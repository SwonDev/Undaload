//! La música que va escrita y no grabada: consolas, ordenadores antiguos, módulos y MIDI. La toca el taller en una carpeta
//! de paso y la oye el reproductor de siempre, con su cola: la primera en cuanto está y las demás según van saliendo.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use undaload_engines::de_rato::Aparte;
use undaload_engines::fallos::en_frase;
use undaload_engines::formatos;
use undaload_engines::musica::Pieza;
use undaload_engines::taller::melodia::{self, Cartel};
use undaload_engines::taller::{self, Fallo, Urgencia};

use crate::musica::cola::Tema;
use crate::runtime::{Buzon, Evento};
use crate::state::{State, Tono};

/// Lo que pueden ocupar las canciones de un archivo ya tocadas.
const MAX_OCUPA: u64 = 1 << 30;
const MAX_NOMBRE: usize = 60;

/// Lo que solo está de paso mientras suena: se borra con ella.
#[derive(Debug)]
pub(crate) struct Suelta {
    /// Puede quedarse días en la cola: no va en la temporal, que macOS vacía.
    carpeta: Aparte,
    /// Si se va, no hace falta tocar las que faltaban.
    vive: Arc<AtomicBool>,
}

impl Suelta {
    /// Una carpeta recién creada para lo que esté de paso.
    pub(super) fn nueva() -> Result<Self, String> {
        Ok(Self {
            carpeta: Aparte::nueva().map_err(en_frase)?,
            vive: Arc::new(AtomicBool::new(true)),
        })
    }

    pub(super) fn carpeta(&self) -> &Path {
        self.carpeta.ruta()
    }

    /// No hace falta tocar las que faltan: lo ya tocado se queda.
    pub(crate) fn parar(&self) {
        self.vive.store(false, Ordering::Relaxed);
    }

    /// ¿Ha salido de aquí este archivo?
    pub(crate) fn es_suyo(&self, ruta: &Path) -> bool {
        ruta.starts_with(self.carpeta.ruta())
    }
}

impl Drop for Suelta {
    fn drop(&mut self) {
        self.parar();
    }
}

/// La primera, ya tocada, y lo que falta para tocar las demás.
pub(super) struct Tocada {
    suelta: Suelta,
    tema: Tema,
    doc: taller::Documento,
    nombre: String,
    cartel: Cartel,
    /// Las que quedan, en el orden en que van detrás.
    quedan: Vec<usize>,
}

/// ¿Puede ser música de esta? Lo que se llama de otra manera que la app conoce no se mira.
fn puede_ser(nombre: &str) -> bool {
    let extension = nombre.rsplit_once('.').map_or("", |n| n.1);
    melodia::lo_parece(nombre) || formatos::de_extension(extension).is_none()
}

/// Toca la primera, si es música de esta. De la que lo es y no se puede tocar, dice por qué.
pub(super) fn tocar(doc: &taller::Documento, nombre: &str) -> Result<Option<Tocada>, Fallo> {
    if !puede_ser(nombre) {
        return Ok(None);
    }
    let cartel = match doc.cartel(nombre).esperar() {
        Ok(c) => c,
        // Lo que por dentro es otra cosa se abre como lo que es.
        Err(Fallo::Desconocido) => return Ok(None),
        Err(_) if !melodia::lo_parece(nombre) => return Ok(None),
        Err(e) => return Err(e),
    };
    let suelta = Suelta::nueva().map_err(|e| {
        undaload_sistema::diario::anotar("visor", e);
        Fallo::NoSeGuarda
    })?;
    let mut orden = (cartel.primera..cartel.pistas.len()).chain(0..cartel.primera);
    // Las hay que no suenan: se empieza por la primera que sí.
    let tema = loop {
        let cual = orden.next().ok_or(Fallo::Mudo)?;
        match una(doc, nombre, &cartel, cual, suelta.carpeta(), Urgencia::Ya) {
            Err(Fallo::Mudo) => {}
            hecho => break hecho?,
        }
    };
    let quedan = orden.collect();
    Ok(Some(Tocada {
        suelta,
        tema,
        doc: doc.clone(),
        nombre: nombre.to_owned(),
        cartel,
        quedan,
    }))
}

/// Toca una pista y la deja lista para la cola.
fn una(
    doc: &taller::Documento,
    nombre: &str,
    cartel: &Cartel,
    cual: usize,
    carpeta: &Path,
    urgencia: Urgencia,
) -> Result<Tema, Fallo> {
    let ruta = carpeta.join(format!("{}.flac", como_se_llama(nombre, cartel, cual)));
    let destino = std::fs::File::create_new(&ruta).map_err(|_| Fallo::NoSeGuarda)?;
    let hecho = doc.tocar(nombre, cual, destino, urgencia).esperar();
    if hecho.is_err() {
        let _ = std::fs::remove_file(&ruta);
    }
    let segundos = hecho?;
    let mut tema = Tema::suelto(Pieza::de(&ruta, None).ok_or(Fallo::NoSeGuarda)?);
    let titulo = &cartel.pistas[cual].titulo;
    if !titulo.is_empty() {
        tema.titulo.clone_from(titulo);
    } else if cartel.pistas.len() > 1 {
        tema.titulo = tf!("Pista {}", cual + 1);
    }
    (tema.artista, tema.album) = (cartel.autor.clone(), cartel.album.clone());
    (tema.sitio, tema.dura) = (Some((1, cual as u32 + 1)), Some(segundos));
    Ok(tema)
}

/// El nombre de una pista. Lo que dice el archivo lo ha escrito cualquiera: ni rutas ni nombres ocultos.
fn como_se_llama(nombre: &str, cartel: &Cartel, cual: usize) -> String {
    let limpio = |t: &str| -> String {
        let t: String = t
            .chars()
            .map(|c| {
                if c.is_control() || "/:\\".contains(c) {
                    ' '
                } else {
                    c
                }
            })
            .take(MAX_NOMBRE)
            .collect();
        t.trim_matches([' ', '.']).to_owned()
    };
    let titulo = limpio(&cartel.pistas[cual].titulo);
    let suyo = limpio(nombre.rsplit_once('.').map_or(nombre, |n| n.0));
    let suyo = if suyo.is_empty() {
        t!("Música").to_owned()
    } else {
        suyo
    };
    if cartel.pistas.len() == 1 {
        return if titulo.is_empty() { suyo } else { titulo };
    }
    let titulo = if titulo.is_empty() {
        tf!("{suyo}, pista {}", cual + 1)
    } else {
        titulo
    };
    format!("{:03} {titulo}", cual + 1)
}

/// La pone a sonar y sigue tocando las demás.
pub(super) fn sonar(s: &mut State, t: Tocada) {
    let Tocada {
        suelta,
        tema,
        doc,
        nombre,
        cartel,
        quedan,
    } = t;
    if !cartel.reparos.is_empty() {
        let mut reparo = cartel.reparos.join("; ");
        if let Some(primera) = reparo.get(..1).map(str::to_uppercase) {
            reparo.replace_range(..1, &primera);
        }
        s.avisar(Tono::Bien, reparo);
    }
    let (carpeta, vive) = (suelta.carpeta().to_owned(), Arc::clone(&suelta.vive));
    // La de antes se va al entrar esta.
    s.visor.suena = Some(suelta);
    crate::musica::tocar(s, vec![tema], 0);
    if !quedan.is_empty() {
        let buzon = s.entorno.buzon();
        s.entorno.lanzar(async move {
            let _ = tokio::task::spawn_blocking(move || {
                las_demas(&doc, &nombre, &cartel, &quedan, &carpeta, &vive, &buzon);
            })
            .await;
        });
    }
}

/// Toca las que faltan y las va mandando a la cola.
fn las_demas(
    doc: &taller::Documento,
    nombre: &str,
    cartel: &Cartel,
    quedan: &[usize],
    carpeta: &Path,
    vive: &AtomicBool,
    buzon: &Buzon,
) {
    let mut ocupa = 0;
    for &cual in quedan {
        if !vive.load(Ordering::Relaxed) || ocupa > MAX_OCUPA {
            return;
        }
        // Las hay que son un ruido del juego, o nada: se saltan.
        let Ok(tema) = una(doc, nombre, cartel, cual, carpeta, Urgencia::DeFondo) else {
            continue;
        };
        ocupa += tema.pieza.tamano;
        buzon.enviar(Evento::Musica(crate::musica::Noticia::Tocada(Box::new(
            tema,
        ))));
    }
}

/// Si en la cola ya no queda nada de lo que está de paso, se borra.
pub(crate) fn soltar_si_sobra(s: &mut State) {
    let temas = s.musica.cola.temas();
    s.visor
        .suena
        .take_if(|x| !temas.iter().any(|t| x.es_suyo(&t.pieza.ruta)));
}

/// Llega una más: va detrás, si lo que hay en la cola sigue siendo lo suyo.
pub(crate) fn llega(s: &mut State, tema: Tema) {
    soltar_si_sobra(s);
    let suena = s.visor.suena.as_ref();
    if suena.is_some_and(|x| x.es_suyo(&tema.pieza.ruta)) {
        s.musica.cola.al_final(vec![tema]);
        crate::musica::cambiada(s);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use undaload_engines::taller::melodia::Pista;

    #[test]
    fn el_nombre_de_una_pista_no_se_sale_de_su_carpeta() {
        let con = |titulo: &str, n| Cartel {
            pistas: vec![
                Pista {
                    titulo: titulo.to_owned(),
                    ..Pista::default()
                };
                n
            ],
            ..Cartel::default()
        };
        assert_eq!(como_se_llama("a.nsf", &con("../../.zshrc", 1), 0), "zshrc");
        assert_eq!(como_se_llama("faro.spc", &con("", 1), 0), "faro");
        assert_eq!(
            como_se_llama("faro.nsf", &con("", 3), 1),
            "002 faro, pista 2"
        );
        assert_eq!(como_se_llama("faro.nsf", &con("Ría", 3), 2), "003 Ría");
        assert_eq!(como_se_llama("....", &con("/", 1), 0), "Música");
        assert!(como_se_llama("a.nsf", &con(&"ñ".repeat(900), 1), 0).len() < 200);
    }

    #[test]
    fn lo_que_la_app_ya_sabe_que_es_no_se_mira() {
        for si in ["a.nsf", "a.VGZ", "a.kar", "sin extensión", "a.rarísimo"] {
            assert!(puede_ser(si), "{si}");
        }
        for no in ["a.pdf", "a.zip", "a.exe", "a.epub"] {
            assert!(!puede_ser(no), "{no}");
        }
    }
}
