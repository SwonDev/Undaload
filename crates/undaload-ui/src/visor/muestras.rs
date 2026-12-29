//! Un cómic y unas fotos inventados, para las escenas: sin taller, sin disco y siempre iguales.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use rune::Pixels;
use undaload_engines::taller::{Detalle, FichaComic, Medida, Mirada, Sentido, Toma};

use super::comic::Comic;
use super::gustos::{Gustos, Modo};
use super::imagen::Imagen;
use super::lamina::Cuadro;
use super::mesa::{De, Hoja};
use super::{Abierto, Especie, Pase, Visor};
use crate::state::State;

/// Lo que mide una página inventada, en píxeles.
const PAGINA: [usize; 2] = [900, 1350];
const FOTO: [usize; 2] = [1600, 1066];

/// Qué se enseña del lector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Escena {
    Doble,
    Manga,
    Tira,
    Vineta,
    Miniaturas,
    Ajustes,
    Ficha,
    Noche,
    Fin,
    FinSinSiguiente,
    Rota,
    /// Le falta el final.
    Cortado,
    /// Con una hoja a medio pasar.
    Pasando,
    Lupa,
    /// Un escaneo limpio y perfilado.
    Limpio,
    Fallo,
    /// Con contraseña, y ya se ha probado una que no era.
    Clave,
    Espera,
}

/// Qué se enseña del visor de imágenes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EscenaImagen {
    Entera,
    Ficha,
    Comparar,
    Recortar,
    Color,
    Guardar,
}

type Punto = [f32; 3];

fn mezcla(a: Punto, b: Punto, t: f32) -> Punto {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
}

/// El mar de una viñeta, visto desde `n`: cielo, sol, dos olas y un faro.
fn paisaje(n: usize, u: f32, v: f32, forma: f32) -> Punto {
    const TINTAS: [[Punto; 4]; 4] = [
        // Cielo, sol, ola de detrás y ola de delante.
        [
            [0.05, 0.17, 0.22],
            [0.85, 0.45, 0.40],
            [0.12, 0.36, 0.44],
            [0.19, 0.57, 0.58],
        ],
        [
            [0.85, 0.91, 0.90],
            [0.96, 0.95, 0.91],
            [0.12, 0.36, 0.44],
            [0.10, 0.28, 0.36],
        ],
        [
            [0.15, 0.21, 0.29],
            [0.90, 0.47, 0.40],
            [0.23, 0.66, 0.65],
            [0.12, 0.36, 0.44],
        ],
        [
            [0.95, 0.82, 0.76],
            [0.88, 0.42, 0.36],
            [0.55, 0.36, 0.52],
            [0.12, 0.36, 0.44],
        ],
    ];
    let [cielo, sol, detras, delante] = TINTAS[n % 4];
    let semilla = n as f32 * 1.7;
    let (sx, sy) = (0.25 + 0.5 * ((semilla * 2.3).sin() * 0.5 + 0.5), 0.3);
    let lejos = ((u - sx) * forma).hypot(v - sy);
    let ola = |alto: f32, k: f32, fase: f32| alto + 0.07 * (u * k + fase + semilla).sin();
    let faro = (u - 0.7).abs() < 0.03 + (v - 0.35).max(0.0) * 0.1 && v > 0.35;
    if v > ola(0.74, 5.0, 1.0) {
        delante
    } else if v > ola(0.62, 4.0, 3.4) {
        detras
    } else if faro && n.is_multiple_of(3) {
        [0.93, 0.90, 0.85]
    } else if lejos < 0.13 {
        sol
    } else {
        mezcla(cielo, sol, (v - 0.2) * 0.25)
    }
}

/// Las viñetas de una página: `[x, y, ancho, alto]`, de cero a uno.
fn reparto(n: usize) -> Vec<[f32; 4]> {
    const M: f32 = 0.045;
    const C: f32 = 0.025;
    let medio = (1.0 - 2.0 * M - C) / 2.0;
    match n % 3 {
        0 => vec![[M, 0.03, 1.0 - 2.0 * M, 0.94]],
        1 => vec![
            [M, 0.03, 1.0 - 2.0 * M, 0.36],
            [M, 0.41, medio, 0.27],
            [M + medio + C, 0.41, medio, 0.27],
            [M, 0.70, 1.0 - 2.0 * M, 0.27],
        ],
        _ => vec![
            [M, 0.03, medio, 0.44],
            [M + medio + C, 0.03, medio, 0.44],
            [M, 0.49, 1.0 - 2.0 * M, 0.48],
        ],
    }
}

fn pintada(ancho: usize, alto: usize, punto: impl Fn(f32, f32) -> Punto) -> Vec<u8> {
    let mut puntos = Vec::with_capacity(ancho * alto * 4);
    for y in 0..alto {
        for x in 0..ancho {
            let [r, g, b] = punto(x as f32 / ancho as f32, y as f32 / alto as f32);
            puntos.extend([b, g, r, 1.0].map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
        }
    }
    puntos
}

fn pagina(n: usize, ancho: usize, alto: usize) -> Vec<u8> {
    const PAPEL: Punto = [0.925, 0.898, 0.851];
    const TINTA: Punto = [0.07, 0.10, 0.11];
    /// Grosor del marco, en partes del ancho.
    const MARCO: f32 = 0.006;
    let vinetas = reparto(n);
    let forma = ancho as f32 / alto as f32;
    pintada(ancho, alto, |u, v| {
        for (i, [x, y, w, h]) in vinetas.iter().enumerate() {
            let (a, b) = ((u - x) / w, (v - y) / h);
            if !(0.0..1.0).contains(&a) || !(0.0..1.0).contains(&b) {
                continue;
            }
            let canto = (u - x).min(x + w - u).min((v - y).min(y + h - v) / forma);
            return if canto < MARCO {
                TINTA
            } else {
                paisaje(n * 3 + i, a, b, w / h * forma)
            };
        }
        PAPEL
    })
}

fn foto(n: usize, ancho: usize, alto: usize) -> Vec<u8> {
    let forma = ancho as f32 / alto as f32;
    pintada(ancho, alto, |u, v| {
        let fondo = paisaje(n, u, v, forma);
        // Una luz que baja, para que no sea plana.
        mezcla(fondo, [0.05, 0.08, 0.11], (v - 0.55) * 0.5)
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Dibujo {
    Pagina(usize),
    Foto(usize),
}

/// Sus puntos, pintados una sola vez: las pruebas recorren todas las escenas a muchos anchos.
fn hecho(que: Dibujo, [ancho, alto]: [usize; 2]) -> Vec<u8> {
    type Hechos = Mutex<HashMap<(Dibujo, [usize; 2]), Arc<OnceLock<Vec<u8>>>>>;
    static HECHOS: LazyLock<Hechos> = LazyLock::new(Mutex::default);
    let suyo = HECHOS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry((que, [ancho, alto]))
        .or_default()
        .clone();
    suyo.get_or_init(|| match que {
        Dibujo::Pagina(n) => pagina(n, ancho, alto),
        Dibujo::Foto(n) => foto(n, ancho, alto),
    })
    .clone()
}

fn grande(que: Dibujo, mide: [usize; 2]) -> Cuadro {
    Cuadro::inventado(mide[0] as u32, mide[1] as u32, hecho(que, mide))
}

/// La misma, en pequeño y con los colores en el orden de las miniaturas.
fn mini(que: Dibujo, mide: [usize; 2]) -> Pixels {
    let mut puntos = hecho(que, mide);
    for punto in puntos.as_chunks_mut::<4>().0 {
        punto.swap(0, 2);
    }
    Pixels::from_rgba(mide[0] as u32, mide[1] as u32, puntos)
}

fn hojas(cuantas: usize, [w, h]: [usize; 2], nombre: impl Fn(usize) -> String) -> Vec<Hoja> {
    (0..cuantas)
        .map(|i| Hoja {
            nombre: nombre(i),
            de: De::Nada,
            numero: i as u32,
            medida: Some([w as f32 * 2.0, h as f32 * 2.0]),
            trazos: false,
            fallo: None,
        })
        .collect()
}

fn poner(
    s: &mut State,
    especie: Especie,
    titulo: &str,
    rutas: Vec<PathBuf>,
    puesto: usize,
) -> Pase {
    s.visor.gustos = Some(super::gustos::Recuerdo::default());
    Pase {
        descarga: None,
        especie,
        titulo: titulo.to_owned(),
        hermanos: rutas,
        puesto,
        clave: "muestra".to_owned(),
        marca: None,
        cierra: false,
    }
}

fn abrir(s: &mut State, pase: Pase, visor: Box<dyn Visor>) {
    s.visor.abierto = Some(Box::new(Abierto {
        pase,
        visor,
        controles: true,
        movido: Cell::new(false),
        quieto_desde: 0.0,
        fijos: Cell::new(false),
        crear: None,
    }));
}

/// Un número de «Cuadernos de Marea», abierto por el medio.
pub(crate) fn comic(s: &mut State, escena: Escena) {
    let cuantas = 48;
    let sola = matches!(escena, Escena::FinSinSiguiente);
    let mut rutas = vec![PathBuf::from("/tmp/Cuadernos de Marea 04.cbz")];
    if !sola {
        rutas.push("/tmp/Cuadernos de Marea 05.cbz".into());
    }
    let pase = poner(s, Especie::Comic, "Cuadernos de Marea 04", rutas, 0);
    let mut c = Comic::con(s, &pase, hojas(cuantas, PAGINA, |i| format!("{i:03}.jpg")));
    match escena {
        Escena::Fallo => {
            c.mesa.hojas.clear();
            c.fallo = Some(tf!(
                "Este cómic {}",
                undaload_engines::taller::Fallo::Danado
            ));
            return abrir(s, pase, Box::new(c));
        }
        Escena::Clave => {
            c.mesa.hojas.clear();
            c.con_clave = Some((None, super::mandos::Clave::NoEs));
            return abrir(s, pase, Box::new(c));
        }
        Escena::Espera => {
            c.mesa.hojas.clear();
            return abrir(s, pase, Box::new(c));
        }
        _ => {}
    }
    c.abierto = true;
    c.cortado = escena == Escena::Cortado;
    c.pagina = 13;
    c.gustos = Gustos {
        modo: match escena {
            Escena::Tira => Modo::Tira,
            Escena::Vineta => Modo::Vineta,
            _ => Modo::Doble,
        },
        sentido: (escena == Escena::Manga).then_some(Sentido::Manga),
        ..Gustos::default()
    };
    c.gustos.luz.noche = escena == Escena::Noche;
    if escena == Escena::Limpio {
        (c.gustos.luz.limpio, c.gustos.luz.nitidez) = (true, 0.6);
    }
    c.mesa.filtro = super::comic::color(&c.gustos.luz);
    c.marcadores = vec![11, 13];
    c.vineta = 1;
    for i in 11..18 {
        c.mesa.poner_imagen(i, 0, grande(Dibujo::Pagina(i), PAGINA));
        let mirada = Mirada {
            contenido: [0.03, 0.02, 0.94, 0.96],
            vinetas: reparto(i),
        };
        c.miradas.insert(i, mirada);
    }
    for i in 0..cuantas {
        c.mesa.poner_mini(i, mini(Dibujo::Pagina(i), [104, 156]));
    }
    if escena == Escena::Rota {
        c.mesa.hojas[14].fallo = Some("está dañado o incompleto".to_owned());
    }
    if escena == Escena::Pasando {
        s.preferencias.lectura.pasar = super::Pasar::Curva;
        c.mesa.a_medias(-0.4);
    }
    if escena == Escena::Lupa {
        c.mesa.lupa_en([430.0, 300.0]);
    }
    c.panel = match escena {
        Escena::Miniaturas | Escena::Vineta => Some(super::comic::Panel::Miniaturas),
        Escena::Ajustes => Some(super::comic::Panel::Ajustes),
        Escena::Ficha => Some(super::comic::Panel::Ficha),
        _ => None,
    };
    c.ficha = Some(FichaComic {
        titulo: Some("La marea volvió antes".to_owned()),
        serie: Some("Cuadernos de Marea".to_owned()),
        numero: Some("4".to_owned()),
        total: Some(12),
        resumen: Some(
            "La farera de la Costa del Norte oye un tambor bajo el rompeolas la misma noche en que \
             el mar se retira más de lo que nadie recuerda."
                .to_owned(),
        ),
        ano: Some(2021),
        autores: vec![
            (t!("Guion").to_owned(), "Inés Robleda".to_owned()),
            (t!("Dibujo").to_owned(), "Tomás Arce, Lía Mendiola".to_owned()),
        ],
        editorial: Some("Ediciones del Muelle".to_owned()),
        idioma: Some("es".to_owned()),
        ..FichaComic::default()
    });
    c.buscar_siguiente(s, &pase);
    if matches!(escena, Escena::Fin | Escena::FinSinSiguiente) {
        c.pagina = cuantas - 1;
        c.acabado = true;
        if let Some(sig) = &mut c.siguiente {
            sig.portada = Some(mini(Dibujo::Pagina(3), [260, 390]));
        }
    }
    abrir(s, pase, Box::new(c));
}

/// Una carpeta de fotos.
pub(crate) fn imagen(s: &mut State, escena: EscenaImagen) {
    let cuantas = 24;
    let nombre = |i: usize| format!("Faro de Finisterre {:02}.heic", i + 1);
    let rutas = (0..cuantas)
        .map(|i| PathBuf::from("/tmp").join(nombre(i)))
        .collect();
    let pase = poner(s, Especie::Imagen, "Faro de Finisterre 04", rutas, 3);
    let mut v = Imagen::con(s, hojas(cuantas, FOTO, nombre), 3);
    for i in 2..6 {
        v.mesa.poner_imagen(i, 0, grande(Dibujo::Foto(i), FOTO));
    }
    for i in 0..cuantas {
        v.mesa.poner_mini(i, mini(Dibujo::Foto(i), [144, 96]));
    }
    let campana = |centro: f32, ancho: f32| {
        (0..64)
            .map(|i| (-((i as f32 / 64.0 - centro) / ancho).powi(2)).exp())
            .collect()
    };
    let detalle = Detalle {
        medida: Medida {
            ancho: FOTO[0] as f32 * 2.0,
            alto: FOTO[1] as f32 * 2.0,
        },
        formato: "public.heic".to_owned(),
        perfil: Some("Display P3".to_owned()),
        bits: Some(10),
        transparente: false,
        resolucion: Some(72.0),
        cuadros: Vec::new(),
        vueltas: 0,
        toma: Toma {
            camara: Some("Fujifilm X-T5".to_owned()),
            objetivo: Some("XF23mmF1.4 R LM WR".to_owned()),
            exposicion: Some(0.008),
            apertura: Some(5.6),
            iso: Some(160),
            focal: Some(23.0),
            fecha: Some("2026:12:18 08:14:03".to_owned()),
            con_sitio: true,
        },
        histograma: [campana(0.62, 0.2), campana(0.45, 0.22), campana(0.3, 0.18)],
    };
    v.detalles.insert(3, Ok(detalle));
    v.muestra(escena);
    abrir(s, pase, Box::new(v));
}
