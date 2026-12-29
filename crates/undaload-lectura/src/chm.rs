//! Los libros de ayuda de Windows (CHM): páginas web comprimidas con LZX dentro de un archivo. Se leen como un
//! libro: ni guiones, ni controles, ni nada que pidan de fuera.

use std::collections::HashMap;

use lzxd::{Lzxd, WindowSize};

use crate::css::Hojas;
use crate::html::{self, Entorno, Pieza, Piezas, atributo};
use crate::modelo::{Libro, Punto, Recurso, Sitio};
use crate::obra::Obra;
use crate::paquete::junto_a;
use crate::{Falla, Res, imagen, n64, texto};

pub(crate) const MARCA: &[u8] = b"ITSF";
const MAX_COSAS: usize = 100_000;
const MAX_PAGINAS: usize = 4_000;
const MAX_SUMA: u64 = 512 << 20;
const TROZO: usize = 32 << 10;

/// Dónde está cada archivo: si va comprimido, desde qué byte y cuánto mide.
#[derive(Clone, Copy)]
struct Sitio2 {
    comprimido: bool,
    desde: u64,
    mide: u64,
}

struct Ayuda<'a> {
    b: &'a [u8],
    /// Dónde empieza el contenido.
    datos: usize,
    cosas: HashMap<String, Sitio2>,
    orden: Vec<String>,
    /// Lo comprimido, ya sin comprimir.
    suelto: Vec<u8>,
}

fn n32(b: &[u8], i: usize) -> Res<usize> {
    let s = b.get(i..i + 4).ok_or(Falla::Danado)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

/// Un número de siete en siete bits, con el mayor delante.
fn encogido(b: &[u8], i: &mut usize) -> Res<u64> {
    let mut n = 0_u64;
    for _ in 0..10 {
        let c = *b.get(*i).ok_or(Falla::Danado)?;
        *i += 1;
        n = n << 7 | u64::from(c & 0x7F);
        if c & 0x80 == 0 {
            return Ok(n);
        }
    }
    Err(Falla::Danado)
}

impl<'a> Ayuda<'a> {
    fn abrir(b: &'a [u8]) -> Res<Self> {
        let version = n32(b, 4)?;
        let indice = usize::try_from(n64(b, 0x48)?).map_err(|_| Falla::Danado)?;
        let datos = if version >= 3 {
            usize::try_from(n64(b, 0x58)?).map_err(|_| Falla::Danado)?
        } else {
            indice
                .checked_add(usize::try_from(n64(b, 0x50)?).map_err(|_| Falla::Danado)?)
                .ok_or(Falla::Danado)?
        };
        let cabeza = b.get(indice..).ok_or(Falla::Danado)?;
        if !cabeza.starts_with(b"ITSP") {
            return Err(Falla::Danado);
        }
        let (empieza, trozo) = (n32(cabeza, 8)?, n32(cabeza, 16)?);
        let cuantos = n32(cabeza, 44)?;
        if !(64..=1 << 20).contains(&trozo) {
            return Err(Falla::Danado);
        }
        let mut suya = Self {
            b,
            datos,
            cosas: HashMap::new(),
            orden: Vec::new(),
            suelto: Vec::new(),
        };
        let paginas = cabeza.get(empieza..).ok_or(Falla::Danado)?;
        for p in paginas.chunks_exact(trozo).take(cuantos) {
            // Las otras son el índice del índice.
            if p.starts_with(b"PMGL") {
                let sobra = n32(p, 4)?.min(trozo);
                suya.apuntar(&p[20.min(trozo)..trozo - sobra.min(trozo - 20)])?;
            }
        }
        suya.descomprimir()?;
        Ok(suya)
    }

    fn apuntar(&mut self, p: &[u8]) -> Res<()> {
        let mut i = 0;
        while i < p.len() {
            let largo = encogido(p, &mut i)? as usize;
            let nombre = i
                .checked_add(largo)
                .and_then(|fin| p.get(i..fin))
                .ok_or(Falla::Danado)?;
            i += largo;
            let nombre = String::from_utf8_lossy(nombre).into_owned();
            let (parte, desde, mide) = (
                encogido(p, &mut i)?,
                encogido(p, &mut i)?,
                encogido(p, &mut i)?,
            );
            if self.orden.len() >= MAX_COSAS {
                return Err(Falla::Demasiado);
            }
            let clave = nombre.trim_start_matches('/').to_lowercase();
            self.cosas.insert(
                clave,
                Sitio2 {
                    comprimido: parte == 1,
                    desde,
                    mide,
                },
            );
            self.orden.push(nombre);
        }
        Ok(())
    }

    fn sin_comprimir(&self, nombre: &str) -> Res<&'a [u8]> {
        let s = self
            .cosas
            .get(nombre)
            .filter(|s| !s.comprimido)
            .ok_or(Falla::Danado)?;
        let desde = usize::try_from(s.desde)
            .ok()
            .and_then(|d| self.datos.checked_add(d))
            .ok_or(Falla::Danado)?;
        let fin = usize::try_from(s.mide)
            .ok()
            .and_then(|m| desde.checked_add(m))
            .ok_or(Falla::Danado)?;
        self.b.get(desde..fin).ok_or(Falla::Danado)
    }

    fn descomprimir(&mut self) -> Res<()> {
        const BASE: &str = "::dataspace/storage/mscompressed/";
        const TABLA: &str =
            "transform/{7fc28940-9d31-11d0-9b27-00a0c91e9c7c}/instancedata/resettable";
        // Los hay sin nada comprimido.
        let Ok(control) = self.sin_comprimir(&format!("{BASE}controldata")) else {
            return Ok(());
        };
        let contenido = self.sin_comprimir(&format!("{BASE}content"))?;
        let tabla = self.sin_comprimir(&format!("{BASE}{TABLA}"))?;
        if control.get(4..8) != Some(b"LZXC") {
            return Err(Falla::NoEs);
        }
        let unidad = if n32(control, 8)? == 2 { TROZO } else { 1 };
        let reinicia = n32(control, 12)?.checked_mul(unidad).ok_or(Falla::Danado)?;
        let ventana = match n32(control, 16)?.checked_mul(unidad).ok_or(Falla::Danado)? {
            0x8000 => WindowSize::KB32,
            0x1_0000 => WindowSize::KB64,
            0x2_0000 => WindowSize::KB128,
            0x4_0000 => WindowSize::KB256,
            0x8_0000 => WindowSize::KB512,
            0x10_0000 => WindowSize::MB1,
            0x20_0000 => WindowSize::MB2,
            _ => return Err(Falla::NoEs),
        };
        let (cuantos, donde) = (n32(tabla, 4)?, n32(tabla, 12)?);
        let mide = n64(tabla, 16)?;
        if mide > MAX_SUMA {
            return Err(Falla::Demasiado);
        }
        let mide = mide as usize;
        let cada = (reinicia / TROZO).max(1);
        let sitio = |n: usize| -> Res<usize> {
            if n >= cuantos {
                return Ok(contenido.len());
            }
            let s = usize::try_from(n64(tabla, donde + n * 8)?).map_err(|_| Falla::Danado)?;
            Ok(s.min(contenido.len()))
        };
        let mut lzx = Lzxd::new(ventana);
        for n in 0..cuantos {
            if self.suelto.len() >= mide {
                break;
            }
            if n % cada == 0 {
                lzx = Lzxd::new(ventana);
            }
            let crudo = contenido.get(sitio(n)?..sitio(n + 1)?).unwrap_or_default();
            let toca = (mide - self.suelto.len()).min(TROZO);
            match lzx.decompress_next(crudo, toca) {
                Ok(b) => self.suelto.extend_from_slice(b),
                // Lo que ya ha salido vale.
                Err(_) if n > 0 => break,
                Err(_) => return Err(Falla::Danado),
            }
        }
        Ok(())
    }

    fn leer(&self, nombre: &str) -> Res<&[u8]> {
        let clave = nombre.trim_start_matches('/').to_lowercase();
        let s = self.cosas.get(&clave).ok_or(Falla::NoEs)?;
        if !s.comprimido {
            return self.sin_comprimir(&clave);
        }
        let desde = usize::try_from(s.desde).map_err(|_| Falla::Danado)?;
        let fin = usize::try_from(s.mide)
            .ok()
            .and_then(|m| desde.checked_add(m))
            .ok_or(Falla::Danado)?;
        self.suelto.get(desde..fin).ok_or(Falla::Danado)
    }
}

/// El índice: listas dentro de listas, con un objeto en cada punto.
fn indice(marcado: &str) -> Vec<(u8, String, String)> {
    let mut hay = Vec::new();
    let (mut hondo, mut nombre, mut donde) = (0_u8, String::new(), String::new());
    for pieza in Piezas::de(marcado) {
        match pieza {
            Pieza::Abre {
                nombre: etiqueta,
                atributos,
                ..
            } => match &*etiqueta {
                "ul" => hondo = hondo.saturating_add(1),
                "param" => {
                    let valor = atributo(atributos, "value").unwrap_or_default();
                    match atributo(atributos, "name")
                        .unwrap_or_default()
                        .to_lowercase()
                        .as_str()
                    {
                        "name" if nombre.is_empty() => nombre = valor,
                        "local" => donde = valor,
                        _ => {}
                    }
                }
                _ => {}
            },
            Pieza::Cierra(etiqueta) => match &*etiqueta {
                "ul" => hondo = hondo.saturating_sub(1),
                "object" if !nombre.is_empty() && hay.len() < MAX_COSAS => hay.push((
                    hondo.saturating_sub(1),
                    std::mem::take(&mut nombre),
                    std::mem::take(&mut donde),
                )),
                _ => {}
            },
            _ => {}
        }
    }
    hay
}

fn es_pagina(nombre: &str) -> bool {
    let n = nombre.to_lowercase();
    n.ends_with(".htm") || n.ends_with(".html")
}

pub(crate) fn leer(b: &[u8]) -> Res<Libro> {
    let a = Ayuda::abrir(b)?;
    let mut libro = Libro {
        formato: "Ayuda de Windows (CHM)".to_owned(),
        ..Libro::default()
    };
    let puntos = a
        .orden
        .iter()
        .find(|n| n.to_lowercase().ends_with(".hhc"))
        .and_then(|n| a.leer(n).ok())
        .map(|b| indice(&texto::descifrar_marcado(b)))
        .unwrap_or_default();
    // Primero en el orden del índice, y detrás lo que no esté en él.
    let limpia = |cita: &str| {
        let cita = cita.rsplit("::").next().unwrap_or(cita);
        junto_a("", cita).to_lowercase()
    };
    let mut paginas: Vec<String> = Vec::new();
    let mut puestas: HashMap<String, u32> = HashMap::new();
    let del_indice = puntos.iter().map(|p| limpia(&p.2));
    let sueltas = a
        .orden
        .iter()
        .filter(|n| es_pagina(n) && !n.starts_with("::"))
        .map(|n| n.trim_start_matches('/').to_lowercase());
    let candidatas: Vec<String> = del_indice.chain(sueltas).collect();
    let mut recursos: HashMap<String, u32> = HashMap::new();
    let hojas = Hojas::default();
    for nombre in candidatas {
        if nombre.is_empty() || puestas.contains_key(&nombre) {
            continue;
        }
        if paginas.len() >= MAX_PAGINAS {
            libro
                .reparos
                .push("es tan larga que se ha dejado el final fuera".to_owned());
            break;
        }
        let Ok(crudo) = a.leer(&nombre) else {
            continue;
        };
        let marcado = texto::descifrar_marcado(crudo);
        let mut obra = Obra::default();
        let mut lamina = |cita: &str| {
            let suya = junto_a(&nombre, cita).to_lowercase();
            if let Some(ya) = recursos.get(&suya) {
                return Some(*ya);
            }
            let medida = imagen::medida(a.leer(&suya).ok()?);
            let cual = libro.recursos.len() as u32;
            libro.recursos.push(Recurso {
                nombre: suya.clone(),
                medida,
            });
            recursos.insert(suya, cual);
            Some(cual)
        };
        html::leer(
            &marcado,
            &mut Entorno {
                hojas: &hojas,
                imagen: &mut lamina,
                dibujo: None,
                medio: None,
            },
            &mut obra,
        );
        let mut suelto = Libro::default();
        if texto::un_capitulo(&mut suelto, obra).is_err() {
            continue;
        }
        let numero = libro.capitulos.len() as u32;
        texto::recolocar(&mut suelto, numero);
        libro.capitulos.append(&mut suelto.capitulos);
        puestas.insert(nombre.clone(), numero);
        paginas.push(nombre);
    }
    if libro.capitulos.is_empty() {
        return Err(Falla::Vacio);
    }
    libro.indice = puntos
        .into_iter()
        .filter_map(|(nivel, titulo, donde)| {
            Some(Punto {
                titulo: crate::fichas::recortado(&titulo),
                nivel,
                sitio: Sitio {
                    capitulo: *puestas.get(&limpia(&donde))?,
                    ..Sitio::default()
                },
            })
        })
        .collect();
    libro.titulo = libro.indice.first().map(|p| p.titulo.clone());
    Ok(libro)
}

pub(crate) fn recurso(b: &[u8], nombre: &str) -> Res<Vec<u8>> {
    Ayuda::abrir(b)?.leer(nombre).map(<[u8]>::to_vec)
}
