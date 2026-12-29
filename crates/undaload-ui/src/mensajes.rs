//! Los mensajes de la conversación abierta. Saben desde cuál han cambiado: así guardarla cuesta lo que se ha
//! dicho desde la última vez, y no la conversación entera.

use std::ops::{Deref, Index, IndexMut};
use std::slice::SliceIndex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::state::Mensaje;

/// La lista. Se lee como cualquier otra; se cambia por aquí.
#[derive(Debug)]
pub struct Mensajes {
    lista: Vec<Mensaje>,
    /// El primero que ha cambiado desde que se guardó.
    tocado: Option<usize>,
    /// Distingue esta conversación de otra que se abra después.
    vuelta: u64,
}

fn otra_vuelta() -> u64 {
    static SIGUIENTE: AtomicU64 = AtomicU64::new(1);
    SIGUIENTE.fetch_add(1, Ordering::Relaxed)
}

impl Default for Mensajes {
    fn default() -> Self {
        Self::guardados(Vec::new())
    }
}

impl From<Vec<Mensaje>> for Mensajes {
    fn from(lista: Vec<Mensaje>) -> Self {
        Self {
            tocado: (!lista.is_empty()).then_some(0),
            ..Self::guardados(lista)
        }
    }
}

impl Mensajes {
    /// Los de una conversación que ya está en el disco.
    pub(crate) fn guardados(lista: Vec<Mensaje>) -> Self {
        Self {
            lista,
            tocado: None,
            vuelta: otra_vuelta(),
        }
    }

    pub fn push(&mut self, m: Mensaje) {
        self.tocar(self.lista.len());
        self.lista.push(m);
    }

    /// Lo pone justo detrás del mensaje `i`, y dice dónde ha quedado. Los de después se corren un sitio.
    pub(crate) fn poner_tras(&mut self, i: usize, m: Mensaje) -> usize {
        let donde = (i + 1).min(self.lista.len());
        self.tocar(donde);
        self.lista.insert(donde, m);
        donde
    }

    /// Deja solo los `n` primeros.
    pub fn truncate(&mut self, n: usize) {
        if n < self.lista.len() {
            self.tocar(n);
            self.lista.truncate(n);
        }
    }

    /// Empieza otra.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut Mensaje> {
        if i < self.lista.len() {
            self.tocar(i);
        }
        self.lista.get_mut(i)
    }

    pub fn last_mut(&mut self) -> Option<&mut Mensaje> {
        self.get_mut(self.lista.len().wrapping_sub(1))
    }

    /// Cambia uno sin contarlo como cambiado: es algo que ya está guardado de otra manera.
    pub(crate) fn sin_tocar(&mut self, i: usize) -> Option<&mut Mensaje> {
        self.lista.get_mut(i)
    }

    /// Ha cambiado algo de lo que se cuenta en el mensaje `i`.
    pub(crate) fn tocar(&mut self, i: usize) {
        self.tocado = Some(self.tocado.map_or(i, |antes| antes.min(i)));
    }

    /// Desde cuál hay que guardar.
    pub(crate) fn tocado(&self) -> Option<usize> {
        self.tocado
    }

    /// Ya está guardada entera.
    pub(crate) fn al_dia(&mut self) {
        self.tocado = None;
    }

    /// Con qué se distingue de otra conversación.
    pub fn vuelta(&self) -> u64 {
        self.vuelta
    }
}

impl Deref for Mensajes {
    type Target = [Mensaje];

    fn deref(&self) -> &[Mensaje] {
        &self.lista
    }
}

impl<I: SliceIndex<[Mensaje]>> Index<I> for Mensajes {
    type Output = I::Output;

    fn index(&self, i: I) -> &I::Output {
        &self.lista[i]
    }
}

impl IndexMut<usize> for Mensajes {
    fn index_mut(&mut self, i: usize) -> &mut Mensaje {
        self.get_mut(i).expect("un mensaje de la conversación")
    }
}

impl<'a> IntoIterator for &'a Mensajes {
    type Item = &'a Mensaje;
    type IntoIter = std::slice::Iter<'a, Mensaje>;

    fn into_iter(self) -> Self::IntoIter {
        self.lista.iter()
    }
}
