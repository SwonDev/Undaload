//! Descargar un capítulo que solo viene en un paquete: se mira qué trae, se elige su archivo y no se baja nada más. Si no
//! se sabe cuál es, se enseña la lista y elige la persona: nunca se baja otro.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rune::TextEdit;
use undaload_engines::engine::EstadoDescarga;
use undaload_engines::manager::{EngineManager, TorrentMirado};
use undaload_sources::archivo;
use undaload_sources::entera::Nombres;
use undaload_sources::publicacion::{self, Numero};

use crate::entera::ObraEntera;
use crate::errores::Sujeto;
use crate::modo::Modo;
use crate::nombrar;
use crate::reproduccion::{self, Clase};
use crate::runtime::{self, Evento, Mirado};
use crate::state::{Dialogo, Resultado, State, Tono};

/// Los que se están buscando dentro de su paquete.
#[derive(Debug, Default)]
pub struct Capitulos(HashSet<Cual>);

/// De qué búsqueda, qué temporada y qué episodio.
type Cual = (u64, u32, u32);

impl Capitulos {
    /// ¿Se está mirando su paquete?
    pub(crate) fn buscando(&self, cual: Cual) -> bool {
        self.0.contains(&cual)
    }

    #[cfg(test)]
    pub(crate) fn poner(&mut self, cual: Cual) {
        self.0.insert(cual);
    }
}

/// Un capítulo pedido, y de dónde sale.
#[derive(Clone, Debug)]
pub struct Pedido {
    cual: Cual,
    /// Cómo se llama el paquete, y con qué enlace se añade.
    paquete: String,
    enlace: String,
}

#[derive(Clone, Debug)]
struct Busca {
    temporada: u32,
    episodio: u32,
    /// Un número suelto es el del episodio: el paquete no trae más que la primera, o la serie se cuenta de corrido.
    vale_sin_temporada: bool,
    /// Con qué nombres se conoce la serie.
    nombres: Vec<String>,
}

/// ¿Se puede coger un archivo de esa copia y dejar los demás?
pub(crate) fn se_puede_elegir(s: &State, r: &Resultado) -> bool {
    nombrar::enlace_para_mirar(r, s.preferencias.privada).is_some()
}

/// Descarga solo ese episodio del paquete. Del que no deja elegir, se baja la temporada: el botón lo ha dicho.
pub(crate) fn pedir(
    s: &mut State,
    obra: &ObraEntera,
    r: &Resultado,
    temporada: u32,
    episodio: u32,
) {
    let Some(enlace) = nombrar::enlace_para_mirar(r, s.preferencias.privada) else {
        runtime::descargar(s, r);
        return;
    };
    let cual = (obra.busqueda, temporada, episodio);
    if s.capitulos.0.contains(&cual) {
        return;
    }
    let ya = s.descarga_de(r);
    if let Some(f) = ya.as_ref().filter(|f| s.cambiando.contains_key(&f.id)) {
        s.avisar(
            Tono::Mal(Sujeto::descarga(&f.id)),
            t!("El paquete se está cambiando ahora mismo: prueba en un momento"),
        );
        return;
    }
    let busca = Busca {
        temporada,
        episodio,
        vale_sin_temporada: obra.corrida || temporada == 1 && es_solo_la_primera(&r.hit.title),
        nombres: std::iter::once(&obra.orden.titulo)
            .chain(&obra.orden.nombres)
            .cloned()
            .collect(),
    };
    let pedido = Pedido {
        cual,
        paquete: crate::obra::de_resultado(r),
        enlace: enlace.texto().to_owned(),
    };
    s.capitulos.0.insert(cual);
    let (motores, infra, buzon) = (s.entorno.motores(), s.entorno.infra(), s.entorno.buzon());
    let entre_todos = !s.preferencias.privada;
    s.entorno.lanzar(async move {
        let hallado = match ya {
            Some(fila) => sumar(&motores, &fila.id, &busca)
                .await
                .map_or_else(Hallado::Fallo, |suma| Hallado::EnLaLista(fila.id, suma)),
            None => match nombrar::mirar(&motores, &infra, enlace, entre_todos).await {
                Some(mirado) => {
                    let dentro = mirado
                        .contenido
                        .iter()
                        .map(|(i, ruta)| (*i, ruta.as_path()));
                    let suyos = los_suyos(&mirado.nombre, dentro, &busca);
                    Hallado::Mirado(Box::new(mirado), suyos)
                }
                None => Hallado::Nada,
            },
        };
        buzon.enviar(Evento::PaqueteMirado(Box::new(pedido), hallado));
    });
}

/// Lo que se ha sabido del paquete.
#[derive(Debug)]
pub enum Hallado {
    /// Lo que trae, sin haberlo añadido, y cuáles son los archivos del episodio.
    Mirado(Box<TorrentMirado>, Vec<usize>),
    /// Ya estaba en Descargas.
    EnLaLista(String, Suma),
    /// No se ha podido cambiar lo que se baja de él, y por qué.
    Fallo(String),
    /// Nadie ha contestado.
    Nada,
}

/// Qué ha pasado al sumar un archivo a un paquete que ya estaba en la lista.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suma {
    /// Se baja también. Falso, si ya estaba en el disco.
    Sumado(bool),
    YaVenia,
    NoSeReconoce,
}

/// Suma el archivo a los que ya se bajan del paquete. Los elegidos se leen dentro del turno: con dos capítulos pulsados
/// seguidos, el segundo no deja fuera al primero.
async fn sumar(motores: &EngineManager, id: &str, busca: &Busca) -> Result<Suma, String> {
    static TURNO: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    /// Un magnet recién añadido aún no sabe qué trae.
    const VECES: u32 = 60;
    let _turno = TURNO.lock().await;
    let mut vez = 0;
    let detalle = loop {
        let detalle = motores
            .detalle(id)
            .await
            .map_err(undaload_engines::fallos::en_frase)?;
        if !detalle.archivos.is_empty() || vez == VECES {
            break detalle;
        }
        vez += 1;
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    };
    let archivos = &detalle.archivos;
    let dentro = archivos.iter().map(|a| (a.indice, a.ruta.as_path()));
    let suyos = los_suyos("", dentro, busca);
    if suyos.is_empty() {
        return Ok(Suma::NoSeReconoce);
    }
    let nuevos: Vec<_> = archivos
        .iter()
        .filter(|a| suyos.contains(&a.indice) && !a.elegido)
        .collect();
    if nuevos.is_empty() {
        return Ok(Suma::YaVenia);
    }
    let cuales = |vale: fn(&undaload_engines::detalle::Archivo) -> bool| -> Vec<usize> {
        archivos
            .iter()
            .filter(|a| vale(a))
            .map(|a| a.indice)
            .collect()
    };
    let (mut elegidos, primero) = (cuales(|a| a.elegido), cuales(|a| a.prioritario));
    elegidos.extend(nuevos.iter().map(|a| a.indice));
    // Con uno por delante, el motor solo tiene elegido ese: se quita, se suma y se vuelve a poner.
    if !primero.is_empty() {
        motores
            .priorizar_archivos(id, &[])
            .await
            .map_err(undaload_engines::fallos::en_frase)?;
    }
    let hecho = motores
        .elegir_archivos(id, &elegidos)
        .await
        .map_err(undaload_engines::fallos::en_frase);
    if !primero.is_empty() {
        motores
            .priorizar_archivos(id, &primero)
            .await
            .map_err(undaload_engines::fallos::en_frase)?;
    }
    hecho?;
    Ok(Suma::Sumado(nuevos.iter().any(|a| a.bajado < a.tamano)))
}

/// Se sabe qué trae el paquete.
pub(crate) fn recibir(s: &mut State, pedido: Pedido, hallado: Hallado) {
    s.capitulos.0.remove(&pedido.cual);
    match hallado {
        Hallado::Mirado(mirado, suyos) if suyos.is_empty() => elegir_a_mano(s, pedido, *mirado),
        Hallado::Mirado(mirado, suyos) => anadir(s, pedido, *mirado, suyos),
        Hallado::EnLaLista(id, suma) => sumado(s, &pedido, id, suma),
        Hallado::Fallo(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(&pedido.paquete)), motivo),
        Hallado::Nada => s.avisar(
            Tono::Mal(Sujeto::llamado(&pedido.paquete)),
            t!("Nadie ha contestado qué trae el paquete. Prueba más tarde o descarga la temporada"),
        ),
    }
}

fn anadir(s: &mut State, pedido: Pedido, mut mirado: TorrentMirado, suyos: Vec<usize>) {
    mirado.elegir(&suyos);
    let titulo = titulo_de(&mirado.contenido, &suyos).unwrap_or(pedido.paquete);
    runtime::alta_si_cabe(
        s,
        Mirado {
            clave: pedido.enlace,
            titulo,
            mirado,
            carpeta: None,
            nombre: None,
            de_serie: true,
            modo: Modo {
                elegidos: Some(suyos),
                ..Modo::default()
            },
        },
    );
}

/// El cuadro de siempre, con la lista abierta y nada marcado.
fn elegir_a_mano(s: &mut State, pedido: Pedido, mirado: TorrentMirado) {
    s.abrir(Dialogo::Anadir {
        texto: TextEdit::new(&pedido.enlace),
        carpeta: None,
    });
    let mut n = nombrar::Nombrar::de_torrent(pedido.enlace, mirado);
    n.archivos = Some(TextEdit::new(""));
    n.ninguno = true;
    s.nombrar = Some(n);
    no_esta_claro(s, pedido.cual);
}

fn no_esta_claro(s: &mut State, (_, _, n): Cual) {
    s.avisar(
        Tono::Mal(Sujeto::LaApp),
        tf!("No está claro cuál es el episodio {n}: elígelo en la lista"),
    );
}

fn sumado(s: &mut State, pedido: &Pedido, id: String, suma: Suma) {
    let (_, _, n) = pedido.cual;
    match suma {
        Suma::Sumado(por_bajar) => {
            let parada = s
                .fila_por_id(&id)
                .is_some_and(|f| f.estado == EstadoDescarga::Pausada);
            if por_bajar {
                runtime::hay_mas_por_mirar(s, id);
            }
            if parada {
                let dicho = tf!("Se descargará también el episodio {n}. Está en pausa");
                s.avisar_de(Tono::Bien, dicho, &pedido.paquete);
            }
        }
        Suma::YaVenia => {
            s.avisar_de(
                Tono::Bien,
                tf!("El episodio {n} ya viene en la descarga"),
                &pedido.paquete,
            );
        }
        // Ahí se ve la lista de sus archivos, y se marcan.
        Suma::NoSeReconoce => {
            s.ir_a(crate::state::Pantalla::Descargas);
            runtime::mirar(s, Some(id));
            no_esta_claro(s, pedido.cual);
        }
    }
}

/// Cómo se llama lo que se baja: «Silo · T1 E3».
fn titulo_de(contenido: &[(usize, PathBuf)], suyos: &[usize]) -> Option<String> {
    contenido
        .iter()
        .filter(|(i, ruta)| suyos.contains(i) && Clase::de(ruta) == Some(Clase::Video))
        .map(|(_, ruta)| {
            crate::obra::titulo(&ruta.file_name().unwrap_or_default().to_string_lossy())
        })
        .find(|t| !t.is_empty())
}

/// «One Punch Man S01 1080p» no trae más que esa: ahí dentro, «03.mkv» es su tercero. En las demás un número suelto
/// puede seguir la cuenta de las anteriores.
fn es_solo_la_primera(paquete: &str) -> bool {
    let primera = Numero::Temporadas {
        primera: 1,
        ultima: 1,
    };
    publicacion::leer(paquete, true).numero == Some(primera)
}

/// El vídeo de ese episodio y los subtítulos que van con él. Nada si no hay ninguno, si hay más de uno o si es de otra
/// serie: el que se descargue tiene que ser el que se ha pedido.
fn los_suyos<'a>(
    torrent: &str,
    archivos: impl Iterator<Item = (usize, &'a Path)>,
    busca: &Busca,
) -> Vec<usize> {
    let archivos: Vec<(usize, &Path)> = archivos.collect();
    // La temporada puede decirla solo la carpeta: «Season 2/03 - Solo.mkv».
    let leidos: Vec<(usize, &Path, archivo::DeObra)> = archivos
        .iter()
        .filter(|(_, ruta)| Clase::de(ruta) == Some(Clase::Video) && !es_muestra(ruta))
        .filter_map(|(i, ruta)| Some((*i, *ruta, archivo::leer(&Path::new(torrent).join(ruta))?)))
        .collect();
    let suyos: Vec<_> = leidos
        .iter()
        .filter(|(_, _, obra)| es_el(obra.parte, busca))
        .collect();
    let [(indice, video, obra)] = suyos[..] else {
        return Vec::new();
    };
    let nombres = Nombres::nuevos(busca.nombres.iter().map(String::as_str));
    let otra_serie = leidos.iter().any(|(_, _, o)| o.llano != obra.llano);
    if otra_serie && !nombres.es_uno(&publicacion::nombre_llano(&obra.titulo)) {
        return Vec::new();
    }
    let tallo = |ruta: &Path| ruta.file_stem().map(|t| t.to_string_lossy().to_lowercase());
    let suyo = tallo(video).unwrap_or_default();
    let subtitulo = |ruta: &Path| {
        const DE_TEXTO: [&str; 6] = ["srt", "ass", "ssa", "sub", "idx", "vtt"];
        let es = |e: &std::ffi::OsStr| DE_TEXTO.iter().any(|s| e.eq_ignore_ascii_case(s));
        ruta.extension().is_some_and(es) && tallo(ruta).is_some_and(|t| t.starts_with(&suyo))
    };
    archivos
        .iter()
        .filter(|(i, ruta)| i == indice || subtitulo(ruta))
        .map(|(i, _)| *i)
        .collect()
}

fn es_muestra(ruta: &Path) -> bool {
    let de_dentro =
        |c: std::path::Component<'_>| c.as_os_str().to_str().is_some_and(archivo::es_de_dentro);
    reproduccion::es_muestra(ruta) || ruta.parent().is_some_and(|p| p.components().any(de_dentro))
}

fn es_el(parte: Option<Numero>, busca: &Busca) -> bool {
    let n = busca.episodio;
    match parte {
        Some(Numero::Episodios {
            temporada,
            desde,
            hasta,
        }) => temporada == busca.temporada && (desde..=hasta).contains(&n),
        Some(Numero::Absoluto { desde, hasta }) => {
            busca.vale_sin_temporada && (desde..=hasta).contains(&n)
        }
        _ => false,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn suyos(archivos: &[&str], temporada: u32, episodio: u32, corrida: bool) -> Vec<usize> {
        let busca = Busca {
            temporada,
            episodio,
            vale_sin_temporada: corrida,
            nombres: vec!["Silo".to_owned(), "One-Punch Man".to_owned()],
        };
        let archivos = archivos.iter().map(|a| Path::new(*a)).enumerate();
        los_suyos("", archivos, &busca)
    }

    #[test]
    fn se_coge_el_suyo_con_sus_subtitulos_y_nada_mas() {
        let paquete = [
            "Silo.S01.1080p/Silo.S01E02.1080p.mkv",
            "Silo.S01.1080p/Silo.S01E03.1080p.mkv",
            "Silo.S01.1080p/Silo.S01E03.1080p.es.srt",
            "Silo.S01.1080p/Silo.S01E13.1080p.mkv",
            "Silo.S01.1080p/Sample/Silo.S01E03.1080p.mkv",
            "Silo.S01.1080p/leeme.txt",
        ];
        assert_eq!(suyos(&paquete, 1, 3, true), [1, 2]);
        assert_eq!(suyos(&paquete, 1, 13, true), [3]);
        // De otra temporada, aunque el número sea el mismo.
        assert!(suyos(&paquete, 2, 3, false).is_empty());
        assert!(suyos(&paquete, 1, 4, true).is_empty(), "no lo trae");
        // La temporada la dice su carpeta.
        let por_carpetas = [
            "Silo/Season 1/03 - Machines.mkv",
            "Silo/Season 2/03 - Solo.mkv",
        ];
        assert_eq!(suyos(&por_carpetas, 2, 3, false), [1]);
    }

    /// Ante la duda se enseña la lista: nunca se baja otro.
    #[test]
    fn si_no_esta_claro_no_se_elige_ninguno() {
        let dos = ["Silo.S01E03.720p.mkv", "Silo.S01E03.1080p.mkv"];
        assert!(suyos(&dos, 1, 3, true).is_empty());
        let mudos = ["Silo/uno.mkv", "Silo/dos.mkv"];
        assert!(suyos(&mudos, 1, 1, true).is_empty());
        // De otra serie que va en el mismo paquete.
        let juntas = ["Silo.S01E01.1080p.mkv", "Andor.S01E03.1080p.mkv"];
        assert!(suyos(&juntas, 1, 3, false).is_empty());
        // Un número suelto solo vale si se sabe de qué temporada es.
        let sueltos = [
            "[Grupo] One Punch Man - 03 [1080p].mkv",
            "[Grupo] One Punch Man - 04 [1080p].mkv",
        ];
        assert!(suyos(&sueltos, 2, 3, false).is_empty());
        assert_eq!(suyos(&sueltos, 1, 3, true), [0]);
    }

    #[test]
    fn se_sabe_si_el_paquete_es_solo_de_la_primera() {
        assert!(es_solo_la_primera("Silo S01 1080p WEB-DL"));
        for no in ["Silo S02 1080p", "Silo S01-S02 1080p", "Silo 1080p"] {
            assert!(!es_solo_la_primera(no), "{no}");
        }
    }

    const IMAN: &str = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Silo";

    /// Un paquete con esos archivos, de cien megas cada uno.
    fn paquete(archivos: &[&str]) -> Box<TorrentMirado> {
        const CADA_UNO: usize = 100 << 20;
        const PIEZA: usize = 16 << 20;
        let nombre = "Silo.S01.1080p";
        let lista: String = archivos
            .iter()
            .map(|a| format!("d6:lengthi{CADA_UNO}e4:pathl{}:{a}ee", a.len()))
            .collect();
        let piezas = (CADA_UNO * archivos.len()).div_ceil(PIEZA) * 20;
        let bytes = format!(
            "d4:infod5:filesl{lista}e4:name{}:{nombre}12:piece lengthi{PIEZA}e6:pieces{piezas}:{}ee",
            nombre.len(),
            "a".repeat(piezas),
        );
        Box::new(TorrentMirado::leer(bytes.into_bytes()).expect("es un torrent"))
    }

    fn llega(s: &mut State, hallado: Hallado) {
        let cual = (1, 1, 3);
        s.capitulos.poner(cual);
        let pedido = Pedido {
            cual,
            paquete: "Silo · T1".to_owned(),
            enlace: IMAN.to_owned(),
        };
        recibir(s, pedido, hallado);
        assert!(!s.capitulos.buscando(cual), "ya no se busca");
    }

    #[test]
    fn al_saber_que_trae_se_descarga_solo_el_suyo() {
        let mut s = State::default();
        let mirado = paquete(&["Silo.S01E02.mkv", "Silo.S01E03.mkv", "Silo.S01E04.mkv"]);
        llega(&mut s, Hallado::Mirado(mirado, vec![1]));
        let alta = s.altas.get(IMAN).expect("se ha pedido");
        assert!(alta.titulo.contains("Silo"), "{}", alta.titulo);
        // Si la app se cierra antes de que entre, al volver se pide lo mismo y no el paquete.
        let pedido = format!("{:?}", alta.pedido);
        assert!(pedido.contains("elegidos: Some([1])"), "{pedido}");
        assert!(s.dialogo.is_none());
    }

    /// «Vale los dos primeros capítulos» cambiaba a Descargas y dejaba la conversación a medias.
    #[test]
    fn pedirlos_hablando_no_saca_de_la_conversacion() {
        use crate::state::{Mensaje, Pantalla, Rol};
        let trae = || paquete(&["Silo.S01E01.mkv", "Silo.S01E02.mkv", "Silo.S01E03.mkv"]);
        let mut s = State {
            pantalla: Pantalla::Asistente,
            mensajes: vec![Mensaje::nuevo(
                Rol::Usuario,
                "vale los dos primeros capítulos",
            )]
            .into(),
            ..State::default()
        };
        llega(&mut s, Hallado::Mirado(trae(), vec![0, 1]));
        assert!(s.altas.contains_key(IMAN), "se ha pedido");
        assert_eq!(s.pantalla, Pantalla::Asistente);
        // Fuera de la charla se va a verlos, como siempre.
        let mut s = State {
            pantalla: Pantalla::Buscar,
            ..State::default()
        };
        llega(&mut s, Hallado::Mirado(trae(), vec![0, 1]));
        assert_eq!(s.pantalla, Pantalla::Descargas);
    }

    #[test]
    fn si_no_se_reconoce_se_ensena_la_lista_sin_nada_marcado() {
        let mut s = State::default();
        llega(
            &mut s,
            Hallado::Mirado(paquete(&["uno.mkv", "dos.mkv"]), Vec::new()),
        );
        assert!(s.altas.is_empty());
        assert!(matches!(s.dialogo, Some(Dialogo::Anadir { .. })));
        let n = s.nombrar.as_ref().expect("con su lista");
        assert!(n.ninguno && n.archivos.is_some());
        assert!(!nombrar::se_quiere(n, 0) && !nombrar::se_quiere(n, 1));
        // Lo que conteste después el cuadro no la cambia.
        nombrar::recibir(&mut s, IMAN, Some(*paquete(&["uno.mkv", "dos.mkv"])));
        assert!(s.nombrar.as_ref().is_some_and(|n| n.ninguno));
        // Y si nadie contesta, se dice y no se baja nada.
        let mut s = State::default();
        llega(&mut s, Hallado::Nada);
        assert!(s.altas.is_empty() && s.dialogo.is_none() && s.aviso.is_some());
    }
}
