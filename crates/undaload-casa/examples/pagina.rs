//! La página del móvil con una app de mentira, para verla en un navegador. Solo en este Mac.
//!
//! `pagina <carpeta con vídeos o audios> [vacia]`. Escribe el enlace para emparejar y dos de invitado.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::watch;
use undaload_casa::pagina::{
    Descarga, Futuro, Libro, Libros, Mando, Opciones, Pagina, Pide, Servible, Vista,
};
use undaload_casa::vecindad::{self, Vecindad};
use undaload_casa::{Identidad, Red};

const COLORES: &str = ":root{--pagina:#eaefee;--panel:#fafcfb;--alzado:#dfe7e5;--campo:#fff;\
    --texto:#121f22;--segundo:#47595c;--detalle:#53646a;--linea:#121f221a;--borde:#121f2233;\
    --acento:#087375;--relleno:#0a7072;--bien:#1a7f4f;--atencion:#955c04;--mal:#c43138;\
    --agua-1:#e85d5a;--agua-2:#8a5cd6;--agua-3:#2b7fd9;--agua-4:#0b9a92}\
    @media(prefers-color-scheme:dark){:root{--pagina:#070b0d;--panel:#0c1214;--alzado:#182124;\
    --campo:#0c1214;--texto:#e9f0ef;--segundo:#9dabac;--detalle:#849395;--linea:#e9f0ef1a;\
    --borde:#e9f0ef33;--acento:#4fd8c9;--relleno:#0b7a7c;--bien:#3ecf8e;--atencion:#f5a524;\
    --mal:#ff6166;--agua-1:#ff8f8a;--agua-2:#b38cf2;--agua-3:#58a6f5;--agua-4:#4fe0cf}}";

struct DeMentira {
    vista: watch::Sender<Vista>,
    archivos: Vec<PathBuf>,
}

fn listo<T: Send + 'static>(que: T) -> Futuro<T> {
    Box::pin(async move { que })
}

impl Mando for DeMentira {
    fn vista(&self) -> watch::Receiver<Vista> {
        self.vista.subscribe()
    }

    fn libros(&self, texto: String, desde: usize, cuantos: usize) -> Futuro<Libros> {
        let suyos = self.archivos.iter().zip(0_i64..).map(|(r, id)| {
            let nombre = r
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            Libro {
                id,
                titulo: nombre.clone(),
                mide: r.metadata().map_or(0, |m| m.len()),
                nombre,
                ..Libro::default()
            }
        });
        let suyos: Vec<Libro> = suyos.filter(|l| l.titulo.contains(&texto)).collect();
        listo(Libros {
            total: suyos.len(),
            libros: suyos.into_iter().skip(desde).take(cuantos).collect(),
        })
    }

    fn pedir(&self, pide: Pide) -> Futuro<Result<Value, String>> {
        println!("{pide:?}");
        let dicho = match pide {
            Pide::Enlace { texto } if texto.contains("malo") => {
                return listo(Err("Eso no es un enlace que se pueda descargar".to_owned()));
            }
            Pide::Pausar { id } | Pide::Seguir { id } => {
                self.vista.send_modify(|v| {
                    for d in v.descargas.iter_mut().filter(|d| d.id == id) {
                        d.accion = if d.accion == Some("pausar") {
                            d.detalle = "En pausa".to_owned();
                            Some("seguir")
                        } else {
                            d.detalle = "4,1 MB/s · quedan 6 min".to_owned();
                            Some("pausar")
                        };
                    }
                });
                json!({})
            }
            Pide::Buscar { .. } => json!({
                "dicho": "3 resultados",
                "resultados": [
                    {"id": "1", "titulo": "Metropolis (1927)", "pie": "1080p · muda · 4,7 GB · Internet Archive"},
                    {"id": "2", "titulo": "Big Buck Bunny", "pie": "4K · 1,2 GB · Lo comparten 412"},
                    {"id": "3", "titulo": "Un nombre larguísimo que no cabe en una línea y tiene que seguir en la de abajo sin romper nada", "pie": "Libro · EPUB · 2,1 MB · Proyecto Gutenberg"},
                ],
            }),
            Pide::Biblioteca { clase, texto, .. } => {
                let fichas: Vec<Value> = self
                    .archivos
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        let nombre = r.file_stem().unwrap_or_default().to_string_lossy();
                        let ext = r.extension().unwrap_or_default().to_string_lossy();
                        let forma = match ext.as_ref() {
                            "mp4" | "mkv" | "mov" => "video",
                            "mp3" | "m4a" | "flac" => "audio",
                            _ => "otro",
                        };
                        json!({"id": i + 1, "titulo": nombre, "pie": format!("{} · Quedan 41 min", ext.to_uppercase()),
                            "forma": forma, "caratula": false, "segundo": 20.0,
                            "avance": if forma == "video" { json!(0.4) } else { Value::Null }})
                    })
                    .filter(|f| clase.as_deref().is_none_or(|c| f["forma"] == *c))
                    .filter(|f| f["titulo"].as_str().is_some_and(|t| t.contains(texto.as_str())))
                    .collect();
                json!({"total": fichas.len(), "fichas": fichas, "clases": [
                    {"id": "video", "nombre": "Películas"}, {"id": "audio", "nombre": "Música"},
                    {"id": "otro", "nombre": "Libros"}]})
            }
            Pide::Bajar { .. } | Pide::Enlace { .. } => {
                json!({"dicho": "Ya se descarga en Estudio"})
            }
            _ => json!({}),
        };
        listo(Ok(dicho))
    }

    fn archivo(&self, id: i64) -> Futuro<Option<Servible>> {
        let suyo = usize::try_from(id - 1)
            .ok()
            .and_then(|i| self.archivos.get(i));
        listo(suyo.map(|r| {
            Servible {
                nombre: r
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                ruta: r.clone(),
            }
        }))
    }

    fn preparar(&self, _: i64, _: f64) -> Futuro<Result<undaload_casa::pagina::Preparado, String>> {
        Box::pin(async { Err("no hay conversor".to_owned()) })
    }

    fn libro(&self, id: i64) -> Futuro<Option<Servible>> {
        self.archivo(id)
    }

    fn caratula(&self, _: i64) -> Futuro<Option<(Vec<u8>, &'static str)>> {
        listo(None)
    }

    fn miniatura(
        &self,
        _: undaload_casa::pagina::Miniatura,
        _: bool,
    ) -> Futuro<Option<(Vec<u8>, &'static str)>> {
        listo(None)
    }

    fn colores(&self) -> String {
        COLORES.to_owned()
    }
}

fn descargas() -> Vista {
    let una = |id: &str, titulo: &str, detalle: &str, avance, accion, tono| Descarga {
        id: id.to_owned(),
        titulo: titulo.to_owned(),
        detalle: detalle.to_owned(),
        avance,
        accion,
        tono,
        ..Descarga::default()
    };
    Vista {
        descargas: vec![
            una(
                "a",
                "Metropolis (1927)",
                "3,2 MB/s · quedan 4 min",
                Some(0.62),
                Some("pausar"),
                None,
            ),
            una(
                "b",
                "Silo · T3 · E4",
                "1,1 MB/s · quedan 12 min",
                Some(0.18),
                Some("pausar"),
                None,
            ),
            una(
                "c",
                "Ubuntu 26.10 para escritorio, con todos sus idiomas y el instalador",
                "En pausa",
                Some(0.4),
                Some("seguir"),
                None,
            ),
            una(
                "d",
                "Fotos de Garajonay",
                "Nadie la comparte ahora",
                Some(0.05),
                None,
                Some("atencion"),
            ),
            Descarga {
                ver: Some(1),
                forma: Some("video"),
                ..una("e", "Sintel", "Lista para ver", None, None, Some("bien"))
            },
        ],
        baja: 4_300_000,
        libre: "485 GB libres".to_owned(),
        alguna_en_marcha: true,
        alguna_parada: true,
        ..Vista::default()
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let carpeta = PathBuf::from(std::env::args().nth(1).ok_or("falta la carpeta")?);
    let vacia = std::env::args().nth(2).is_some();
    let mut archivos: Vec<PathBuf> = std::fs::read_dir(&carpeta)?
        .flatten()
        .map(|d| d.path())
        .collect();
    archivos.retain(|r| r.is_file());
    archivos.sort();
    let llegada = carpeta.join("llegada");
    let (vecindad, mut llegan) = Vecindad::nueva(vecindad::Opciones {
        identidad: Identidad::nueva()?,
        alias: "Estudio".to_owned(),
        llegada: Box::new(move || llegada.clone()),
        conocidos: Vec::new(),
        guardar: Box::new(|_| {}),
        puerto: Some(0),
        suyo: None,
    });
    let mando = Arc::new(DeMentira {
        vista: watch::Sender::new(if vacia {
            Vista {
                libre: "485 GB libres".into(),
                ..Vista::default()
            }
        } else {
            descargas()
        }),
        archivos: if vacia { Vec::new() } else { archivos.clone() },
    });
    let pagina = Pagina::nueva(Opciones {
        mando: mando.clone(),
        vecindad,
        moviles: Vec::new(),
        guardar: Box::new(|_| {}),
        identidad: Identidad::de_la_pagina(&[Red::propia().ip()])?,
        puerto: Some(53_381),
        nombre: || None,
        qbittorrent: None,
    });
    pagina.encender_en(vec![Red::propia()]);
    let e = pagina.emparejar().ok_or("no escucha")?;
    println!("EMPAREJAR {} {:?}", e.url, e.cifras);
    if std::env::var_os("LLEVAR").is_some() {
        println!(
            "LLEVAR {}",
            pagina.invitar(archivos).ok_or("no escucha")?.url
        );
    } else {
        println!(
            "DEJAR {}",
            pagina.invitar(Vec::new()).ok_or("no escucha")?.url
        );
    }
    loop {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_millis(700)) => {
                // Con `ACEPTA`, el sí del Mac se da solo.
                let espera = pagina.mirar().borrow().esperando.clone();
                if let Some(e) = espera.filter(|_| std::env::var_os("ACEPTA").is_some()) {
                    pagina.contestar(&e.id, true);
                }
                mando.vista.send_if_modified(|v| {
                    let mut cambia = false;
                    for d in v.descargas.iter_mut().filter(|d| d.accion == Some("pausar")) {
                        d.avance = d.avance.map(|a| (a + 0.003).min(1.0));
                        cambia = true;
                    }
                    cambia
                });
            }
            Some(l) = llegan.recv() => println!("LLEGADO {l:?}"),
        }
    }
}
