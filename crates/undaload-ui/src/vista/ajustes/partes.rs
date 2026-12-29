//! Ajustes son más de mil cajas y se ven cien: solo está montado lo que queda cerca de lo que se ve. Cada apartado que no lo está
//! deja un hueco que mide lo mismo que él, así que ni la barra ni lo que se lee se mueven, y se monta al acercarse. Así entrar
//! cuesta menos, y cambiar algo también: Rune rehace en cada cambio todo lo que esté montado.
//!
//! Con un lector de pantalla, o con el teclado dentro de la lista, está todo: se llega a cualquier sitio sin acercarse antes.
//!
//! Lo que mide cada uno se apunta al montarlo y se guarda para la próxima vez. De lo que nunca se ha visto viene de serie lo
//! medido en `altos.txt`, y lo que no esté ni ahí se calcula.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use rune::Tx;
use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_idioma::Idioma;

use super::super::Lienzo;
use super::super::piezas::margen;
use super::{ANCHO, Apartado};
use crate::runtime::Evento;
use crate::state::{Pantalla, State};

const CUANTOS: usize = Apartado::TODOS.len();
/// Lo que ocupa el título de un apartado, a bulto: solo sirve para saber qué se ve.
const TITULO: f32 = 99.0;
/// Cuántas ventanas se montan por encima y por debajo de la que se ve: al entrar, después y, lo ya montado, hasta cuántas se
/// conserva. Entre las dos últimas hay sitio para ir y venir sin montar y desmontar.
const AL_ENTRAR: f32 = 0.75;
const CERCA: f32 = 2.0;
const LEJOS: f32 = 3.0;
/// Lo que dura la entrada en la sección, en segundos: mientras no se monta más que lo que haga falta.
const ENTRADA: f64 = 0.5;
/// Lo que se deja todo montado después de ir a un sitio concreto.
const TRAS_IR: f64 = 1.0;
/// Formas de verse que se recuerdan.
const RECORDADOS: usize = 24;
const ARCHIVO: &str = "altos-de-ajustes.json";

/// De qué depende lo que mide un apartado, además de lo que lleva dentro.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct Molde {
    ancho: u16,
    /// La letra y el alto de una fila, en centésimas.
    letra: u16,
    fila: u16,
    idioma: u8,
    /// Con «Avanzado» desplegado.
    abierto: bool,
}

impl Molde {
    fn de(l: &Lienzo, abierto: bool) -> Self {
        let centesimas = |v: f32| (v * 100.0).round() as u16;
        Self {
            ancho: (l.panel - 2.0 * margen(l)).min(ANCHO).round() as u16,
            letra: centesimas(l.k.text_scale()),
            fila: centesimas(l.densidad),
            idioma: undaload_idioma::actual() as u8,
            abierto,
        }
    }
}

type Medidos = [Option<f32>; CUANTOS];

/// Lo guardado en el disco. De otra versión no vale: puede traer más ajustes.
#[derive(Debug, Serialize, Deserialize)]
pub struct Guardados {
    version: String,
    moldes: Vec<(Molde, Medidos)>,
}

/// Un bit por apartado.
type Puestos = u8;
const TODOS: Puestos = Puestos::MAX;
const _: () = assert!(CUANTOS == Puestos::BITS as usize);

/// Qué apartados están montados y lo que mide cada uno.
#[derive(Clone, Debug)]
pub struct Partes {
    /// Nada: lo decide la vista, que sabe lo que cabe.
    puestos: Cell<Option<Puestos>>,
    /// Hay reloj, que es quien trae lo que falta. Sin él está todo.
    con_reloj: Cell<bool>,
    molde: Cell<Option<Molde>>,
    medidos: RefCell<HashMap<Molde, Medidos>>,
    por_guardar: Cell<bool>,
    ventana: Cell<f32>,
    /// Desde cuándo se ve, en el reloj de la app, y hasta cuándo se deja todo.
    desde: Cell<Option<f64>>,
    enteros_hasta: Cell<Option<f64>>,
}

impl Default for Partes {
    fn default() -> Self {
        Self {
            puestos: Cell::new(Some(TODOS)),
            con_reloj: Cell::default(),
            molde: Cell::default(),
            medidos: RefCell::default(),
            por_guardar: Cell::default(),
            ventana: Cell::default(),
            desde: Cell::default(),
            enteros_hasta: Cell::default(),
        }
    }
}

impl Partes {
    /// Al entrar en Ajustes, se empieza por lo que se ve.
    pub(crate) fn empezar(&self) {
        self.desde.set(None);
        self.enteros_hasta.set(None);
        self.puestos.set((!self.con_reloj.get()).then_some(TODOS));
    }

    /// Todo de una vez: se va a un sitio que puede no estar cerca.
    pub(crate) fn enteros(&self) {
        self.puestos.set(Some(TODOS));
        // El reloj dirá hasta cuándo.
        self.enteros_hasta.set(None);
        self.desde.set(None);
    }

    /// Lo que mide cada uno, y si se sabe de todos o hay alguno calculado.
    fn altos(&self, molde: Molde) -> ([f32; CUANTOS], bool) {
        let suyos = self.medidos.borrow().get(&molde).copied();
        let suyos = suyos.unwrap_or_default();
        let altos = std::array::from_fn(|i| suyos[i].unwrap_or_else(|| calculado(molde, i)));
        (altos, suyos.iter().all(Option::is_some))
    }

    /// Lo que ocupa cada uno de los que no se montan en este fotograma.
    pub(super) fn huecos(&self, s: &State, l: &Lienzo, abierto: bool) -> Medidos {
        let molde = Molde::de(l, abierto);
        self.molde.set(Some(molde));
        self.ventana.set(l.alto);
        if self.puestos.get() == Some(TODOS) {
            return [None; CUANTOS];
        }
        let (altos, exactos) = self.altos(molde);
        let puestos = self.puestos.get().unwrap_or_else(|| {
            if s.donde.va_a_ensenar() {
                return TODOS;
            }
            let iba = l
                .donde
                .as_ref()
                .and_then(|(donde, lugar)| donde.altura(lugar, super::CUERPO));
            let iba = iba.unwrap_or_default();
            let cerca = los_de_cerca(&altos, iba, l.alto, AL_ENTRAR);
            // Al volver a media lista, si lo de encima no se sabe lo que mide se monta: corregirlo movería lo que se lee.
            let primero = cerca.isolate_lowest_one();
            let encima = if exactos { 0 } else { primero.wrapping_sub(1) };
            cerca | encima
        });
        self.puestos.set(Some(puestos));
        std::array::from_fn(|i| (puestos & (1 << i) == 0).then_some(altos[i]))
    }

    /// Lo que mide uno que ya está montado.
    pub(super) fn mide(&self, i: usize, alto: f32) {
        let Some(molde) = self.molde.get() else {
            return;
        };
        let mut medidos = self.medidos.borrow_mut();
        if medidos.len() >= RECORDADOS && !medidos.contains_key(&molde) {
            medidos.clear();
        }
        let suyo = &mut medidos.entry(molde).or_default()[i];
        if *suyo != Some(alto) {
            *suyo = Some(alto);
            self.por_guardar.set(true);
        }
    }

    /// Lo que se guardó otro día. Lo medido hoy manda.
    pub(crate) fn recordar(&self, guardados: Guardados) {
        if guardados.version != crate::al_dia::VERSION {
            return;
        }
        let mut medidos = self.medidos.borrow_mut();
        for (molde, altos) in guardados.moldes {
            medidos.entry(molde).or_insert(altos);
        }
    }
}

/// Los que quedan a menos de tantas ventanas de la que se ve. Encima de todos puede haber avisos, que los bajan: de eso ya
/// guarda el margen.
fn los_de_cerca(altos: &[f32; CUANTOS], altura: f32, ventana: f32, margen: f32) -> Puestos {
    // La que se recordaba puede quedar más abajo del final, si ahora la lista mide menos: se verá el final.
    let todo: f32 = altos.iter().map(|alto| TITULO + alto).sum();
    let altura = altura.min((todo - ventana).max(0.0));
    let (arriba, abajo) = (altura - ventana * margen, altura + ventana * (1.0 + margen));
    let mut y = 0.0;
    let mut cerca = 0;
    for (i, alto) in altos.iter().enumerate() {
        let acaba = y + TITULO + alto;
        if y < abajo && acaba > arriba {
            cerca |= 1 << i;
        }
        y = acaba;
    }
    cerca
}

/// Lo que viene de serie, o a partir de ello.
fn calculado(molde: Molde, i: usize) -> f32 {
    /// Lo que crece al estrecharse y al agrandar la letra.
    const POR_ANCHO: f32 = 0.5;
    const POR_LETRA: f32 = 1.0;
    let serie = de_serie();
    let del_idioma = || serie.iter().filter(|m| m.idioma == molde.idioma);
    let lejos = |m: &&DeSerie| {
        let ancho = (f32::from(m.ancho) / f32::from(molde.ancho.max(1)))
            .ln()
            .abs();
        let letra = (f32::from(m.letra) / f32::from(molde.letra.max(1)))
            .ln()
            .abs();
        ancho + letra
    };
    let cerca = del_idioma().min_by(|a, b| lejos(a).total_cmp(&lejos(b)));
    let Some(m) = cerca.or_else(|| serie.first()) else {
        return 0.0;
    };
    let por_ancho = (f32::from(m.ancho) / f32::from(molde.ancho.max(1))).powf(POR_ANCHO);
    let por_letra = (f32::from(molde.letra) / f32::from(m.letra)).powf(POR_LETRA);
    m.altos[i] * por_ancho * por_letra * f32::from(molde.fila) / 100.0
}

struct DeSerie {
    idioma: u8,
    ancho: u16,
    letra: u16,
    altos: [f32; CUANTOS],
}

fn de_serie() -> &'static [DeSerie] {
    static SERIE: std::sync::LazyLock<Vec<DeSerie>> = std::sync::LazyLock::new(|| {
        let leida = |linea: &str| {
            let mut partes = linea.split(' ');
            let dicho = partes.next()?;
            let idioma = Idioma::TODOS.into_iter().find(|i| i.id() == dicho)?;
            let ancho = partes.next()?.parse().ok()?;
            let letra = partes.next()?.parse().ok()?;
            let mut altos = [0.0; CUANTOS];
            for alto in &mut altos {
                *alto = partes.next()?.parse().ok()?;
            }
            Some(DeSerie {
                idioma: idioma as u8,
                ancho,
                letra,
                altos,
            })
        };
        let lineas = include_str!("altos.txt").lines();
        lineas
            .filter(|l| !l.starts_with('#'))
            .filter_map(leida)
            .collect()
    });
    &SERIE
}

/// Monta lo que se acerca y suelta lo que ha quedado lejos. Dice si hay que volver a pintar.
pub(crate) fn seguir(s: &State, ahora: f64, tx: &mut Tx) -> bool {
    let partes = &s.selectores.partes;
    partes.con_reloj.set(true);
    let buscando = !s.selectores.filtro.text.trim().is_empty();
    let (Some(molde), Some(hay)) = (partes.molde.get(), partes.puestos.get()) else {
        return false;
    };
    if s.pantalla != Pantalla::Ajustes || buscando {
        return false;
    }
    let dentro = tx.focus_within(super::CUERPO);
    // VoiceOver encendido, o algo que ya esté leyendo la ventana.
    let con_lector = tx.system_screen_reader() || tx.assistive_technology();
    if con_lector || dentro && tx.focus_visible() {
        partes.puestos.set(Some(TODOS));
        return hay != TODOS;
    }
    let desde = partes.desde.get().unwrap_or(ahora);
    partes.desde.set(Some(desde));
    let mut espera = |hasta: f64| tx.wake_after(Duration::from_secs_f64(hasta - ahora));
    if hay == TODOS {
        let hasta = partes.enteros_hasta.get().unwrap_or(ahora + TRAS_IR);
        partes.enteros_hasta.set(Some(hasta));
        if ahora < hasta {
            espera(hasta);
            return false;
        }
    }
    let altura = s.donde.altura(&s.donde.lugar(), super::CUERPO);
    let altura = altura.unwrap_or_default();
    let (altos, _) = partes.altos(molde);
    let cerca = |margen: f32| los_de_cerca(&altos, altura, partes.ventana.get(), margen);
    let entrando = ahora < desde + ENTRADA;
    if entrando {
        espera(desde + ENTRADA);
    }
    let hacen_falta = cerca(if entrando { AL_ENTRAR } else { CERCA });
    // Lo que se está usando no se suelta, aunque se haya deslizado lejos: un campo a medias o una lista abierta.
    let en_uso = dentro || s.selectores.abierto.is_some();
    let siguen = if en_uso || entrando {
        hay
    } else {
        hay & cerca(LEJOS)
    };
    let puestos = siguen | hacen_falta;
    partes.puestos.set(Some(puestos));
    if puestos != TODOS {
        partes.enteros_hasta.set(None);
    }
    puestos != hay
}

/// Lo guardado otro día, en otro hilo.
pub(crate) fn leer(s: &State) {
    let Some(ruta) = donde(s) else { return };
    let buzon = s.entorno.buzon();
    s.entorno.runtime.spawn_blocking(move || {
        if let Some(guardados) = guardado::leer(&ruta, |b| serde_json::from_slice(b).ok()) {
            buzon.enviar(Evento::AltosDeAjustes(guardados));
        }
    });
}

/// Al salir de Ajustes, lo que se haya medido de nuevo, en otro hilo.
pub(crate) fn guardar(s: &State) {
    let partes = &s.selectores.partes;
    if !partes.por_guardar.take() {
        return;
    }
    let Some(ruta) = donde(s) else { return };
    let guardados = Guardados {
        version: crate::al_dia::VERSION.to_owned(),
        moldes: partes
            .medidos
            .borrow()
            .iter()
            .map(|(m, a)| (*m, *a))
            .collect(),
    };
    s.entorno.runtime.spawn_blocking(move || {
        // Sin ello solo tarda un poco más la próxima vez.
        let escrito = serde_json::to_vec(&guardados).map_err(Into::into);
        let escrito = escrito.and_then(|b| guardado::guardar_con_anterior(&ruta, &b));
        if let Err(e) = escrito {
            undaload_sistema::diario::anotar("ajustes", e);
        }
    });
}

fn donde(s: &State) -> Option<PathBuf> {
    s.entorno.junto_a_ajustes(ARCHIVO)
}

#[cfg(test)]
mod tests;
