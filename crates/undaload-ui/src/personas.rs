//! Seguir a quien sea: escritoras, artistas, directores y canales de vídeo. Quién es se averigua en
//! las fichas públicas, se pregunta una sola vez si hay dos con ese nombre, y de lo que saque se avisa
//! con lo que haga falta para bajarlo.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use undaload_engines::fallos::HaFallado as _;

use serde::{Deserialize, Serialize};
use undaload_sources::autoria::{self, Clase, Ficha, Obra};
use undaload_sources::net::HttpTransport;
use undaload_sources::publicacion::nombre_llano;
use undaload_sources::{Category, SourceKind};

use crate::avisos_del_mac::{self, AvisoDelMac, Destino};
use crate::biblioteca::acciones::{self, Vuelta};
use crate::consultor::{self, InfraRed};
use crate::errores::Sujeto;
use crate::motivo::Motivo;
use crate::novedades;
use crate::runtime::{self, Evento};
use crate::seguidos::{self, Conocidas, Seguidos};
use crate::seguir_webs::Seguido;
use crate::state::{Dialogo, Resultado, State, Tono};

/// Cada cuánto se miran las obras de alguien: sus fichas cambian poco y piden calma.
const CADA_CUANTO: i64 = 6 * 60 * 60;
/// Obras nuevas de las que se avisa por persona en una vuelta.
const POR_PERSONA: usize = 3;
/// Y si además se bajan solas.
const POR_PERSONA_SI_BAJA: usize = 50;
/// Lo que se deja entre dos preguntas: `MusicBrainz` no admite más de una por segundo.
const PAUSA: std::time::Duration = std::time::Duration::from_millis(1_100);

/// Alguien que se sigue, tal como se guarda.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Persona {
    /// Con qué se piden sus obras.
    pub id: String,
    /// Cómo se llama.
    pub nombre: String,
    /// Lo que la distingue.
    pub dato: String,
    /// Cuándo se empezó a seguir, en segundos Unix.
    pub desde: i64,
    /// Lo nuevo se baja solo, además de avisar.
    pub bajar: bool,
}

impl Persona {
    /// ¿Tiene forma de ficha? Lo que llega de un archivo ajeno no siempre.
    pub fn vale(&self) -> bool {
        let conocida = self
            .id
            .split_once(':')
            .is_some_and(|(de, _)| matches!(de, "ol" | "mb" | "wd" | "yt" | "pt" | "jr"));
        // Una dirección o lo que se busca ocupan más que un código.
        let (conocida, cabe) = match crate::seguir_webs::Seguido::leer(&self.id) {
            Some(suyo) => (suyo.vale(), 1_000),
            None => (conocida, 200),
        };
        conocida && self.id.len() <= cabe && !self.nombre.is_empty() && self.nombre.len() <= 200
    }

    /// Qué se sigue de ella, por su identificador.
    pub fn clase(&self) -> Clase {
        match self.id.split_once(':').map(|(de, _)| de) {
            Some("ol") => Clase::Autoria,
            Some("mb") => Clase::Artista,
            Some("wd") => Clase::Direccion,
            Some("jr") => Clase::Juego,
            _ => Clase::Canal,
        }
    }
}

/// Cómo se llaman sus obras, para decirlo en el aviso.
pub fn de_que(clase: Clase) -> &'static str {
    match clase {
        Clase::Autoria => t!("Libro nuevo"),
        Clase::Artista => t!("Disco nuevo"),
        Clase::Direccion => t!("Película nueva"),
        Clase::Canal => t!("Vídeo nuevo"),
        Clase::Juego => t!("Versión nueva para Mac"),
    }
}

/// Lo mismo, según de qué se siga: lo nuevo de una búsqueda puede ser cualquier cosa.
pub fn que_ha_salido(persona: &str, clase: Clase) -> &'static str {
    match crate::seguir_webs::Seguido::leer(persona) {
        Some(crate::seguir_webs::Seguido::Busqueda { .. }) => t!("Resultado nuevo"),
        Some(crate::seguir_webs::Seguido::Pelicula { .. }) => t!("Ya se puede ver"),
        _ => de_que(clase),
    }
}

/// Qué se puede hacer con una obra nueva.
#[derive(Clone, Debug)]
pub enum Salida {
    /// Ya hay una copia que bajar.
    Copia(Box<Resultado>),
    /// Es un vídeo: se baja desde su página.
    Pagina(String),
    /// Aún no hay copias: se puede buscar.
    Buscar(String),
    /// Es la versión de un juego: se abre su ficha, por su identificador.
    Juego(String),
}

/// Con lo que dice su título: de ahí salen su nombre y las reglas que le tocan.
fn de_copia(mut copia: Resultado) -> Salida {
    consultor::poner_ficha(&mut copia);
    Salida::Copia(Box::new(copia))
}

/// Una obra nueva de alguien que se sigue.
#[derive(Clone, Debug)]
pub struct Estreno {
    /// De quién, por su identificador.
    pub persona: String,
    /// Su nombre.
    pub de: String,
    /// Identificador de la obra.
    pub obra: String,
    /// Título.
    pub titulo: String,
    /// Qué es.
    pub clase: Clase,
    /// Qué se puede hacer con ella.
    pub salida: Salida,
}

/// Lo que han dado las personas seguidas en una vuelta.
#[derive(Debug, Default)]
pub struct Ronda {
    /// Obras de las que avisar.
    pub estrenos: Vec<Estreno>,
    /// Qué pasa con cada una, por su identificador.
    pub motivos: Vec<(String, Motivo)>,
}

/// Busca en todas las fichas a quien se llama así. Con `clase`, solo en la suya. Devuelve una si está
/// claro y varias si hay que preguntar.
///
/// # Errors
/// Por qué no se puede preguntar. Sin nada escrito, que no ha contestado quien podía saberlo: hay que insistir.
pub async fn quien_es(
    nombre: &str,
    clase: Option<Clase>,
    infra: &InfraRed,
) -> Result<Vec<Ficha>, String> {
    let sin_red = t!("No se puede preguntar ahora por quién es");
    let autores = red(infra, SourceKind::OpenLibrary).ok_or(sin_red)?;
    let otras = red(infra, SourceKind::GitHub).ok_or(sin_red)?;
    let videos = red(infra, SourceKind::PeerTube).ok_or(sin_red)?;
    let toca = |suya: Clase| clase.is_none_or(|c| c == suya);
    let (libros, discos, wikidata, canales) = tokio::join!(
        async {
            match toca(Clase::Autoria) {
                true => autoria::buscar_autores(autores.as_ref(), nombre).await,
                false => Ok(Vec::new()),
            }
        },
        async {
            match toca(Clase::Artista) {
                true => autoria::buscar_artistas(otras.as_ref(), nombre).await,
                false => Ok(Vec::new()),
            }
        },
        async {
            match toca(Clase::Direccion) || toca(Clase::Canal) {
                true => autoria::buscar_en_wikidata(otras.as_ref(), nombre).await,
                false => Ok(Vec::new()),
            }
        },
        async {
            match toca(Clase::Canal) {
                true => autoria::buscar_canales(videos.as_ref(), nombre).await,
                false => Ok(Vec::new()),
            }
        },
    );
    let fichas = de_quien_conteste([libros, discos, wikidata, canales])?;
    let suyas = fichas.into_iter().filter(|f| toca(f.clase)).collect();
    Ok(autoria::quienes(nombre, suyas))
}

/// Lo de las que han contestado. Si no traen a nadie y alguna calla, no se sabe si está.
fn de_quien_conteste(partes: [Result<Vec<Ficha>, String>; 4]) -> Result<Vec<Ficha>, String> {
    let (mut fichas, mut callan) = (Vec::new(), false);
    for parte in partes {
        match parte {
            Ok(suyas) => fichas.extend(suyas),
            Err(motivo) => {
                callan = true;
                undaload_sistema::diario::anotar("fichas", motivo);
            }
        }
    }
    if fichas.is_empty() && callan {
        return Err(String::new());
    }
    Ok(fichas)
}

fn red(infra: &InfraRed, kind: SourceKind) -> Option<Arc<dyn HttpTransport>> {
    infra.transporte_de_fichas(kind)
}

/// Días desde 1970 de una fecha «2026-03-14».
fn dia_de(fecha: &str) -> Option<i64> {
    let mut partes = fecha.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (año, mes, dia) = (partes.next()??, partes.next()??, partes.next()??);
    Some(crate::formato::dias_hasta(año, mes, dia))
}

/// ¿Es una obra posterior a cuando se empezó a seguir? Sin fecha no se sabe: vale que sea nueva en
/// la ficha.
fn reciente(obra: &Obra, desde: i64, clase: Clase) -> bool {
    // Un canal fecha cada vídeo al día, y su lista es corta: si se borra uno, entra otro antiguo.
    if clase == Clase::Canal {
        return dia_de(&obra.fecha).is_none_or(|dia| dia >= desde / 86_400 - 1);
    }
    // Un proyecto solo da versiones: la que no estaba es nueva.
    if clase == Clase::Juego {
        return true;
    }
    // Las fechas de los catálogos bailan: se admite el año anterior.
    let año_desde = 1970 + desde / 31_556_952 - 1;
    obra.fecha
        .get(..4)
        .and_then(|a| a.parse::<i64>().ok())
        .is_none_or(|año| año >= año_desde)
}

/// De lo que hay en la ficha, lo que toca mirar en esta vuelta: primero las obras de las que aún no
/// se ha avisado y después algunas de las avisadas sin copias, por turnos.
fn por_contar(obras: Vec<Obra>, conocidas: &Conocidas, persona: &Persona, ahora: i64) -> Vec<Obra> {
    let (mut pendientes, mut nuevas): (Vec<Obra>, Vec<Obra>) = obras
        .into_iter()
        .filter(|o| !conocidas.ids.contains(&o.id) && reciente(o, persona.desde, persona.clase()))
        .partition(|o| conocidas.avisadas.contains(&o.id));
    // De lo que se baja solo no se deja nada para otro día.
    nuevas.truncate(if persona.bajar {
        POR_PERSONA_SI_BAJA
    } else {
        POR_PERSONA
    });
    if !pendientes.is_empty() {
        let turno = usize::try_from(ahora / CADA_CUANTO).unwrap_or(0) * POR_PERSONA;
        let inicio = turno % pendientes.len();
        pendientes.rotate_left(inicio);
        pendientes.truncate(POR_PERSONA);
    }
    nuevas.extend(pendientes);
    nuevas
}

/// ¿Es `r` esa obra de esa persona? Todas las palabras de una y de otra tienen que estar.
fn es_la_obra(r: &Resultado, obra: &str, de: &str, clase: Clase) -> bool {
    let suyas = nombre_llano(&r.hit.title);
    let esta = |texto: &str| nombre_llano(texto).iter().all(|p| suyas.contains(p));
    // Una película no suele llevar en el título quién la dirigió.
    esta(obra) && (clase == Clase::Direccion || esta(de))
}

async fn buscar_copia(
    obra: &Obra,
    persona: &Persona,
    seguidos: &Seguidos,
    infra: &Arc<InfraRed>,
) -> Option<Resultado> {
    let clase = persona.clase();
    let (categoria, consulta) = match clase {
        Clase::Autoria => (
            Category::Libros,
            format!("{} {}", obra.titulo, persona.nombre),
        ),
        Clase::Artista => (
            Category::Music,
            format!("{} {}", persona.nombre, obra.titulo),
        ),
        Clase::Direccion => (
            Category::Movies,
            format!(
                "{} {}",
                obra.titulo,
                obra.fecha.get(..4).unwrap_or_default()
            ),
        ),
        Clase::Canal | Clase::Juego => return None,
    };
    let mut tareas = tokio::task::JoinSet::new();
    // Una publicación de una plataforma no es una copia que se pueda guardar sola.
    let fuentes = consultor::fuentes_para(Some(categoria));
    for kind in fuentes.into_iter().filter(|k| !k.es_plataforma()) {
        let (consulta, infra) = (consulta.clone(), infra.clone());
        tareas.spawn(async move {
            consultor::consultar(kind, &consulta, Some(categoria), &infra).await
        });
    }
    let mut copias = Vec::new();
    while let Some(fin) = tareas.join_next().await {
        if let Ok(Ok(mas)) = fin {
            copias.extend(mas);
        }
    }
    copias.retain(|r| es_la_obra(r, &obra.titulo, &persona.nombre, clase));
    let criterio = seguidos::abrir(seguidos).criterio.clone();
    crate::eleccion::elegir(&copias, &criterio).cloned()
}

/// Mira qué ha sacado cada persona que toque mirar.
pub async fn mirar(
    seguidos: &Seguidos,
    infra: &Arc<InfraRed>,
    motores: &undaload_engines::manager::EngineManager,
    ahora: i64,
) -> Ronda {
    let personas = seguidos::abrir(seguidos).personas.clone();
    let mut ronda = Ronda::default();
    for persona in personas {
        let conocidas = {
            let registro = seguidos::abrir(seguidos);
            registro.obras.get(&persona.id).cloned()
        };
        if conocidas
            .as_ref()
            .is_some_and(|c| ahora - c.mirada < CADA_CUANTO)
        {
            continue;
        }
        if let Some(crate::seguir_webs::Seguido::Pelicula { titulo, año }) =
            crate::seguir_webs::Seguido::leer(&persona.id)
        {
            // Ya se avisó y espera a que la persona haga sitio o la baje.
            if conocidas.is_some_and(|c| c.ids.contains(&persona.id)) {
                continue;
            }
            let motivo = match crate::quiero::mirar(&titulo, año, seguidos, infra, ahora).await {
                crate::quiero::Hallada::Esta(copia) => {
                    ronda.estrenos.push(Estreno {
                        persona: persona.id.clone(),
                        de: persona.dato.clone(),
                        obra: persona.id.clone(),
                        titulo: persona.nombre.clone(),
                        clase: Clase::Direccion,
                        salida: Salida::Copia(copia),
                    });
                    Motivo::Esperando
                }
                crate::quiero::Hallada::AunNo(motivo) => motivo,
            };
            // Sin respuesta no se ha mirado: se repite en la vuelta siguiente.
            if motivo != Motivo::SinFuentes {
                let suya = {
                    let mut registro = seguidos::abrir(seguidos);
                    registro.obras.entry(persona.id.clone()).or_default().mirada = ahora;
                    registro.por_guardar()
                };
                let _ = suya.escribir().ha_fallado("seguidos");
            }
            ronda.motivos.push((persona.id, motivo));
            continue;
        }
        // Lo que llega de una búsqueda ya es la copia: no hay que buscarla después.
        let mut copias = std::collections::HashMap::new();
        let halladas = if let Some(suyo) = crate::seguir_webs::Seguido::leer(&persona.id) {
            suyo.lo_que_hay(motores, infra, &mut copias).await
        } else {
            let Some(red) = red(infra, SourceKind::GitHub) else {
                break;
            };
            tokio::time::sleep(PAUSA).await;
            autoria::obras(red.as_ref(), &persona.id).await
        };
        let Ok(obras) = halladas else {
            ronda.motivos.push((persona.id, Motivo::SinFuentes));
            continue;
        };
        // La primera vez, todo lo que hay ya es de antes.
        let Some(conocidas) = conocidas else {
            let suya = {
                let mut registro = seguidos::abrir(seguidos);
                let apunte = registro.obras.entry(persona.id.clone()).or_default();
                apunte.mirada = ahora;
                apunte.ids = obras.into_iter().map(|o| o.id).collect();
                registro.por_guardar()
            };
            let _ = suya.escribir().ha_fallado("seguidos");
            ronda.motivos.push((persona.id, Motivo::SinObrasNuevas));
            continue;
        };
        let mut motivo = Motivo::SinObrasNuevas;
        let nuevas = por_contar(obras, &conocidas, &persona, ahora);
        for obra in nuevas {
            let salida = if let Some((_, juego)) = persona
                .id
                .split_once(':')
                .filter(|_| persona.clase() == Clase::Juego)
            {
                Salida::Juego(juego.to_owned())
            } else if let Some(copia) = copias.remove(&obra.id) {
                de_copia(copia)
            } else if let Some(url) = &obra.url {
                Salida::Pagina(url.clone())
            } else if let Some(copia) = buscar_copia(&obra, &persona, seguidos, infra).await {
                de_copia(copia)
            } else {
                // Se sigue preguntando por ella hasta que aparezca; el aviso sale una vez.
                motivo = Motivo::SinCopias;
                if conocidas.avisadas.contains(&obra.id) {
                    continue;
                }
                Salida::Buscar(format!("{} {}", persona.nombre, obra.titulo))
            };
            ronda.estrenos.push(Estreno {
                persona: persona.id.clone(),
                de: persona.nombre.clone(),
                obra: obra.id,
                titulo: obra.titulo,
                clase: persona.clase(),
                salida,
            });
        }
        // Solo la hora: lo avisado lo apunta la interfaz cuando lo recibe.
        let suya = {
            let mut registro = seguidos::abrir(seguidos);
            registro.obras.entry(persona.id.clone()).or_default().mirada = ahora;
            registro.por_guardar()
        };
        let _ = suya.escribir().ha_fallado("seguidos");
        ronda.motivos.push((persona.id, motivo));
    }
    ronda
}

/// De quién es un resultado, si su título lo dice: «Artista - Disco» o «Título — Autora».
pub fn firmado_por(r: &Resultado) -> Option<(Clase, String)> {
    let (clase, nombre) = match r.hit.category {
        Category::Music => (Clase::Artista, r.ficha.titulo.split_once(" - ")?.0),
        Category::Libros => (
            Clase::Autoria,
            r.ficha
                .titulo
                .rsplit_once(" — ")
                .or_else(|| r.ficha.titulo.rsplit_once(" by "))?
                .1,
        ),
        _ => return None,
    };
    let nombre = nombre.trim();
    // «Varios artistas» no es nadie a quien seguir.
    let llano = nombre_llano(nombre);
    let nadie = llano
        .first()
        .is_none_or(|p| p == "various" || p == "varios");
    (!nadie && llano.len() <= 6).then(|| (clase, nombre.to_owned()))
}

/// El nombre que se pide seguir con una frase: «avísame de lo nuevo de …».
pub fn pedida_en(frase: &str) -> Option<String> {
    const FORMAS: [&[&str]; 6] = [
        &["avisame", "de", "lo", "nuevo", "de"],
        &["avisame", "de", "lo", "ultimo", "de"],
        &["avisame", "cuando", "saque", "algo"],
        &["avisame", "cuando", "salga", "algo", "de"],
        &["sigue", "a"],
        &["quiero", "seguir", "a"],
    ];
    let palabras: Vec<&str> = frase.split_whitespace().collect();
    let llanas: Vec<String> = palabras.iter().map(|p| nombre_llano(p).join("")).collect();
    let forma = FORMAS.iter().find(|forma| {
        llanas.len() > forma.len() && llanas.iter().zip(forma.iter()).all(|(a, b)| a == b)
    })?;
    let nombre = palabras[forma.len()..]
        .join(" ")
        .trim_end_matches(['.', '!', '?'])
        .trim_matches(['«', '»', '"'])
        .to_owned();
    // «sigue a la descarga» no es seguir a nadie; «La Oreja de Van Gogh» sí es alguien.
    let resto = &llanas[forma.len()..];
    let de_la_app = matches!(resto[0].as_str(), "esa" | "ese" | "esta" | "este")
        || matches!(resto[0].as_str(), "la" | "las" | "el" | "los")
            && resto.get(1).is_some_and(|p| {
                matches!(
                    p.as_str(),
                    "descarga" | "descargas" | "siguiente" | "otra" | "misma" | "otro" | "mismo"
                )
            });
    // «la serie Silo»: la serie es «Silo».
    let nombre = nombre
        .strip_prefix("la serie ")
        .map_or(nombre.clone(), str::to_owned);
    (!nombre.is_empty() && nombre.split_whitespace().count() <= 6 && !de_la_app).then_some(nombre)
}

/// En qué está la pregunta de a quién seguir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Se escribe el nombre.
    Escribir,
    /// Se pregunta a las fichas.
    Averiguando,
    /// Hay que elegir.
    Elegir(Vec<Ficha>),
    /// No se ha encontrado, o no contestan.
    Fallo(String),
}

/// Abre el cuadro para escribir a quién seguir.
pub fn abrir(s: &mut State) {
    s.abrir(Dialogo::Seguir {
        texto: rune::TextEdit::new(""),
        paso: Paso::Escribir,
        desde_el_chat: false,
    });
}

/// Lo pedido hablando: se enseña a quién se refiere antes de seguir a nadie, porque el nombre puede
/// ser también el de una serie.
pub fn preguntar_por(s: &mut State, nombre: &str) {
    s.abrir(Dialogo::Seguir {
        texto: rune::TextEdit::new(nombre),
        paso: Paso::Escribir,
        desde_el_chat: true,
    });
    averiguar(s, nombre, None);
}

/// ¿Se sigue ya a alguien con ese nombre y de esa clase?
pub fn seguida<'a>(s: &'a State, nombre: &str, clase: Clase) -> Option<&'a Persona> {
    let pedido = nombre_llano(nombre);
    s.preferencias
        .personas
        .iter()
        .find(|p| p.clase() == clase && nombre_llano(&p.nombre) == pedido)
}

/// Por quién se pregunta ahora. Preguntar por otra persona o cerrar el cuadro acaba con lo de antes.
static AHORA: AtomicU64 = AtomicU64::new(0);

fn dejar_de_preguntar() {
    AHORA.fetch_add(1, Ordering::Relaxed);
}

/// Averigua quién es en las fichas públicas. Si no hay dudas se sigue sin preguntar más.
pub fn averiguar(s: &mut State, nombre: &str, clase: Option<Clase>) {
    let nombre = nombre.trim().to_owned();
    if nombre.is_empty() {
        return;
    }
    if !matches!(s.dialogo, Some(Dialogo::Seguir { .. })) {
        s.abrir(Dialogo::Seguir {
            texto: rune::TextEdit::new(nombre.clone()),
            paso: Paso::Escribir,
            desde_el_chat: false,
        });
    }
    let Some(Dialogo::Seguir { paso, .. }) = &mut s.dialogo else {
        return;
    };
    if *paso == Paso::Averiguando {
        return;
    }
    *paso = Paso::Averiguando;
    let infra = s.entorno.infra.clone();
    let buzon = s.entorno.buzon();
    let mia = AHORA.fetch_add(1, Ordering::Relaxed) + 1;
    s.entorno.runtime.spawn(async move {
        // Si no contestan se insiste, cada poco, mientras el cuadro siga abierto.
        let mut espera = 5;
        loop {
            let fin = quien_es(&nombre, clase, &infra).await;
            if AHORA.load(Ordering::Relaxed) != mia {
                return;
            }
            let callan = fin.as_ref().is_err_and(String::is_empty);
            buzon.enviar(Evento::Identidad(nombre.clone(), fin));
            if !callan {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_secs(espera)).await;
            espera = 10;
            if AHORA.load(Ordering::Relaxed) != mia {
                return;
            }
        }
    });
}

/// Lo que dicen las fichas. Si entretanto se cerró el cuadro o se cambió el nombre, ya no interesa.
pub(crate) fn identificada(s: &mut State, nombre: &str, fin: Result<Vec<Ficha>, String>) {
    let Some(Dialogo::Seguir {
        texto,
        paso,
        desde_el_chat,
    }) = &mut s.dialogo
    else {
        return dejar_de_preguntar();
    };
    // Lo pedido hablando se puede seguir ya como serie; si después se sabe quién es, se añade.
    let puede_llegar = *desde_el_chat && matches!(&*paso, Paso::Elegir(f) if f.is_empty());
    if *paso != Paso::Averiguando && !puede_llegar {
        return dejar_de_preguntar();
    }
    // Se escribió otro nombre mientras tanto: lo hallado ya no es suyo.
    if texto.text.trim() != nombre {
        *paso = Paso::Escribir;
        return dejar_de_preguntar();
    }
    match fin {
        // Que no contesten no es que no esté: se sigue mirando quién es.
        Err(motivo) if motivo.is_empty() => {
            if *desde_el_chat {
                *paso = Paso::Elegir(Vec::new());
            }
        }
        Err(motivo) => *paso = Paso::Fallo(motivo),
        // Desde el chat siempre se elige: aunque no haya fichas, puede ser una serie.
        Ok(fichas) if *desde_el_chat => *paso = Paso::Elegir(fichas),
        Ok(fichas) => match fichas.as_slice() {
            [] => *paso = Paso::Fallo(tf!("No encuentro a nadie que se llame «{nombre}»")),
            [una] => {
                let una = una.clone();
                seguir(s, &una);
            }
            _ => *paso = Paso::Elegir(fichas),
        },
    }
}

/// Lo que se guardó de quien es, en el idioma de ahora: se guarda siempre como lo dijo la fuente, en español.
pub(crate) fn dato_dicho(dato: &str) -> String {
    if undaload_idioma::en_espanol() {
        return dato.to_owned();
    }
    let parte = |p: &str| {
        let suya = match p {
            "Libros" => t!("Libros"),
            "Música" => t!("Música"),
            "Cine" => t!("Cine"; "a lo que se dedica alguien"),
            "Canal" => t!("Canal"),
            "Canal de PeerTube" => t!("Canal de PeerTube"),
            "Lista" => t!("Lista"),
            "Búsqueda" => t!("Búsqueda"),
            "grupo" => t!("grupo"; "de música"),
            "orquesta" => t!("orquesta"; "de música"),
            "coro" => t!("coro"; "de música"),
            "artista" => t!("artista"; "de música"),
            _ => {
                return if let Some(año) = p.strip_prefix("desde ") {
                    tf!("desde {año}")
                } else if let Some(fecha) = p.strip_prefix("nacimiento: ") {
                    tf!("nacimiento: {fecha}")
                } else if let Some(cuantos) = p.strip_suffix(" siguiéndolo") {
                    tf!("{cuantos} siguiéndolo")
                } else if let Some(donde) = p.strip_prefix("Búsqueda en ") {
                    tf!("Búsqueda en {}", undaload_idioma::rotulo(donde))
                } else if let Some(obra) = p.strip_prefix('«').and_then(|p| p.strip_suffix('»')) {
                    tf!("«{obra}»")
                } else {
                    p.to_owned()
                };
            }
        };
        suya.to_owned()
    };
    let partes: Vec<String> = dato.split(" · ").map(parte).collect();
    partes.join(" · ")
}

/// Empieza a seguir a quien dice la ficha.
pub fn seguir(s: &mut State, ficha: &Ficha) {
    seguir_a(
        s,
        Persona {
            id: ficha.id.clone(),
            nombre: ficha.nombre.clone(),
            dato: ficha.dato.clone(),
            desde: crate::consultor::ahora(),
            bajar: false,
        },
    );
    s.dialogo = None;
}

/// Baja solo, o deja de bajar, lo nuevo de alguien.
pub fn alternar_bajar(s: &mut State, id: &str) {
    runtime::preferir(s, |p| {
        if let Some(persona) = p.personas.iter_mut().find(|p| p.id == id) {
            persona.bajar = !persona.bajar;
        }
    });
    let Some(p) = s.preferencias.personas.iter().find(|p| p.id == id) else {
        return;
    };
    let (dicho, nombre) = (
        if p.bajar {
            t!("Lo nuevo se descargará solo")
        } else {
            t!("Ya solo te avisaré")
        },
        p.nombre.clone(),
    );
    s.avisar_de(Tono::Bien, dicho, &nombre);
}

/// ¿Se puede bajar solo lo suyo? De un disco o un libro hay que elegir la copia.
#[must_use]
pub fn se_baja_solo(id: &str) -> bool {
    ["yt:", "pt:"].iter().any(|de| id.starts_with(de))
        || crate::seguir_webs::Seguido::leer(id).is_some()
}

/// Empieza a seguirla.
pub(crate) fn seguir_a(s: &mut State, persona: Persona) {
    if !s.preferencias.personas.iter().any(|p| p.id == persona.id) {
        runtime::preferir(s, |p| p.personas.push(persona.clone()));
        runtime::mirar_novedades(s);
    }
    if crate::quiero::es_una(&persona.id) {
        let dicho = t!("La descargaré en cuanto haya una buena copia");
        s.avisar_de(Tono::Bien, dicho, &persona.nombre);
        return;
    }
    s.avisar_de(
        Tono::Bien,
        format!(
            "{}: {}",
            if persona.bajar {
                t!("Se descargará solo")
            } else {
                t!("Te avisaré")
            },
            crate::formato::minuscula(que_ha_salido(&persona.id, persona.clase()))
        ),
        &persona.nombre,
    );
}

/// Lo que pasa al pulsarla en el lateral.
pub(crate) fn que_se_ve(p: &Persona) -> &'static str {
    match Seguido::leer(&p.id) {
        Some(Seguido::Canal(_) | Seguido::Lista(_)) => t!("Ver lo que trae"),
        Some(Seguido::Busqueda { .. }) => t!("Buscar otra vez"),
        Some(Seguido::Pelicula { .. }) => t!("Buscarla ahora"),
        None => t!("Buscar lo suyo"),
    }
}

/// Lleva a lo suyo: la ficha de un juego, lo que trae una lista, su búsqueda o lo que pida arreglar.
pub(crate) fn ir_a_lo_suyo(s: &mut State, id: &str) {
    match Seguido::leer(id) {
        // De una lista se ve lo que trae; una búsqueda se repite como se hizo.
        Some(Seguido::Canal(url) | Seguido::Lista(url)) => runtime::abrir_enlace(s, &url),
        Some(Seguido::Busqueda { categoria, texto }) => {
            s.categoria = categoria;
            runtime::buscar_texto(s, &texto);
        }
        Some(Seguido::Pelicula { titulo, año }) => {
            let año = año.map(|a| format!(" {a}")).unwrap_or_default();
            runtime::buscar_texto(s, &format!("{titulo}{año}"));
        }
        None => {
            let salida = s.motivos_seguido.get(id).and_then(|m| m.salida());
            let suya = s.preferencias.personas.iter().find(|p| p.id == id);
            if let Some(nombre) = suya.map(|p| p.nombre.clone()) {
                salida
                    .unwrap_or(crate::motivo::Salida::Buscar)
                    .ir(s, &nombre);
            }
        }
    }
}

/// Alguien que se ha dejado de seguir, con todo lo que se sabía. Sin lo que ya se conocía de sus obras, al volver
/// a seguirla lo viejo parecería nuevo.
#[derive(Clone, Debug)]
pub struct Dejada {
    persona: Persona,
    /// En qué puesto de la lista estaba.
    puesto: usize,
    conocidas: Option<Conocidas>,
    estrenos: Vec<Estreno>,
    motivo: Option<Motivo>,
}

impl PartialEq for Dejada {
    fn eq(&self, otra: &Self) -> bool {
        self.persona == otra.persona && self.puesto == otra.puesto
    }
}

impl Dejada {
    pub fn nombre(&self) -> &str {
        &self.persona.nombre
    }
}

/// Vuelve a seguirla, como estaba.
pub(crate) fn recoger(s: &mut State, d: Dejada) {
    let id = d.persona.id.clone();
    if s.preferencias.personas.iter().any(|p| p.id == id) {
        return;
    }
    if let Some(conocidas) = d.conocidas {
        let mut registro = seguidos::abrir(&s.entorno.seguidos);
        registro.obras.insert(id.clone(), conocidas);
        let suya = registro.por_guardar();
        s.entorno.en_fila(move || {
            let _ = suya.escribir().ha_fallado("seguidos");
        });
    }
    s.estrenos.extend(d.estrenos);
    novedades::guardar(s, || ());
    s.motivos_seguido.extend(d.motivo.map(|m| (id, m)));
    runtime::preferir(s, |p| {
        let puesto = d.puesto.min(p.personas.len());
        p.personas.insert(puesto, d.persona);
    });
}

/// Deja de seguirla y olvida lo que se sabía de sus obras. Se puede deshacer.
pub fn dejar(s: &mut State, id: &str) {
    let Some((puesto, persona)) = s
        .preferencias
        .personas
        .iter()
        .enumerate()
        .find(|(_, p)| p.id == id)
        .map(|(i, p)| (i, p.clone()))
    else {
        return;
    };
    let nombre = persona.nombre.clone();
    let estrenos = s.estrenos.extract_if(.., |e| e.persona == id).collect();
    novedades::guardar(s, || ());
    let motivo = s.motivos_seguido.remove(id);
    let conocidas = {
        let mut registro = seguidos::abrir(&s.entorno.seguidos);
        let suyas = registro.obras.remove(id);
        let suya = registro.por_guardar();
        s.entorno.en_fila(move || {
            // Si no se puede escribir queda un apunte de sobra, que no hace nada.
            let _ = suya.escribir();
        });
        suyas
    };
    runtime::preferir(s, |p| p.personas.retain(|x| x.id != id));
    acciones::apilar(
        s,
        Vuelta::Seguida(Box::new(Dejada {
            persona,
            puesto,
            conocidas,
            estrenos,
            motivo,
        })),
    );
    s.avisar_con_vuelta(t!("Dejaste de seguir"), nombre);
}

/// Cuenta las obras nuevas y, con el aviso ya dado, las apunta.
pub(crate) fn recibir(s: &mut State, ronda: Ronda) {
    s.motivos_seguido.extend(ronda.motivos);
    for estreno in ronda.estrenos {
        let titulo = format!("{}: {}", estreno.de, estreno.titulo);
        let de = que_ha_salido(&estreno.persona, estreno.clase);
        let solo = s
            .preferencias
            .personas
            .iter()
            .any(|p| p.id == estreno.persona && p.bajar && se_baja_solo(&p.id));
        let aviso = if crate::fuera::se_calla(s, || avisos_del_mac::es_de_adultos(&titulo)) {
            (t!("Hay algo nuevo"), t!("De lo que sigues en Undaload"))
        } else {
            (de, &*titulo)
        };
        crate::sistema::avisar(
            s.permiso_avisos,
            &AvisoDelMac::nuevo(&estreno.obra, aviso.0, aviso.1, Destino::Descargas),
        );
        s.avisar_de(Tono::Bien, de, &titulo);
        novedades::llega_obra(s, estreno.clone());
        let consta = novedades::guardar(s, || ());
        let suya = {
            let mut registro = seguidos::abrir(&s.entorno.seguidos);
            let apunte = registro.obras.entry(estreno.persona.clone()).or_default();
            // Sin copias se sigue buscando: solo se apunta que ya se avisó.
            let lista = match estreno.salida {
                Salida::Buscar(_) => &mut apunte.avisadas,
                Salida::Copia(_) | Salida::Pagina(_) | Salida::Juego(_) => &mut apunte.ids,
            };
            lista.push(estreno.obra.clone());
            registro.por_guardar()
        };
        // Sin constar lo nuevo no se da por avisado: al abrir otra vez se repite.
        s.entorno.en_fila_y(
            move || if consta.ya() { suya.escribir() } else { Ok(()) },
            |s, fin| {
                if let Err(error) = fin {
                    s.avisar(
                        Tono::Mal(Sujeto::LaApp),
                        tf!(
                            "No se pudo guardar lo que sigues: {}",
                            undaload_engines::fallos::en_frase(error)
                        ),
                    );
                }
            },
        );
        // Lo que ya está en marcha no hay que ofrecerlo.
        let en_marcha = solo
            && match &estreno.salida {
                Salida::Pagina(url) => {
                    crate::paginas::bajar_lo_nuevo(s, url, &estreno.titulo, &estreno.de);
                    true
                }
                Salida::Copia(r) => runtime::descargar_solo(s, r),
                Salida::Buscar(_) | Salida::Juego(_) => false,
            };
        if en_marcha {
            novedades::quitar_obra(s, &estreno.obra);
            crate::quiero::llego(s, &estreno.persona);
        }
    }
}

/// El botón de un aviso: baja la copia, abre la página del vídeo o la busca. Con eso deja de ser nueva.
pub fn hacer(s: &mut State, obra: &str) {
    let Some((salida, de)) = s
        .estrenos
        .iter()
        .find(|e| e.obra == obra)
        .map(|e| (e.salida.clone(), e.persona.clone()))
    else {
        return;
    };
    novedades::quitar_obra(s, obra);
    crate::quiero::llego(s, &de);
    match salida {
        Salida::Copia(r) => runtime::descargar(s, &r),
        Salida::Pagina(url) => runtime::abrir_enlace(s, &url),
        Salida::Buscar(texto) => runtime::buscar_texto(s, &texto),
        Salida::Juego(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alguien(nombre: &str) -> Ficha {
        Ficha {
            id: format!("wd:{nombre}"),
            nombre: nombre.to_owned(),
            dato: "Cine · directora".to_owned(),
            clase: Clase::Direccion,
            peso: 1,
        }
    }

    /// «No encuentro a nadie» solo se dice si han contestado todas.
    #[test]
    fn si_una_calla_no_se_da_por_buscado() {
        let cae = || Err("contesta 503".to_owned());
        let nadie = || Ok(Vec::new());
        assert_eq!(
            de_quien_conteste([nadie(), nadie(), nadie(), nadie()]),
            Ok(Vec::new())
        );
        assert_eq!(
            de_quien_conteste([nadie(), nadie(), cae(), nadie()]),
            Err(String::new())
        );
        let una = alguien("Agnès Varda");
        assert_eq!(
            de_quien_conteste([cae(), Ok(vec![una.clone()]), cae(), cae()]),
            Ok(vec![una])
        );
    }

    #[test]
    fn mientras_no_contestan_se_sigue_mirando_y_cuando_llega_aparece() {
        let cuadro = |chat: bool| {
            let mut s = State::default();
            s.abrir(Dialogo::Seguir {
                texto: rune::TextEdit::new("Varda"),
                paso: Paso::Averiguando,
                desde_el_chat: chat,
            });
            s
        };
        let paso = |s: &State| match &s.dialogo {
            Some(Dialogo::Seguir { paso, .. }) => paso.clone(),
            _ => panic!("se ha cerrado"),
        };
        let dos = || vec![alguien("Agnès Varda"), alguien("Rosalie Varda")];

        let mut s = cuadro(false);
        identificada(&mut s, "Varda", Err(String::new()));
        assert_eq!(paso(&s), Paso::Averiguando);
        identificada(&mut s, "Varda", Ok(dos()));
        assert_eq!(paso(&s), Paso::Elegir(dos()));

        // Han contestado y no está: ahora sí se dice.
        let mut s = cuadro(false);
        identificada(&mut s, "Varda", Ok(Vec::new()));
        assert!(matches!(paso(&s), Paso::Fallo(m) if m.contains("Varda")));

        // Hablando, la serie se puede elegir sin esperar, y quien llegue después se añade.
        let mut s = cuadro(true);
        identificada(&mut s, "Varda", Err(String::new()));
        assert_eq!(paso(&s), Paso::Elegir(Vec::new()));
        identificada(&mut s, "Varda", Ok(dos()));
        assert_eq!(paso(&s), Paso::Elegir(dos()));
    }

    /// Dejar de seguir se deshace entero: en su puesto y sabiendo lo que ya se conocía, que si no parecería nuevo.
    #[test]
    fn de_quien_es_se_dice_en_el_idioma_de_ahora() {
        let en =
            |dato: &str| undaload_idioma::con(undaload_idioma::Idioma::Ingles, || dato_dicho(dato));
        assert_eq!(
            en("Canal de PeerTube · tilvids.com · 12 siguiéndolo"),
            "PeerTube channel · tilvids.com · 12 followers"
        );
        assert_eq!(
            en("Música · grupo · Spain · desde 1994"),
            "Music · group · Spain · since 1994"
        );
        assert_eq!(
            en("Libros · nacimiento: 1929 · «Los desposeídos»"),
            "Books · born 1929 · “Los desposeídos”"
        );
        assert_eq!(en("Búsqueda en Libros"), "Search in Books");
        assert_eq!(dato_dicho("Cine · directora"), "Cine · directora");
    }

    #[test]
    fn dejar_de_seguir_se_deshace_como_estaba() {
        let mut s = State::default();
        let persona = |id: &str| Persona {
            id: id.to_owned(),
            nombre: format!("Nombre de {id}"),
            ..Persona::default()
        };
        s.preferencias.personas = ["a", "b", "c"].map(persona).to_vec();
        let conocidas = Conocidas {
            mirada: 7,
            ids: vec!["obra-vieja".to_owned()],
            ..Conocidas::default()
        };
        seguidos::abrir(&s.entorno.seguidos)
            .obras
            .insert("b".to_owned(), conocidas.clone());
        dejar(&mut s, "b");
        assert_eq!(s.preferencias.personas.len(), 2);
        assert!(!seguidos::abrir(&s.entorno.seguidos).obras.contains_key("b"));
        assert!(acciones::deshacer_aqui(&mut s));
        let ids: Vec<&str> = s.preferencias.personas.iter().map(|p| &*p.id).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(
            seguidos::abrir(&s.entorno.seguidos).obras.get("b"),
            Some(&conocidas)
        );
        assert!(!acciones::deshacer_aqui(&mut s), "ya no queda nada");
    }

    #[test]
    fn la_frase_de_seguir_se_entiende_y_no_se_confunde() {
        for (frase, nombre) in [
            ("Avísame de lo nuevo de Rosalía", "Rosalía"),
            (
                "avisame de lo nuevo de «Ursula K. Le Guin».",
                "Ursula K. Le Guin",
            ),
            ("Sigue a Blender Studio", "Blender Studio"),
            ("sigue a La Oreja de Van Gogh", "La Oreja de Van Gogh"),
            ("avísame de lo nuevo de la serie Silo", "Silo"),
        ] {
            assert_eq!(pedida_en(frase).as_deref(), Some(nombre), "{frase}");
        }
        for frase in [
            "sigue a la descarga",
            "sigue con todo",
            "busca lo nuevo de Rosalía",
            "avísame de lo nuevo de",
        ] {
            assert_eq!(pedida_en(frase), None, "{frase}");
        }
    }

    fn obra(id: &str, fecha: &str) -> Obra {
        Obra {
            id: id.to_owned(),
            titulo: id.to_owned(),
            fecha: fecha.to_owned(),
            url: None,
        }
    }

    // Finales de 2026: el 11 de diciembre.
    const DESDE: i64 = 1_797_000_000;

    #[test]
    fn lo_de_hace_anos_no_es_nuevo_aunque_entre_ahora_en_la_ficha() {
        let disco = |f| reciente(&obra("x", f), DESDE, Clase::Artista);
        assert!(disco("2026-03-01"));
        assert!(disco(""));
        assert!(!disco("1969"));
        // En un canal cuenta el día: lo de marzo ya estaba cuando se empezó a seguir.
        let video = |f| reciente(&obra("x", f), DESDE, Clase::Canal);
        assert!(!video("2026-03-01"));
        assert!(video("2026-12-20"));
        assert_eq!(dia_de("1970-01-01"), Some(0));
        assert_eq!(dia_de("2026-12-11"), Some(DESDE / 86_400));
    }

    #[test]
    fn las_avisadas_sin_copias_no_tapan_a_las_nuevas() {
        let persona = Persona {
            id: "mb:x".to_owned(),
            nombre: "X".to_owned(),
            desde: DESDE,
            ..Persona::default()
        };
        let conocidas = Conocidas {
            avisadas: ["a", "b", "c", "d"].map(str::to_owned).to_vec(),
            ..Conocidas::default()
        };
        let obras = ["a", "b", "c", "d", "nueva"].map(|i| obra(i, "2026"));
        let toca = |ahora| -> Vec<String> {
            por_contar(obras.to_vec(), &conocidas, &persona, ahora)
                .into_iter()
                .map(|o| o.id)
                .collect()
        };
        let primera = toca(0);
        assert_eq!(primera[0], "nueva");
        assert_eq!(primera.len(), 1 + POR_PERSONA);
        // En la vuelta siguiente se miran las que quedaron fuera.
        assert!(!primera.contains(&"d".to_owned()));
        assert!(toca(CADA_CUANTO).contains(&"d".to_owned()));
    }
}
