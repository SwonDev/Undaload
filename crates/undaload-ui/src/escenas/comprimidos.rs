//! Comprimidos: los que van en trozos, los que llevan contraseña, los dañados y el cuadro para hacer uno.

use std::sync::Arc;

use rune::TextEdit;
use undaload_engines::crear::Clase;
use undaload_engines::descomprimir::Marcha;
use undaload_engines::explicacion::{Hallazgo, Suerte};
use undaload_engines::store::Descarga;
use undaload_engines::verificacion::Resumen;
use undaload_engines::{EngineKind, EstadoDescarga};

use crate::comprimidos::{Faena, Obra, Pedido};
use crate::que_es::{Asunto, Porque, Traba};
use crate::state::{Dialogo, Pantalla, State, Verificacion};

fn poner(s: &mut State, id: &str, nombre: &str, progreso: f64, megas: u64) {
    s.registro.push(Descarga {
        infohash: id.into(),
        nombre: nombre.into(),
        motor: EngineKind::Directa,
        estado: if progreso < 100.0 {
            EstadoDescarga::Descargando
        } else {
            EstadoDescarga::Completada
        },
        progreso,
        tamano: Some(megas << 20),
        ruta: Some(format!("/tmp/Descargas/{nombre}")),
    });
}

fn mirada(s: &mut State, id: &str, motivo: Option<&str>) {
    let resumen = Resumen {
        analizados: 1,
        motores: vec!["clamscan".into()],
        parcial: motivo.is_some(),
        dudosos: motivo.iter().map(|_| "suyo".to_owned()).collect(),
        hallazgos: motivo
            .map(|m| Hallazgo {
                archivo: "suyo".into(),
                suerte: Suerte::Dudoso,
                por_que: vec![m.to_owned()],
            })
            .into_iter()
            .collect(),
        ..Resumen::default()
    };
    s.verificaciones
        .insert(id.into(), Verificacion::Hecha(resumen));
}

/// Ese lleva contraseña, y sin ella no se ha podido mirar.
pub(super) fn con_clave(s: &mut State, id: &str) {
    mirada(
        s,
        id,
        Some("Lleva contraseña y no se puede mirar por dentro"),
    );
}

/// Uno en trozos que baja, otro al que le falta uno, con contraseña, dañado y descomprimiéndose.
pub(super) fn lista(s: &mut State) {
    s.pantalla = Pantalla::Descargas;
    for n in 1..=4 {
        let progreso = if n < 3 { 100.0 } else { 40.0 / f64::from(n) };
        poner(
            s,
            &format!("b{n}"),
            &format!("Tierras altas (curso completo).part{n}.rar"),
            progreso,
            1900,
        );
    }
    for n in [1, 3] {
        let id = format!("f{n}");
        poner(s, &id, &format!("Atlas del cielo.7z.00{n}"), 100.0, 700);
        mirada(
            s,
            &id,
            Some(
                "Falta un trozo: «Atlas del cielo.7z.002». Hasta tenerlos todos no se puede abrir ni mirar",
            ),
        );
    }
    poner(s, "c1", "Partituras de órgano.rar", 100.0, 84);
    mirada(
        s,
        "c1",
        Some("Lleva dentro algo con contraseña: no se ha podido mirar"),
    );
    poner(s, "d1", "Fotografías de 1931.zip", 100.0, 310);
    mirada(
        s,
        "d1",
        Some("Está dañado: solo se ha podido abrir y mirar una parte"),
    );
    poner(s, "m1", "Mapas de relieve.7z", 100.0, 2600);
    mirada(s, "m1", None);
    let marcha = Marcha::default();
    marcha.de_muestra(43, 100);
    s.comprimidos.en_marcha.insert(
        "m1".into(),
        Obra {
            que: Faena::Sacar,
            marcha: Arc::new(marcha),
        },
    );
}

/// Los trozos, a la vista.
pub(super) fn trozos(s: &mut State) {
    lista(s);
    s.comprimidos
        .desplegados
        .insert("Tierras altas (curso completo).rar".into());
}

fn cuadro(s: &mut State, escrito: &str, fallo: Option<&str>) {
    lista(s);
    s.poner(Dialogo::ClaveDeComprimido {
        id: "c1".into(),
        nombre: "Partituras de órgano".into(),
        clave: TextEdit::new(escrito).secure(),
        recordar: fallo.is_none(),
        probando: false,
        fallo: fallo.map(str::to_owned),
    });
}

pub(super) fn clave(s: &mut State) {
    cuadro(s, "", None);
}

pub(super) fn clave_mal(s: &mut State) {
    cuadro(s, "organo1931", Some("Con esa contraseña no se abre"));
}

pub(super) fn hacer(s: &mut State) {
    lista(s);
    s.poner(Dialogo::Comprimir(Pedido {
        ids: vec![1],
        cuales: "«Fotografías de 1931»".into(),
        nombre: TextEdit::new("Fotografías de 1931"),
        clase: Clase::Zip,
        clave: TextEdit::new("").secure(),
        trozo: 1,
        fallo: None,
    }));
}

pub(super) fn hacer_mal(s: &mut State) {
    hacer(s);
    if let Some(Dialogo::Comprimir(p)) = &mut s.dialogo {
        p.clave = TextEdit::new("ñandú").secure();
        p.fallo = p.receta().err();
    }
}

/// Descargas de las que no se abren aquí, con lo que se ofrece de cada una.
fn raros(s: &mut State) {
    s.pantalla = Pantalla::Descargas;
    for (id, nombre, megas) in [
        ("r1", "Rotulador-3.2-win64.exe", 84),
        ("r2", "Plano de la casa.dwg", 12),
        ("r3", "Cartel de feria.cdr", 210),
        ("r4", "Copia del móvil", 640),
        ("r5", "Agenda.apk", 38),
    ] {
        poner(s, id, nombre, 100.0, megas);
        mirada(s, id, None);
    }
}

pub(super) fn que_es(s: &mut State) {
    raros(s);
    s.poner(Dialogo::QueEs(Asunto::de(
        std::path::Path::new("/tmp/Descargas/Cartel de feria.cdr"),
        None,
    )));
}

pub(super) fn que_es_ajeno(s: &mut State) {
    raros(s);
    s.poner(Dialogo::QueEs(Asunto::de(
        std::path::Path::new("/tmp/Descargas/Rotulador-3.2-win64.exe"),
        None,
    )));
}

/// Una foto sin extensión: por dentro se sabe lo que es, y se pasa a otros formatos ahora mismo.
pub(super) fn que_es_foto(s: &mut State) {
    raros(s);
    s.poner(Dialogo::QueEs(Asunto::de(
        std::path::Path::new("/tmp/Descargas/Copia del móvil"),
        Some("heic"),
    )));
}

/// La misma foto sin analizar todavía: se dice, y ni se abre ni se copia.
pub(super) fn que_es_sin_analizar(s: &mut State) {
    que_es_foto(s);
    if let Some(Dialogo::QueEs(asunto)) = &mut s.dialogo {
        asunto.traba = Some(Traba {
            porque: Porque::SinAnalizar,
            en_el_finder: true,
        });
    }
}

/// Uno con malware que sigue en la lista: no queda más que cerrar.
pub(super) fn que_es_malware(s: &mut State) {
    que_es_ajeno(s);
    if let Some(Dialogo::QueEs(asunto)) = &mut s.dialogo {
        asunto.traba = Some(Traba {
            porque: Porque::Malware,
            en_el_finder: false,
        });
    }
}

pub(super) fn que_es_nada(s: &mut State) {
    raros(s);
    s.poner(Dialogo::QueEs(Asunto::de(
        std::path::Path::new("/tmp/Descargas/Copia del móvil"),
        None,
    )));
}
