//! Buscar por persona: «Gilbert M. Anderson», «películas de Buster Keaton», «lo de Granados». Quién es y qué ha hecho lo
//! dice la ficha ([`super::fichas`]); aquí se reconoce que se pide así y se pregunta por sus obras a las fuentes de siempre,
//! que no saben de quién es cada una.

use undaload_sources::fichas::{LoDe, Tipo};
use undaload_sources::rank;

use crate::consultor;
use crate::formato;
use crate::runtime::Evento;
use crate::state::State;

/// Lo que se pide de alguien y quién lo hace. Con las que no dicen quién solo se sabe qué se busca.
const DE_QUIEN: [(&str, Option<Tipo>); 25] = [
    ("libros", Some(Tipo::Autoria)),
    ("libro", Some(Tipo::Autoria)),
    ("novelas", Some(Tipo::Autoria)),
    ("poemas", Some(Tipo::Autoria)),
    ("cuentos", Some(Tipo::Autoria)),
    ("audiolibros", Some(Tipo::Autoria)),
    ("books", Some(Tipo::Autoria)),
    ("discos", Some(Tipo::Artista)),
    ("disco", Some(Tipo::Artista)),
    ("musica", Some(Tipo::Artista)),
    ("canciones", Some(Tipo::Artista)),
    ("discografia", Some(Tipo::Artista)),
    ("music", Some(Tipo::Artista)),
    ("songs", Some(Tipo::Artista)),
    ("albums", Some(Tipo::Artista)),
    ("peliculas", Some(Tipo::Cine)),
    ("pelis", Some(Tipo::Cine)),
    ("cortos", Some(Tipo::Cine)),
    ("filmografia", Some(Tipo::Cine)),
    ("films", Some(Tipo::Cine)),
    ("movies", Some(Tipo::Cine)),
    ("series", None),
    ("juegos", None),
    ("comics", None),
    ("tebeos", None),
];

/// Obras suyas por las que se pregunta, de las más conocidas.
const OBRAS: usize = 6;

/// La clase que dicen las dos primeras palabras: «libros de…», «películas con…», «books by…».
fn clase(palabras: &[&str]) -> Option<Option<Tipo>> {
    let [que, de, _, ..] = palabras else {
        return None;
    };
    let (que, de) = (formato::llano(que), formato::llano(de));
    let (_, hace) = DE_QUIEN.iter().find(|(clase, _)| *clase == que)?;
    let une = matches!(de.as_str(), "de" | "del" | "by")
        || *hace == Some(Tipo::Cine) && matches!(de.as_str(), "con" | "with");
    une.then_some(*hace)
}

/// ¿Empieza por la clase de lo que se pide, y sobra en el nombre?
pub(super) fn dice_la_clase(palabras: &[&str]) -> bool {
    clase(palabras).is_some()
}

/// Si se pide lo que ha hecho alguien, de quién.
pub(super) fn lo_de(texto: &str) -> Option<(LoDe, String)> {
    let palabras: Vec<&str> = texto.split_whitespace().collect();
    if let Some(Some(hace)) = clase(&palabras) {
        return Some((LoDe::QuienHace(hace), palabras[2..].join(" ")));
    }
    let llanas: Vec<String> = palabras.iter().map(|p| formato::llano(p)).collect();
    let llanas: Vec<&str> = llanas.iter().map(String::as_str).collect();
    let sobran = match llanas.as_slice() {
        ["todo", "lo", "de", _, ..] => 3,
        ["lo" | "obras" | "cosas", "de", _, ..] | ["works" | "everything", "by", _, ..] => 2,
        _ => return None,
    };
    Some((LoDe::Alguien, palabras[sobran..].join(" ")))
}

/// Ha llegado quién es: se pregunta por su nombre, si se le ha llamado de otra manera, y por sus películas. Ninguna fuente
/// sabe que Gilbert M. Anderson sale en «The Great Train Robbery».
pub(super) fn preguntar(s: &mut State, id: u64) {
    let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id && !b.privada) else {
        return;
    };
    let Some(ficha) = b.ficha.clone() else { return };
    let Some(quien) = &ficha.quien else { return };
    let palabras = |t: &str| {
        let mut suyas = rank::palabras_clave(t);
        suyas.sort();
        suyas
    };
    let mut preguntas: Vec<String> = Vec::new();
    // «Lo de Granados», tal cual, no lo entiende ninguna: se pregunta por «Enrique Granados» y por «Granados».
    let suyos = std::iter::once(&quien.nombre).chain(ficha.nombres.first());
    for nombre in suyos {
        if palabras(&b.texto) != palabras(nombre) {
            preguntas.push(nombre.clone());
        }
    }
    if ficha.de_cine() {
        let suyas = ficha.obras.iter().filter_map(|o| {
            let nombre = o.fuera.as_ref().unwrap_or(&o.nombre);
            Some(format!("{nombre} {}", o.año?))
        });
        b.de_sus_obras = suyas.take(OBRAS).collect();
        preguntas.extend(b.de_sus_obras.iter().cloned());
        // Con su año son de ella y de nadie más: valen para saber qué filas se piden.
        let nuevas = b.de_sus_obras.iter().filter(|o| !b.nombres.contains(o));
        let nuevas: Vec<String> = nuevas.cloned().collect();
        b.nombres.extend(nuevas);
    }
    // La ficha puede llegar en dos veces, primero sin sus obras: lo que ya se ha preguntado no se repite.
    preguntas.retain(|p| {
        let nueva = !b.vuelta.hechas.contains(&p.to_lowercase());
        if nueva {
            b.vuelta.hechas.push(p.to_lowercase());
        }
        nueva
    });
    if preguntas.is_empty() {
        return;
    }
    b.vuelta.esperando += preguntas.len();
    let (texto, nombres) = (b.texto.clone(), b.nombres.clone());
    let (categoria, filtros) = (b.categoria, b.filtros.clone());
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    let vigente = s.entorno.vigente();
    s.entorno.lanzar(async move {
        for pregunta in preguntas {
            // Se ha buscado otra cosa: lo que falta ya no le importa a nadie.
            if vigente.load(std::sync::atomic::Ordering::Relaxed) != id {
                return;
            }
            for lote in consultor::buscar_una_obra(&pregunta, categoria, &infra).await {
                let (mas, llegada) =
                    consultor::preparar_lote(lote, &texto, &nombres, categoria, &filtros);
                buzon.enviar(Evento::Llegada {
                    busqueda: id,
                    llegada,
                });
                buzon.enviar(Evento::Parcial { busqueda: id, mas });
            }
            buzon.enviar(Evento::DeVuelta(id));
        }
    });
}

#[cfg(test)]
mod pruebas {
    use std::sync::Arc;

    use undaload_sources::fichas::{Ficha, Obra, Quien};

    use super::*;
    use crate::state::Busqueda;

    #[test]
    fn se_sabe_cuando_se_pide_lo_de_alguien() {
        let hace = |t| Some(LoDe::QuienHace(t));
        for (texto, como, quien) in [
            (
                "libros de Mary Shelley",
                hace(Tipo::Autoria),
                "Mary Shelley",
            ),
            (
                "películas de Buster Keaton",
                hace(Tipo::Cine),
                "Buster Keaton",
            ),
            ("pelis con Buster Keaton", hace(Tipo::Cine), "Buster Keaton"),
            ("music by Scott Joplin", hace(Tipo::Artista), "Scott Joplin"),
            ("lo de Granados", Some(LoDe::Alguien), "Granados"),
            ("todo lo de Granados", Some(LoDe::Alguien), "Granados"),
            ("obras de Galdós", Some(LoDe::Alguien), "Galdós"),
            ("Gilbert M. Anderson", None, ""),
            ("juego de tronos", None, ""),
            ("el libro de la selva", None, ""),
            ("lo de", None, ""),
            ("series de humor", None, ""),
        ] {
            let suyo = lo_de(texto);
            assert_eq!(suyo.as_ref().map(|(l, _)| *l), como, "{texto}");
            assert_eq!(suyo.map(|(_, q)| q).unwrap_or_default(), quien, "{texto}");
        }
        // «Cosas de casa» es una serie: el nombre se deja entero hasta saber que no lo es.
        assert_eq!(crate::entera::solo_nombre("Cosas de casa"), "Cosas de casa");
        assert_eq!(
            crate::entera::solo_nombre("películas con Buster Keaton"),
            "Buster Keaton"
        );
    }

    fn de_cine() -> Ficha {
        let obra = |nombre: &str, fuera: Option<&str>, año| {
            serde_json::from_value::<Obra>(serde_json::json!({
                "id": format!("wd:Q{año}"), "nombre": nombre, "llanos": [], "año": año,
                "clase": "Peliculas", "fuera": fuera,
            }))
            .expect("es una obra")
        };
        Ficha {
            nombre: "Broncho Billy Anderson".to_owned(),
            nombres: vec!["Gilbert M. Anderson".to_owned()],
            quien: Some(Quien {
                tipo: Tipo::Cine,
                nombre: "Broncho Billy Anderson".to_owned(),
                url: "https://www.wikidata.org/wiki/Q946745".to_owned(),
            }),
            obras: vec![
                obra(
                    "Asalto y robo de un tren",
                    Some("The Great Train Robbery"),
                    1903,
                ),
                obra("Western Girls", None, 1912),
            ],
            ..Ficha::default()
        }
    }

    #[test]
    fn se_pregunta_por_sus_obras_una_vez_y_en_privado_no() {
        let buscando = |privada: bool| {
            let mut s = State {
                busqueda: Some(Busqueda {
                    id: 1,
                    texto: "Gilbert M. Anderson".to_owned(),
                    privada,
                    ficha: Some(Arc::new(de_cine())),
                    ..Busqueda::default()
                }),
                ..State::default()
            };
            preguntar(&mut s, 1);
            s
        };
        let mut s = buscando(false);
        let suyas = ["The Great Train Robbery 1903", "Western Girls 1912"];
        let b = s.busqueda.as_ref().expect("hay búsqueda");
        assert_eq!(
            (b.de_sus_obras.as_slice(), b.vuelta.esperando),
            (&suyas.map(str::to_owned)[..], 3)
        );
        assert!(suyas.iter().all(|n| b.nombres.iter().any(|x| x == n)));
        preguntar(&mut s, 1);
        let b = s.busqueda.as_ref().expect("la misma");
        assert_eq!((b.vuelta.esperando, b.nombres.len()), (3, 2));
        let s = buscando(true);
        let b = s.busqueda.as_ref().expect("hay búsqueda");
        assert!(b.nombres.is_empty() && b.vuelta.esperando == 0);
    }
}
