//! La lista de Descargas, hecha una vez y guardada hasta que cambia algo de lo que depende.
//!
//! Con mil descargas, juntarlas, ordenarlas y repartirlas cuesta más que pintarlas. De qué depende cada parte se dice
//! aquí y en ningún otro sitio: las filas, de [`Origen`]; cómo se reparten, de [`Segun`]. Se compara lo de ahora con
//! lo de entonces, así que quien cambia algo no tiene que avisar.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use rune::Tx;
use serde::{Deserialize, Serialize};

use undaload_engines::Transferencia;
use undaload_engines::manager::EnDisco;
use undaload_engines::musica::Cancion;
use undaload_engines::store::Descarga;

use crate::candado;
use crate::formato;
use crate::reloj::Reloj;
use crate::reproduccion;
use crate::state::{Fila, Grupo, Pantalla, State};
use crate::vista::descargas::Reparto;

/// Por qué se ordena.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orden {
    /// En marcha, paradas y terminadas, cada grupo con su título: como siempre.
    #[default]
    Estado,
    Nombre,
    Tamano,
    Velocidad,
    /// Lo último, primero.
    Fecha,
}

impl Orden {
    pub const TODOS: [Self; 5] = [
        Self::Estado,
        Self::Nombre,
        Self::Tamano,
        Self::Velocidad,
        Self::Fecha,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Estado => t!("Estado"),
            Self::Nombre => t!("Nombre"),
            Self::Tamano => t!("Tamaño"),
            Self::Velocidad => t!("Velocidad"),
            Self::Fecha => t!("Fecha"),
        }
    }
}

/// Cómo quiere la persona su lista de Descargas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gustos {
    pub orden: Orden,
    pub al_reves: bool,
    /// Una línea por descarga, con sus datos en columnas.
    pub en_columnas: bool,
}

/// Cambia cómo se ve. Con todas las filas cambiando de sitio a la vez, unas pasarían por encima de otras.
pub(crate) fn gustar(s: &mut State, cambio: impl FnOnce(&mut Gustos), tx: &mut Tx) {
    crate::runtime::preferir(s, |p| cambio(&mut p.lista_descargas));
    tx.instant();
}

/// Ordena por eso; si ya lo estaba, al revés.
pub(crate) fn ordenar_por(s: &mut State, orden: Orden, tx: &mut Tx) {
    gustar(
        s,
        |g| {
            g.al_reves = g.orden == orden && !g.al_reves && orden != Orden::Estado;
            g.orden = orden;
        },
        tx,
    );
}

/// Lo ya hecho, con lo que se miró para hacerlo.
#[derive(Default)]
pub struct Lista {
    filas: RefCell<Option<(Origen, Rc<[Fila]>)>>,
    reparto: RefCell<Option<(Segun, Rc<Reparto>)>>,
    /// La que tiene el puntero encima.
    encima: Option<String>,
    /// Cuándo se movió por última vez sobre ella.
    movido: f64,
    /// La que se ha pausado, seguido o quitado con el puntero encima.
    quieta: Option<Quieta>,
    /// En el ancho de ahora caben columnas: donde no, elegirlas no cambiaría nada y no se ofrecen.
    pub(crate) caben_columnas: std::cell::Cell<bool>,
}

/// Una fila que se queda donde estaba: bajo el puntero quedaría el botón de otra, y una segunda pulsación la pararía.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Quieta {
    pub id: String,
    puesto: Puesto,
    /// Si se ha quitado, cómo era: su motor ya no la da.
    quitada: Option<Fila>,
}

impl Quieta {
    /// Dónde va `f`, si es la que se queda. Una que mientras tanto ha terminado sí va con las suyas.
    pub(crate) fn puesto_de(&self, f: &Fila) -> Option<Puesto> {
        let sigue = self.quitada.is_some() || Grupo::de(f) != Grupo::Terminadas;
        (self.id == f.id && sigue).then_some(self.puesto)
    }
}

/// Segundos que se queda si el puntero no se mueve de encima.
const SIN_MOVERLO: f64 = 2.0;

/// Dónde estaba una fila: en qué grupo, y cuántas tenía delante en él.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Puesto {
    pub grupo: Grupo,
    pub delante: usize,
}

/// Todo lo que miran las filas.
struct Origen {
    transferencias: Vec<Transferencia>,
    registro: Vec<Descarga>,
    puestos: HashSet<String>,
    proyectos: BTreeMap<String, String>,
    terminaron: HashMap<String, i64>,
    cola: Vec<String>,
    esperan_turno: HashSet<String>,
    /// Cómo dice llamarse cada canción, y dónde está la de cada archivo.
    canciones: Vec<Arc<Cancion>>,
    indice: Rc<crate::musica::Indice>,
    titulos: BTreeMap<String, String>,
    tarjetas: BTreeMap<String, String>,
    /// Cómo se llama por dentro cada libro.
    libros: Arc<HashMap<std::path::PathBuf, String>>,
}

impl Origen {
    fn de(s: &State) -> Self {
        Self {
            transferencias: s.transferencias.clone(),
            registro: s.registro.clone(),
            puestos: s.puestos.clone(),
            proyectos: s.preferencias.proyectos.clone(),
            terminaron: s.terminaron.clone(),
            cola: s.cola.clone(),
            esperan_turno: s.esperan_turno.clone(),
            canciones: s.musica.fichas.clone(),
            indice: Rc::clone(&s.musica.indice),
            titulos: s.preferencias.titulos.clone(),
            tarjetas: s.preferencias.tarjetas.clone(),
            libros: Arc::clone(s.biblioteca.libros()),
        }
    }

    fn sigue(&self, s: &State) -> bool {
        let suyas = &s.musica.fichas;
        self.transferencias == s.transferencias
            && self.registro == s.registro
            && self.cola == s.cola
            && self.esperan_turno == s.esperan_turno
            && self.puestos == s.puestos
            && self.proyectos == s.preferencias.proyectos
            && self.terminaron == s.terminaron
            && Rc::ptr_eq(&self.indice, &s.musica.indice)
            && self.titulos == s.preferencias.titulos
            && self.tarjetas == s.preferencias.tarjetas
            && (Arc::ptr_eq(&self.libros, s.biblioteca.libros())
                || self.libros == *s.biblioteca.libros())
            && self.canciones.len() == suyas.len()
            // Quien cambia una canción guardada aquí se lleva una copia: la misma es que está igual.
            && self.canciones.iter().zip(suyas).all(|(a, b)| Arc::ptr_eq(a, b))
    }
}

/// Todo lo que mira el reparto.
pub(crate) struct Segun {
    filas: Rc<[Fila]>,
    /// Si lo de adultos no se enseña, lo que consta de cada fila.
    consta: Option<Vec<candado::Consta>>,
    /// Las que se pueden enseñar.
    pub visibles: Rc<[Fila]>,
    /// Lo que se busca en la lista, ya llano.
    pub buscado: String,
    /// Las que el motor aún no ha aceptado, por su clave, y si han fallado.
    pub altas: Vec<(String, Entrando)>,
    /// Las que la persona comparte.
    pub propias: HashSet<String>,
    /// Las que no están en su carpeta.
    pub faltan: HashSet<String>,
    /// Las marcadas por malware.
    pub malware: HashSet<String>,
    /// El grupo que se ha elegido ver.
    pub grupo: Option<Grupo>,
    /// Si se ha elegido ver solo las que tienen archivos que faltan.
    pub solo_faltan: bool,
    /// Y si solo se quieren las que tienen un error.
    pub solo_con_error: bool,
    /// La que se queda donde estaba.
    pub quieta: Option<Quieta>,
    /// Por qué se ordena, y si al revés.
    pub orden: (Orden, bool),
    /// Cuándo terminó cada una, si se ordena por eso.
    pub terminaron: HashMap<String, i64>,
    /// Cómo estaban, si se ordena por velocidad: de un segundo a otro cambian poco.
    pub antes: Option<Vec<String>>,
    /// Con el puntero en la lista ninguna cambia de sitio porque corra más que otra.
    pub sin_mover: bool,
}

/// Por qué se ordena ahora.
fn orden_de(s: &State) -> (Orden, bool) {
    let g = &s.preferencias.lista_descargas;
    (g.orden, g.al_reves)
}

impl Segun {
    fn de(s: &State, filas: Rc<[Fila]>) -> Self {
        let cerrado = candado::tapado(s);
        let faltan = faltan(s);
        let malware = malware(s, &filas);
        Self {
            consta: cerrado.then(|| filas.iter().map(|f| candado::consta(s, f)).collect()),
            visibles: if cerrado {
                candado::sin_las_tapadas(s, filas.to_vec()).into()
            } else {
                Rc::clone(&filas)
            },
            buscado: buscado(s),
            altas: altas(s).map(|(k, como)| (k.to_owned(), como)).collect(),
            propias: s.propias.clone(),
            faltan,
            malware,
            grupo: s.grupo,
            solo_faltan: s.solo_faltan,
            solo_con_error: s.solo_con_error,
            quieta: s.lista.quieta.clone(),
            orden: orden_de(s),
            terminaron: if orden_de(s).0 == Orden::Fecha {
                s.terminaron.clone()
            } else {
                HashMap::new()
            },
            antes: como_estaban(s),
            sin_mover: s.lista.encima.is_some(),
            filas,
        }
    }

    fn sigue(&self, s: &State, filas: &Rc<[Fila]>) -> bool {
        // Mientras la ola se lleva filas, las que se ven se hacen cada vez: lo que cuenta es que sean las mismas.
        (Rc::ptr_eq(&self.filas, filas) || self.filas == *filas)
            && self.grupo == s.grupo
            && self.solo_faltan == s.solo_faltan
            && self.solo_con_error == s.solo_con_error
            && self.quieta == s.lista.quieta
            && self.orden == orden_de(s)
            && (self.orden.0 != Orden::Fecha || self.terminaron == s.terminaron)
            && self.consta.is_some() == candado::tapado(s)
            && self.buscado == buscado(s)
            && self.propias == s.propias
            && self.faltan.len()
                == s.en_disco
                    .values()
                    .filter(|e| matches!(e, EnDisco::Falta))
                    .count()
            && self
                .faltan
                .iter()
                .all(|id| matches!(s.en_disco.get(id), Some(EnDisco::Falta)))
            && self.malware == malware(s, filas)
            && altas(s).eq(self.altas.iter().map(|(k, como)| (k.as_str(), *como)))
            && self.consta.as_ref().is_none_or(|c| {
                filas
                    .iter()
                    .map(|f| candado::consta(s, f))
                    .eq(c.iter().copied())
            })
    }
}

/// Los renglones de la última vez, si ya iban por velocidad y del mismo lado.
fn como_estaban(s: &State) -> Option<Vec<String>> {
    let orden = orden_de(s);
    let ultimo = s.lista.reparto.borrow();
    let (segun, reparto) = ultimo.as_ref()?;
    (orden.0 == Orden::Velocidad && segun.orden == orden).then(|| reparto.claves())
}

fn faltan(s: &State) -> HashSet<String> {
    s.en_disco
        .iter()
        .filter(|&(_, estado)| matches!(estado, EnDisco::Falta))
        .map(|(id, _)| id.clone())
        .collect()
}

fn malware(s: &State, filas: &[Fila]) -> HashSet<String> {
    filas
        .iter()
        .filter(|f| reproduccion::con_malware(s, &f.id))
        .map(|f| f.id.clone())
        .collect()
}

fn buscado(s: &State) -> String {
    formato::llano(s.filtro_descargas.text.trim())
}

/// Cómo está una que su motor aún no tiene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entrando {
    Entra,
    /// No aparece nadie que la comparta, y se sigue buscando: ni está parada ni es un error.
    Sigue,
    Falla,
}

/// Las altas que se pueden enseñar, y cómo están.
fn altas(s: &State) -> impl Iterator<Item = (&str, Entrando)> {
    s.altas
        .iter()
        .filter(move |(clave, alta)| candado::deja_ver_el_alta(s, clave, alta))
        .map(|(clave, alta)| {
            let como = match alta.fallo {
                Some(_) if alta.sigue => Entrando::Sigue,
                Some(_) => Entrando::Falla,
                None => Entrando::Entra,
            };
            (clave.as_str(), como)
        })
}

/// Todas las descargas, en su orden.
pub(crate) fn filas(s: &State) -> Rc<[Fila]> {
    if let Some((origen, filas)) = &*s.lista.filas.borrow()
        && origen.sigue(s)
    {
        return Rc::clone(filas);
    }
    let filas: Rc<[Fila]> = s.hacer_filas().into();
    *s.lista.filas.borrow_mut() = Some((Origen::de(s), Rc::clone(&filas)));
    filas
}

/// Las que se ven en Descargas: las mismas, menos mientras se quita alguna.
pub(crate) fn a_la_vista(s: &State) -> Rc<[Fila]> {
    let quitada = s.lista.quieta.as_ref().and_then(|q| q.quitada.as_ref());
    if s.tsunami.cambia_las_filas() || s.yendose.esconde_filas() || quitada.is_some() {
        // Lo que ya se ha quitado, aunque su motor aún lo cuente, solo se ve si la ola tiene que llevárselo.
        let se_ve = |f: &Fila| !s.yendose.se_fue(&f.id) || s.tsunami.retiene_la_fila(&f.id);
        let mut filas = s.filas_a_la_vista();
        filas.retain(se_ve);
        // La quitada con el puntero encima aún se ve: su puesto se lo da el reparto.
        if let Some(suya) = quitada
            && filas.iter().all(|f| f.id != suya.id)
        {
            filas.push(suya.clone());
        }
        filas.into()
    } else {
        filas(s)
    }
}

/// Lo que se ve en Descargas, renglón a renglón.
pub(crate) fn reparto(s: &State) -> Rc<Reparto> {
    let filas = a_la_vista(s);
    if let Some((segun, reparto)) = &*s.lista.reparto.borrow()
        && segun.sigue(s, &filas)
    {
        return Rc::clone(reparto);
    }
    let segun = Segun::de(s, filas);
    let reparto = Rc::new(Reparto::nuevo(&segun));
    *s.lista.reparto.borrow_mut() = Some((segun, Rc::clone(&reparto)));
    reparto
}

/// Va a cambiar de grupo. Si tiene el puntero encima, se queda en su puesto hasta que se vaya.
pub(crate) fn sujetar(s: &mut State, id: &str) {
    if s.pantalla != Pantalla::Descargas || s.lista.encima.as_deref() != Some(id) || sujeta(s, id) {
        return;
    }
    if let Some(puesto) = reparto(s).puesto(id) {
        s.lista.quieta = Some(Quieta {
            id: id.to_owned(),
            puesto,
            quitada: None,
        });
    }
}

/// Lo mismo, de una que ya no está.
pub(crate) fn sujetar_la_quitada(s: &mut State, id: &str) {
    sujetar(s, id);
    let suya = s.fila_por_id(id);
    if let Some(q) = s.lista.quieta.as_mut().filter(|q| q.id == id) {
        q.quitada = suya;
    }
}

/// ¿Se queda esa donde estaba?
pub(crate) fn sujeta(s: &State, id: &str) -> bool {
    s.lista.quieta.as_ref().is_some_and(|q| q.id == id)
}

/// ¿Ya no está, y solo se ve porque el puntero sigue encima?
pub(crate) fn sujeta_ya_quitada(s: &State, id: &str) -> bool {
    let q = s.lista.quieta.as_ref();
    q.is_some_and(|q| q.id == id && q.quitada.is_some())
}

/// El puntero entra en una fila o sale de ella. Dice si alguna se va por eso a su sitio.
pub(crate) fn anda_el_puntero(s: &mut State, id: &str, dentro: bool, ahora: f64) -> bool {
    if dentro {
        s.lista.encima = Some(id.to_owned());
        s.lista.movido = ahora;
    } else if s.lista.encima.as_deref() == Some(id) {
        s.lista.encima = None;
    }
    let se_va =
        s.lista.quieta.is_some() && !s.lista.encima.as_deref().is_some_and(|e| sujeta(s, e));
    if se_va {
        soltar(s);
    }
    se_va
}

/// Se mueve sin salir de la suya.
pub(crate) fn se_mueve_el_puntero(s: &mut State, ahora: f64) {
    s.lista.movido = ahora;
}

fn soltar(s: &mut State) {
    s.lista.quieta = None;
    s.sin_viaje();
}

/// La suelta si el puntero lleva un rato sin moverse o ya no se está en Descargas. Dice si la había.
pub(crate) fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    if s.lista.quieta.is_none() {
        return false;
    }
    let queda = s.lista.movido + SIN_MOVERLO - ahora;
    if s.pantalla == Pantalla::Descargas && queda > 0.0 {
        Reloj::FilaQuieta.en(tx, Duration::from_secs_f64(queda));
        return false;
    }
    soltar(s);
    // No llega de fuera: la fila hace su viaje como si acabara de pulsarse.
    tx.animated();
    true
}

/// Arreglado el último error, se vuelven a ver todas: con el próximo no puede vaciarse la lista ella sola.
pub(crate) fn soltar_los_errores(s: &mut State) {
    if s.solo_con_error && buscado(s).is_empty() && !reparto(s).solo_con_error {
        s.solo_con_error = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Alta;

    fn escena(nombre: &str) -> State {
        let mut s = State::default();
        let escena = crate::escenas::ESCENAS.iter().find(|e| e.0 == nombre);
        escena.expect("escena").1(&mut s);
        s
    }

    /// Mientras no cambia nada se enseña lo ya hecho, y con cualquier cambio se ve lo nuevo.
    #[test]
    fn se_hace_una_vez_y_se_rehace_con_cada_cambio() {
        type Cambio = (&'static str, fn(&mut State));
        let de_las_filas: [Cambio; 7] = [
            ("lo que dicen los motores", |s| {
                s.transferencias[3].progreso += 0.5;
            }),
            ("lo que se recuerda", |s| {
                s.registro.push(Descarga {
                    infohash: "otra".into(),
                    nombre: "Otra".into(),
                    motor: undaload_engines::EngineKind::Rqbit,
                    estado: undaload_engines::EstadoDescarga::Completada,
                    progreso: 100.0,
                    tamano: None,
                    ruta: None,
                });
            }),
            ("el nombre que se le puso", |s| {
                let id = s.transferencias[0].infohash.clone();
                s.puestos.insert(id);
            }),
            ("de qué proyecto es", |s| {
                let id = s.transferencias[1].infohash.clone();
                s.preferencias.proyectos.insert(id, "Proyecto".into());
            }),
            ("cuándo terminó", |s| {
                s.terminaron.insert("otra".into(), 100);
            }),
            ("el orden de la cola", |s| s.cola.reverse()),
            ("la que espera su turno para compartirse", |s| {
                let id = s.transferencias[4].infohash.clone();
                s.esperan_turno.insert(id);
            }),
        ];
        let del_reparto: [Cambio; 9] = [
            ("lo que se busca", |s| {
                s.filtro_descargas = rune::TextEdit::new("quijote");
            }),
            ("el grupo elegido", |s| s.grupo = Some(Grupo::Terminadas)),
            ("solo las que tienen un error", |s| s.solo_con_error = true),
            ("solo faltan archivos", |s| s.solo_faltan = true),
            ("un archivo desaparece", |s| {
                let id = s.transferencias[0].infohash.clone();
                s.en_disco.insert(id, EnDisco::Falta);
            }),
            ("lo que se añade", |s| {
                s.altas.insert("nueva".into(), Alta::default());
            }),
            ("lo que falla al añadirse", |s| {
                s.altas.get_mut("nueva").expect("está").fallo = Some("No contesta".into());
            }),
            ("lo que es de la persona", |s| {
                let id = s.transferencias[2].infohash.clone();
                s.propias.insert(id);
            }),
            ("el candado", |s| s.preferencias.con_candado = true),
        ];
        let mut s = escena("mil-descargas");
        for (que, cambiar) in de_las_filas {
            let (antes, repartidas) = (filas(&s), reparto(&s));
            assert!(Rc::ptr_eq(&antes, &filas(&s)), "antes de {que}");
            assert!(Rc::ptr_eq(&repartidas, &reparto(&s)), "antes de {que}");
            cambiar(&mut s);
            assert!(!Rc::ptr_eq(&antes, &filas(&s)), "{que}");
            assert_eq!(filas(&s)[..], s.hacer_filas()[..], "{que}");
            assert!(!Rc::ptr_eq(&repartidas, &reparto(&s)), "{que}");
        }
        for (que, cambiar) in del_reparto {
            let (antes, repartidas) = (filas(&s), reparto(&s));
            assert!(Rc::ptr_eq(&repartidas, &reparto(&s)), "antes de {que}");
            cambiar(&mut s);
            assert!(Rc::ptr_eq(&antes, &filas(&s)), "{que} no cambia las filas");
            assert!(!Rc::ptr_eq(&repartidas, &reparto(&s)), "{que}");
        }
    }

    /// Con el candado echado, lo que pasa a ser de adultos se va de la lista en el acto.
    #[test]
    fn con_el_candado_echado_lo_de_adultos_se_va_en_el_acto() {
        let mut s = escena("descargas");
        s.preferencias.con_candado = true;
        let id = filas(&s)[0].id.clone();
        let sale = |s: &State| {
            crate::vista::descargas::en_orden(s)
                .iter()
                .any(|r| r.ids.contains(&id))
        };
        assert!(sale(&s));
        crate::continuar::marcar_adulta(&mut s, &id);
        assert!(!sale(&s));
    }
}
