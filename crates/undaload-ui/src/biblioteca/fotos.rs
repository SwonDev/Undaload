//! Cuándo se hizo una foto o un vídeo, según la cámara, y qué se ve en una foto. Lo abre el taller encerrado y lo mira
//! Vision, todo en este Mac: con eso «playa» encuentra las de la playa.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

use undaload_engines::taller::{self, Lanzador, Limites, Pintar, Taller, Urgencia};
use undaload_reproductor::cajas::caja;

use super::Clase;
use super::lectura::DeSi;

/// Lado mayor de lo que mira Vision: le sobra para saber qué es.
const LADO: f32 = 384.0;
/// Lo que se dice de una foto, como mucho.
const CUANTAS: usize = 10;
/// De 1904, que es desde cuando cuentan los vídeos, a 1970.
const DESDE_1904: i64 = 2_082_844_800;

/// Cómo se dice en español cada cosa que reconoce Vision, con lo que la persona escribiría para encontrarla.
static EN_ESPANOL: &str = include_str!("ve.tsv");

/// Quien abre las fotos, una detrás de otra.
pub(super) struct Mirador(Taller);

impl Mirador {
    pub(super) fn nuevo(lanzador: Lanzador) -> Self {
        let limites = Limites {
            de_fondo: true,
            ..Limites::default()
        };
        Self(Taller::nuevo(lanzador, limites))
    }

    /// Lo que se sabe de una foto o de un vídeo por dentro.
    pub(super) fn mirar(&self, ruta: &Path, clase: Clase) -> DeSi {
        match clase {
            Clase::Videos => DeSi {
                hecha: File::open(ruta).ok().and_then(de_un_video),
                ..DeSi::default()
            },
            _ => self.foto(ruta).unwrap_or_default(),
        }
    }

    fn foto(&self, ruta: &Path) -> Option<DeSi> {
        let doc = taller::abrir(&self.0, ruta).ok()?;
        let detalle = doc.detalle(0).esperar().ok()?;
        let (ancho, alto) = (detalle.medida.ancho, detalle.medida.alto);
        let escala = (LADO / ancho.max(alto)).min(1.0);
        let lado = |n: f32| (n * escala).round().max(1.0) as u32;
        let que = Pintar::entera(0, lado(ancho), lado(alto));
        let puntos = doc.pintar(que, Urgencia::DeFondo).esperar().ok();
        let puntos = puntos.and_then(|l| Some((l.mide(), l.rgba()?)));
        let (ve, huella) = puntos.map_or_else(Default::default, |((w, h), rgba)| {
            let (w, h) = (w as usize, h as usize);
            let ve = undaload_engines::taller::que_se_ve(w, h, &rgba);
            (ve, huella(w, h, &rgba))
        });
        Some(DeSi {
            hecha: detalle.toma.fecha.as_deref().and_then(de_la_camara),
            ve: en_espanol(&ve),
            huella,
            ..DeSi::default()
        })
    }
}

/// Cómo es una foto a grandes rasgos: en cada una de sus ocho filas, si cada parte es más clara que la de su izquierda.
/// Dos que se parecen difieren en pocas, aunque una sea más pequeña o esté más comprimida. De una lisa no dice nada.
fn huella(ancho: usize, alto: usize, rgba: &[u8]) -> Option<u64> {
    const COLUMNAS: usize = 9;
    const FILAS: usize = 8;
    /// Con menos diferencia entre lo más claro y lo más oscuro, es un color.
    const LISA: u64 = 12;
    if ancho < COLUMNAS || alto < FILAS || rgba.len() != ancho * alto * 4 {
        return None;
    }
    let puntos = rgba.as_chunks::<4>().0;
    let clara = |c: usize, f: usize| {
        let (x, y) = (
            c * ancho / COLUMNAS..(c + 1) * ancho / COLUMNAS,
            f * alto / FILAS..(f + 1) * alto / FILAS,
        );
        let cuantos = (x.len() * y.len()) as u64;
        let suma: u64 = y
            .flat_map(|y| &puntos[y * ancho + x.start..y * ancho + x.end])
            .map(|p| (u64::from(p[0]) * 3 + u64::from(p[1]) * 6 + u64::from(p[2])) / 10)
            .sum();
        suma / cuantos
    };
    let luces: Vec<u64> = (0..FILAS)
        .flat_map(|f| (0..COLUMNAS).map(move |c| (c, f)))
        .map(|(c, f)| clara(c, f))
        .collect();
    let (menos, mas) = (luces.iter().min()?, luces.iter().max()?);
    (mas - menos >= LISA).then(|| {
        luces
            .chunks(COLUMNAS)
            .flat_map(|fila| fila.windows(2))
            .fold(0, |h, par| (h << 1) | u64::from(par[1] > par[0]))
    })
}

/// «2026:12:23 11:00:00», en segundos y sin mover la hora: es la del sitio en el que se hizo.
fn de_la_camara(fecha: &str) -> Option<i64> {
    let mut n = fecha
        .split([':', ' ', '-', 'T', '.', '+'])
        .map(|p| p.trim().parse::<i64>().ok());
    let mut otro = || n.next().flatten();
    let (año, mes, dia) = (otro()?, otro()?, otro()?);
    let (hora, minuto, segundo) = (
        otro().unwrap_or(0),
        otro().unwrap_or(0),
        otro().unwrap_or(0),
    );
    // Una cámara sin poner en hora dice el año 0 o 1980.
    let vale = (1981..=2200).contains(&año)
        && (1..=12).contains(&mes)
        && (1..=31).contains(&dia)
        && (0..24).contains(&hora)
        && (0..60).contains(&minuto)
        && (0..=60).contains(&segundo);
    vale.then(|| {
        crate::formato::dias_hasta(año, mes, dia) * 86_400 + hora * 3_600 + minuto * 60 + segundo
    })
}

/// Cuándo se grabó un MP4 o un MOV, según su cabecera. Solo se leen las cabeceras de sus cajas.
fn de_un_video(mut de: File) -> Option<i64> {
    let fin = de.metadata().ok()?.len();
    let (desde, hasta) = caja(&mut de, *b"moov", 0, fin)?;
    let (desde, _) = caja(&mut de, *b"mvhd", desde, hasta)?;
    de.seek(SeekFrom::Start(desde)).ok()?;
    let mut b = [0_u8; 12];
    de.read_exact(&mut b).ok()?;
    let creado = if b[0] == 1 {
        u64::from_be_bytes(b[4..12].try_into().ok()?)
    } else {
        u64::from(u32::from_be_bytes(b[4..8].try_into().ok()?))
    };
    let unix = i64::try_from(creado).ok()? - DESDE_1904;
    // Sin poner, es un cero; antes de 1990 no se grababa así.
    (631_152_000..7_258_118_400).contains(&unix).then_some(unix)
}

/// Lo reconocido, en palabras de la persona. Lo que no está en la lista se queda como lo dice Vision.
fn en_espanol(ve: &[String]) -> Vec<String> {
    let mut dicho: Vec<String> = Vec::new();
    for cosa in ve.iter().take(CUANTAS) {
        let suya = EN_ESPANOL
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .find(|(en, _)| en == cosa)
            .map_or_else(|| cosa.replace('_', " "), |(_, es)| es.to_owned());
        if !dicho.contains(&suya) {
            dicho.push(suya);
        }
    }
    dicho
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_fecha_de_la_camara_se_entiende_o_no_vale() {
        assert_eq!(de_la_camara("2026:12:23 11:00:00"), Some(1_798_023_600));
        assert_eq!(de_la_camara("1970:01:01 00:00:00"), None);
        assert_eq!(de_la_camara("0000:00:00 00:00:00"), None);
        assert_eq!(de_la_camara("2026:13:40"), None);
        assert_eq!(de_la_camara("ayer"), None);
        assert_eq!(crate::formato::fecha_sin_hora(1_798_023_600), "23 dic 2026");
    }

    #[test]
    fn de_un_video_se_lee_cuando_se_grabo_aunque_la_cabecera_vaya_al_final() {
        let caja = |nombre: &[u8; 4], dentro: &[u8]| {
            let mut c = u32::try_from(dentro.len() + 8)
                .unwrap()
                .to_be_bytes()
                .to_vec();
            c.extend(nombre);
            c.extend(dentro);
            c
        };
        let mut mvhd = vec![0; 4];
        let suyo = u32::try_from(1_798_023_600 + DESDE_1904).unwrap();
        mvhd.extend(suyo.to_be_bytes());
        mvhd.extend([0; 92]);
        let mut video = caja(b"ftyp", b"isom");
        video.extend(caja(b"mdat", &[7; 500]));
        video.extend(caja(b"moov", &caja(b"mvhd", &mvhd)));
        let ruta = std::env::temp_dir().join(format!("undaload-fotos-{}.mp4", std::process::id()));
        let leer = |b: &[u8]| {
            std::fs::write(&ruta, b).unwrap();
            de_un_video(File::open(&ruta).unwrap())
        };
        assert_eq!(leer(&video), Some(1_798_023_600));
        // Cortado por cualquier sitio, ni falla ni se inventa nada.
        for hasta in 0..video.len() {
            assert_eq!(leer(&video[..hasta]), None, "{hasta}");
        }
        std::fs::remove_file(&ruta).unwrap();
    }

    #[test]
    fn la_misma_foto_mas_pequena_deja_casi_la_misma_huella() {
        let pintar = |w: usize, h: usize, de: fn(f32, f32) -> f32| -> Vec<u8> {
            (0..h)
                .flat_map(|y| (0..w).map(move |x| (x as f32 / w as f32, y as f32 / h as f32)))
                .flat_map(|(x, y)| {
                    let v = (de(x, y).clamp(0.0, 1.0) * 255.0) as u8;
                    [v, v, v, 255]
                })
                .collect()
        };
        let olas = |x: f32, y: f32| 0.5 + 0.4 * (x * 9.0 + y * 4.0).sin();
        let otra = |x: f32, y: f32| 0.5 + 0.4 * (y * 11.0 - x * 7.0).cos();
        let grande = huella(360, 240, &pintar(360, 240, olas)).unwrap();
        let chica = huella(90, 60, &pintar(90, 60, olas)).unwrap();
        let ajena = huella(360, 240, &pintar(360, 240, otra)).unwrap();
        let distintas = crate::biblioteca::calculo::DISTINTAS;
        assert!((grande ^ chica).count_ones() <= distintas);
        assert!((grande ^ ajena).count_ones() > distintas * 2);
        assert_eq!(huella(90, 60, &pintar(90, 60, |_, _| 0.5)), None, "lisa");
        assert_eq!(huella(3, 3, &[0; 36]), None);
    }

    #[test]
    fn lo_que_se_ve_se_dice_en_espanol_y_sin_repetir() {
        let ve = ["beach", "ocean", "airplane", "aircraft", "honeydew_x"].map(str::to_owned);
        let dicho = en_espanol(&ve);
        assert_eq!(dicho, ["playa", "mar océano", "avión", "honeydew x"]);
        for l in EN_ESPANOL.lines() {
            let (en, es) = l.split_once('\t').expect("dos columnas");
            assert!(!en.is_empty() && !es.trim().is_empty(), "{l}");
        }
    }
}
