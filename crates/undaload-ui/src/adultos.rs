//! Cómo se enseña lo de adultos. Tres preguntas, y cada una se contesta en un solo sitio:
//!
//! - ¿se puede enseñar ahora? [`crate::candado::se_ensena`];
//! - ¿va con todo lo demás o solo en su sección? [`con_lo_demas`];
//! - ¿se nombra fuera de la app? [`se_dice_fuera`].
//!
//! Que algo sea de adultos se sigue sabiendo y guardando igual, se enseñe como se enseñe: de eso viven el candado,
//! lo que sale fuera y el filtro de menores.

use serde::{Deserialize, Serialize};
use undaload_sources::{Category, SourceKind, rank};

use crate::runtime;
use crate::state::State;

/// Dónde sale lo de adultos dentro de la app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Adultos {
    /// Mezclado, como una cosa más. Su sección sigue de atajo.
    ConLoDemas,
    /// En su sección, y donde la persona lo ponga.
    #[default]
    EnSuSeccion,
    /// En ningún sitio. Los archivos siguen en su carpeta.
    NoEnsenarlo,
}

impl Adultos {
    pub const TODOS: [Self; 3] = [Self::EnSuSeccion, Self::ConLoDemas, Self::NoEnsenarlo];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::ConLoDemas => t!("Con todo lo demás"),
            Self::EnSuSeccion => t!("En su sección"),
            Self::NoEnsenarlo => t!("No enseñarlo"),
        }
    }
}

/// Cómo sale ahora en la Biblioteca, con lo elegido y el candado ya mirados.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sale {
    ConLoDemas,
    /// En su sección, en los favoritos y en las colecciones: ahí lo ha puesto la persona.
    #[default]
    EnSuSitio,
    EnNingunSitio,
}

textos! { /// Lo que se contesta a quien lo pide habiendo elegido no verlo.
pub const APAGADO: &str = t!("Has elegido no enseñar lo de adultos. Se cambia en Ajustes, en «Privacidad»"); }

/// Las webs que solo tienen contenido para adultos.
pub const SUS_WEBS: [SourceKind; 0] = [];

/// ¿Ha elegido no verlo?
pub fn apagado(s: &State) -> bool {
    s.preferencias.adultos == Adultos::NoEnsenarlo
}

/// ¿Sale mezclado con lo demás? Con el candado echado, no.
pub fn con_lo_demas(s: &State) -> bool {
    s.preferencias.adultos == Adultos::ConLoDemas && !crate::candado::cerrado(s)
}

/// Cómo sale en la Biblioteca.
pub fn como_sale(s: &State) -> Sale {
    if crate::candado::tapado(s) {
        Sale::EnNingunSitio
    } else if con_lo_demas(s) {
        Sale::ConLoDemas
    } else {
        Sale::EnSuSitio
    }
}

/// ¿Se está en la Biblioteca donde lo de adultos se lee por su título?
pub fn se_lee_su_titulo(s: &State) -> bool {
    use crate::biblioteca::Sitio;
    let suyo = matches!(
        s.biblioteca.sitio,
        Sitio::Adultos | Sitio::Favoritos | Sitio::Coleccion(_)
    );
    con_lo_demas(s) || suyo && !crate::candado::tapado(s)
}

/// ¿Y en la Papelera?
pub fn se_leen_en_la_papelera(s: &State) -> bool {
    con_lo_demas(s) || s.biblioteca.con_nombres && !crate::candado::cerrado(s)
}

/// ¿Va mezclado en una búsqueda de esa categoría? Solo en «Todo»: quien elige otra ya ha dicho qué quiere. Con
/// `sin_adultos`, tampoco: es una de Undine en la que no toca.
pub fn se_mezcla(s: &State, categoria: Option<Category>, sin_adultos: bool) -> bool {
    categoria.is_none() && !sin_adultos && con_lo_demas(s)
}

/// ¿Se puede nombrar fuera de la ventana: en Spotlight, Siri, el widget, los avisos del Mac y el móvil? Es intimidad
/// de quien usa el Mac, así que lo enciende la persona, y con el candado puesto no vale aunque esté abierto.
pub fn se_dice_fuera(s: &State) -> bool {
    s.preferencias.adultos_fuera
        && !s.preferencias.con_candado
        && s.preferencias.adultos != Adultos::NoEnsenarlo
}

/// ¿Pide la persona contenido para adultos, por la categoría o con sus palabras?
pub fn lo_pide(texto: &str, categoria: Option<Category>) -> bool {
    categoria == Some(Category::Adult) || rank::pide_adultos(texto)
}

/// ¿Parece de adultos algo que nadie ha pedido así? Lo dicen su fuente, su título y lo que cuenta quien lo publica. `nombrado` es lo que
/// se ha pedido por su nombre: «Sexo en Nueva York» no lo delata si es lo que se busca.
pub(crate) fn sin_haberlo_pedido(r: &crate::state::Resultado, nombrado: &[&str]) -> bool {
    use undaload_sources::publicacion::nombre_llano;
    if r.hit.category == Category::Adult || r.hit.procedencia.adulta {
        return true;
    }
    if rank::es_adulto(r.hit.category, &r.hit.title) || rank::parece_de_un_estudio(&r.hit.title) {
        return true;
    }
    let suyas: Vec<String> = nombrado.iter().flat_map(|n| nombre_llano(n)).collect();
    let demas: Vec<String> = rank::plegar(&r.hit.title)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty() && !suyas.contains(&p.to_lowercase()))
        .map(str::to_owned)
        .collect();
    rank::insinua_adultos(&demas.join(" "))
}

/// Quita de una lista lo que nadie ha pedido así, y devuelve lo quitado. En un disco o un libro, una palabra suelta no basta.
pub(crate) fn quitar_lo_no_pedido(
    lista: &mut Vec<crate::state::Resultado>,
    nombrado: &[&str],
) -> Vec<crate::state::Resultado> {
    let suya = |r: &crate::state::Resultado| {
        if matches!(
            r.hit.category,
            Category::Movies | Category::Tv | Category::Anime | Category::Otros
        ) {
            sin_haberlo_pedido(r, nombrado)
        } else {
            r.hit.category == Category::Adult
                || r.hit.procedencia.adulta
                || rank::es_adulto(r.hit.category, &r.hit.title)
        }
    };
    let (fuera, quedan) = std::mem::take(lista).into_iter().partition(suya);
    *lista = quedan;
    fuera
}

/// ¿Vale esta búsqueda entre contenido para adultos? Ahí el filtro de menores es más estricto que buscando en todo:
/// si no lo pasa, ni se pregunta a sus webs ni se cuenta o se ofrece nada suyo.
pub fn vale_entre_lo_suyo(texto: &str) -> bool {
    !rank::consulta_vetada(texto, Some(Category::Adult))
}

/// Cambia dónde sale. Lo que ya se ve en pantalla se pone al día en el acto.
pub fn elegir(s: &mut State, cual: Adultos) {
    if s.preferencias.adultos == cual {
        return;
    }
    runtime::preferir(s, |p| p.adultos = cual);
    al_traer(s);
}

/// Ya está elegido, aquí o en la copia de otro Mac: lo que se ve pasa a ser como se ha dicho.
pub(crate) fn al_traer(s: &mut State) {
    let suya = |r: &String| rank::pide_adultos(r);
    if s.preferencias.adultos != Adultos::ConLoDemas && s.preferencias.recientes.iter().any(suya) {
        // Las recientes están siempre a la vista en el lateral.
        runtime::preferir(s, |p| p.recientes.retain(|r| !suya(r)));
    }
    if apagado(s) {
        crate::candado::recoger(s);
    }
    crate::candado::mezclar_lo_buscado(s);
    al_cambiar(s);
}

/// Lo enciende o lo apaga fuera de la app.
pub fn alternar_fuera(s: &mut State) {
    runtime::preferir(s, |p| p.adultos_fuera = !p.adultos_fuera);
}

/// Lo que depende de cómo se enseña se vuelve a calcular.
pub(crate) fn al_cambiar(s: &mut State) {
    crate::biblioteca::al_dia_con_adultos(s);
    s.biblioteca.sucia = true;
    crate::continuar::ensuciar(s);
    crate::explorar::al_dia_con_adultos(s);
    s.reagrupar();
}
