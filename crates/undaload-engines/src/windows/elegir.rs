//! Cuál de todos los programas de una carpeta es el juego. Si no está claro, lo dice la persona.

use std::path::{Path, PathBuf};

use super::pe::{self, Clase, Ejecutable, Procesador};
use super::que_es::{archivos, es_de_apoyo, extension, nombre};
use super::{atajo, lugar};

/// Un programa que puede ser el juego.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidato {
    pub ruta: PathBuf,
    puntos: i32,
}

/// Lo que ha de sacarle el primero al segundo para no preguntar.
const CLARO: i32 = 15;
/// Los que se enseñan como mucho.
const SE_ENSENAN: usize = 6;

/// Los programas que pueden ser el juego, el más probable delante.
#[must_use]
pub fn candidatos(carpeta: &Path, titulo: &str) -> Vec<Candidato> {
    let buscado = palabras(titulo);
    let mut hallados: Vec<Candidato> = archivos(carpeta, 6)
        .into_iter()
        .filter(|r| extension(r) == "exe")
        .filter_map(|ruta| {
            let puntos = puntos(&ruta, carpeta, &buscado)?;
            Some(Candidato { ruta, puntos })
        })
        .collect();
    hallados.sort_by(|a, b| (-a.puntos, &a.ruta).cmp(&(-b.puntos, &b.ruta)));
    hallados
}

fn puntos(ruta: &Path, carpeta: &Path, buscado: &[String]) -> Option<i32> {
    let suyo = nombre(ruta);
    let Some(Ejecutable::Pe(cabecera)) = pe::leer(ruta) else {
        return None;
    };
    if es_de_apoyo(&suyo)
        || cabecera.biblioteca
        || matches!(cabecera.clase, Clase::Controlador | Clase::Otra)
        || ["setup", "install"].iter().any(|p| suyo.starts_with(p))
    {
        return None;
    }
    let hondo = ruta
        .strip_prefix(carpeta)
        .map_or(0, |r| r.components().count().saturating_sub(1));
    let mut n = 50 - 6 * i32::try_from(hondo).unwrap_or(9);
    if cabecera.clase == Clase::Consola {
        n -= 25;
    }
    if cabecera.procesador == Procesador::X64 {
        n += 4;
    }
    let suyas = palabras(&suyo);
    let juntas = suyas.concat();
    let comunes = buscado
        .iter()
        .filter(|p| suyas.contains(p) || juntas.contains(p.as_str()))
        .count();
    if !buscado.is_empty() && comunes > 0 {
        n += 15
            + 20 * i32::try_from(comunes).unwrap_or(1) / i32::try_from(buscado.len()).unwrap_or(1);
    }
    if suyo.contains("launcher") || suyo.contains("config") || suyo.contains("settings") {
        n -= 12;
    }
    // Los de herramientas miden poco; el juego, no siempre mucho.
    if ruta.metadata().is_ok_and(|m| m.len() > 5 << 20) {
        n += 6;
    }
    Some(n)
}

/// Las palabras de un nombre que dicen algo.
fn palabras(texto: &str) -> Vec<String> {
    texto
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| {
            p.chars().count() > 2 && !["the", "los", "las", "del", "win", "x64", "x86"].contains(p)
        })
        .map(str::to_owned)
        .collect()
}

/// El que es, o los que pueden ser si no está claro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cual {
    Este(PathBuf),
    Pregunta(Vec<PathBuf>),
    Ninguno,
}

/// Elige entre los de una carpeta.
#[must_use]
pub fn elegir(carpeta: &Path, titulo: &str) -> Cual {
    decidir(candidatos(carpeta, titulo))
}

fn decidir(lista: Vec<Candidato>) -> Cual {
    match lista.as_slice() {
        [] => Cual::Ninguno,
        [uno] => Cual::Este(uno.ruta.clone()),
        [uno, otro, ..] if uno.puntos - otro.puntos >= CLARO => Cual::Este(uno.ruta.clone()),
        varios => Cual::Pregunta(
            varios
                .iter()
                .take(SE_ENSENAN)
                .map(|c| c.ruta.clone())
                .collect(),
        ),
    }
}

/// El que ha dejado puesto un instalador: el de sus accesos directos y, si no hay, el que haya en Program Files.
#[must_use]
pub fn instalado(disco: &Path, titulo: &str) -> Cual {
    let mut de_atajos: Vec<PathBuf> = lugar::DE_ATAJOS
        .iter()
        .flat_map(|c| archivos(&disco.join(c), 6))
        .filter(|r| extension(r) == "lnk" && !es_de_apoyo(&nombre(r)))
        .filter_map(|r| lugar::del_mac(disco, &atajo::destino(&r)?))
        .filter(|r| extension(r) == "exe" && puntos(r, disco, &[]).is_some())
        .collect();
    de_atajos.sort();
    de_atajos.dedup();
    match de_atajos.as_slice() {
        [uno] => return Cual::Este(uno.clone()),
        [] => {}
        _ => {
            let buscado = palabras(titulo);
            let mut lista = de_atajos
                .into_iter()
                .filter_map(|ruta| {
                    let base = ruta.parent()?.to_owned();
                    let puntos = puntos(&ruta, &base, &buscado)?;
                    Some(Candidato { ruta, puntos })
                })
                .collect::<Vec<_>>();
            lista.sort_by_key(|c| -c.puntos);
            return decidir(lista);
        }
    }
    let mut lista: Vec<Candidato> = lugar::DE_PROGRAMAS
        .iter()
        .flat_map(|c| candidatos(&disco.join(c), titulo))
        .collect();
    lista.sort_by_key(|c| -c.puntos);
    decidir(lista)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::pe::de_mentira;

    fn base(nombre: &str, que: &[&str]) -> PathBuf {
        let b =
            std::env::temp_dir().join(format!("undaload-elegir-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        for ruta in que {
            let r = b.join(ruta);
            std::fs::create_dir_all(r.parent().expect("padre")).expect("carpeta");
            std::fs::write(&r, de_mentira(0x8664, 2)).expect("escribir");
        }
        b
    }

    #[test]
    fn el_juego_y_no_lo_que_lo_acompana() {
        let b = base(
            "uno",
            &[
                "uzdoom.exe",
                "updater.exe",
                "UnityCrashHandler64.exe",
                "_Redist/vc_redist.x64.exe",
                "unins000.exe",
            ],
        );
        assert_eq!(elegir(&b, "UZDoom 5"), Cual::Este(b.join("uzdoom.exe")));
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn por_su_nombre_aunque_este_mas_hondo() {
        let b = base("hondo", &["bin/x64/faro.exe", "bin/x64/mapas.exe"]);
        assert_eq!(
            elegir(&b, "El faro (2024)"),
            Cual::Este(b.join("bin/x64/faro.exe"))
        );
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn si_no_esta_claro_se_pregunta_y_si_no_hay_se_dice() {
        let b = base("duda", &["uno.exe", "dos.exe"]);
        assert_eq!(
            elegir(&b, "Otro"),
            Cual::Pregunta(vec![b.join("dos.exe"), b.join("uno.exe")])
        );
        assert_eq!(elegir(&b.join("nada"), "Otro"), Cual::Ninguno);
        let _ = std::fs::remove_dir_all(b);
    }
}
