use std::sync::Arc;

use undaload_engines::store::Elemento;
use undaload_sources::entera::Episodio;
use undaload_sources::fichas::TemporadaPublica;

use super::*;
use crate::biblioteca::{Ficha, Lectura};
use crate::runtime::Entorno;

const HOY: &str = "2026-12-25";

fn serie(nombre: &str, temporadas: &[(u32, &[&str])]) -> Serie {
    Serie {
        nombre: nombre.into(),
        url: String::new(),
        estreno: None,
        sigue: true,
        clase: String::new(),
        temporadas: temporadas
            .iter()
            .map(|(numero, fechas)| TemporadaPublica {
                numero: *numero,
                episodios: fechas
                    .iter()
                    .zip(1..)
                    .map(|(f, numero)| Episodio {
                        numero,
                        fecha: (*f).to_owned(),
                        titulo: String::new(),
                    })
                    .collect(),
            })
            .collect(),
        corrida: false,
        cuenta: String::new(),
        generos: Vec::new(),
        nota: None,
        minutos: None,
    }
}

fn con(series: &[&str], archivos: &[&str]) -> State {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    s.preferencias.series = series.iter().map(|x| (*x).to_owned()).collect();
    let fichas = archivos.iter().zip(1..).map(|(r, id)| {
        let ruta = PathBuf::from("/yo").join(r);
        let l = Lectura::de(&ruta, false, &[PathBuf::from("/yo")]);
        let e = Elemento {
            id,
            ruta,
            ..Elemento::default()
        };
        Ficha::nueva(e, l)
    });
    let mut fichas: Vec<Ficha> = fichas.collect();
    obras::unir(&mut fichas, &obras::Saber::default());
    s.biblioteca.poner_fichas(Arc::new(fichas));
    s
}

fn publica(s: &State, nombre: &str, suya: Serie) {
    seguidos::abrir(&s.entorno.seguidos)
        .publicas
        .poner(nombre, suya);
}

#[test]
fn los_dias_se_dicen_por_su_nombre_y_solo_los_de_esta_semana() {
    // El 25 de diciembre de 2026 es viernes.
    for (fecha, dicho) in [
        ("2026-12-24", None),
        (HOY, Some("Hoy")),
        ("2026-12-26", Some("Mañana")),
        ("2026-12-27", Some("El domingo")),
        ("2026-12-31", Some("El jueves")),
        ("2027-01-01", None),
        ("mañana", None),
        ("2026-13-01", None),
    ] {
        assert_eq!(que_dia(fecha, HOY), dicho, "{fecha}");
    }
    assert_eq!(fecha_corta("2027-01-15", HOY), "15 ene");
    assert_eq!(fecha_corta("2099-01-15", HOY), "15 ene 2099");
}

#[test]
fn falta_lo_ya_emitido_de_la_temporada_empezada_y_lo_de_hoy_es_un_estreno() {
    let s = con(
        &["Silo", "Dark"],
        &[
            "Series/Silo/Silo.S01E01.mkv",
            "Series/Silo/Silo.S01E02.mkv",
            "Series/Silo/Silo.S02E01.mkv",
        ],
    );
    let emitido = "2026-11-01";
    publica(
        &s,
        "Silo",
        serie(
            "Silo",
            &[
                (1, &[emitido, emitido]),
                (2, &[emitido, emitido, "2026-12-18", HOY, "2027-01-01"]),
                (3, &[""]),
            ],
        ),
    );
    // De esta no se tiene nada: no le falta nada, pero sale el lunes.
    publica(&s, "Dark", serie("Dark", &[(1, &[emitido, "2026-12-28"])]));
    let hay = mirar(&s, HOY);
    assert_eq!(hay[0].nombre, "Silo", "sale antes");
    let sale = |x: &Seguida| x.sale.clone().map(|y| (y.fecha, y.temporada, y.episodio));
    assert_eq!(sale(&hay[0]), Some((HOY.to_owned(), 2, 4)));
    let faltan = hay[0].faltan.clone().expect("faltan dos");
    assert_eq!((faltan.temporada, &faltan.episodios[..]), (2, &[2, 3][..]));
    assert_eq!(faltan.dicho(), "Te faltan 2 de la T2");
    assert!(hay[0].archivo.is_some());
    assert_eq!(sale(&hay[1]), Some(("2026-12-28".to_owned(), 1, 2)));
    assert_eq!((hay[1].faltan.clone(), hay[1].archivo), (None, None));
}

#[test]
fn lo_que_ya_se_esta_bajando_no_falta() {
    let mut s = con(&["Silo"], &["Series/Silo/Silo.S01E01.mkv"]);
    let emitido = "2026-11-01";
    publica(&s, "Silo", serie("Silo", &[(1, &[emitido; 4])]));
    let faltan = |s: &State| mirar(s, HOY)[0].faltan.clone().map(|f| f.episodios);
    assert_eq!(faltan(&s), Some(vec![2, 3, 4]));
    s.transferencias = vec![undaload_engines::Transferencia {
        infohash: "a".repeat(40),
        nombre: "Silo.S01E03.1080p.WEB".into(),
        progreso: 12.0,
        estado: EstadoDescarga::Descargando,
        tamano: Some(9),
        motor: undaload_engines::EngineKind::Rqbit,
        velocidad: None,
        restante: None,
        ruta: None,
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }];
    assert_eq!(faltan(&s), Some(vec![2, 4]));
    s.transferencias[0].estado = EstadoDescarga::Error;
    assert_eq!(faltan(&s), Some(vec![2, 3, 4]), "ese no va a llegar");
}

#[test]
fn lo_que_se_recuerda_se_vuelve_a_mirar_si_cambia_lo_que_se_sigue() {
    let mut s = con(&["Silo"], &[]);
    let una = seguidas(&s);
    assert!(Rc::ptr_eq(&una, &seguidas(&s)));
    s.preferencias.series.push("Dark".into());
    assert_eq!(seguidas(&s).len(), 2);
    let dos = seguidas(&s);
    s.proximos.olvidar();
    assert!(!Rc::ptr_eq(&dos, &seguidas(&s)));
}

#[test]
fn las_fechas_se_guardan_y_lo_que_se_deja_de_seguir_se_olvida() {
    let base = std::env::temp_dir().join(format!("undaload-proximos-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("carpeta");
    let ruta = base.join("seguidos.json");
    let mut suyas = Publicas::default();
    suyas.leer(Some(&ruta));
    suyas.poner("Silo", serie("Silo", &[(1, &["2026-12-31"])]));
    let escribir = suyas.por_guardar().expect("hay dónde guardarlas");
    escribir();
    let mut otra = Publicas::default();
    otra.leer(Some(&ruta));
    assert_eq!(otra.de, suyas.de);
    let ahora = crate::consultor::ahora();
    assert!(!otra.de["Silo"].caduca(ahora));
    assert!(otra.de["Silo"].caduca(ahora + 2 * DE_LO_QUE_SIGUE));
    let _ = std::fs::remove_dir_all(base);
}
