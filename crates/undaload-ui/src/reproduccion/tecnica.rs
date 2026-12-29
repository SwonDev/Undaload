//! Con qué está hecho un vídeo o un sonido que se tiene, sin abrirlo: una línea en su ficha y, si se quiere,
//! lo demás.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use undaload_engines::componentes::Componente;
use undaload_engines::tecnica::{Imagen, Luz, Tecnica};

use super::{Clase, medidas, nombre_de_idioma};
use crate::biblioteca::{self, Donde};
use crate::descarga::{self, Acceso};
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Pantalla, State};

/// Más no se recuerdan: volver a mirarlo es un momento.
const MAX_SABIDAS: usize = 400;

/// Lo que ya se ha mirado.
#[derive(Debug, Default)]
pub struct Tecnicas {
    /// Sin nada mientras se mira, y si no se ha podido.
    sabidas: HashMap<PathBuf, Option<Tecnica>>,
    /// Se quiere ver todo, y no solo la línea.
    pub abierta: bool,
}

impl Tecnicas {
    /// Lo que se sabe de un archivo.
    pub fn de(&self, ruta: &Path) -> Option<&Tecnica> {
        self.sabidas.get(ruta)?.as_ref()
    }

    /// Lo pone sin mirarlo, para las escenas.
    pub(crate) fn poner(&mut self, ruta: PathBuf, tecnica: Option<Tecnica>) {
        self.sabidas.insert(ruta, tecnica);
    }
}

/// El archivo de la ficha que se está mirando, si es uno solo y se puede leer ya.
fn el_de_la_ficha(s: &State) -> Option<PathBuf> {
    match s.pantalla {
        Pantalla::Biblioteca => {
            let b = &s.biblioteca;
            let e = b.de_clave(b.abierta.as_deref()?)?;
            let [id] = e.ids[..] else { return None };
            let f = b.ficha(id)?;
            let fila = f.e.descarga.as_deref().and_then(|d| s.fila_por_id(d));
            let se_puede = biblioteca::acceso(s, fila.as_ref(), &f.e) == Acceso::Libre
                && !biblioteca::es_malo(s, fila.as_ref(), &f.e)
                && biblioteca::donde(s, fila.as_ref(), &f.e) == Donde::Aqui;
            se_puede.then(|| f.e.ruta.clone())
        }
        Pantalla::Descargas => {
            let f = s.fila_por_id(s.descarga_abierta.as_deref()?)?;
            de_la_descarga(s, &f)
        }
        _ => None,
    }
    .filter(|r| Clase::de(r).is_some())
}

/// El archivo de una descarga que es uno solo y está limpia.
pub fn de_la_descarga(s: &State, f: &crate::state::Fila) -> Option<PathBuf> {
    let [ruta] = &descarga::a_mano(s, f)?[..] else {
        return None;
    };
    Clase::de(ruta).is_some().then(|| ruta.clone())
}

/// Lo que suena, si está entero en el disco.
fn el_que_suena(s: &State) -> Option<PathBuf> {
    let v = s.viendo.as_ref().filter(|v| v.de_audio)?;
    let entero = s.fila_por_id(&v.id).is_none_or(|f| f.terminada());
    v.en_disco().filter(|_| entero)
}

/// Mira lo que haga falta para lo que se está enseñando.
pub(super) fn latir(s: &mut State) {
    let desplegado = s.musica.desplegado == Some(crate::musica::Desplegado::Sonido);
    let de_la_musica = if desplegado { el_que_suena(s) } else { None };
    for ruta in [el_de_la_ficha(s), de_la_musica].into_iter().flatten() {
        pedir(s, ruta);
    }
}

fn pedir(s: &mut State, ruta: PathBuf) {
    if s.cine.tecnicas.sabidas.contains_key(&ruta) {
        return;
    }
    // Por esto no se baja nada: sin el conversor, no se sabe.
    let componentes = s
        .entorno
        .componentes()
        .filter(|c| c.detectar(Componente::Conversor).is_some())
        .cloned();
    let Some(componentes) = componentes else {
        return;
    };
    if s.cine.tecnicas.sabidas.len() >= MAX_SABIDAS {
        s.cine.tecnicas.sabidas.clear();
    }
    s.cine.tecnicas.sabidas.insert(ruta.clone(), None);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        if let Ok(t) = undaload_engines::tecnica::mirar(&ruta, &componentes).await {
            buzon.enviar(Evento::Cine(super::detras::Noticia::Tecnica(
                ruta,
                Box::new(t),
            )));
        }
    });
}

/// «4K», «1080p»: como lo llama todo el mundo. Una panorámica tiene menos líneas y es lo mismo.
fn resolucion(i: &Imagen) -> String {
    let lineas = [
        (3_200, 1_800, "4K"),
        (2_200, 1_300, "1440p"),
        (1_700, 1_000, "1080p"),
        (1_100, 700, "720p"),
        (0, 560, "576p"),
        (0, 460, "480p"),
    ];
    let suya = lineas
        .iter()
        .find(|(ancho, alto, _)| *ancho > 0 && i.ancho >= *ancho || i.alto >= *alto);
    match suya {
        Some((.., nombre)) if i.ancho < 7_000 => (*nombre).to_owned(),
        Some(_) => "8K".to_owned(),
        None => format!("{} × {}", i.ancho, i.alto),
    }
}

fn luz(l: Luz) -> Option<&'static str> {
    match l {
        Luz::Normal => None,
        Luz::Hdr10 => Some("HDR10"),
        Luz::Hlg => Some(t!("HDR (HLG)")),
        Luz::DolbyVision | Luz::DolbySola => Some(t!("Dolby Vision")),
    }
}

fn kilohercios(h: u32) -> String {
    format!("{} kHz", formato::decimal(f64::from(h) / 1_000.0))
}

/// Lo que cabe en una línea: «1080p · HEVC · HDR10 · Dolby Digital 5.1 · 8,4 Mb/s».
pub fn resumen(t: &Tecnica) -> String {
    let mut partes = Vec::new();
    if let Some(i) = &t.imagen {
        partes.push(resolucion(i));
        partes.push(medidas::codec(&i.codec));
        partes.extend(luz(i.luz).map(str::to_owned));
    }
    if let Some(s) = t.sonidos.first() {
        partes.push(format!(
            "{} {}",
            medidas::codec(&s.codec),
            medidas::canales(s.canales)
        ));
        if t.imagen.is_none() {
            partes.extend(s.hercios.map(kilohercios));
        }
    }
    partes.extend(t.caudal.map(|k| medidas::caudal(f64::from(k) * 1_000.0)));
    partes.join(" · ")
}

/// Todo lo demás, cada cosa con su nombre.
pub fn renglones(t: &Tecnica) -> Vec<(String, String)> {
    let mut lista = Vec::new();
    let mut hay = |que: &str, partes: Vec<Option<String>>| {
        let partes: Vec<String> = partes.into_iter().flatten().collect();
        if !partes.is_empty() {
            lista.push((que.to_owned(), partes.join(" · ")));
        }
    };
    if let Some(i) = &t.imagen {
        hay(
            t!("Imagen"),
            vec![
                Some(format!("{} × {}", i.ancho, i.alto)),
                Some(medidas::codec(&i.codec)),
                luz(i.luz).map(str::to_owned),
                (i.bits > 8).then(|| tf!("{} bits", i.bits)),
                i.fotogramas.map(medidas::por_segundo),
                i.entrelazada.then(|| t!("entrelazada").to_owned()),
            ],
        );
    }
    let varios = t.sonidos.len() > 1;
    for (n, s) in t.sonidos.iter().enumerate() {
        let que = if varios {
            tf!("Sonido {}", n + 1)
        } else {
            t!("Sonido").to_owned()
        };
        hay(
            &que,
            vec![
                s.idioma.as_deref().map(nombre_de_idioma),
                Some(medidas::codec(&s.codec)),
                Some(medidas::canales(s.canales)),
                s.envolvente.then(|| {
                    if s.codec == "dts" {
                        "DTS:X"
                    } else {
                        t!("Atmos")
                    }
                    .to_owned()
                }),
                s.hercios.map(kilohercios),
                s.caudal.map(|k| medidas::caudal(f64::from(k) * 1_000.0)),
            ],
        );
    }
    let mut idiomas: Vec<String> = t
        .textos
        .iter()
        .map(|x| {
            x.idioma
                .as_deref()
                .map_or_else(|| t!("sin indicar").to_owned(), nombre_de_idioma)
        })
        .collect();
    idiomas.dedup();
    hay(
        t!("Subtítulos"),
        vec![(!idiomas.is_empty()).then(|| idiomas.join(", "))],
    );
    hay(
        t!("Capítulos"),
        vec![(t.capitulos > 1).then(|| t.capitulos.to_string())],
    );
    hay(
        t!("Dura"),
        vec![t.segundos.map(|s| formato::reloj(s as u64))],
    );
    hay(
        t!("Caudal"),
        vec![t.caudal.map(|k| medidas::caudal(f64::from(k) * 1_000.0))],
    );
    lista
}

/// Por dónde pasa lo que suena, del archivo al altavoz.
pub fn camino(s: &State) -> Option<String> {
    let ruta = el_que_suena(s)?;
    let t = s.cine.tecnicas.de(&ruta)?;
    let suena = t.sonidos.first()?;
    let mut pasos = vec![
        [
            Some(medidas::codec(&suena.codec)),
            suena.hercios.map(kilohercios),
            Some(medidas::canales(suena.canales)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", "),
    ];
    let a = &s.preferencias.musica;
    if a.nivelar != undaload_reproductor::Nivelado::No {
        pasos.push(t!("volumen igualado").to_owned());
    }
    if a.bandas.iter().any(|b| b.abs() >= 0.05) {
        pasos.push(t!("ecualizador").to_owned());
    }
    if super::volumen(s) > 100.0 {
        pasos.push(t!("reforzado").to_owned());
    }
    pasos.push(
        s.salidas
            .actual
            .as_ref()
            .map_or_else(|| t!("la salida del Mac").to_owned(), |x| x.nombre.clone()),
    );
    Some(pasos.join(" → "))
}

#[cfg(test)]
mod tests {
    use undaload_engines::tecnica::{Sonido, Texto};

    use super::*;

    fn pelicula() -> Tecnica {
        Tecnica {
            segundos: Some(8_887.0),
            caudal: Some(18_250),
            imagen: Some(Imagen {
                codec: "hevc".into(),
                ancho: 3_840,
                alto: 1_608,
                fotogramas: Some(23.98),
                bits: 10,
                luz: Luz::Hdr10,
                entrelazada: false,
            }),
            sonidos: vec![
                Sonido {
                    codec: "eac3".into(),
                    idioma: Some("spa".into()),
                    canales: 6,
                    hercios: Some(48_000),
                    caudal: Some(768),
                    envolvente: true,
                },
                Sonido {
                    codec: "aac".into(),
                    canales: 2,
                    ..Sonido::default()
                },
            ],
            textos: vec![Texto {
                codec: "subrip".into(),
                idioma: Some("eng".into()),
            }],
            capitulos: 12,
        }
    }

    #[test]
    fn la_linea_dice_lo_que_importa_y_lo_demas_va_debajo() {
        let t = pelicula();
        let linea = resumen(&t);
        assert!(
            linea.starts_with("4K · HEVC (H.265) · HDR10 · Dolby Digital Plus 5.1 · 18,"),
            "una panorámica de 1608 líneas también es 4K: {linea}"
        );
        let todo = renglones(&t);
        let de = |que: &str| {
            let suyo = todo.iter().find(|(q, _)| q == que);
            suyo.map(|(_, v)| v.as_str())
        };
        assert_eq!(
            de("Sonido 1"),
            Some("Español · Dolby Digital Plus · 5.1 · Atmos · 48 kHz · 768 kb/s")
        );
        assert_eq!(
            (de("Subtítulos"), de("Capítulos")),
            (Some("Inglés"), Some("12"))
        );
        assert_eq!(de("Sonido"), None);
        assert!(renglones(&Tecnica::default()).is_empty());
    }

    #[test]
    fn cada_tamano_se_llama_como_en_la_caja() {
        let de = |ancho, alto| {
            resolucion(&Imagen {
                ancho,
                alto,
                ..Imagen::default()
            })
        };
        assert_eq!(de(1_920, 800), "1080p");
        assert_eq!(de(1_280, 544), "720p");
        assert_eq!(de(720, 576), "576p");
        assert_eq!(de(640, 480), "480p");
        assert_eq!(de(320, 240), "320 × 240");
        assert_eq!(de(7_680, 4_320), "8K");
    }
}
