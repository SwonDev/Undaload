use std::path::{Path, PathBuf};
use std::sync::Arc;

use undaload_engines::store::Elemento;

use super::*;
use crate::biblioteca::{Ficha, Lectura, Orden, poner_al_dia_ya};

const EN: &str = "/yo/Documents/aMule Downloads/Películas";

/// La carpeta de verdad de una persona, con fechas sin orden, como las deja una descarga.
fn suya() -> State {
    let nombres = include_str!("../../../undaload-sources/src/numerada/nombres.txt");
    let fichas = nombres.lines().enumerate().map(|(i, nombre)| {
        let e = Elemento {
            id: i as i64 + 1,
            ruta: Path::new(EN).join(nombre),
            en_carpeta: true,
            tamano: 700_000_000,
            anadido: 1_700_000_000 + (i as i64 * 7_919) % 1_000,
            ..Elemento::default()
        };
        let l = Lectura::de(&e.ruta, false, &[PathBuf::from(EN)]);
        Ficha::nueva(e, l)
    });
    let mut s = State::default();
    s.biblioteca.poner_fichas(Arc::new(fichas.collect()));
    contar(&mut s);
    poner_al_dia_ya(&mut s);
    s
}

fn en_orden(s: &State) -> Vec<i64> {
    s.biblioteca.entradas.iter().map(|e| e.ids[0]).collect()
}

#[test]
fn las_suyas_salen_limpias_y_en_su_orden() {
    let s = suya();
    let b = &s.biblioteca;
    assert_eq!(b.entradas.len(), 76);
    assert!(b.entradas.iter().all(|e| e.clase == Clase::Peliculas));
    let titulo = |i: usize| {
        b.entradas
            .iter()
            .find(|e| e.ids[0] == i as i64)
            .unwrap()
            .titulo
            .clone()
    };
    assert_eq!(titulo(1), "Capitán América - El primer vengador (2011)");
    assert_eq!(titulo(27), "Spider-Man (2002)");
    assert_eq!(titulo(44), "Lobezno inmortal (2013)");
    // La que no lleva número va aparte, por su fecha.
    let numeradas: Vec<i64> = en_orden(&s).into_iter().filter(|id| *id != 76).collect();
    assert_eq!(numeradas, (1..=75).collect::<Vec<i64>>());
}

#[test]
fn se_ofrecen_hechas_y_al_crearlas_van_por_su_numero() {
    let mut s = suya();
    assert_eq!(
        dicho(se_ofrecen(&s)),
        "Tus archivos ya traen 2 colecciones: «UCM», de 38, y «Fuera del UCM», de 37"
    );
    contestar(&mut s, true);
    assert!(se_ofrecen(&s).is_empty());
    let [ucm, fuera] = &s.biblioteca.colecciones[..] else {
        panic!("dos: {:?}", s.biblioteca.colecciones);
    };
    assert_eq!(
        (ucm.nombre.as_str(), fuera.nombre.as_str()),
        ("UCM", "Fuera del UCM")
    );
    assert_eq!(ucm.elementos[..3], [1, 2, 3]);
    assert_eq!(ucm.elementos[26..28], [34, 48], "la 34 va detrás de la 26");
    assert!(
        s.aviso
            .as_ref()
            .unwrap()
            .texto
            .contains("«UCM» y «Fuera del UCM»")
    );
    let (id, suyos) = (ucm.id, ucm.elementos.clone());
    crate::biblioteca::ir(&mut s, Sitio::Coleccion(id));
    poner_al_dia_ya(&mut s);
    assert_eq!(s.preferencias.biblioteca.orden, Orden::Recientes);
    assert_eq!(en_orden(&s), suyos);
    // Ya están: no se vuelven a ofrecer.
    contar(&mut s);
    assert!(s.biblioteca.hechas.is_empty());
}

/// La numeración es una para las dos colecciones: solo falta la que no está en ninguna.
#[test]
fn con_una_que_falta_se_ponen_en_orden_y_se_dice_cual() {
    let mut s = suya();
    let solo = |quita: &[usize]| {
        let base = suya();
        let todas = base.biblioteca.fichas.iter().cloned().enumerate();
        let quedan = todas.filter(|(i, _)| !quita.contains(&(i + 1)));
        quedan.map(|(_, f)| f).collect::<Vec<_>>()
    };
    let una = |hay, faltan: &[u32]| Numeracion {
        hasta: 75,
        hay,
        faltan: faltan.to_vec(),
    };
    assert_eq!(numeraciones(&solo(&[])), [una(75, &[])]);
    assert_eq!(numeraciones(&solo(&[37])), [una(74, &[37])]);
    // Dos series que empiezan las dos por el uno no comparten nada.
    let de = |coleccion: &str, puestos: &[u32]| -> Vec<Arc<Ficha>> {
        let ficha = |n: &u32| {
            let nombre = format!("{n:03} - [{coleccion}] Película {n} (2001).mkv");
            let e = Elemento {
                ruta: Path::new(EN).join(nombre),
                ..Elemento::default()
            };
            let l = Lectura::de(&e.ruta, false, &[PathBuf::from(EN)]);
            Arc::new(Ficha::nueva(e, l))
        };
        puestos.iter().map(ficha).collect()
    };
    let dos = [de("Una", &[1, 2, 4, 5]), de("Otra", &[1, 2, 3])].concat();
    let faltan: Vec<Vec<u32>> = numeraciones(&dos).into_iter().map(|n| n.faltan).collect();
    assert_eq!(faltan, [vec![3], vec![]]);

    let quedan = solo(&[37]).iter().map(|f| Ficha::clone(f)).collect();
    s.biblioteca.poner_fichas(Arc::new(quedan));
    assert_eq!(poner_en_orden(&mut s), Some(2));
    let suyos = |s: &State| -> Vec<Vec<i64>> {
        s.biblioteca
            .colecciones
            .iter()
            .map(|c| c.elementos.clone())
            .collect()
    };
    let bien = suyos(&s);
    assert!(bien.iter().all(|c| c.is_sorted()), "{bien:?}");
    assert_eq!(poner_en_orden(&mut s), Some(0), "ya estaban");
    // Desordenada a mano y con una suya añadida: se ordena, y la suya se queda detrás.
    s.biblioteca.colecciones[0].elementos.reverse();
    s.biblioteca.colecciones[0].elementos.insert(0, 76);
    assert_eq!(poner_en_orden(&mut s), Some(1));
    let mut espera = bien[0].clone();
    espera.push(76);
    assert_eq!(suyos(&s)[0], espera);
}

#[test]
fn un_no_vale_para_siempre_y_dos_sueltas_no_son_una_coleccion() {
    let mut s = suya();
    contestar(&mut s, false);
    contar(&mut s);
    assert!(s.biblioteca.hechas.is_empty() && s.biblioteca.colecciones.is_empty());
    let mut s = suya();
    let pocas: Vec<Ficha> = s
        .biblioteca
        .fichas
        .iter()
        .take(2)
        .map(|f| (**f).clone())
        .collect();
    s.biblioteca.poner_fichas(Arc::new(pocas));
    contar(&mut s);
    assert!(s.biblioteca.hechas.is_empty());
}
