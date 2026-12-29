//! Qué se baja de una lista o un canal: todo de entrada, y se quita lo que no se quiera. Se puede buscar en
//! los títulos, y marcar o quitar de golpe lo que se ve.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rune::TextEdit;
use undaload_engines::directa::nombre_de_obra;
use undaload_engines::video::{DeLista, Lista};

use crate::formato;
use crate::paginas::{Pagina, QueHay};
use crate::state::State;

/// Con menos que estos no hace falta buscar entre ellos.
pub const SE_BUSCA_DESDE: usize = 15;

/// Lo elegido de una lista, por su puesto.
#[derive(Clone, Debug, Default)]
pub struct Eleccion {
    /// Los que la persona ha quitado.
    fuera: HashSet<usize>,
    /// Lo que se busca en los títulos.
    pub filtro: TextEdit,
    /// La parte del canal que se mira; sin ella, todas.
    pub seccion: Option<String>,
}

/// En qué está la casilla de todos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Todos {
    Ninguno,
    Algunos,
    Todos,
}

impl Eleccion {
    /// Los puestos de los que se ven con lo que se busca.
    #[must_use]
    pub fn a_la_vista(&self, lista: &Lista) -> Vec<usize> {
        let buscado = formato::llano(self.filtro.text.trim());
        let palabras: Vec<&str> = buscado.split_whitespace().collect();
        lista
            .elementos
            .iter()
            .enumerate()
            .filter(|(_, e)| self.seccion.is_none() || e.seccion == self.seccion)
            .filter(|(_, e)| {
                palabras.is_empty() || {
                    let titulo = formato::llano(&e.titulo);
                    palabras.iter().all(|p| titulo.contains(p))
                }
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// ¿Se bajará el de este puesto?
    #[must_use]
    pub fn marcado(&self, lista: &Lista, i: usize) -> bool {
        // Lo que no se ve por la parte elegida no se baja: elegir «Shorts» es querer los Shorts.
        lista.elementos.get(i).is_some_and(|e| {
            !e.cerrado
                && !self.fuera.contains(&i)
                && (self.seccion.is_none() || e.seccion == self.seccion)
        })
    }

    fn poner(&mut self, i: usize, dentro: bool) {
        if dentro {
            self.fuera.remove(&i);
        } else {
            self.fuera.insert(i);
        }
    }

    /// Cómo están los que se ven.
    #[must_use]
    pub fn todos(&self, lista: &Lista) -> Todos {
        let (mut dentro, mut fuera) = (false, false);
        for i in self.a_la_vista(lista) {
            if lista.elementos[i].cerrado {
                continue;
            }
            if self.marcado(lista, i) {
                dentro = true;
            } else {
                fuera = true;
            }
        }
        match (dentro, fuera) {
            (true, false) => Todos::Todos,
            (true, true) => Todos::Algunos,
            _ => Todos::Ninguno,
        }
    }

    /// Los que se bajarán, por su puesto.
    #[must_use]
    pub fn elegidos(&self, lista: &Lista) -> Vec<usize> {
        (0..lista.elementos.len())
            .filter(|i| self.marcado(lista, *i))
            .collect()
    }

    /// Lo que se le pide al motor.
    #[must_use]
    pub fn pedido(&self, lista: &Lista) -> DeLista {
        DeLista {
            elegidos: self
                .elegidos(lista)
                .into_iter()
                .map(|i| (i + 1, lista.elementos[i].clone()))
                .collect(),
            total: lista.elementos.len(),
            // En un canal el primero es el más nuevo: mañana sería el segundo. Y las imágenes, casi siempre igual.
            numerar: !lista.canal && !lista.imagenes && !lista.archivos_directos,
        }
    }
}

/// Las partes de un canal, por orden: «Vídeos», «Directos», «Shorts». Ninguna si no está partido.
#[must_use]
pub fn secciones(lista: &Lista) -> Vec<String> {
    let mut partes: Vec<String> = Vec::new();
    for e in &lista.elementos {
        if let Some(seccion) = &e.seccion
            && !partes.contains(seccion)
        {
            partes.push(seccion.clone());
        }
    }
    if partes.len() < 2 {
        partes.clear();
    }
    partes
}

/// Cómo se llama una parte de un canal: de «Blender - Videos», «Vídeos».
#[must_use]
pub fn nombre_de_seccion(seccion: &str) -> String {
    let suyo = seccion.rsplit(" - ").next().unwrap_or(seccion);
    match suyo {
        "Videos" => t!("Vídeos").to_owned(),
        "Live" => t!("Directos"; "de un canal").to_owned(),
        "Playlists" => t!("Listas").to_owned(),
        otra => otra.to_owned(),
    }
}

/// La carpeta de una lista, dentro de la que se use.
#[must_use]
pub fn carpeta(dentro_de: &Path, lista: &Lista) -> PathBuf {
    dentro_de.join(nombre_de_obra(&lista.titulo))
}

fn abierta(s: &mut State) -> Option<(&mut Eleccion, &Lista)> {
    let Pagina { que, eleccion, .. } = s.pagina.as_mut()?;
    match que {
        Some(Ok(QueHay::Lista(lista))) => Some((eleccion, lista)),
        _ => None,
    }
}

/// Marca o quita uno.
pub fn alternar(s: &mut State, i: usize) {
    if let Some((eleccion, lista)) = abierta(s)
        && lista.elementos.get(i).is_some_and(|e| !e.cerrado)
    {
        let dentro = !eleccion.marcado(lista, i);
        eleccion.poner(i, dentro);
    }
}

/// Marca todos los que se ven; si ya lo están, los quita.
pub fn alternar_todos(s: &mut State) {
    if let Some((eleccion, lista)) = abierta(s) {
        let dentro = eleccion.todos(lista) != Todos::Todos;
        for i in eleccion.a_la_vista(lista) {
            eleccion.poner(i, dentro);
        }
    }
}

/// Mira solo una parte del canal, o todas.
pub fn elegir_seccion(s: &mut State, seccion: Option<String>) {
    if let Some((eleccion, _)) = abierta(s) {
        eleccion.seccion = seccion;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_engines::video::ElementoLista;

    fn canal() -> Lista {
        let de = |titulo: &str, seccion: &str, cerrado| ElementoLista {
            url: format!("https://v.example/{titulo}"),
            titulo: titulo.to_owned(),
            seccion: Some(seccion.to_owned()),
            cerrado,
            ..ElementoLista::default()
        };
        Lista {
            titulo: "Blender: oficial".into(),
            canal: true,
            elementos: vec![
                de("Charla BCON26", "Blender - Videos", false),
                de("Novedades", "Blender - Videos", false),
                de("[Private video]", "Blender - Videos", true),
                de("Un corto", "Blender - Shorts", false),
            ],
            ..Lista::default()
        }
    }

    #[test]
    fn de_entrada_van_todos_y_la_casilla_actua_sobre_lo_que_se_ve() {
        let lista = canal();
        let mut s = State {
            pagina: Some(Pagina::nueva(
                "u".into(),
                Some(Ok(QueHay::Lista(lista.clone()))),
            )),
            ..State::default()
        };
        let elegidos = |s: &State| s.pagina.as_ref().unwrap().eleccion.elegidos(&lista);
        assert_eq!(elegidos(&s), [0, 1, 3], "el privado no se puede bajar");
        // Buscando «bcon» solo se ve uno: la casilla quita ese y deja los demás.
        s.pagina.as_mut().unwrap().eleccion.filtro = TextEdit::new("bcon26");
        alternar_todos(&mut s);
        assert_eq!(elegidos(&s), [1, 3]);
        let e = &s.pagina.as_ref().unwrap().eleccion;
        assert_eq!(e.todos(&lista), Todos::Ninguno);
        s.pagina.as_mut().unwrap().eleccion.filtro = TextEdit::default();
        let e = &s.pagina.as_ref().unwrap().eleccion;
        assert_eq!(e.todos(&lista), Todos::Algunos);
        alternar_todos(&mut s);
        assert_eq!(elegidos(&s), [0, 1, 3]);
        alternar(&mut s, 2);
        assert_eq!(elegidos(&s), [0, 1, 3]);
    }

    #[test]
    fn elegir_una_parte_del_canal_deja_fuera_las_demas() {
        let lista = canal();
        assert_eq!(
            secciones(&lista)
                .iter()
                .map(|x| nombre_de_seccion(x))
                .collect::<Vec<_>>(),
            ["Vídeos", "Shorts"]
        );
        let e = Eleccion {
            seccion: Some("Blender - Shorts".into()),
            ..Eleccion::default()
        };
        let pedido = e.pedido(&lista);
        assert_eq!(pedido.elegidos.len(), 1);
        assert_eq!((pedido.elegidos[0].0, pedido.numerar), (4, false));
        assert_eq!(
            carpeta(Path::new("/v"), &lista),
            Path::new("/v").join("Blender - oficial")
        );
    }
}
