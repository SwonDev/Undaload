//! Lo que se está quitando ahora mismo. En cuanto se confirma, queda apagado y sin botones, y se dice cuánto va; al
//! acabar, lo que no se ha podido vuelve a su sitio y se dice por qué. No sabe de olas: aunque no la haya, esto se ve.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rune::Tx;

use crate::errores::{Aviso, Lleva, Sujeto};
use crate::formato;
use crate::state::{State, Tono};

/// Segundos que se tarda en empezar a contar: antes, el número solo parpadearía.
const EN_CONTAR: f64 = 0.5;
/// Los que no se han podido, por su nombre; los demás se cuentan.
const NOMBRADOS: usize = 3;

/// Una de las que se van.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Una {
    /// Cómo se dice en un aviso. Lo de adultos, sin su nombre.
    nombre: String,
    bytes: u64,
}

/// Lo que se ha pedido quitar de una vez.
#[derive(Debug)]
struct Tanda {
    numero: u64,
    /// De la Biblioteca.
    ids: HashSet<i64>,
    /// De Descargas, con lo que ocupa cada una.
    descargas: HashMap<String, u64>,
    /// Los archivos de la Biblioteca, por donde estaban.
    rutas: HashMap<PathBuf, Una>,
    a_la_papelera: bool,
    van: usize,
    /// Lo que ocupan los que ya están en la Papelera.
    bytes: u64,
    /// Los que no se han podido, y por qué.
    no: Vec<(String, String)>,
    /// Ya ha contestado por todas: falta contarlo.
    acabada: bool,
    desde: Option<f64>,
}

impl Tanda {
    fn cuantas(&self) -> usize {
        self.ids.len() + self.descargas.len()
    }
}

/// Lo que ha quedado de una tanda.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Quedan {
    pub cuantas: usize,
    pub a_la_papelera: bool,
    pub bytes: u64,
    pub no: Vec<(String, String)>,
    /// Cómo se llaman los que ya no estaban en su carpeta. No cuentan en `cuantas`.
    pub faltan: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Yendose {
    /// Lo que ya no estaba en su carpeta al tirar cada tanda, mientras se ofrezca quitarlo de la Biblioteca.
    perdidos: HashMap<u64, Vec<i64>>,
    tandas: Vec<Tanda>,
    siguiente: u64,
    /// Lo que ya se ha ido, mientras su lista aún lo tenga. De una descarga, hasta cuándo se le espera a su motor.
    idos: HashSet<i64>,
    idas: HashMap<String, Option<f64>>,
    /// Se ha pasado de [`EN_CONTAR`]: se dice por cuántas va.
    se_cuenta: bool,
}

impl Yendose {
    /// ¿Se va, o se acaba de ir, todo eso de la Biblioteca?
    pub(crate) fn se_van(&self, ids: &[i64]) -> bool {
        let va =
            |id: &i64| self.idos.contains(id) || self.tandas.iter().any(|t| t.ids.contains(id));
        self.hay_algo() && !ids.is_empty() && ids.iter().all(va)
    }

    /// Lo mismo, de una descarga.
    pub(crate) fn se_va(&self, id: &str) -> bool {
        self.idas.contains_key(id) || self.tandas.iter().any(|t| t.descargas.contains_key(id))
    }

    /// Ya no está, aunque su motor aún no se haya enterado.
    pub(crate) fn se_fue(&self, id: &str) -> bool {
        self.idas.contains_key(id)
    }

    /// Hay descargas que ya no están y que un motor sigue dando.
    pub(crate) fn esconde_filas(&self) -> bool {
        !self.idas.is_empty()
    }

    fn hay_algo(&self) -> bool {
        !self.tandas.is_empty() || !self.idos.is_empty()
    }

    /// Se está tirando algo de la Biblioteca.
    pub(crate) fn de_la_biblioteca(&self) -> bool {
        self.tandas.iter().any(|t| !t.ids.is_empty())
    }

    /// Hay algo de camino a la Papelera que aún no se puede deshacer.
    pub(crate) fn va_a_la_papelera(&self) -> bool {
        self.tandas.iter().any(|t| t.a_la_papelera && !t.acabada)
    }

    /// «Moviendo 7 a la Papelera…», y por cuántos va si tarda. Donde sale el aviso de que ya está.
    pub(crate) fn aviso(&self) -> Option<Aviso> {
        let total: usize = self.tandas.iter().map(Tanda::cuantas).sum();
        if total == 0 {
            return None;
        }
        let cuantas = formato::cantidad(total as u64);
        let texto = if self.tandas.iter().all(|t| t.a_la_papelera) {
            tf!("Moviendo {cuantas} a la Papelera…")
        } else {
            tf!("Quitando {cuantas} de la lista…")
        };
        let van: usize = self.tandas.iter().map(|t| t.van).sum();
        let detalle = if self.se_cuenta && total > 1 {
            tf!("Van {} de {cuantas}", formato::cantidad(van as u64))
        } else {
            String::new()
        };
        Some(Aviso {
            texto,
            detalle,
            tono: Tono::Bien,
            hasta: None,
            lleva: None,
        })
    }

    fn empezar(&mut self, tanda: Tanda) -> u64 {
        self.siguiente += 1;
        if self.tandas.is_empty() {
            self.se_cuenta = false;
        }
        self.tandas.push(Tanda {
            numero: self.siguiente,
            ..tanda
        });
        self.siguiente
    }

    fn tanda(&mut self, numero: u64) -> Option<&mut Tanda> {
        self.tandas.iter_mut().find(|t| t.numero == numero)
    }

    /// Un archivo de la Biblioteca está en la Papelera. Lo que se va con él no se cuenta.
    pub(crate) fn va_un_archivo(&mut self, numero: u64, ruta: &Path) {
        if let Some(tanda) = self.tanda(numero)
            && let Some(una) = tanda.rutas.get(ruta)
        {
            tanda.van += 1;
            tanda.bytes += una.bytes;
        }
    }

    /// Ha contestado por todas las suyas.
    pub(crate) fn ha_contestado(&mut self, numero: u64) {
        if let Some(tanda) = self.tanda(numero) {
            tanda.acabada = true;
        }
    }

    /// La de Descargas de la que se han ido `idas`, que ya ha contestado por todas: lo que no se ha ido deja de estar
    /// apagado. Dos seguidas pueden acabar a la vez y contarse al revés.
    pub(crate) fn recoger(&mut self, idas: &[String]) -> Quedan {
        let es = |t: &Tanda| match idas.first() {
            Some(id) => t.descargas.contains_key(id),
            None => t.van == 0,
        };
        let cual = self.tandas.iter().position(|t| t.acabada && es(t));
        cual.map_or_else(Quedan::default, |i| self.sacar(i))
    }

    /// Acaba una de la Biblioteca. `idos`, los que ya no están; `no`, los que siguen y por qué.
    pub(crate) fn acabar_en_la_biblioteca(
        &mut self,
        numero: u64,
        idos: &[i64],
        no: &[(PathBuf, String)],
        faltan: &[PathBuf],
    ) -> Quedan {
        let Some(i) = self.tandas.iter().position(|t| t.numero == numero) else {
            return Quedan::default();
        };
        let tanda = &mut self.tandas[i];
        for (ruta, motivo) in no {
            let suya = tanda.rutas.get(ruta).map(|u| u.nombre.clone());
            let nombre = suya.unwrap_or_else(|| {
                let archivo = ruta.file_name().unwrap_or_default();
                tf!("«{}»", archivo.to_string_lossy())
            });
            tanda.no.push((nombre, motivo.clone()));
        }
        // Lo que venía con la obra y ya no está no hace falta contarlo: se iba a ir con ella.
        let suyos = faltan.iter().filter_map(|ruta| tanda.rutas.get(ruta));
        let faltan: Vec<String> = suyos.map(|u| u.nombre.clone()).collect();
        self.idos.extend(idos);
        let queda = self.sacar(i);
        Quedan {
            cuantas: queda.cuantas.saturating_sub(faltan.len()),
            faltan,
            ..queda
        }
    }

    /// Los que ya no estaban al tirar esa tanda. Se dicen una vez.
    pub(crate) fn perdidos(&mut self, numero: u64) -> Vec<i64> {
        self.perdidos.remove(&numero).unwrap_or_default()
    }

    fn sacar(&mut self, i: usize) -> Quedan {
        let t = self.tandas.remove(i);
        Quedan {
            cuantas: t.cuantas(),
            a_la_papelera: t.a_la_papelera,
            bytes: t.bytes,
            no: t.no,
            faltan: Vec::new(),
        }
    }

    /// Se ha pedido deshacer: lo que vuelve ya no está apagado.
    pub(crate) fn vuelven(&mut self) {
        self.idos.clear();
        self.idas.clear();
    }
}

/// Se ha confirmado que esos de la Biblioteca van a la Papelera. Da el número con el que se cuenta lo que pasa.
pub(crate) fn de_la_biblioteca(s: &mut State, ids: &[i64]) -> u64 {
    let rutas = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .map(|f| {
            let una = Una {
                nombre: crate::biblioteca::acciones::nombrado(f),
                bytes: f.e.tamano,
            };
            (f.e.ruta.clone(), una)
        })
        .collect();
    s.yendose.empezar(Tanda {
        numero: 0,
        ids: ids.iter().copied().collect(),
        descargas: HashMap::new(),
        rutas,
        a_la_papelera: true,
        van: 0,
        bytes: 0,
        no: Vec::new(),
        acabada: false,
        desde: None,
    })
}

/// Una descarga ya no está, o no se ha podido con ella. `tirada` es que sus archivos están en la Papelera.
pub(crate) fn va_una(s: &mut State, numero: u64, id: &str, fin: Result<bool, String>) {
    let motivo = match fin {
        Ok(tirada) => {
            crate::lista::sujetar_la_quitada(s, id);
            if let Some(tanda) = s.yendose.tanda(numero) {
                tanda.van += 1;
                tanda.bytes += tanda.descargas.get(id).filter(|_| tirada).unwrap_or(&0);
                s.yendose.idas.insert(id.to_owned(), None);
            }
            return;
        }
        Err(motivo) => motivo,
    };
    // Sigue en la lista: su nombre se lee ahora, y no el de todas al empezar.
    let nombre = match s.fila_por_id(id) {
        Some(f) if crate::continuar::es_adulta_la_fila(s, &f) => t!("algo de Adultos").to_owned(),
        Some(f) => tf!("«{}»", f.titulo()),
        None => "una".to_owned(),
    };
    if let Some(tanda) = s.yendose.tanda(numero) {
        tanda.no.push((nombre, motivo));
    }
}

/// Lo mismo que [`de_la_biblioteca`], de esas descargas: su número y lo que ocupa cada una.
pub(crate) fn de_descargas(
    s: &mut State,
    suyas: impl IntoIterator<Item = (String, u64)>,
    a_la_papelera: bool,
) -> u64 {
    s.yendose.empezar(Tanda {
        numero: 0,
        ids: HashSet::new(),
        descargas: suyas.into_iter().collect(),
        rutas: HashMap::new(),
        a_la_papelera,
        van: 0,
        bytes: 0,
        no: Vec::new(),
        acabada: false,
        desde: None,
    })
}

/// «Ocupan 3,5 GB hasta que la vacíes»: tirarlo no libera nada todavía.
pub(crate) fn lo_que_ocupa(cuantas: usize, bytes: u64) -> String {
    match (cuantas, bytes) {
        (_, 0) => String::new(),
        (1, b) => tf!("Ocupa {} hasta que la vacíes", formato::tamano(b)),
        (_, b) => tf!("Ocupan {} hasta que la vacíes", formato::tamano(b)),
    }
}

/// Cuenta que con algunas no se ha podido: cuáles son y por qué. Las demás ya no están, y si han ido a la Papelera se
/// ofrece devolverlas.
pub(crate) fn contar_las_que_no(s: &mut State, q: &Quedan, se_deshace: bool) {
    let idas = q.cuantas.saturating_sub(q.no.len());
    let n = |n: usize| formato::cantidad(n as u64);
    let texto = match (idas, q.a_la_papelera) {
        (0, true) if q.cuantas == 1 => t!("No se ha podido mover a la Papelera").to_owned(),
        (0, true) => t!("No se ha movido nada a la Papelera").to_owned(),
        (0, false) => t!("No se ha podido quitar de la lista").to_owned(),
        (_, true) => tf!("{} de {} en la Papelera", n(idas), n(q.cuantas)),
        (_, false) => tf!("{} de {} fuera de la lista", n(idas), n(q.cuantas)),
    };
    let mut detalle: Vec<String> =
        q.no.iter()
            .take(NOMBRADOS)
            .map(|(nombre, motivo)| {
                let motivo = formato::minuscula(motivo);
                tf!("Sigue en su sitio {nombre}: {motivo}")
            })
            .collect();
    if q.no.len() > NOMBRADOS {
        detalle.push(tf!("Y {} más", n(q.no.len() - NOMBRADOS)));
    }
    s.poner_aviso(Aviso {
        texto,
        detalle: detalle.join("\n"),
        tono: Tono::Mal(Sujeto::LaApp),
        hasta: None,
        lleva: se_deshace.then_some(Lleva::Deshacer),
    });
}

/// Cuenta que algunos ya no estaban en su carpeta: no hay nada que mover, y se ofrece quitarlos de la Biblioteca.
pub(crate) fn contar_los_que_faltan(s: &mut State, numero: u64, q: &Quedan, ids: Vec<i64>) {
    let (texto, mut detalle) = match q.faltan.as_slice() {
        [] => return,
        [nombre] => (
            formato::mayuscula(&tf!("{nombre} ya no está en su carpeta")),
            t!("Se ha borrado o cambiado de sitio fuera de Undaload").to_owned(),
        ),
        varios => {
            let n = formato::cantidad(varios.len() as u64);
            let nombrados = varios.iter().take(NOMBRADOS).cloned();
            (
                tf!("{n} archivos ya no están en su carpeta"),
                nombrados.collect::<Vec<_>>().join("\n"),
            )
        }
    };
    if q.faltan.len() > NOMBRADOS {
        let n = formato::cantidad((q.faltan.len() - NOMBRADOS) as u64);
        detalle.push('\n');
        detalle.push_str(&tf!("Y {} más", n));
    }
    s.yendose.perdidos.insert(numero, ids);
    s.poner_aviso(Aviso {
        texto,
        detalle,
        tono: Tono::Mal(Sujeto::LaApp),
        hasta: None,
        lleva: Some(Lleva::Olvidar(numero)),
    });
}

/// Pasa el tiempo. Dice si cambia lo que se ve.
pub(crate) fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    /// Lo que se le da al motor para dejar de contar una que ya se ha quitado.
    const SE_ENTERA: f64 = 5.0;
    let mut cambia = false;
    let y = &mut s.yendose;
    if !y.tandas.is_empty() && !y.se_cuenta {
        let desde = |t: &mut Tanda| *t.desde.get_or_insert(ahora);
        let primera = y.tandas.iter_mut().map(desde).fold(f64::MAX, f64::min);
        let falta = primera + EN_CONTAR - ahora;
        y.se_cuenta = falta <= 0.0;
        cambia |= y.se_cuenta;
        if !y.se_cuenta {
            tx.wake_after(Duration::from_secs_f64(falta));
        }
    }
    if !y.idos.is_empty() {
        let (biblioteca, tsunami) = (&s.biblioteca, &s.tsunami);
        let sigue = |id: &i64| {
            biblioteca.ficha(*id).is_some_and(|f| f.e.tirado == 0)
                || tsunami.se_lleva(&[*id]).is_some()
        };
        y.idos.retain(sigue);
    }
    if !y.idas.is_empty() {
        let vivas: HashSet<&str> = s
            .transferencias
            .iter()
            .map(|t| t.infohash.as_str())
            .chain(s.registro.iter().map(|d| d.infohash.as_str()))
            .collect();
        let tsunami = &s.tsunami;
        let antes = y.idas.len();
        y.idas.retain(|id, hasta| {
            let hasta = *hasta.get_or_insert(ahora + SE_ENTERA);
            tsunami.retiene_la_fila(id) || vivas.contains(id.as_str()) && ahora < hasta
        });
        cambia |= y.idas.len() != antes;
        if !y.idas.is_empty() {
            tx.wake_after(Duration::from_secs_f64(SE_ENTERA));
        }
    }
    cambia
}

#[cfg(test)]
#[path = "yendose/pruebas.rs"]
mod pruebas;
