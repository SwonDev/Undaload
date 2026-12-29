//! Lo que quita pasos: muchos enlaces de una vez y las reglas propias.

use std::path::PathBuf;

use rune::TextEdit;

use crate::biblioteca::Clase;
use crate::reglas::{self, Cuando, Regla};
use crate::state::{Dialogo, State};

const HUELLA: &str = "08ada5a7a6183aae1e09d831df6748d566095a";

/// Un texto como los que se copian de un foro: con frases por medio, repetidos y uno cortado.
fn pegado() -> String {
    let magnet = |n: u8, nombre: &str, bytes: u64| {
        format!("magnet:?xt=urn:btih:{HUELLA}{n:02x}&dn={nombre}&xl={bytes}")
    };
    format!(
        "Aquí van todos:\n{}\n{}\n1) {}, y también {}\n\
         Los cómics (https://ejemplo.org/pepper/Pepper-Carrot-38.cbz) y \
         https://ejemplo.org/pepper/Pepper-Carrot-39.cbz.\n\
         El vídeo: https://video.blender.org/w/caminandes-3\n\
         ed2k://|file|Don Quijote de la Mancha.epub|4800000|{}|/\n\
         otra vez: {}\ned2k://|file|cortado.avi|10\n",
        magnet(1, "Caminandes.S01E01.1080p", 180_000_000),
        magnet(2, "Caminandes.S01E02.1080p", 210_000_000),
        magnet(3, "Metropolis.1927.2160p.BluRay", 8_400_000_000),
        magnet(4, "Blender-5.2-macOS-arm64.dmg", 410_000_000),
        "a".repeat(32),
        magnet(1, "Caminandes.S01E01.1080p", 180_000_000),
    )
}

pub(super) fn lote(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    // Uno ya se tiene.
    s.transferencias[0].infohash = format!("{HUELLA}04");
    s.preferencias.reglas.todas = vec![comics()];
    s.poner(Dialogo::Anadir {
        texto: TextEdit::new(pegado()),
        carpeta: None,
    });
    if let Some(lote) = &mut s.lote {
        lote.lineas[2].carpeta = Some("/Volumes/Cine/Clásicos".into());
    }
}

/// Todo lo pegado se tiene ya.
pub(super) fn lote_repetido(s: &mut State) {
    lote(s);
    if let Some(lote) = &mut s.lote {
        for l in &mut lote.lineas {
            l.ya = true;
        }
    }
}

/// Un enlace con rango que supera el tope y deja elegir cuáles bajar.
pub(super) fn enlaces_rango(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    s.poner(Dialogo::Anadir {
        texto: TextEdit::new("https://ejemplo.org/coleccion/tomo-[001-140].cbz"),
        carpeta: None,
    });
    if let Some(lote) = &mut s.lote {
        lote.lineas[1].quitada = true;
    }
}

/// Ha fallado una parte: se dice una vez y se reintenta solo eso.
pub(super) fn lote_fallado(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    let numero = crate::lote::abrir(s, 97);
    let fallos = [
        (
            "Nosferatu.1922.1080p",
            "Todavía nadie lo comparte; sigue buscando sola.",
        ),
        (
            "Pepper-Carrot-39.cbz",
            "Esa dirección no existe (error 404)",
        ),
        (
            "Caminandes.S01E03.1080p",
            "El servidor tarda demasiado en contestar",
        ),
    ];
    for (nombre, fallo) in fallos {
        let alta = crate::state::Alta {
            titulo: nombre.to_owned(),
            fallo: Some(fallo.to_owned()),
            lote: Some(numero),
            pedido: Some(crate::altas::Pedido::Enlace {
                texto: format!("https://ejemplo.org/{nombre}"),
                carpeta: None,
                calidad: None,
                modo: crate::modo::Modo::default(),
            }),
            ..crate::state::Alta::default()
        };
        s.altas.insert(nombre.to_owned(), alta);
    }
    crate::lote::latir(s);
}

fn comics() -> Regla {
    Regla {
        cuando: Cuando::Clase(Clase::Comics),
        carpeta: "/yo/Descargas/Undaload/Cómics".into(),
        idioma: None,
        limite: crate::reglas::Limite::default(),
    }
}

fn varias() -> Vec<Regla> {
    vec![
        Regla {
            cuando: Cuando::Serie("Caminandes".to_owned()),
            carpeta: "/yo/Descargas/Undaload/Series/Caminandes".into(),
            idioma: Some("es".to_owned()),
            limite: crate::reglas::Limite::default(),
        },
        Regla {
            cuando: Cuando::MasDe(reglas::GRANDE),
            carpeta: "/Volumes/Grande".into(),
            idioma: None,
            limite: crate::reglas::Limite::default(),
        },
        comics(),
    ]
}

fn con_biblioteca(s: &mut State) {
    super::biblioteca::rejilla(s);
    let suyas = s.biblioteca.fichas.iter();
    let mut fichas: Vec<_> = suyas.map(|f| f.as_ref().clone()).collect();
    for f in &mut fichas {
        f.e.bajado = true;
        if f.l.clase == Clase::Comics && f.l.puesto == Some((0, 38)) {
            f.e.ruta = PathBuf::from("/yo/Descargas/Undaload/Pepper&Carrot #38.cbz");
        }
    }
    s.biblioteca.poner_fichas(std::sync::Arc::new(fichas));
}

/// La que se deduce de lo que se acaba de hacer, antes de aceptarla.
pub(super) fn regla(s: &mut State) {
    con_biblioteca(s);
    reglas::abrir(s, comics(), None);
}

/// La de una serie, con su idioma.
pub(super) fn regla_de_serie(s: &mut State) {
    con_biblioteca(s);
    let regla = Regla {
        carpeta: "/yo/Descargas/Undaload/De la tele".into(),
        ..varias().remove(0)
    };
    reglas::abrir(s, regla, None);
}

/// La de una web.
pub(super) fn regla_de_una_web(s: &mut State) {
    con_biblioteca(s);
    let regla = Regla {
        cuando: Cuando::Web("archive.org".to_owned()),
        carpeta: "/yo/Descargas/Undaload/Internet Archive".into(),
        ..comics()
    };
    reglas::abrir(s, regla, None);
}

/// La de unas palabras del nombre.
pub(super) fn regla_de_un_nombre(s: &mut State) {
    con_biblioteca(s);
    let regla = Regla {
        cuando: Cuando::Nombre("Pepper".to_owned()),
        carpeta: "/yo/Descargas/Undaload/Pepper".into(),
        ..comics()
    };
    reglas::abrir(s, regla, None);
}

/// La pregunta, una sola vez.
pub(super) fn regla_ofrecida(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    let c = reglas::Cosa {
        clase: Some(Clase::Comics),
        ..reglas::Cosa::default()
    };
    reglas::ofrecer(s, &c, &comics().carpeta, "Pepper&Carrot #38");
    reglas::latir(s);
}

pub(super) fn reglas_en_ajustes(s: &mut State) {
    super::biblioteca::en_ajustes(s);
    s.preferencias.reglas.todas = varias();
}

const HORA: i64 = 3_600;

/// Lo de esta noche: una lista, otra que llega y otra que no.
pub(super) fn noche(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    let ahora = crate::consultor::ahora();
    let filas = s.filas();
    let lista = filas.iter().find(|f| {
        f.terminada()
            && crate::descarga::acceso(s, f) == crate::descarga::Acceso::Libre
            && crate::reproduccion::que_ver(s, f).is_some()
    });
    let bajan: Vec<&crate::state::Fila> = filas.iter().filter(|f| f.restante.is_some()).collect();
    let cita = |f: &crate::state::Fila, para: i64| crate::noche::Cita {
        clave: f.id.clone(),
        id: Some(f.id.clone()),
        titulo: f.titulo(),
        para,
        pedida: ahora - HORA,
        avisada: true,
        tarde: true,
        adulta: false,
    };
    let mut citas: Vec<crate::noche::Cita> =
        lista.into_iter().map(|f| cita(f, ahora + HORA)).collect();
    citas.extend(
        bajan
            .iter()
            .enumerate()
            .map(|(i, f)| cita(f, ahora + if i == 0 { 2 * HORA } else { HORA / 2 })),
    );
    s.preferencias.noche.citas = citas;
}

fn medida(s: &mut State) {
    s.preferencias.noche.medidas = crate::noche::Medidas {
        dias: vec![(1, 11_000_000)],
        clases: std::collections::BTreeMap::new(),
    };
}

/// La ficha de un resultado, con lo que se puede prometer.
pub(super) fn noche_en_la_ficha(s: &mut State) {
    super::detalle(s);
    medida(s);
}

/// Se quería una copia que no llega y hay otra que sí.
pub(super) fn noche_no_llega(s: &mut State) {
    super::detalle(s);
    medida(s);
    let ahora = crate::consultor::ahora();
    let copia = |titulo: &str, gb: f64| {
        let mut r = super::resultado(
            titulo,
            undaload_sources::SourceKind::OTRA_DE_MUESTRA,
            undaload_sources::Category::Movies,
            1,
            300,
        );
        r.hit.size = Some((gb * 1e9) as u64);
        r
    };
    s.dialogo = Some(Dialogo::Noche(Box::new(crate::noche::Duda {
        pedida: copia("Metropolis 1927 2160p BluRay x265 Castellano", 38.4),
        propuesta: copia("Metropolis 1927 1080p BluRay x265 Castellano", 6.9),
        cuando: Some(ahora + HORA),
        cuando_la_pedida: Some(ahora + 5 * HORA),
        llega: true,
        para: ahora + 2 * HORA,
    })));
}

pub(super) fn noche_ninguna_llega(s: &mut State) {
    noche_no_llega(s);
    if let Some(Dialogo::Noche(d)) = &mut s.dialogo {
        d.llega = false;
        d.cuando = Some(crate::consultor::ahora() + 6 * HORA);
    }
}

/// Lo que se puede quitar: visto, repetido y grande, con lo que se recupera de verdad.
pub(super) fn despejar(s: &mut State) {
    super::biblioteca::espacio(s);
    s.disco = Some((3_100_000_000, 994_000_000_000));
    s.biblioteca.despejar.sucia = true;
    let medidas = s
        .biblioteca
        .fichas
        .iter()
        .map(|f| {
            let bloque = undaload_engines::biblioteca::duplicados::Bloque {
                disco: 1,
                familia: f.e.inodo,
                suyo: if f.e.id == 2 { 0 } else { f.e.tamano },
                parientes: if f.e.id == 2 { 2 } else { 1 },
                mide: f.e.tamano,
            };
            (f.e.id, vec![bloque])
        })
        .collect();
    let vuelta = s.biblioteca.despejar.vuelta;
    crate::biblioteca::recibir(s, crate::biblioteca::Noticia::Medidas(vuelta, medidas));
    crate::biblioteca::despejar::poner_al_dia(s);
    for (i, c) in s.biblioteca.despejar.lista.iter_mut().enumerate() {
        let se_ve = c.clase != Clase::Programas;
        (c.visto, c.se_comparte) = (se_ve && i % 3 == 1, i == 1);
    }
}

/// Con algo que no cabía esperando, dos elegidas y algo ya en la Papelera.
pub(super) fn despejar_para(s: &mut State) {
    despejar(s);
    let r = super::resultado(
        "Metropolis 1927 2160p BluRay",
        undaload_sources::SourceKind::OTRA_DE_MUESTRA,
        undaload_sources::Category::Movies,
        1,
        300,
    );
    s.biblioteca.despejar.para = Some(crate::biblioteca::despejar::Para {
        titulo: "Metropolis 1927 2160p BluRay".to_owned(),
        tamano: 38_400_000_000,
        pendiente: crate::sitio::Pendiente::Resultado(Box::new(r)),
    });
    let ids: Vec<i64> = s.biblioteca.despejar.lista[..2]
        .iter()
        .flat_map(|c| c.ids.clone())
        .collect();
    crate::biblioteca::despejar::alternar(s, &ids);
    s.biblioteca.papelera = vec![undaload_engines::manager::Papelera {
        apunte: 1,
        cuando: 1_798_000_000,
        de: "/yo/Descargas/Undaload/Películas/Safety Last (1923).mkv".into(),
        a: "/yo/.Trash/Safety Last (1923).mkv".into(),
        tamano: 5_800_000_000,
    }];
}

/// Elegidas las dos copias que hay de lo mismo.
pub(super) fn despejar_sin_copia(s: &mut State) {
    despejar(s);
    crate::biblioteca::despejar::alternar(s, &[1, 90]);
}

/// Ya hay sitio: se sigue con lo que no cabía.
pub(super) fn despejar_cabe(s: &mut State) {
    despejar_para(s);
    s.disco = Some((80_000_000_000, 994_000_000_000));
    s.biblioteca.despejar.elegidas.clear();
    s.biblioteca.papelera.clear();
}

/// Una semana con de todo.
pub(super) fn semana(s: &mut State) {
    con_biblioteca(s);
    let ahora = crate::consultor::ahora();
    let suyas = s.biblioteca.fichas.iter();
    let mut fichas: Vec<_> = suyas.map(|f| f.as_ref().clone()).collect();
    for f in &mut fichas {
        f.e.acceso = 1;
        f.e.descarga = None;
        f.e.anadido = ahora - f.e.id * 4 * HORA;
    }
    s.biblioteca.poner_fichas(std::sync::Arc::new(fichas));
    s.novedades = vec![super::resultado(
        "Caminandes S01E04 1080p WEB",
        undaload_sources::SourceKind::DE_MUESTRA_CON_AVISOS,
        undaload_sources::Category::Tv,
        1,
        120,
    )];
    s.preferencias.semana = true;
    s.biblioteca.sitio = crate::biblioteca::Sitio::Semana;
    crate::biblioteca::semana::latir(s);
}

/// Una en la que no ha pasado nada.
pub(super) fn semana_tranquila(s: &mut State) {
    con_biblioteca(s);
    s.preferencias.semana = true;
    s.biblioteca.sitio = crate::biblioteca::Sitio::Semana;
    crate::biblioteca::semana::latir(s);
}

/// La ficha de un capítulo de una serie que se sigue: qué se hace con lo nuevo, sin ir a Ajustes.
pub(super) fn serie_seguida(s: &mut State) {
    super::detalle(s);
    medida(s);
    let mut r = super::resultado(
        "Caminandes S01E03 1080p WEB",
        undaload_sources::SourceKind::DE_MUESTRA_CON_AVISOS,
        undaload_sources::Category::Tv,
        1,
        120,
    );
    r.hit.size = Some(1_200_000_000);
    s.preferencias.series = vec!["Caminandes".to_owned()];
    reglas::elegir_lo_nuevo(s, "Caminandes", reglas::LoNuevo::Bajar);
    s.motivos_seguido
        .insert("Caminandes".to_owned(), crate::motivo::Motivo::NoCabe);
    s.disco = Some((1_500_000_000, 494_000_000_000));
    s.abierto = Some(r);
}
