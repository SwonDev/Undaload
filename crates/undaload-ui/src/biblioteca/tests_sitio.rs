//! Hacer sitio y la semana.

use std::sync::Arc;

use undaload_engines::biblioteca::duplicados::{Bloque, Copia, Iguales};
use undaload_engines::store::Elemento;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

use super::despejar::{self, Cuales};
use super::repetidos::Paso;
use super::semana;
use super::*;
use crate::state::Pantalla;

const GB: u64 = 1_000_000_000;
const DIA: i64 = 86_400;

fn elemento(id: i64, nombre: &str, gb: u64) -> Elemento {
    Elemento {
        id,
        ruta: Path::new("/yo/Undaload").join(nombre),
        en_carpeta: true,
        bajado: true,
        acceso: LIMPIO,
        tamano: gb * GB,
        inodo: id.unsigned_abs(),
        ..Elemento::default()
    }
}

fn con(elementos: Vec<Elemento>) -> State {
    let mut s = State::default();
    let fichas = elementos
        .into_iter()
        .map(|e| {
            let l = Lectura::de(&e.ruta, e.paquete, &[]);
            Ficha::nueva(e, l)
        })
        .collect();
    s.biblioteca.poner_fichas(Arc::new(fichas));
    s.disco = Some((2 * GB, 900 * GB));
    s
}

fn descarga(id: &str, estado: EstadoDescarga, progreso: f64) -> Transferencia {
    Transferencia {
        infohash: id.to_owned(),
        nombre: format!("{id}.mkv"),
        progreso,
        estado,
        tamano: Some(9 * GB),
        motor: EngineKind::Rqbit,
        velocidad: None,
        restante: None,
        ruta: Some(format!("/yo/Undaload/{id}.mkv").into()),
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }
}

fn medir(s: &mut State, de: impl Fn(&Elemento) -> Bloque) {
    let medidas = s
        .biblioteca
        .fichas
        .iter()
        .map(|f| (f.e.id, vec![de(&f.e)]))
        .collect();
    let vuelta = s.biblioteca.despejar.vuelta;
    recibir(s, Noticia::Medidas(vuelta, medidas));
    despejar::poner_al_dia(s);
}

fn entero(e: &Elemento) -> Bloque {
    Bloque {
        disco: 1,
        familia: e.inodo,
        suyo: e.tamano,
        parientes: 1,
        mide: e.tamano,
    }
}

/// Ni lo suyo que comparte, ni lo que aún baja, ni lo que está en iCloud o no se puede tocar.
#[test]
fn solo_se_ofrece_lo_que_se_puede_quitar_y_nada_va_elegido() {
    let suyo = |id, nombre: &str, d: &str| Elemento {
        descarga: Some(d.to_owned()),
        ..elemento(id, nombre, 9)
    };
    let mut s = con(vec![
        elemento(1, "Metropolis.1927.mkv", 8),
        suyo(2, "Mia.mkv", "mia"),
        suyo(3, "Baja.mkv", "baja"),
        suyo(4, "Entera.mkv", "entera"),
        Elemento {
            en_nube: true,
            ..elemento(5, "Nube.mkv", 7)
        },
        Elemento {
            solo_lectura: true,
            ..elemento(6, "Fijo.mkv", 7)
        },
        Elemento {
            tirado: 3,
            ..elemento(7, "Tirado.mkv", 7)
        },
        elemento(8, "Chico.epub", 0),
    ]);
    s.transferencias = vec![
        descarga("mia", EstadoDescarga::Completada, 100.0),
        descarga("baja", EstadoDescarga::Descargando, 40.0),
        descarga("entera", EstadoDescarga::Completada, 100.0),
    ];
    s.propias.insert("mia".to_owned());
    crate::sitio::hacer(&mut s);
    assert_eq!(
        (s.pantalla, s.biblioteca.sitio.clone()),
        (Pantalla::Biblioteca, Sitio::Espacio)
    );
    despejar::poner_al_dia(&mut s);
    let d = &s.biblioteca.despejar;
    let ids: Vec<i64> = d.lista.iter().flat_map(|c| c.ids.clone()).collect();
    assert_eq!(ids, [4, 1]);
    assert!(d.lista[0].se_comparte && !d.lista[1].se_comparte);
    assert!(d.elegidas.is_empty(), "nada se elige solo");
}

/// Dos clones: cada uno por su cuenta no libera nada; los dos, lo que mide uno.
#[test]
fn lo_que_se_recupera_es_del_conjunto() {
    let mut s = con(vec![
        elemento(1, "a.mkv", 8),
        elemento(2, "b.mkv", 8),
        elemento(3, "c.mkv", 5),
    ]);
    ir(&mut s, Sitio::Espacio);
    despejar::alternar(&mut s, &[1]);
    assert_eq!(
        despejar::con_lo_elegido(&s),
        None,
        "sin medir no se dice una cifra"
    );
    medir(&mut s, |e| {
        if e.id == 3 {
            entero(e)
        } else {
            Bloque {
                disco: 1,
                familia: 99,
                suyo: 0,
                parientes: 2,
                mide: e.tamano,
            }
        }
    });
    assert_eq!(despejar::con_lo_elegido(&s), Some(0));
    despejar::alternar(&mut s, &[2]);
    assert_eq!(despejar::con_lo_elegido(&s), Some(8 * GB));
    despejar::alternar(&mut s, &[3]);
    assert_eq!(despejar::con_lo_elegido(&s), Some(13 * GB));
    despejar::alternar(&mut s, &[3]);
    assert_eq!(s.biblioteca.despejar.elegidas.len(), 2);
}

#[test]
fn lo_repetido_sale_aparte_y_el_que_se_queda_no() {
    let mut s = con(vec![
        elemento(1, "a.mkv", 8),
        elemento(2, "copia/a.mkv", 8),
        elemento(3, "c.mkv", 5),
    ]);
    ir(&mut s, Sitio::Espacio);
    let copia = |id| Copia {
        id,
        familia: id.unsigned_abs(),
        suyo: 8 * GB,
    };
    s.biblioteca.repetidos.paso = Paso::Listo(vec![Iguales {
        tamano: 8 * GB,
        elementos: vec![copia(1), copia(2)],
    }]);
    medir(&mut s, entero);
    s.biblioteca.despejar.cuales = Cuales::Repetido;
    let vistas = despejar::a_la_vista(&s);
    assert_eq!(vistas.len(), 1);
    assert_eq!(vistas[0].ids, [2], "se queda el más antiguo");
    despejar::alternar_todas(&mut s);
    assert_eq!(s.biblioteca.despejar.elegidas, BTreeSet::from([2]));
    // Si se elige que se quede el otro, cambia el que sobra.
    repetidos::elegir(&mut s, 1, 2);
    despejar::poner_al_dia(&mut s);
    assert_eq!(despejar::a_la_vista(&s)[0].ids, [1]);
}

#[test]
fn la_semana_solo_sale_si_se_activa_y_ha_pasado_algo() {
    let ahora = 1_800_000_000;
    let de = |id, nombre: &str, hace: i64| Elemento {
        anadido: ahora - hace,
        ..elemento(id, nombre, 1)
    };
    let mut s = con(vec![
        de(1, "Metropolis.1927.mkv", DIA),
        de(2, "Silo.S01E01.mkv", 2 * DIA),
        de(3, "Silo.S01E02.mkv", 2 * DIA),
        de(4, "Disco/01 Uno.flac", DIA),
        de(5, "Disco/02 Dos.flac", DIA),
        de(6, "Viejo.1950.mkv", 9 * DIA),
        Elemento {
            acceso: SIN_GARANTIAS,
            ..de(7, "Dudoso.2020.mkv", DIA)
        },
        Elemento {
            adulto: Some(true),
            ..de(8, "Otra.2020.mkv", DIA)
        },
        Elemento {
            bajado: false,
            ..de(9, "Mia.2020.mkv", DIA)
        },
    ]);
    assert_eq!(semana::de(&s, ahora), None, "apagada de fábrica");
    semana::alternar(&mut s);
    let semana = semana::de(&s, ahora).expect("ha llegado algo");
    // Un disco es una cosa; dos capítulos, dos. Ni lo dudoso, ni lo de adultos, ni lo que ya se tenía.
    assert_eq!((semana.llegado, semana.bytes), (4, 5 * GB));
    assert_eq!(semana.sin_ver, 3);
    assert_eq!(semana.ultimas.len(), 3, "una portada por temporada");
    assert_eq!(semana::de(&s, ahora + 30 * DIA), None, "vacía no se enseña");
    ir(&mut s, Sitio::Semana);
    semana::alternar(&mut s);
    assert_eq!(s.biblioteca.sitio, Sitio::Todo);
}

/// Un clon tirado no libera lo que mide, y de lo que macOS no deja mirar se dice lo que medía.
#[test]
fn lo_que_libera_la_papelera_es_lo_que_ocupa() {
    let mut s = con(Vec::new());
    let tirado = |apunte| undaload_engines::manager::Papelera {
        apunte,
        a: format!("/yo/.Trash/{apunte}").into(),
        tamano: 8 * GB,
        cuando: 0,
        de: PathBuf::new(),
    };
    let clon = Bloque {
        disco: 1,
        familia: 7,
        suyo: 0,
        parientes: 2,
        mide: 8 * GB,
    };
    recibir(
        &mut s,
        Noticia::Papelera(
            0,
            Ok((vec![tirado(1), tirado(2)], [(1, vec![clon])].into())),
        ),
    );
    assert_eq!(s.biblioteca.recupera_la_papelera(&[1]), 0);
    assert_eq!(s.biblioteca.recupera_la_papelera(&[1, 2]), 8 * GB);
}

/// «Ya visto» sale de lo que el reproductor apunta: hasta los créditos es verlo entero, y a medias no.
#[test]
fn ya_visto_es_lo_que_se_ha_visto() {
    let mut s = con(vec![
        elemento(1, "Metropolis.1927.mkv", 8),
        elemento(2, "Caminandes.S01E01.mkv", 5),
    ]);
    for (nombre, segundo) in [
        ("Metropolis.1927.mkv", 5_390.0),
        ("Caminandes.S01E01.mkv", 2_000.0),
    ] {
        let visto = crate::continuar::Visto {
            segundo,
            duracion: Some(5_400.0),
            de_audio: false,
            acabado: false,
        };
        let ruta = Path::new("/yo/Undaload").join(nombre);
        crate::continuar::apuntar(&mut s, "", 0, &ruta, visto).expect("se apunta");
    }
    let vistas: Vec<(i64, bool)> = despejar::candidatas(&s)
        .iter()
        .map(|c| (c.ids[0], c.visto))
        .collect();
    assert_eq!(vistas, [(1, true), (2, false)]);
}
