//! Lo que se le pide al asistente sobre la Biblioteca. Enseñar lleva allí; ordenar abre la vista previa, que
//! es donde se dice que sí; y lo que ocupa se contesta en la conversación.

use undaload_brain::biblioteca::{Apartado, EnBiblioteca};

use super::{Clase, Sitio, ir, organizar, poner_al_dia};
use crate::adultos::Sale;
use crate::formato;
use crate::state::{Pantalla, State};

/// Cuántas se cuentan de las que más ocupan.
const MAYORES: usize = 5;

/// Lo que se le contesta a un móvil: lo suyo lo mira allí, y lo que cambia algo se decide en el Mac.
fn desde_un_movil(s: &mut State, que: EnBiblioteca) -> String {
    match que {
        EnBiblioteca::Ver(Apartado::Adultos | Apartado::Papelera) => {
            t!("Eso solo se ve en el Mac.").to_owned()
        }
        EnBiblioteca::Ver(a) if cuantas(s, &sitio(a)) == 0 => nada(a),
        EnBiblioteca::Ver(a) => tf!("Tienes {} en la pestaña Biblioteca.", a.dicho()),
        EnBiblioteca::Espacio => lo_que_mas_ocupa(s, true),
        EnBiblioteca::Ordenar(_)
        | EnBiblioteca::PorNumero
        | EnBiblioteca::Repetidos
        | EnBiblioteca::Vaciar => {
            t!("Eso se decide viendo cómo quedaría: pídemelo en el Mac.").to_owned()
        }
    }
}

/// Va a ese sitio. Hablando con ella se queda en la conversación: el cuadro sale encima, y lo que conteste se tiene que poder leer.
fn acercarse(s: &mut State, sitio: Sitio) {
    if !(s.va_directo && s.pantalla == Pantalla::Asistente) {
        ir(s, sitio);
    }
}

/// Lo hace, y dice qué contar.
pub fn hacer(s: &mut State, que: EnBiblioteca) -> String {
    if !s.biblioteca.cargada {
        return t!("Aún estoy leyendo tu Biblioteca. Pídemelo otra vez en un momento.").to_owned();
    }
    if crate::runtime::lo_pide_un_movil(s) {
        return desde_un_movil(s, que);
    }
    let de_adultos = matches!(
        que,
        EnBiblioteca::Ver(Apartado::Adultos) | EnBiblioteca::Ordenar(Apartado::Adultos)
    );
    if de_adultos && crate::candado::tapado(s) {
        return format!("{}.", crate::candado::por_que_no(s));
    }
    match que {
        EnBiblioteca::Ver(a) => {
            let sitio = sitio(a);
            if cuantas(s, &sitio) == 0 {
                return nada(a);
            }
            ir(s, sitio);
            tf!("Aquí tienes {}.", a.dicho())
        }
        EnBiblioteca::Ordenar(a) => {
            let ids: Vec<i64> = s
                .biblioteca
                .fichas
                .iter()
                .filter(|f| es_de(&sitio(a), s.biblioteca.sale, f))
                .filter(|f| !f.de_servidor())
                .map(|f| f.e.id)
                .collect();
            if ids.is_empty() {
                return nada(a);
            }
            acercarse(s, sitio(a));
            organizar::proponer(s, Some(ids));
            t!("Así quedarían las carpetas. No se mueve nada hasta que lo digas.").to_owned()
        }
        EnBiblioteca::PorNumero => match super::hechas::poner_en_orden(s) {
            None => t!("No tienes nada numerado con su colección delante, como «027 - [Saga] Título (2002)».")
                .to_owned(),
            Some(0) => t!("Tus colecciones numeradas ya estaban en orden.").to_owned(),
            Some(_) => {
                acercarse(s, Sitio::Todo);
                t!("Tus colecciones numeradas, en orden. Los archivos siguen donde estaban.").to_owned()
            }
        },
        EnBiblioteca::Espacio => lo_que_mas_ocupa(s, false),
        EnBiblioteca::Repetidos => {
            if s.biblioteca.cuentas.todo == 0 {
                return nada(Apartado::Todo);
            }
            acercarse(s, Sitio::Espacio);
            t!("Miro qué tienes repetido. No se quita nada hasta que elijas.").to_owned()
        }
        EnBiblioteca::Vaciar => {
            if s.biblioteca.papelera.is_empty() {
                return nada(Apartado::Papelera);
            }
            acercarse(s, Sitio::Papelera);
            let todo = s.biblioteca.papelera.iter().map(|p| p.apunte).collect();
            super::acciones::preguntar_vaciar(s, todo);
            t!("Mira qué hay dentro: lo que se borre no se podrá recuperar.").to_owned()
        }
    }
}

pub(crate) fn sitio(a: Apartado) -> Sitio {
    Sitio::Clase(match a {
        Apartado::Todo => return Sitio::Todo,
        Apartado::Favoritos => return Sitio::Favoritos,
        Apartado::Papelera => return Sitio::Papelera,
        Apartado::Adultos => return Sitio::Adultos,
        Apartado::Peliculas => Clase::Peliculas,
        Apartado::Series => Clase::Series,
        Apartado::Videos => Clase::Videos,
        Apartado::Musica => Clase::Musica,
        Apartado::Comics => Clase::Comics,
        Apartado::Libros => Clase::Libros,
        Apartado::Imagenes => Clase::Imagenes,
        Apartado::Programas => Clase::Programas,
        Apartado::Android => Clase::Android,
        Apartado::Recursos => Clase::Recursos,
        Apartado::Juegos => Clase::Juegos,
        Apartado::Modelos => Clase::Modelos,
        Apartado::Documentos => Clase::Documentos,
    })
}

/// ¿Está en ese apartado, saliendo así lo de adultos?
pub(crate) fn es_de(sitio: &Sitio, sale: Sale, f: &crate::biblioteca::Ficha) -> bool {
    let tirado = *sitio == Sitio::Papelera;
    if (f.e.tirado != 0) != tirado {
        return false;
    }
    match sitio {
        Sitio::Papelera => true,
        Sitio::Adultos => f.adulta,
        Sitio::Favoritos => f.e.favorito && f.en_lo_de_la_persona(sale),
        Sitio::Clase(c) => f.l.clase == *c && f.con_lo_demas(sale),
        _ => f.con_lo_demas(sale),
    }
}

fn cuantas(s: &State, sitio: &Sitio) -> usize {
    let b = &s.biblioteca;
    match sitio {
        Sitio::Clase(c) => b.cuentas.clases.get(c).map_or(0, |(n, _)| *n),
        Sitio::Favoritos => b.cuentas.favoritos,
        Sitio::Papelera => b.papelera.len(),
        Sitio::Adultos => b.cuentas.adultos,
        _ => b.cuentas.todo,
    }
}

fn nada(a: Apartado) -> String {
    match a {
        Apartado::Todo => {
            t!("Aún no hay nada en tu Biblioteca. Lo que descargues aparece solo.").to_owned()
        }
        Apartado::Favoritos => t!("Aún no has marcado ningún favorito.").to_owned(),
        Apartado::Papelera => t!("No has tirado nada desde aquí.").to_owned(),
        Apartado::Adultos => t!("No tienes nada en Adultos.").to_owned(),
        _ => tf!(
            "No veo {} en tu Biblioteca. Si los guardas en otra carpeta, añádela en Ajustes.",
            a.dicho()
                .trim_start_matches("tus ")
                .trim_start_matches("tu ")
        ),
    }
}

textos! { /// Cómo empieza lo que se contesta a qué ocupa más: detrás van los títulos.
const OCUPA: &str = t!("Tu Biblioteca ocupa "); }

/// ¿Es lo que se contesta a qué ocupa más, en cualquiera de los idiomas?
pub(crate) fn dice_lo_que_ocupa(dicho: &str) -> bool {
    let en_cada_uno = undaload_idioma::Idioma::TODOS.into_iter();
    en_cada_uno
        .map(|i| undaload_idioma::con(i, || *OCUPA))
        .any(|principio| dicho.starts_with(principio))
}

/// «1. Metropolis (1927), 8,4 GB». Una temporada cuenta junta, que es como se tira. `al_movil` no nombra lo que solo se ve
/// en este Mac.
fn lo_que_mas_ocupa(s: &mut State, al_movil: bool) -> String {
    poner_al_dia(s);
    let b = &s.biblioteca;
    let mut grupos: std::collections::HashMap<String, (String, u64)> = Default::default();
    // Lo de adultos cuenta en el total, pero solo se nombra si va con lo demás.
    // Lo que ya no está en el disco no ocupa: quitarlo de aquí no libera nada.
    let en_el_disco =
        |f: &&std::sync::Arc<super::Ficha>| f.e.tirado == 0 && !f.e.falta && !f.de_servidor();
    let total = b.fichas.iter().filter(en_el_disco);
    let total = total.map(|f| f.e.tamano).sum();
    let de_aqui = |f: &&std::sync::Arc<super::Ficha>| en_el_disco(f) && f.con_lo_demas(b.sale);
    let se_dice =
        |f: &&std::sync::Arc<super::Ficha>| !al_movil || !crate::casa::movil::solo_de_aqui(s, f);
    for f in b.fichas.iter().filter(de_aqui).filter(se_dice) {
        let (clave, titulo) = match &f.l.grupo {
            Some(g) => (g.clave.clone(), g.titulo.clone()),
            None => (format!("e:{}", f.e.id), f.l.titulo.clone()),
        };
        grupos.entry(clave).or_insert((titulo, 0)).1 += f.e.tamano;
    }
    if grupos.is_empty() {
        return nada(Apartado::Todo);
    }
    let mut grupos: Vec<(String, u64)> = grupos.into_values().collect();
    grupos.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let lineas: Vec<String> = grupos
        .iter()
        .take(MAYORES)
        .enumerate()
        .map(|(i, (titulo, bytes))| format!("{}. {titulo}, {}", i + 1, formato::tamano(*bytes)))
        .collect();
    tf!(
        "{OCUPA}{}. Lo que más:\n{}\n\nEn Biblioteca, Espacio, puedes ver también lo repetido.",
        formato::tamano(total),
        lineas.join("\n")
    )
}
