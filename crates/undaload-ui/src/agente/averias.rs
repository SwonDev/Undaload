//! «Me falla esto»: qué le pasa a algo de la app y qué se prueba ahora. La causa la mide la app; el modelo solo traduce
//! lo que cuenta la persona a una de las palabras de [`Falla`].
//!
//! Se prueba una cosa cada vez y ninguna dos veces. Aquí no se cambia nada: lo que toque lo pide el modelo con sus
//! herramientas y pasa por el permiso de siempre. Que un vídeo se ve bien solo lo sabe quien lo ve, así que un arreglo
//! se apunta como bueno cuando ella lo dice, y la próxima vez que le pase lo mismo a algo parecido va el primero.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use undaload_brain::acciones::{Aparato, Faena};
use undaload_brain::agente::orden::{Averiado, DeSuMenu, DelMac, Falla, Orden, SIGUE_IGUAL, YA_VA};
use undaload_engines::EngineKind;
use undaload_engines::componentes::Componente;
use undaload_engines::taller::{Fallo, Lanzador, Limites, Taller};
use undaload_engines::tecnica::Tecnica;

use super::asas::Cosa;
use crate::conexion;
use crate::descarga::{self, Que, Situacion};
use crate::modelo::Modelo;
use crate::state::{Fila, State};

/// Los que se recuerdan.
const MAX_RECORDADOS: usize = 60;

/// Algo que se puede probar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arreglo {
    /// Repasar sus datos en el disco: lo que falte se vuelve a pedir.
    Repasar,
    /// Que la imagen no la saque el chip de vídeo.
    SinGrafica,
    /// Una copia que abre cualquier programa del Mac.
    Copia,
    /// Una más ligera.
    CopiaLigera,
    Epub,
    Descomprimir,
    /// Buscar otros y ajustarlos a esa copia.
    Subtitulos,
    /// Por dónde suena el Mac.
    Sonido,
    /// Qué lo tiene ocupado.
    Carga,
    /// Otra distinta de lo mismo.
    Otra,
}

impl Arreglo {
    /// Con qué se hace.
    fn con(self) -> &'static str {
        match self {
            Self::Repasar => "con_una_descarga, comprobar",
            Self::SinGrafica => "con_una_descarga, imagen_sin_la_grafica",
            Self::Copia => "hacer, convertir_mac",
            Self::CopiaLigera => "hacer, convertir_movil",
            Self::Epub => "con_una_descarga, pasar_a_epub",
            Self::Descomprimir => "hacer, descomprimir",
            Self::Subtitulos => "subtitulos, con su idioma: busca otros y los ajusta",
            Self::Sonido => "mirar_mac, sonido",
            Self::Carga => "mirar_mac, va_lento",
            Self::Otra => "buscar otra copia y ofrecérsela",
        }
    }

    fn es(self, orden: &Orden) -> bool {
        let convierte = |a: Aparato| matches!(orden, Orden::Hacer { pasos, .. } if pasos.contains(&Faena::Convertir(Some(a))));
        match self {
            Self::Repasar => matches!(orden, Orden::Comprobar(_)),
            Self::SinGrafica => matches!(orden, Orden::SinGrafica(_)),
            Self::Copia => convierte(Aparato::Mac),
            Self::CopiaLigera => convierte(Aparato::Movil),
            Self::Epub => matches!(
                orden,
                Orden::DeSuMenu {
                    que: DeSuMenu::Epub,
                    ..
                }
            ),
            Self::Descomprimir => {
                matches!(orden, Orden::Hacer { pasos, .. } if pasos.contains(&Faena::Descomprimir))
            }
            Self::Subtitulos => matches!(orden, Orden::Subtitulos { .. }),
            Self::Sonido => matches!(orden, Orden::MirarMac(DelMac::Sonido)),
            Self::Carga => matches!(orden, Orden::MirarMac(DelMac::Carga)),
            Self::Otra => matches!(orden, Orden::Buscar(_)),
        }
    }
}

/// Lo que le sirvió una vez. No dice con qué: solo de qué clase era.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sirvio {
    falla: Falla,
    /// Con qué estaba hecho, o su extensión.
    tipo: String,
    arreglo: Arreglo,
}

/// Lo que se está probando.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Prueba {
    /// Con qué: la ruta de su archivo.
    ruta: PathBuf,
    falla: Falla,
    tipo: String,
    arreglo: Arreglo,
}

/// Lo probado mientras la app sigue abierta.
#[derive(Debug, Default)]
pub struct Averias {
    probadas: Vec<Prueba>,
    /// Lo último que se ha dicho que se pruebe.
    propuesta: Option<Prueba>,
    /// Hecha, y a la espera de que ella diga cómo ha quedado.
    en_prueba: Option<Prueba>,
    /// El juego de Windows del que se le pregunta.
    pub(super) juego: Option<super::juegos::Preguntado>,
}

/// Lo que se ve de un archivo al mirarlo por dentro.
#[derive(Debug)]
pub enum Dentro {
    /// Un vídeo o un sonido. Nada si no se deja leer.
    Video(Option<Box<Tecnica>>),
    /// Un documento.
    Documento(Result<(), Fallo>),
    /// No hay con qué mirarlo.
    SinMirar,
}

/// Lo que se le contesta al modelo.
#[derive(Debug, PartialEq)]
enum Dicho {
    /// La causa y lo que se puede probar, por orden.
    Prueba(String, Vec<Arreglo>),
    /// La causa y con qué herramienta se arregla: cómo queda lo mide la app.
    Hazlo(String, &'static str),
    /// Lo tiene que hacer ella, y qué.
    Ella(String, &'static str),
    /// No tiene arreglo: por qué, y qué otra salida hay.
    No(String, &'static str),
}

/// Lo mira en segundo plano.
pub fn mirar_por_dentro(s: &State, ruta: PathBuf) -> impl Future<Output = Dentro> + Send + use<> {
    let componentes = s
        .entorno
        .componentes()
        .filter(|c| c.detectar(Componente::Conversor).is_some())
        .cloned();
    async move {
        if crate::reproduccion::es_video(&ruta) || crate::reproduccion::es_audio(&ruta) {
            let Some(componentes) = componentes else {
                return Dentro::SinMirar;
            };
            let visto = undaload_engines::tecnica::mirar(&ruta, &componentes).await;
            return Dentro::Video(visto.ok().map(Box::new));
        }
        let leido = tokio::task::spawn_blocking(move || {
            let lanzador = Lanzador::este().ok()?;
            let taller = Taller::nuevo(lanzador, Limites::default());
            let doc = undaload_engines::taller::abrir(&taller, &ruta).ok()?;
            let nombre = ruta.file_name()?.to_string_lossy().into_owned();
            Some(match doc.indice().esperar() {
                Ok(_) | Err(Fallo::Desconocido) => doc.lectura(&nombre).esperar().map(drop),
                Err(e) => Err(e),
            })
        });
        match leido.await {
            Ok(Some(leido)) => Dentro::Documento(leido),
            _ => Dentro::SinMirar,
        }
    }
}

/// Qué se prueba con un vídeo o un sonido que ya está entero.
fn de_un_video(falla: Falla, t: Option<&Tecnica>, de_torrent: bool) -> Dicho {
    let repaso = de_torrent.then_some(Arreglo::Repasar);
    let con = |resto: &[Arreglo]| repaso.into_iter().chain(resto.iter().copied()).collect();
    let Some(t) = t else {
        return Dicho::Prueba(
            "El archivo no se deja leer: está dañado o incompleto.".to_owned(),
            con(&[Arreglo::Otra]),
        );
    };
    let imagen = t.imagen.as_ref();
    match falla {
        Falla::SinImagen | Falla::SeVeMal if imagen.is_none() => Dicho::No(
            "Ese archivo solo trae sonido: no hay ninguna imagen que enseñar.".to_owned(),
            "buscar otra copia que sí la traiga",
        ),
        Falla::SinSonido if t.sonidos.is_empty() => Dicho::No(
            "Ese archivo no trae ninguna pista de sonido.".to_owned(),
            "buscar otra copia que sí lo traiga",
        ),
        Falla::SinImagen | Falla::SeVeMal => Dicho::Prueba(
            "Trae imagen y se deja leer. Puede que el chip de vídeo no la saque bien.".to_owned(),
            con(&[Arreglo::SinGrafica, Arreglo::Copia, Arreglo::Otra]),
        ),
        Falla::SinSonido => Dicho::Prueba(
            "Trae sonido y se deja leer. Puede estar saliendo por otro sitio.".to_owned(),
            con(&[Arreglo::Sonido, Arreglo::Copia, Arreglo::Otra]),
        ),
        Falla::Subtitulos => Dicho::Prueba(
            "Los que tiene no van con esta copia, o no se han encontrado. El vídeo está bien."
                .to_owned(),
            if crate::reproduccion::traer::hay_sitios() {
                vec![Arreglo::Subtitulos, Arreglo::Otra]
            } else {
                vec![Arreglo::Otra]
            },
        ),
        Falla::Tirones | Falla::Lento => Dicho::Prueba(
            "El archivo está entero. O el Mac está ocupado o el vídeo le pesa.".to_owned(),
            vec![Arreglo::Carga, Arreglo::CopiaLigera, Arreglo::Otra],
        ),
        Falla::NoAbre | Falla::Parada => Dicho::Prueba(
            "El archivo está entero y se deja leer.".to_owned(),
            con(&[Arreglo::Copia, Arreglo::Otra]),
        ),
    }
}

/// Qué se prueba con un libro o un documento.
fn de_un_documento(leido: &Result<(), Fallo>, de_torrent: bool, epub: bool, zip: bool) -> Dicho {
    let repaso = de_torrent.then_some(Arreglo::Repasar);
    let con = |resto: &[Arreglo]| repaso.into_iter().chain(resto.iter().copied()).collect();
    match leido {
        Ok(()) if epub => Dicho::Prueba(
            "Aquí se lee bien. Si no lo abre otro programa o el lector, es por su formato."
                .to_owned(),
            vec![Arreglo::Epub],
        ),
        Ok(()) => Dicho::Hazlo("Aquí se lee bien.".to_owned(), "hacer, ver: ábreselo"),
        Err(Fallo::ConDrm) => Dicho::No(
            "Está protegido por quien lo vende, y esa protección no se quita.".to_owned(),
            "abrirlo con el programa de esa tienda y la cuenta con la que se compró",
        ),
        Err(Fallo::ConClave) => Dicho::Ella(
            "Tiene contraseña.".to_owned(),
            "abrirlo en Undaload y escribirla cuando la pida: a ti no te la tiene que dar",
        ),
        Err(Fallo::Danado | Fallo::Vacio) => Dicho::Prueba(
            "El archivo está dañado o incompleto.".to_owned(),
            con(&[Arreglo::Otra]),
        ),
        Err(_) if zip => Dicho::Prueba(
            "No es un documento: es un comprimido.".to_owned(),
            vec![Arreglo::Descomprimir],
        ),
        Err(_) => Dicho::Prueba(
            "No está en un formato que Undaload sepa leer.".to_owned(),
            con(&[Arreglo::Otra]),
        ),
    }
}

/// Por un proxy solo va lo que conecta: ni DHT, ni quien quiera llamar.
const POR_PROXY: &str = "Los torrents salen por el proxy, y por ahí se encuentra a mucha menos gente: puede ser solo eso, y no la copia.";

/// Lo que se hace con una que no ha terminado. Que sigue lo mide la app.
fn de_una_descarga(s: &State, f: &Fila) -> Dicho {
    let estado = format!("Está {}.", descarga::para_el_modelo(s, f));
    if s.sin_red {
        return Dicho::Hazlo("Este Mac no tiene conexión.".to_owned(), "mirar_mac, red");
    }
    let por_proxy = f.motor == EngineKind::Rqbit && s.preferencias.torrents_por_proxy();
    if s.avisos.sin_nadie.contains_key(&f.id) {
        if por_proxy {
            return Dicho::Ella(
                format!("Ahora mismo no se encuentra a nadie que la comparta. {POR_PROXY}"),
                "salir por una VPN en vez del proxy, en Ajustes, en «Descargar solo por»; si no quiere, buscar otra copia",
            );
        }
        return Dicho::Hazlo(
            "Ahora mismo nadie la comparte: así no va a terminar.".to_owned(),
            "buscar otra copia y ofrecérsela",
        );
    }
    match descarga::situacion(s, f) {
        Situacion::ConMalware => {
            return Dicho::No(
                "El análisis ha encontrado malware y por eso está parada.".to_owned(),
                "buscar otra copia",
            );
        }
        Situacion::EnPausa => return Dicho::Hazlo(estado, "seguir"),
        Situacion::EnCola(_) => {
            return Dicho::Hazlo(estado, "con_una_descarga, primera_de_la_cola");
        }
        Situacion::Ed2kApagado => {
            return Dicho::Ella(estado, "encender eD2k en Ajustes, en Descargas");
        }
        Situacion::Comprobando => {
            return Dicho::Hazlo(estado, "esperar: cuando acabe sigue sola");
        }
        _ => {}
    }
    match descarga::salida(s, f) {
        Some(Que::HacerSitio) => Dicho::Hazlo("No queda sitio en el disco.".to_owned(), "espacio"),
        Some(Que::Arreglar) => Dicho::Hazlo(estado, "con_una_descarga, arreglar_su_fallo"),
        Some(Que::Marcha) => Dicho::Hazlo(estado, "seguir"),
        Some(_) => Dicho::Ella(estado, "pulsar el botón que sale en su línea, en Descargas"),
        None => freno(s).unwrap_or_else(|| {
            // Lo que la frena, medido en ella y no en la conexión.
            let porque = crate::lentitud::para_el_modelo(s, &f.id).map_or_else(
                || "Nada la frena en este Mac: va a lo que da quien la comparte.".to_owned(),
                |porque| format!("Va lenta: {porque}."),
            );
            let proxy = if por_proxy {
                format!(" {POR_PROXY}")
            } else {
                String::new()
            };
            Dicho::Hazlo(
                format!("{estado} {porque}{proxy}"),
                "buscar otra copia con más gente, si no quiere esperar",
            )
        }),
    }
}

/// Lo que ha puesto la persona y no deja ir más deprisa.
fn freno(s: &State) -> Option<Dicho> {
    let c = conexion::de(s);
    let con = match c.arreglo? {
        conexion::Arreglo::QuitarLimite => "limitar, con bajada_kib 0",
        conexion::Arreglo::QuitarTranquilo => "menu, tranquilo",
        conexion::Arreglo::QuitarHorario => "ajuste, horas_lentas, nunca",
        conexion::Arreglo::BajarAhora => "ajuste, horas_de_bajar, siempre",
        conexion::Arreglo::AjustesDeRed => "mirar_mac, red",
        conexion::Arreglo::AbrirPuerto
        | conexion::Arreglo::OtroPuerto
        | conexion::Arreglo::Comprobar
        | conexion::Arreglo::QueHacer => "puertos, con abrir",
        conexion::Arreglo::ElegirRed | conexion::Arreglo::CambiarProxy => {
            return Some(Dicho::Ella(c.causa, "elegir la red o el proxy en Ajustes"));
        }
        conexion::Arreglo::VerDescargas => return None,
    };
    Some(Dicho::Hazlo(c.causa, con))
}

fn de_emule(s: &State) -> Dicho {
    let p = &s.preferencias;
    if !p.ed2k {
        return Dicho::Ella(
            "eD2k está apagado.".to_owned(),
            "encenderlo en Ajustes, en Descargas",
        );
    }
    if p.sale_por_algo() {
        return Dicho::No(
            "Con la VPN o el proxy puestos, eD2k no sale: iría con su dirección de verdad."
                .to_owned(),
            "quitar la VPN o el proxy, si quiere usarlo",
        );
    }
    if s.fallo_ed2k.is_some() {
        return Dicho::Hazlo(
            "El motor de eD2k no arranca.".to_owned(),
            "piezas, reparar, amule",
        );
    }
    match &s.puertos {
        Some(p) if p.bien => Dicho::Hazlo(
            "Llegan conexiones de fuera: tiene ID alta, que es lo bueno. Cuántos usuarios tenga el servidor no da \
             velocidad: lo que tarda es la cola de cada persona que comparte ese archivo."
                .to_owned(),
            "descargas",
        ),
        Some(p) => Dicho::Hazlo(
            p.para_modelo(),
            "puertos, con abrir; si no deja, con en_su_pagina",
        ),
        None => Dicho::Hazlo(
            "Aún no se ha mirado si llegan conexiones.".to_owned(),
            "puertos, con abrir",
        ),
    }
}

fn de_las_fuentes(s: &State) -> Dicho {
    if s.sin_red {
        return Dicho::Hazlo("Este Mac no tiene conexión.".to_owned(), "mirar_mac, red");
    }
    let rotas = crate::consultor::FUENTES
        .iter()
        .filter(|k| s.chequeo.rota(**k).is_some())
        .count();
    if rotas == 0 {
        return Dicho::Hazlo(
            super::de_fuentes::para_el_modelo(s),
            "buscar otra vez, con menos palabras",
        );
    }
    Dicho::No(
        format!(
            "{rotas} de las fuentes han cambiado su web y lo que contestan ya no se entiende. Desde aquí no se arregla: \
             hace falta una versión nueva de Undaload. {}",
            super::de_fuentes::para_el_modelo(s)
        ),
        "buscar en las demás, que ya se hace solo; en Fuentes se ve cuáles son",
    )
}

fn del_asistente(s: &State) -> Dicho {
    match &s.modelo {
        Modelo::Impedido(_) | Modelo::Fallo(_) => Dicho::Ella(
            "El modelo no se ha podido poner en marcha.".to_owned(),
            "elegir otro en Ajustes, en Asistente, donde pone por qué",
        ),
        _ => Dicho::Hazlo(
            "El modelo está en marcha y contesta. Si va lento, puede que el Mac esté ocupado."
                .to_owned(),
            "mirar_mac, va_lento; y si es siempre, modelos, para asistente y que_quepan",
        ),
    }
}

/// Lo que falla que no es un archivo.
pub fn de_una_parte(s: &State, que: Averiado, falla: Falla) -> String {
    let de_una = que == Averiado::Fuentes
        && matches!(falla, Falla::Lento | Falla::Parada)
        && conexion::activas(s).next().is_some();
    if de_una {
        return "Las fuentes solo buscan. Si lo que va mal es una descarga, llama otra vez con su id: lo da descargas."
            .to_owned();
    }
    contar(
        &match que {
            Averiado::Emule => de_emule(s),
            Averiado::Fuentes => de_las_fuentes(s),
            Averiado::Asistente | Averiado::Esto(_) => del_asistente(s),
        },
        None,
        0,
    )
}

/// Una descarga a medias se contesta ya. Nada si hay que mirar el archivo.
pub fn sin_terminar(s: &State, cosa: &Cosa) -> Option<String> {
    let Cosa::Descarga(id, _) = cosa else {
        return None;
    };
    let f = s.fila_por_id(id)?;
    (!f.terminada()).then(|| contar(&de_una_descarga(s, &f), None, 0))
}

/// Lo que se sabe de un archivo entero, y lo siguiente que se prueba.
pub fn de_un_archivo(
    s: &mut State,
    cosa: &Cosa,
    ruta: &Path,
    falla: Falla,
    dentro: &Dentro,
) -> String {
    let de_torrent = matches!(cosa, Cosa::Descarga(id, _)
        if s.fila_por_id(id).is_some_and(|f| f.motor == EngineKind::Rqbit));
    let extension = ruta.extension().unwrap_or_default();
    let mut tipo = extension.to_string_lossy().to_lowercase();
    let dicho = match dentro {
        Dentro::Video(t) => {
            if let Some(i) = t.as_ref().and_then(|t| t.imagen.as_ref()) {
                tipo.clone_from(&i.codec);
            }
            let callado = s
                .viendo
                .as_ref()
                .is_some_and(|v| v.silencio && v.ruta == ruta);
            if falla == Falla::SinSonido && callado {
                Dicho::Ella(
                    "En el reproductor está quitado el sonido.".to_owned(),
                    "pulsar la M con el vídeo delante",
                )
            } else {
                de_un_video(falla, t.as_deref(), de_torrent)
            }
        }
        Dentro::Documento(leido) => {
            let epub = matches!(cosa, Cosa::Suya(id, _)
                if crate::biblioteca::acciones::opciones(s, &[*id])
                    .iter()
                    .any(|o| o.que == Que::Epub && o.no.is_none()));
            let zip = undaload_engines::descomprimir::es_comprimido(ruta);
            de_un_documento(leido, de_torrent, epub, zip)
        }
        Dentro::SinMirar => Dicho::Prueba(
            "No se ha podido mirar por dentro.".to_owned(),
            if de_torrent {
                vec![Arreglo::Repasar, Arreglo::Otra]
            } else {
                vec![Arreglo::Otra]
            },
        ),
    };
    let Dicho::Prueba(causa, arreglos) = dicho else {
        return contar(&dicho, None, 0);
    };
    let averias = &mut s.agente.averias;
    let probado = |a: &Arreglo| {
        averias
            .probadas
            .iter()
            .any(|p| p.ruta == ruta && p.falla == falla && p.arreglo == *a)
    };
    let sirvio = |a: &Arreglo| {
        s.preferencias
            .arreglos
            .iter()
            .any(|v| v.falla == falla && v.tipo == tipo && v.arreglo == *a)
    };
    let mut quedan: Vec<Arreglo> = arreglos.iter().filter(|a| !probado(a)).copied().collect();
    // Las que ya le sirvieron con algo así, delante. Buscar otra es siempre lo último.
    quedan.sort_by_key(|a| (*a == Arreglo::Otra, !sirvio(a)));
    let van = arreglos.len() - quedan.len();
    let Some(ahora) = quedan.first().copied() else {
        averias.propuesta = None;
        return contar(
            &Dicho::No(
                format!("{causa} Ya se ha probado todo lo que hay."),
                "abrirlo con otro programa, o quedarse sin esa copia",
            ),
            None,
            van,
        );
    };
    let conocido = sirvio(&ahora);
    averias.propuesta = Some(Prueba {
        ruta: ruta.to_owned(),
        falla,
        tipo,
        arreglo: ahora,
    });
    contar(
        &Dicho::Prueba(causa, vec![ahora]),
        Some((falla, conocido)),
        van,
    )
}

fn contar(dicho: &Dicho, prueba: Option<(Falla, bool)>, van: usize) -> String {
    let mut en = match dicho {
        Dicho::Prueba(causa, arreglos) => json!({
            "causa": causa,
            "prueba_ahora": arreglos.first().map(|a| a.con()),
        }),
        Dicho::Hazlo(causa, con) => json!({
            "causa": causa, "prueba_ahora": con, "despues": "míralo otra vez con que_falla o con descargas",
        }),
        Dicho::Ella(causa, que) => json!({"causa": causa, "tiene_que_hacerlo_la_persona": que}),
        Dicho::No(causa, salida) => {
            json!({"causa": causa, "no_tiene_arreglo": true, "otra_salida": salida})
        }
    };
    if let Some((falla, conocido)) = prueba {
        en["despues"] = Value::from(if falla.la_nota_ella() {
            format!("ábreselo y pregúntale con preguntar: «{YA_VA}» o «{SIGUE_IGUAL}»")
        } else {
            "ábreselo y mira si se abre".to_owned()
        });
        if conocido {
            en["otra_vez_le_sirvio"] = json!(true);
        }
    }
    if van > 0 {
        en["ya_probadas"] = json!(van);
    }
    en.to_string()
}

/// Se ha hecho algo: si era lo que se había dicho que se probara, ya no se repite.
pub fn al_hacer(s: &mut State, orden: &Orden) {
    let averias = &mut s.agente.averias;
    if averias
        .propuesta
        .as_ref()
        .is_some_and(|p| p.arreglo.es(orden))
        && let Some(p) = averias.propuesta.take()
    {
        averias.probadas.push(p.clone());
        averias.en_prueba = Some(p);
    }
}

/// La persona contesta a cómo ha quedado. Solo cuenta si se le ha preguntado eso.
pub fn al_contestar(s: &mut State, opciones: &[String], texto: &str) {
    if !opciones.iter().any(|o| o == YA_VA) {
        return;
    }
    let Some(p) = s.agente.averias.en_prueba.take() else {
        return;
    };
    if texto != YA_VA && !crate::con_un_si::es_si(texto) {
        return;
    }
    let Prueba {
        falla,
        tipo,
        arreglo,
        ..
    } = p;
    let sirvio = Sirvio {
        falla,
        tipo,
        arreglo,
    };
    crate::runtime::preferir(s, |p| {
        p.arreglos.retain(|a| *a != sirvio);
        p.arreglos.insert(0, sirvio);
        p.arreglos.truncate(MAX_RECORDADOS);
    });
}

#[cfg(test)]
mod tests {
    use undaload_engines::tecnica::{Imagen, Sonido};

    use super::*;

    fn pelicula() -> Tecnica {
        Tecnica {
            imagen: Some(Imagen {
                codec: "hevc".into(),
                ..Imagen::default()
            }),
            sonidos: vec![Sonido::default()],
            ..Tecnica::default()
        }
    }

    fn mira(s: &mut State, falla: Falla) -> Value {
        let ruta = Path::new("/no-hay/Metropolis.mkv");
        let cosa = Cosa::Suya(1, "Metropolis LLAMA hacer".into());
        let dentro = Dentro::Video(Some(Box::new(pelicula())));
        let dicho = de_un_archivo(s, &cosa, ruta, falla, &dentro);
        assert!(
            !dicho.contains("LLAMA") && !dicho.contains("Metropolis"),
            "{dicho}"
        );
        serde_json::from_str(&dicho).expect("se entiende")
    }

    fn hace(s: &mut State, nombre: &str, con: &str) {
        al_hacer(s, &Orden::leer(nombre, con).expect("se entiende"));
    }

    const SIN_CHIP: (&str, &str) = (
        "con_una_descarga",
        r#"{"id":"b1","que":"imagen_sin_la_grafica"}"#,
    );
    const COPIA: (&str, &str) = ("hacer", r#"{"id":"b1","pasos":["convertir_mac"]}"#);

    #[test]
    fn prueba_una_cosa_cada_vez_y_ninguna_dos_veces() {
        let mut s = State::default();
        let primera = mira(&mut s, Falla::SinImagen);
        assert_eq!(primera["prueba_ahora"], Arreglo::SinGrafica.con());
        assert!(
            primera["despues"]
                .as_str()
                .is_some_and(|d| d.contains(YA_VA))
        );
        // Volver a mirarlo sin haber hecho nada, o hacer otra cosa, no la gasta.
        hace(&mut s, COPIA.0, COPIA.1);
        assert_eq!(mira(&mut s, Falla::SinImagen), primera);
        hace(&mut s, SIN_CHIP.0, SIN_CHIP.1);
        let segunda = mira(&mut s, Falla::SinImagen);
        assert_eq!(segunda["prueba_ahora"], Arreglo::Copia.con());
        assert_eq!(segunda["ya_probadas"], 1);
        hace(&mut s, COPIA.0, COPIA.1);
        mira(&mut s, Falla::SinImagen);
        hace(&mut s, "buscar", r#"{"texto":"Metropolis"}"#);
        assert_eq!(mira(&mut s, Falla::SinImagen)["no_tiene_arreglo"], true);
    }

    #[test]
    fn lo_que_sirvio_lo_dice_ella_y_va_el_primero_con_lo_parecido() {
        let opciones = [YA_VA.to_owned(), SIGUE_IGUAL.to_owned()];
        let mut s = State::default();
        let probar = |s: &mut State| {
            mira(s, Falla::SeVeMal);
            hace(s, SIN_CHIP.0, SIN_CHIP.1);
            mira(s, Falla::SeVeMal);
            hace(s, COPIA.0, COPIA.1);
        };
        probar(&mut s);
        // Un «sí» a otra pregunta no dice que se vea bien.
        al_contestar(&mut s, &["Sí".to_owned(), "No".to_owned()], "sí");
        assert!(s.preferencias.arreglos.is_empty());
        al_contestar(&mut s, &opciones, YA_VA);
        assert_eq!(s.preferencias.arreglos.len(), 1);
        let guardado = serde_json::to_string(&s.preferencias.arreglos).expect("se guarda");
        assert!(!guardado.contains("Metropolis"), "{guardado}");
        s.agente.averias = Averias::default();
        let otra = mira(&mut s, Falla::SeVeMal);
        assert_eq!(otra["prueba_ahora"], Arreglo::Copia.con());
        assert_eq!(otra["otra_vez_le_sirvio"], true);
        // Si sigue igual, no se apunta nada.
        let mut s = State::default();
        probar(&mut s);
        al_contestar(&mut s, &opciones, SIGUE_IGUAL);
        assert!(s.preferencias.arreglos.is_empty());
    }

    #[test]
    fn lo_que_no_tiene_arreglo_se_dice() {
        let sin = |que: Dicho| assert!(matches!(que, Dicho::No(..)), "{que:?}");
        let mut t = pelicula();
        t.imagen = None;
        sin(de_un_video(Falla::SinImagen, Some(&t), true));
        let mut t = pelicula();
        t.sonidos.clear();
        sin(de_un_video(Falla::SinSonido, Some(&t), true));
        sin(de_un_documento(&Err(Fallo::ConDrm), true, true, false));
        // La contraseña es cosa suya, y al asistente no se la tiene que dar.
        let clave = de_un_documento(&Err(Fallo::ConClave), false, false, false);
        assert!(matches!(clave, Dicho::Ella(..)), "{clave:?}");
        let zip = de_un_documento(&Err(Fallo::Desconocido), false, false, true);
        assert!(matches!(zip, Dicho::Prueba(_, a) if a == [Arreglo::Descomprimir]));
    }

    /// Cada cosa que se dice que se pruebe la entiende la app con esas palabras.
    #[test]
    fn lo_que_se_propone_se_puede_pedir() {
        for (arreglo, nombre, con) in [
            (
                Arreglo::Repasar,
                "con_una_descarga",
                r#"{"id":"d1","que":"comprobar"}"#,
            ),
            (Arreglo::SinGrafica, SIN_CHIP.0, SIN_CHIP.1),
            (Arreglo::Copia, COPIA.0, COPIA.1),
            (
                Arreglo::CopiaLigera,
                "hacer",
                r#"{"id":"b1","pasos":["convertir_movil"]}"#,
            ),
            (
                Arreglo::Epub,
                "con_una_descarga",
                r#"{"id":"b1","que":"pasar_a_epub"}"#,
            ),
            (
                Arreglo::Descomprimir,
                "hacer",
                r#"{"id":"b1","pasos":["descomprimir"]}"#,
            ),
            (
                Arreglo::Subtitulos,
                "subtitulos",
                r#"{"id":"b1","idioma":"es"}"#,
            ),
            (Arreglo::Sonido, "mirar_mac", r#"{"que":"sonido"}"#),
            (Arreglo::Carga, "mirar_mac", r#"{"que":"va_lento"}"#),
            (Arreglo::Otra, "buscar", r#"{"texto":"Sintel"}"#),
        ] {
            let orden = Orden::leer(nombre, con).expect(con);
            assert!(arreglo.es(&orden), "{arreglo:?}");
            assert!(arreglo.con().starts_with(nombre), "{arreglo:?}");
        }
    }
}
