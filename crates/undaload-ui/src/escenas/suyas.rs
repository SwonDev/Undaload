//! La carpeta de películas numeradas que la persona ya tenía, y lo que se ve mientras se tiran unas cuantas cosas.

use undaload_engines::store::Elemento;

use super::biblioteca::{elemento, poner};
use crate::biblioteca::cerca::{Cerca, Hallada};
use crate::biblioteca::{self, Clase, Noticia, Sitio};
use crate::state::State;

const NOMBRES: &str = include_str!("../../../undaload-sources/src/numerada/nombres.txt");

fn numeradas(s: &mut State) {
    let suyas = NOMBRES.lines().enumerate().map(|(i, nombre)| {
        let id = i as i64 + 1;
        Elemento {
            // De todas las fechas: lo que manda es su número.
            anadido: 1_790_000_000 - (id * 7_919 % 400) * 86_400,
            ..elemento(
                id,
                &format!("Cine/{nombre}"),
                480_000_000 + id as u64 * 9_000_000,
            )
        }
    });
    poner(s, suyas.collect());
    biblioteca::ir(s, Sitio::Clase(Clase::Peliculas));
    biblioteca::poner_al_dia_ya(s);
}

/// Añadida: con su título, su año y por su número. Sus colecciones se ofrecen hechas.
pub(super) fn anadida(s: &mut State) {
    numeradas(s);
    biblioteca::hechas::contar(s);
}

/// Con las dos creadas, dentro de una.
pub(super) fn coleccion(s: &mut State) {
    anadida(s);
    biblioteca::hechas::contestar(s, true);
    s.aviso = None;
    if let Some(c) = s.biblioteca.colecciones.first() {
        let id = c.id;
        biblioteca::ir(s, Sitio::Coleccion(id));
    }
    biblioteca::poner_al_dia_ya(s);
}

/// Aún sin añadir: se ofrece donde se vería.
pub(super) fn cerca(s: &mut State) {
    super::biblioteca::rejilla(s);
    s.biblioteca.cerca = Cerca::Hallada(Hallada {
        carpeta: "/yo/Documents/aMule Downloads/Películas".into(),
        clase: Clase::Peliculas,
        cuantas: 76,
        camino: "aMule Downloads › Películas".into(),
    });
}

/// No se puede saber sin que macOS pregunte.
pub(super) fn cerca_sin_permiso(s: &mut State) {
    super::biblioteca::rejilla(s);
    s.biblioteca.cerca = Cerca::PorPermiso(vec!["/yo/Documents".into(), "/yo/Downloads".into()]);
}

/// Leyéndose una carpeta recién añadida.
pub(super) fn leyendo(s: &mut State) {
    numeradas(s);
    s.biblioteca.mirando = true;
}

fn tirando_en_la_biblioteca(s: &mut State) {
    let suyas = s.biblioteca.entradas.iter().skip(1).step_by(2).take(7);
    let ids: Vec<i64> = suyas.map(|e| e.ids[0]).collect();
    let numero = crate::yendose::de_la_biblioteca(s, &ids);
    biblioteca::soltar(s);
    for id in &ids[..3] {
        if let Some(f) = s.biblioteca.ficha(*id) {
            let ruta = f.e.ruta.clone();
            biblioteca::recibir(s, Noticia::VaUnArchivo(numero, ruta));
        }
    }
}

/// Siete camino de la Papelera, en la rejilla.
pub(super) fn tirando(s: &mut State) {
    numeradas(s);
    tirando_en_la_biblioteca(s);
}

pub(super) fn tirando_en_lista(s: &mut State) {
    super::biblioteca::lista(s);
    tirando_en_la_biblioteca(s);
}

/// Cinco descargas camino de la Papelera.
pub(super) fn tirando_descargas(s: &mut State) {
    super::fondo::cola_larga(s);
    let suyas = s.filas().into_iter().step_by(2).take(5);
    let suyas: Vec<_> = suyas
        .map(|f| (f.id.clone(), f.tamano.unwrap_or(0)))
        .collect();
    crate::yendose::de_descargas(s, suyas, true);
}

/// Con una no se ha podido: sigue en su sitio, y se dice por qué.
pub(super) fn una_no(s: &mut State) {
    numeradas(s);
    let ids: Vec<i64> = s
        .biblioteca
        .entradas
        .iter()
        .take(7)
        .map(|e| e.ids[0])
        .collect();
    let numero = crate::yendose::de_la_biblioteca(s, &ids);
    let ruta = s.biblioteca.ficha(ids[3]).map(|f| f.e.ruta.clone());
    let no = [(
        ruta.unwrap_or_default(),
        "lo compartes desde ahí: deja de compartirlo antes de tirarlo".to_owned(),
    )];
    let queda = s.yendose.acabar_en_la_biblioteca(numero, &[], &no, &[]);
    crate::yendose::contar_las_que_no(s, &queda, true);
}

/// El que se iba a tirar ya no está en su carpeta: se ofrece quitarlo de la Biblioteca.
pub(super) fn ya_no_esta(s: &mut State) {
    numeradas(s);
    let id = s.biblioteca.entradas[3].ids[0];
    let numero = crate::yendose::de_la_biblioteca(s, &[id]);
    let ruta = s.biblioteca.ficha(id).map(|f| f.e.ruta.clone());
    let faltan = [ruta.unwrap_or_default()];
    let queda = s.yendose.acabar_en_la_biblioteca(numero, &[], &[], &faltan);
    crate::yendose::contar_los_que_faltan(s, numero, &queda, vec![id]);
}

/// Ya están: cuántas y lo que ocupan.
pub(super) fn tiradas(s: &mut State) {
    numeradas(s);
    s.avisar_con_vuelta(
        "7 archivos en la Papelera",
        crate::yendose::lo_que_ocupa(7, 3_500_000_000),
    );
}
