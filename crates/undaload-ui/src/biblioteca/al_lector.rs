//! Los libros fuera de aquí: pasarlos a EPUB y copiarlos al Kindle o al Kobo que haya conectado, en lo que él abra.

use std::path::{Path, PathBuf};

use rune::Tx;
use undaload_engines::taller::Envase;
use undaload_engines::tinta::{self, Aparato, Dado};
use undaload_engines::{Result, libros};

use super::acciones::{self, Acabado, Convirtiendo};
use super::{Ficha, Noticia};
use crate::errores::Sujeto;
use crate::formato;
use crate::icons;
use crate::menus::{self, Hoja, Linea};
use crate::runtime::Evento;
use crate::state::{State, Tono};
use crate::visor::documento::lanzador;

/// Cómo ha acabado una copia al lector.
#[derive(Debug)]
pub struct Llegado {
    /// «El faro», como se nombra en un aviso.
    cual: String,
    donde: &'static str,
    fin: std::result::Result<Dado, String>,
}

#[cfg(test)]
impl Llegado {
    pub(super) fn de_muestra(fin: std::result::Result<Dado, String>) -> Self {
        Self {
            cual: "«El faro»".to_owned(),
            donde: "Kobo",
            fin,
        }
    }
}

/// Los conectados en los que se lee ese archivo.
fn en_los_que_se_lee<'a>(s: &'a State, ruta: &Path) -> impl Iterator<Item = &'a Aparato> {
    let suyos = s.biblioteca.lectores.iter();
    suyos.filter(move |a| tinta::como(a.marca, ruta).is_some())
}

/// Lo que dice la orden: «Enviar al Kindle». Nada si no hay ninguno en el que se lea.
pub fn nombre(s: &State, ruta: &Path) -> Option<String> {
    let mut hay = en_los_que_se_lee(s, ruta);
    let primero = hay.next()?;
    Some(if hay.next().is_some() {
        t!("Enviar a un lector…").to_owned()
    } else {
        tf!("Enviar al {}", primero.marca.nombre())
    })
}

/// Lo copia o, con más de uno conectado, pregunta a cuál.
pub(super) fn pedir(s: &mut State, f: &Ficha, tx: &mut Tx) {
    let ruta = f.e.ruta.clone();
    let hay: Vec<Aparato> = en_los_que_se_lee(s, &ruta).cloned().collect();
    let (cual, titulo) = (acciones::nombrado(f), f.l.titulo.clone());
    match &hay[..] {
        [] => {}
        [uno] => dar(s, uno.clone(), cual, titulo, ruta),
        varios => {
            let linea = |(i, a): (usize, &Aparato)| {
                let disco = a.raiz.file_name().unwrap_or_default().to_string_lossy();
                let nombre = tf!("{} («{disco}»)", a.marca.nombre());
                Linea::nueva(i.to_string(), nombre).icono(&icons::LECTOR)
            };
            let hoja = Hoja::de(varios.iter().enumerate().map(linea).collect());
            menus::abrir_hoja(s, hoja, acciones::ANCLA, tx, move |s, elegido, _| {
                if let Some(a) = elegido.parse().ok().and_then(|i: usize| hay.get(i)) {
                    dar(s, a.clone(), cual, titulo, ruta);
                }
            });
        }
    }
}

fn dar(s: &mut State, a: Aparato, cual: String, titulo: String, ruta: PathBuf) {
    if !acciones::hay_sitio_para_convertir(s) {
        return;
    }
    let (buzon, puesto) = (s.entorno.buzon(), s.visor.lanzador.clone());
    let donde = a.marca.nombre();
    let dicho = tf!("Enviar {cual} al {donde}");
    let tarea = s.entorno.lanzar_cortable(async move {
        let fin = async { tinta::dar(&a, &ruta, &titulo, lanzador(puesto)?).await };
        let fin: Result<Dado> = fin.await;
        let fin = fin.map_err(undaload_engines::fallos::en_frase);
        let llegado = Llegado { cual, donde, fin };
        buzon.enviar(Evento::Biblioteca(Noticia::Acabado(Acabado::EnElLector(
            llegado,
        ))));
    });
    s.biblioteca.convirtiendo = Some(Convirtiendo {
        titulo: dicho,
        parte: None,
        tarea,
    });
}

/// Ya está en el lector, o no se ha podido.
pub(super) fn acabar(s: &mut State, llegado: Llegado) {
    // Si ya no consta, se paró cuando acababa.
    if s.biblioteca.convirtiendo.take().is_none() {
        return;
    }
    let Llegado { cual, donde, fin } = llegado;
    s.biblioteca.ultimo = Some(fin.is_ok());
    match fin {
        Ok(Dado::Copiado(_)) => s.avisar_de(
            Tono::Bien,
            tf!("En el {donde}. Expúlsalo antes de desconectarlo"),
            &formato::mayuscula(&cual),
        ),
        Ok(Dado::YaEstaba) => s.avisar_de(
            Tono::Bien,
            tf!("Ya estaba en el {donde}"),
            &formato::mayuscula(&cual),
        ),
        Err(motivo) => s.avisar(
            Tono::Mal(Sujeto::llamado(formato::mayuscula(&cual))),
            tf!("No ha llegado al {donde}: {motivo}"),
        ),
    }
}

/// Deja al lado el mismo libro en EPUB.
pub(super) fn a_epub(s: &mut State, cual: &str, ruta: PathBuf) {
    let puesto = s.visor.lanzador.clone();
    acciones::con_el_conversor(
        s,
        tf!("Pasar {cual} a EPUB"),
        t!("Ya lo tienes en EPUB"),
        ruta,
        move |ruta, donde, _, _, _| {
            Box::pin(async move {
                let hecho = libros::pasar(&ruta, &donde, Envase::Epub, lanzador(puesto)?).await?;
                Ok(Some(hecho.into()))
            })
        },
    );
}
