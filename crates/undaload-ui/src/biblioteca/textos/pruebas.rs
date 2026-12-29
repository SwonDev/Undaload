use undaload_engines::store::Elemento;
use undaload_engines::taller::lectura::{Capitulo, Parrafo};

use super::*;
use crate::biblioteca::{self, Biblioteca, Lectura as Nombre};

fn libro(partes: &[&[&str]]) -> Libro {
    let parrafo = |t: &&str| {
        Bloque::Parrafo(Parrafo {
            texto: (*t).to_owned(),
            ..Parrafo::default()
        })
    };
    Libro {
        capitulos: partes
            .iter()
            .map(|p| Capitulo {
                bloques: p.iter().map(parrafo).collect(),
            })
            .collect(),
        ..Libro::default()
    }
}

#[test]
fn un_libro_se_parte_por_capitulos_sin_cortar_parrafos() {
    let largo = "marea ".repeat(400);
    let l = libro(&[&["Uno", " ", "dos"], &[&largo, &largo], &[]]);
    let trozos = de_un_libro(&l);
    let sitios: Vec<u32> = trozos.iter().map(|t| t.sitio).collect();
    assert_eq!(sitios, [0, 1, 1]);
    assert_eq!(trozos[0].texto, "Uno\ndos");
    assert!(trozos.iter().all(|t| t.texto.len() <= DE_UN_TROZO));
}

/// Una biblioteca con su índice puesto, sin leer nada del disco.
fn con(elementos: Vec<(Elemento, &str)>) -> State {
    let indice = Textos::en_memoria().expect("índice");
    for (e, dice) in &elementos {
        let suyo = Trozo {
            sitio: 3,
            texto: (*dice).to_owned(),
        };
        indice
            .guardar(e.id, e.modificado, e.tamano, &[suyo])
            .expect("guardar");
    }
    let fichas = elementos
        .into_iter()
        .map(|(e, _)| {
            let l = Nombre::de(&e.ruta, false, &["/yo".into()]);
            Ficha::nueva(e, l)
        })
        .collect();
    let mut s = State {
        biblioteca: Biblioteca {
            cargada: true,
            ..Biblioteca::default()
        },
        ..State::default()
    };
    s.biblioteca.poner_fichas(Arc::new(fichas));
    s.biblioteca.textos.indice = Some(Perezosa::ya(Arc::new(indice)));
    s
}

fn de(id: i64, ruta: &str) -> Elemento {
    Elemento {
        id,
        ruta: Path::new("/yo").join(ruta),
        ..Elemento::default()
    }
}

/// Lo que contestaría el índice a lo escrito, ya recibido.
fn preguntar(s: &mut State, texto: &str) -> Vec<i64> {
    s.biblioteca.buscar = rune::TextEdit::new(texto);
    biblioteca::buscado(s);
    let pedido = s.biblioteca.textos.pedido.clone();
    if let Some(indice) = s.biblioteca.textos.indice.as_ref().and_then(|i| i.usar()) {
        let hallados = indice.buscar(&pedido, HALLADOS).expect("buscar");
        recibir(s, &pedido, hallados);
    }
    a_la_vista(s).iter().map(|(f, _)| f.e.id).collect()
}

#[test]
fn se_encuentra_por_lo_que_dice_y_lo_de_adultos_solo_en_su_sitio() {
    let mut s = con(vec![
        (de(1, "Libros/Uno.epub"), "La marea sube despacio"),
        (
            de(2, "Documentos/Acta.pdf"),
            "Se aprueba el cuadro de mareas",
        ),
        (de(3, "Adultos/Otro.pdf"), "marea alta"),
    ]);
    assert_eq!(preguntar(&mut s, "marea").len(), 2);
    assert_eq!(preguntar(&mut s, "cuadro mareas"), [2]);
    biblioteca::ir(&mut s, Sitio::Adultos);
    assert_eq!(preguntar(&mut s, "marea"), [3]);
    biblioteca::ir(&mut s, Sitio::Clase(Clase::Libros));
    assert_eq!(preguntar(&mut s, "marea"), [1]);
    // Una respuesta que llega tarde no pisa a la de ahora.
    recibir(&mut s, "otra cosa", Vec::new());
    assert_eq!(a_la_vista(&s).len(), 1);
}

#[test]
fn se_leen_los_que_faltan_una_sola_vez() {
    let s = State::default();
    let indice = Textos::en_memoria().expect("índice");
    let por_leer = |id, modificado| PorLeer {
        id,
        ruta: format!("/yo/{id}.pdf").into(),
        modificado,
        tamano: 9,
    };
    let leidos = std::cell::RefCell::new(Vec::new());
    let leer = |ruta: &Path| {
        leidos.borrow_mut().push(ruta.display().to_string());
        Vec::new()
    };
    let pasar = |hay: &[PorLeer]| leer_todos(&indice, hay, &s.entorno.buzon(), || true, leer);
    pasar(&[por_leer(1, 5), por_leer(2, 5)]);
    // El segundo no se dejó leer: tampoco se insiste.
    pasar(&[por_leer(1, 5), por_leer(2, 5)]);
    assert_eq!(leidos.borrow().len(), 2);
    pasar(&[por_leer(1, 6)]);
    assert_eq!(
        leidos.borrow().last().map(String::as_str),
        Some("/yo/1.pdf")
    );
    assert!(!indice.al_dia(2, 5, 9).expect("leer"), "ya no está");
    leer_todos(
        &indice,
        &[por_leer(7, 1)],
        &s.entorno.buzon(),
        || false,
        leer,
    );
    assert_eq!(leidos.borrow().len(), 3, "se ha dejado para otra tanda");
}
