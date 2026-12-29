use std::path::Path;

use undaload_engines::store::Elemento;

use super::*;
use crate::biblioteca::Lectura;
use crate::biblioteca::obras::{self, Saber};

fn ficha(id: i64, ruta: &str) -> Ficha {
    let ruta = Path::new("/yo").join(ruta);
    let l = Lectura::de(&ruta, false, &["/yo".into()]);
    let e = Elemento {
        id,
        ruta,
        ..Elemento::default()
    };
    Ficha::nueva(e, l)
}

fn con(fichas: &mut [Ficha], apuntar: impl Fn(&mut Apuntada)) {
    let mut saber = Saber::default();
    for f in fichas.iter() {
        let mut a = Apuntada {
            clave: clave_de_archivo(f),
            ..Apuntada::default()
        };
        apuntar(&mut a);
        saber.apuntadas.insert(a.clave.clone(), a);
    }
    obras::unir(fichas, &saber);
}

#[test]
fn lo_escrito_manda_sobre_lo_que_dice_el_archivo() {
    let mut f = [ficha(1, "Libros/regenta_v2_final.epub")];
    con(&mut f, |a| {
        a.titulo = Some("La Regenta".into());
        a.autor = Some("Leopoldo Alas".into());
    });
    let dice = f[0].l.dice.clone().unwrap_or_default();
    assert_eq!(f[0].l.titulo, "La Regenta");
    assert_eq!(dice.autor.as_deref(), Some("Leopoldo Alas"));
    assert!(
        f[0].llano.contains("leopoldo alas"),
        "se encuentra por quien lo escribe"
    );

    // De un cómic se corrige la serie y cada número sigue con el suyo.
    let mut f = [
        ficha(1, "Cómics/peper carot #36.cbz"),
        ficha(2, "Cómics/peper carot #37.cbz"),
    ];
    con(&mut f, |a| a.saga = Some("Pepper&Carrot".into()));
    assert_eq!(f[0].l.titulo, "Pepper&Carrot #36");
    assert_eq!(f[1].l.titulo, "Pepper&Carrot #37");
    let junta = |f: &Ficha| f.junta().map(|g| g.titulo);
    assert_eq!(junta(&f[0]).as_deref(), Some("Pepper&Carrot"));

    // Un disco repartido en dos carpetas pasa a ser uno.
    let mut f = [
        ficha(1, "Música/cosas/01 Uno.flac"),
        ficha(2, "Música/varios/02 Dos.flac"),
    ];
    con(&mut f, |a| {
        a.saga = Some("Montreux".into());
        a.autor = Some("Nina Simone".into());
    });
    assert_eq!(f[0].l.grupo, f[1].l.grupo);
    assert_eq!(junta(&f[0]).as_deref(), Some("Nina Simone - Montreux"));
}

/// De una película no se corrige así, y lo que no dice nada no cambia nada.
#[test]
fn lo_que_no_toca_se_queda_como_estaba() {
    let mut f = [
        ficha(1, "Películas/Metropolis (1927).mkv"),
        ficha(2, "Libros/Niebla.epub"),
    ];
    let antes = (f[0].l.titulo.clone(), f[1].l.clone());
    con(&mut f, |a| a.estrellas = Some(4));
    assert_eq!((f[0].l.titulo.clone(), f[1].l.clone()), antes);
    con(&mut f[..1], |a| a.autor = Some("Nadie".into()));
    assert!(f[0].l.dice.is_none());
}

#[test]
fn no_sale_nada_hasta_que_se_pulsa_buscar_y_elegir_solo_rellena() {
    let mut s = State::default();
    s.biblioteca
        .poner_fichas(std::sync::Arc::new(vec![ficha(1, "Libros/regenta.epub")]));
    proponer(&mut s, &[1]);
    let c = abierta(&mut s).expect("se abre").clone();
    assert!(c.buscado.is_none() && c.hallados.is_none());
    buscar(&mut s);
    // En las pruebas nunca se pregunta fuera.
    let c = abierta(&mut s).expect("sigue").clone();
    assert!(matches!(c.hallados, Some(Err(_))), "{c:?}");
    recibir(&mut s, "otra cosa", Ok(Vec::new()));
    assert!(matches!(
        abierta(&mut s).and_then(|c| c.hallados.clone()),
        Some(Err(_))
    ));
    let e = Edicion {
        titulo: "La Regenta".into(),
        autor: "Leopoldo Alas".into(),
        año: Some(1884),
    };
    elegir(&mut s, &e);
    guardar(&mut s);
    assert!(corregidos(&s, &[1]));
    assert!(s.dialogo.is_none());
}
