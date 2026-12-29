//! Lo que se sugiere mientras se escribe en el buscador: lo que ya se ha buscado, las series que se siguen y los títulos
//! conocidos que van dentro de la app ([`undaload_sources::titulos`]). No se le pregunta a nadie: nada de lo que se
//! escribe sale del Mac.
//!
//! Comparte sitio y teclas con lo que se propone al escribir una dirección ([`crate::web_escrita`]). Intro sin haber
//! señalado ninguna busca lo escrito.

use std::sync::Arc;

use rune::{Key, KeyEvent, Mods, TextEdit};
use undaload_sources::category::Category;
use undaload_sources::rank;
use undaload_sources::titulos::{self, Titulos};

use crate::enlace::Enlace;
use crate::formato;
use crate::runtime::{self, Evento};
use crate::state::State;

/// Las que salen como mucho, y cuántas de ellas son de lo de uno.
const SALEN: usize = 6;
const DE_LO_MIO: usize = 3;

/// De dónde sale una.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum De {
    /// Se ha buscado hace poco.
    Reciente,
    /// Una serie que se sigue.
    Seguida,
    /// Una obra conocida: qué es y de cuándo.
    Conocida(Category, Option<u16>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sugerida {
    pub texto: String,
    pub de: De,
}

/// Lo que se sugiere ahora.
#[derive(Debug, Default)]
pub struct Sugerencias {
    pub lista: Vec<Sugerida>,
    /// La que está señalada con las flechas.
    pub elegida: Option<usize>,
    /// De cuál es lo que se espera: lo que llegue de otra ya no vale.
    vez: u64,
    /// Los títulos conocidos, mientras se escribe. Después se sueltan.
    titulos: Option<Arc<Titulos>>,
}

/// Lo que se ha encontrado para una de las veces.
#[derive(Debug)]
pub struct Halladas {
    vez: u64,
    lista: Vec<Sugerida>,
    titulos: Option<Arc<Titulos>>,
}

/// ¿Toca sugerir algo con esto escrito? Lo que no se busca y lo de adultos, nunca.
fn se_ofrecen(s: &State, escrito: &str) -> bool {
    // Con una letra saldría cualquier cosa, menos en chino, donde una ya es una palabra.
    let bastante = escrito.chars().count() > 1 || escrito.chars().any(|c| c > '\u{2e80}');
    bastante
        && s.web_escrita.url.is_none()
        && Enlace::leer(escrito).is_none()
        && s.categoria != Some(Category::Adult)
        && !prohibida(escrito)
}

fn prohibida(texto: &str) -> bool {
    rank::consulta_vetada(texto, None)
        || rank::pide_adultos(texto)
        || rank::es_adulto(Category::Otros, texto)
}

/// Lo que se ha buscado y lo que se sigue. En privado, o con lo suyo cerrado con Touch ID, nada.
fn lo_mio(s: &State) -> Vec<Sugerida> {
    if s.preferencias.privada || crate::candado::cerrado(s) {
        return Vec::new();
    }
    let de = |textos: &[String], de: De| -> Vec<Sugerida> {
        let suyos = textos.iter().filter(|t| !prohibida(t));
        suyos
            .map(|t| Sugerida {
                texto: t.clone(),
                de: de.clone(),
            })
            .collect()
    };
    let mut mias = de(&s.preferencias.recientes, De::Reciente);
    mias.extend(de(&s.preferencias.series, De::Seguida));
    mias
}

/// Las que casan con lo escrito: lo de uno y después lo conocido, sin repetir ninguna ni devolver lo que ya está escrito.
fn juntar(mias: Vec<Sugerida>, escrito: &str, conocidos: Option<&Titulos>) -> Vec<Sugerida> {
    let mut lista: Vec<Sugerida> = Vec::new();
    let mut dichas = vec![formato::llano(escrito)];
    let mut poner = |lista: &mut Vec<Sugerida>, una: Sugerida| {
        let llana = formato::llano(&una.texto);
        if !dichas.contains(&llana) {
            dichas.push(llana);
            lista.push(una);
        }
    };
    for una in mias {
        if lista.len() < DE_LO_MIO && titulos::casa(&una.texto, escrito) {
            poner(&mut lista, una);
        }
    }
    // Alguno puede estar ya entre los de uno.
    let conocidos = conocidos.map(|t| t.que_casan(escrito, SALEN * 2));
    for t in conocidos.into_iter().flatten() {
        if lista.len() == SALEN {
            break;
        }
        let de = De::Conocida(t.clase, t.ano);
        poner(
            &mut lista,
            Sugerida {
                texto: t.nombre,
                de,
            },
        );
    }
    lista
}

/// Ha cambiado lo escrito. Se busca aparte: leer la lista la primera vez son unas centésimas.
pub fn mirar(s: &mut State) {
    s.sugerencias.vez += 1;
    s.sugerencias.elegida = None;
    let escrito = s.consulta.text.trim().to_owned();
    if !se_ofrecen(s, &escrito) {
        s.sugerencias.lista.clear();
        return;
    }
    let (vez, titulos) = (s.sugerencias.vez, s.sugerencias.titulos.clone());
    let (mias, buzon) = (lo_mio(s), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let buscar = move || {
            let titulos = titulos.or_else(leer);
            Halladas {
                vez,
                lista: juntar(mias, &escrito, titulos.as_deref()),
                titulos,
            }
        };
        if let Ok(halladas) = tokio::task::spawn_blocking(buscar).await {
            buzon.enviar(Evento::Sugeridas(halladas));
        }
    });
}

fn leer() -> Option<Arc<Titulos>> {
    match Titulos::leer() {
        Ok(titulos) => Some(Arc::new(titulos)),
        Err(e) => {
            undaload_sistema::diario::anotar("sugerencias", e);
            None
        }
    }
}

/// Llega lo encontrado. Lo de una letra de antes no pisa a lo de ahora.
pub(crate) fn recibir(s: &mut State, halladas: Halladas) {
    if halladas.vez == s.sugerencias.vez {
        s.sugerencias.lista = halladas.lista;
        s.sugerencias.titulos = halladas.titulos;
    }
}

/// Lo mismo que [`mirar`], sin esperar: para las escenas y las pruebas.
pub(crate) fn mirar_ya(s: &mut State) {
    s.sugerencias.vez += 1;
    let escrito = s.consulta.text.trim().to_owned();
    s.sugerencias.lista = if se_ofrecen(s, &escrito) {
        juntar(lo_mio(s), &escrito, leer().as_deref())
    } else {
        Vec::new()
    };
}

/// Ya no se escribe: fuera, y con ellas los títulos que se tenían a mano.
pub fn quitar(s: &mut State) {
    s.sugerencias = Sugerencias {
        vez: s.sugerencias.vez + 1,
        ..Sugerencias::default()
    };
}

/// La que queda señalada, de `cuantas`, al pulsar ↓ o ↑. Nada si la tecla no es de esas. «Ninguna» también es una parada:
/// es lo escrito.
pub(crate) fn con_flechas(
    tecla: &Key,
    cuantas: usize,
    elegida: Option<usize>,
) -> Option<Option<usize>> {
    let paso = match tecla {
        Key::Down => 1,
        Key::Up => cuantas,
        _ => return None,
    };
    let ahora = elegida.map_or(0, |i| i + 1);
    Some(((ahora + paso) % (cuantas + 1)).checked_sub(1))
}

/// Las flechas señalan una y Escape las quita. Dice si la tecla era suya.
pub fn tecla(s: &mut State, ev: &KeyEvent) -> bool {
    let cuantas = s.sugerencias.lista.len();
    if cuantas == 0 || ev.mods != Mods::default() {
        return false;
    }
    if ev.key == Key::Escape {
        quitar(s);
        return true;
    }
    let Some(elegida) = con_flechas(&ev.key, cuantas, s.sugerencias.elegida) else {
        return false;
    };
    s.sugerencias.elegida = elegida;
    // El teclado sigue en el campo: a quien no ve la pantalla hay que decirle cuál es.
    if let Some(i) = s.sugerencias.elegida {
        let dicha = &s.sugerencias.lista[i];
        let dicha = format!("{}: {}", dicha.texto, nota(&dicha.de));
        s.anuncios.push(dicha);
    }
    true
}

/// Intro con una señalada la busca. Dice si había alguna.
pub fn aceptar(s: &mut State) -> bool {
    let Some(i) = s.sugerencias.elegida else {
        return false;
    };
    buscar(s, i);
    true
}

/// Busca una de ellas, en la categoría en la que se esté.
pub fn buscar(s: &mut State, i: usize) {
    let Some(suya) = s.sugerencias.lista.get(i) else {
        return;
    };
    s.consulta = TextEdit::new(&suya.texto);
    runtime::buscar(s);
}

/// De dónde sale, dicho en dos palabras: «Película · 1972».
pub fn nota(de: &De) -> String {
    match de {
        De::Reciente => t!("Búsqueda reciente").to_owned(),
        De::Seguida => t!("La sigues").to_owned(),
        De::Conocida(clase, ano) => {
            let clase = match clase {
                Category::Tv => t!("Serie"),
                Category::Games => t!("Juego"),
                Category::Libros => t!("Libro"),
                _ => t!("Película"),
            };
            ano.map_or_else(|| clase.to_owned(), |ano| format!("{clase} · {ano}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Busqueda, Pantalla};

    /// Con una búsqueda hecha: el buscador está arriba, y no en la portada.
    fn con(escrito: &str) -> State {
        let mut s = State {
            pantalla: Pantalla::Buscar,
            busqueda: Some(Busqueda::default()),
            consulta: TextEdit::new(escrito),
            ..State::default()
        };
        s.preferencias.recientes = vec!["El padre Brown".to_owned(), "porno".to_owned()];
        s.preferencias.series = vec!["Silo".to_owned()];
        s
    }

    fn textos(s: &mut State) -> Vec<String> {
        mirar_ya(s);
        let lista = s.sugerencias.lista.iter();
        lista.map(|una| una.texto.clone()).collect()
    }

    #[test]
    fn delante_va_lo_de_uno_y_despues_lo_conocido() {
        let mut s = con("el padr");
        let salen = textos(&mut s);
        assert_eq!(salen[..2], ["El padre Brown", "El padrino"], "{salen:?}");
        assert_eq!(salen.len(), SALEN);
        assert_eq!(nota(&s.sugerencias.lista[0].de), "Búsqueda reciente");
        assert_eq!(nota(&s.sugerencias.lista[1].de), "Película · 1972");
        // Lo que ya está escrito no se sugiere, ni una serie que se sigue sale dos veces.
        assert_eq!(textos(&mut con("sil"))[0], "Silo");
        assert!(!textos(&mut con("silo")).contains(&"Silo".to_owned()));
    }

    #[test]
    fn tambien_en_la_portada_y_nunca_con_una_letra_ni_con_una_direccion() {
        let mut portada = con("el padr");
        portada.busqueda = None;
        assert!(crate::vista::en_portada(&portada));
        assert!(textos(&mut portada).contains(&"El padrino".to_owned()));
        // Sin nada escrito, la portada está como siempre.
        portada.consulta = TextEdit::new("");
        assert!(textos(&mut portada).is_empty());
        for nada in ["e", "", "  ", "https://archive.org/details/faro"] {
            let mut s = con(nada);
            crate::web_escrita::mirar(&mut s);
            assert!(textos(&mut s).is_empty(), "{nada}");
        }
        assert!(!textos(&mut con("教")).is_empty());
    }

    #[test]
    fn ni_lo_privado_ni_lo_de_adultos() {
        let mut s = con("el padr");
        s.preferencias.privada = true;
        assert!(!textos(&mut s).contains(&"El padre Brown".to_owned()));
        assert!(textos(&mut con("porn")).is_empty());
        assert!(!textos(&mut con("po")).contains(&"porno".to_owned()));
        let mut s = con("el padr");
        s.categoria = Some(Category::Adult);
        assert!(textos(&mut s).is_empty());
    }

    #[test]
    fn con_las_flechas_se_senala_e_intro_sin_senalar_busca_lo_escrito() {
        let mut s = con("el padr");
        mirar_ya(&mut s);
        assert!(!aceptar(&mut s), "sin señalar ninguna");
        assert!(tecla(&mut s, &Key::Down.into()) && tecla(&mut s, &Key::Down.into()));
        assert_eq!(s.sugerencias.elegida, Some(1));
        assert!(aceptar(&mut s));
        assert_eq!(s.consulta.text, "El padrino");
        // Al buscar se sueltan, también la lista de títulos.
        assert!(s.sugerencias.lista.is_empty() && s.sugerencias.titulos.is_none());
        assert!(
            !tecla(&mut s, &Key::Down.into()),
            "↓ vuelve a ser de los resultados"
        );
    }

    /// La respuesta de una letra puede llegar después que la de la siguiente.
    #[test]
    fn lo_que_llega_tarde_no_pisa_a_lo_de_ahora() {
        let mut s = con("el padr");
        mirar_ya(&mut s);
        let antes = s.sugerencias.lista.clone();
        let tarde = Halladas {
            vez: s.sugerencias.vez - 1,
            lista: Vec::new(),
            titulos: None,
        };
        recibir(&mut s, tarde);
        assert_eq!(s.sugerencias.lista, antes);
    }

    /// La fecha de la lista tiene que ser la que se dice en Licencias.
    #[test]
    fn licencias_dice_de_cuando_es_la_lista() {
        let titulos = Titulos::leer().expect("va dentro de la app");
        let fichas = crate::licencias::dentro().expect("lista");
        let suya = fichas
            .iter()
            .find(|f| f.pieza.nombre == "Títulos de Wikidata");
        let suya = suya.expect("ficha de Wikidata");
        assert_eq!(suya.licencia.as_ref(), "CC0-1.0");
        assert_eq!(titulos.fecha(), Some(&*suya.pieza.version));
    }
}
