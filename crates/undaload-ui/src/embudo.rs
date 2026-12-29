//! El embudo de una búsqueda: qué pasa con cada fila desde que la fuente la manda hasta que se enseña.
//! Vive en memoria mientras dura la búsqueda y solo lleva cifras: ni lo buscado, ni títulos, ni
//! direcciones.

use std::collections::HashSet;
use std::fmt;
use std::ops::AddAssign;

use undaload_sources::SourceKind;
use undaload_sources::category::Category;
use undaload_sources::torznab::TorznabConfig;
use undaload_sources::veto::Donde;

use crate::state::{Busqueda, Resultado};

/// Las filas de una fuente, repartidas por lo que ha sido de ellas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cuenta {
    /// Las que mandó.
    pub llegaron: usize,
    /// Sin nada por donde bajarlas, o que la propia fuente da por peligrosas.
    pub ilegibles: usize,
    /// De una categoría que no es la pedida.
    pub de_otra: usize,
    /// Su título no responde a lo buscado.
    pub no_es_eso: usize,
    /// Para adultos, sin haberlo pedido.
    pub adultos: usize,
    /// Dicen que no cumplen el idioma, la calidad o el tamaño pedidos.
    pub incumplen: usize,
    /// Son el mismo archivo que otra fila.
    pub unidas: usize,
    /// Las esconde un filtro que la persona ha puesto sobre la lista.
    pub filtradas: usize,
    /// Las que se enseñan.
    pub ensenadas: usize,
    /// Las que el filtro de menores aparta al combinarlas. No se cuentan: en [`de`] es como si no hubieran llegado.
    pub vetadas: usize,
}

impl Cuenta {
    /// ¿Se sabe qué ha sido de cada una?
    pub fn cuadra(&self) -> bool {
        self.llegaron == self.partes().iter().sum::<usize>()
    }

    fn partes(&self) -> [usize; 8] {
        [
            self.ilegibles,
            self.de_otra,
            self.no_es_eso,
            self.adultos,
            self.incumplen,
            self.unidas,
            self.filtradas,
            self.ensenadas,
        ]
    }
}

impl AddAssign for Cuenta {
    fn add_assign(&mut self, otra: Self) {
        self.llegaron += otra.llegaron;
        self.ilegibles += otra.ilegibles;
        self.de_otra += otra.de_otra;
        self.no_es_eso += otra.no_es_eso;
        self.adultos += otra.adultos;
        self.incumplen += otra.incumplen;
        self.unidas += otra.unidas;
        self.filtradas += otra.filtradas;
        self.ensenadas += otra.ensenadas;
        self.vetadas += otra.vetadas;
    }
}

/// En el orden de [`Cuenta::CABECERA`].
impl fmt::Display for Cuenta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.llegaron)?;
        self.partes().iter().try_for_each(|n| write!(f, " | {n}"))
    }
}

/// Una cuenta por fuente.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Libro(Vec<(SourceKind, Cuenta)>);

impl Libro {
    /// La de una fuente, para apuntar en ella.
    pub fn de(&mut self, kind: SourceKind) -> &mut Cuenta {
        let i = match self.0.iter().position(|(k, _)| *k == kind) {
            Some(i) => i,
            None => {
                self.0.push((kind, Cuenta::default()));
                self.0.len() - 1
            }
        };
        &mut self.0[i].1
    }

    /// Una que llegó y no se va a enseñar ni a contar.
    pub fn no_llego(&mut self, kind: SourceKind) {
        let llegaron = &mut self.de(kind).llegaron;
        *llegaron = llegaron.saturating_sub(1);
    }

    /// Todas.
    pub fn cuentas(&self) -> impl Iterator<Item = &(SourceKind, Cuenta)> {
        self.0.iter()
    }

    /// Las de los dos.
    #[must_use]
    pub fn con(mut self, otro: &Self) -> Self {
        for (kind, cuenta) in &otro.0 {
            *self.de(*kind) += *cuenta;
        }
        self
    }
}

/// El embudo entero de una búsqueda.
pub fn de(b: &Busqueda) -> Libro {
    let mut libro = b.llegadas.clone().con(&b.repartidas);
    for (_, cuenta) in &mut libro.0 {
        let vetadas = std::mem::take(&mut cuenta.vetadas);
        cuenta.llegaron = cuenta.llegaron.saturating_sub(vetadas);
    }
    libro
}

/// Por dónde se sigue preguntando a una fuente.
#[derive(Clone, Debug)]
pub enum Paso {
    /// Una ruta de la fuente; `primera` es la de la primera página.
    Ruta {
        primera: String,
        ruta: String,
        numero: u32,
    },
    /// Un buscador de la persona, saltándose las que ya dio.
    Indexador {
        config: Box<TorznabConfig>,
        desde: u32,
    },
    /// Una web de la persona, por la dirección que ha dado ella para seguir. `van` son las páginas ya leídas.
    Web {
        web: Box<undaload_sources::propio::Buscador>,
        sigue: String,
        van: u32,
    },
}

/// La página siguiente de una pregunta ya hecha.
#[derive(Clone, Debug)]
pub struct Siguiente {
    pub kind: SourceKind,
    /// Lo que se le preguntó.
    pub texto: String,
    pub categoria: Option<Category>,
    pub paso: Paso,
}

/// Lo que ha dado una pregunta, recién leído.
#[derive(Debug, Default)]
pub struct Lote {
    pub resultados: Vec<Resultado>,
    /// Lo que la fuente dice que es de otra categoría.
    pub de_otra: Vec<Resultado>,
    /// Lo que se sabe del recuento: cuántas llegaron y cuántas no se pudieron leer.
    pub libro: Libro,
    pub siguientes: Vec<Siguiente>,
}

impl Lote {
    /// Sin lo que no se enseña nunca. Tampoco lo cuenta.
    #[must_use]
    pub fn sin_lo_vetado(mut self, donde: Donde) -> Self {
        let libro = &mut self.libro;
        for lista in [&mut self.resultados, &mut self.de_otra] {
            for r in lista.extract_if(.., |r| !crate::consultor::se_admite(r, donde)) {
                libro.no_llego(r.hit.source);
            }
        }
        self
    }
}

/// Lo que se apunta de un lote; las filas van aparte.
#[derive(Debug, Default)]
pub struct Llegada {
    pub libro: Libro,
    pub de_otra: Vec<Resultado>,
    pub siguientes: Vec<Siguiente>,
}

impl Busqueda {
    /// Apunta lo que ha llegado de una pregunta.
    pub fn anotar(&mut self, llegada: Llegada) {
        self.llegadas = std::mem::take(&mut self.llegadas).con(&llegada.libro);
        self.de_otra.extend(llegada.de_otra);
        self.siguientes.extend(llegada.siguientes);
    }

    /// ¿Trae `mas` algo que esa fuente no hubiera dado ya? Las hay que repiten la primera página.
    pub fn es_nuevo(&self, mas: &[Resultado]) -> bool {
        let ya: HashSet<String> = self
            .brutos
            .iter()
            .chain(&self.de_otra)
            .map(Resultado::clave)
            .collect();
        mas.iter().any(|r| !ya.contains(&r.clave()))
    }
}

#[cfg(test)]
impl Cuenta {
    pub const CABECERA: &'static str = "llegaron | no se leen | de otra categoría | \
         no es eso | adultos | no cumplen | unidas | filtradas | se enseñan";
    pub const COLUMNAS: usize = 9;
}
