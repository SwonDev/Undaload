//! Escenas del material para crear, las aplicaciones de Android y el recibo de una descarga. Los
//! nombres, autores e imágenes son inventados.

use undaload_engines::recibo::Recibo;
use undaload_reproductor::Imagen;
use undaload_sources::category::Recurso;
use undaload_sources::{Category, SourceKind};

use super::{con_busqueda, descarga_detalle, resultado};
use crate::caratulas;
use crate::state::{Respuesta, Resultado, State};

/// Una miniatura de mentira: tablas de dos tonos que salen de su título.
fn muestra(s: &mut State, titulo: &str) -> String {
    const LADO: u32 = 128;
    let semilla = titulo
        .bytes()
        .fold(7_u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    let base = [
        (semilla & 0x7f) + 80,
        ((semilla >> 7) & 0x5f) + 60,
        ((semilla >> 14) & 0x3f) + 40,
    ];
    let mut rgb = Vec::with_capacity((LADO * LADO * 3) as usize);
    for y in 0..LADO {
        for x in 0..LADO {
            let tabla = (y / 22 + semilla) % 3;
            let veta = (x * 3 + y * (tabla + 1)) % 17;
            for c in base {
                rgb.push((c + tabla * 18 + veta).min(255) as u8);
            }
        }
    }
    let url = format!("https://cdn.polyhaven.com/asset_img/muestra/{semilla:08x}.png");
    let imagen = Imagen {
        ancho: LADO,
        alto: LADO,
        rgb,
    };
    s.caratulas
        .poner_de_muestra(&caratulas::clave_de_fuera(&url), Some(&imagen));
    url
}

struct Ficha {
    titulo: &'static str,
    fuente: SourceKind,
    clase: &'static str,
    autor: &'static str,
    licencia: Option<&'static str>,
    mib: u64,
    miniatura: bool,
}

fn de_ficha(s: &mut State, categoria: Category, f: &Ficha) -> Resultado {
    let mut r = resultado(f.titulo, f.fuente, categoria, 0, 0);
    r.hit.infohash = None;
    r.hit.magnet = None;
    r.hit.seeders = None;
    r.hit.leechers = None;
    r.hit.size = (f.mib > 0).then_some(f.mib << 20);
    r.hit.category_code = Some(f.clase.to_owned());
    r.hit.source_url = Some("https://ejemplo.org/ficha".into());
    // Cada una, la suya: dos con la misma dirección son la misma y saldrían como una.
    let archivo = format!("https://ejemplo.org/{}.zip", f.titulo.replace(' ', "-"));
    r.hit.descarga_directa = (f.fuente != SourceKind::Modrinth).then_some(archivo);
    r.hit.procedencia.autor = Some(f.autor.to_owned());
    r.hit.procedencia.licencia = f.licencia.map(str::to_owned);
    r.hit.procedencia.miniatura = f.miniatura.then(|| muestra(s, f.titulo));
    r
}

const MATERIAL: [Ficha; 7] = [
    Ficha {
        titulo: "Madera de roble · 2K-JPG",
        fuente: SourceKind::AmbientCg,
        clase: "textura",
        autor: "ambientCG",
        licencia: Some("CC0-1.0"),
        mib: 7,
        miniatura: true,
    },
    Ficha {
        titulo: "Pared de ladrillo visto",
        fuente: SourceKind::PolyHaven,
        clase: "textura",
        autor: "Autora de Ejemplo en Poly Haven",
        licencia: Some("CC0-1.0"),
        mib: 12,
        miniatura: true,
    },
    Ficha {
        titulo: "Amanecer en el campo",
        fuente: SourceKind::PolyHaven,
        clase: "hdri",
        autor: "Poly Haven",
        licencia: Some("CC0-1.0"),
        mib: 6,
        miniatura: true,
    },
    Ficha {
        titulo: "Cráneo de mamut · escaneo 3D GLB",
        fuente: SourceKind::Smithsonian,
        clase: "modelo3d",
        autor: "Smithsonian",
        licencia: Some("CC0-1.0"),
        mib: 0,
        miniatura: false,
    },
    Ficha {
        titulo: "Para Elisa — Beethoven (Piano) · Partitura PDF",
        fuente: SourceKind::Mutopia,
        clase: "partitura",
        autor: "L. V. Beethoven",
        licencia: Some("Public Domain"),
        mib: 1,
        miniatura: false,
    },
    Ficha {
        titulo: "Mapas claros · Mod de Minecraft 26.4 · Fabric",
        fuente: SourceKind::Modrinth,
        clase: "mod",
        autor: "autor",
        licencia: Some("LicenseRef-All-Rights-Reserved"),
        mib: 0,
        miniatura: false,
    },
    Ficha {
        titulo: "Un paquete de sombras de nombre larguísimo que no cabe en una sola línea de ningún ancho razonable · Shader de Minecraft 26.4 · Fabric, NeoForge, Quilt",
        fuente: SourceKind::Modrinth,
        clase: "mod",
        autor: "persona_con_un_nombre_de_usuario_muy_largo_y_sin_espacios",
        licencia: None,
        mib: 0,
        miniatura: false,
    },
];

fn en(s: &mut State, categoria: Category, texto: &str, fichas: &[Ficha]) {
    let lista = fichas.iter().map(|f| de_ficha(s, categoria, f)).collect();
    s.categoria = Some(categoria);
    con_busqueda(s, texto, lista, Respuesta::Lista(fichas.len()));
    if let Some(b) = &mut s.busqueda {
        b.categoria = Some(categoria);
        b.fuentes
            .retain(|(k, _)| fichas.iter().any(|f| f.fuente == *k));
    }
    s.reordenar();
}

pub(super) fn recursos(s: &mut State) {
    en(s, Category::Recursos, "madera", &MATERIAL);
}

pub(super) fn recursos_texturas(s: &mut State) {
    recursos(s);
    s.recurso = Some(Recurso::Textura);
    s.reordenar();
}

pub(super) fn recurso_ficha(s: &mut State) {
    recursos(s);
    s.abierto = s
        .resultados
        .iter()
        .find(|r| r.hit.source == SourceKind::PolyHaven)
        .cloned();
}

pub(super) fn android(s: &mut State) {
    const APPS: [Ficha; 3] = [
        Ficha {
            titulo: "Lector 2.0 — Lee libros sin conexión",
            fuente: SourceKind::Fdroid,
            clase: "apk",
            autor: "Equipo de Ejemplo",
            licencia: Some("GPL-3.0-only"),
            mib: 9,
            miniatura: true,
        },
        Ficha {
            titulo: "Lector de cómics 0.9.1 — Abre CBZ y CBR",
            fuente: SourceKind::IzzyOnDroid,
            clase: "apk",
            autor: "autora",
            licencia: Some("Apache-2.0"),
            mib: 14,
            miniatura: false,
        },
        Ficha {
            titulo: "Lector de noticias 5 — Sin anuncios",
            fuente: SourceKind::Fdroid,
            clase: "apk",
            autor: "autor",
            licencia: None,
            mib: 4,
            miniatura: false,
        },
    ];
    en(s, Category::Android, "lector", &APPS);
    // El último sale de GitHub, donde nadie lo ha revisado: se ve cuánta gente lo conoce.
    if let Some(b) = &mut s.busqueda
        && let Some(r) = b.brutos.last_mut()
    {
        r.hit.source = SourceKind::GitHub;
        r.hit.procedencia.licencia = Some("MIT".to_owned());
        r.hit.procedencia.estrellas = Some(1_284);
    }
    s.reordenar();
}

/// El filtro de permiso no deja nada: se dice y se puede quitar.
pub(super) fn recursos_sin_permiso(s: &mut State) {
    en(s, Category::Recursos, "sombras", &MATERIAL[5..]);
    s.cribar(crate::criba::Por::Licencia, |c| c.con_licencia = true);
}

/// La ficha de una descarga con su recibo.
pub(super) fn descarga_con_recibo(s: &mut State) {
    descarga_detalle(s);
    let recibo = Recibo {
        titulo: "Madera de roble · 2K-JPG".into(),
        fuente: "ambientCG".into(),
        licencia: Some("CC0-1.0".into()),
        ..Recibo::default()
    };
    // Las escenas guardan en memoria: si no se pudiera, la captura saldría sin el botón y se vería.
    let _ = s.entorno.motores().store().guardar_recibo("a1", &recibo);
}
