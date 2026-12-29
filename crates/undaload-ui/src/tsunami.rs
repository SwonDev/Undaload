//! El tsunami: al quitar unas cuantas cosas de golpe, una ola más alta que la ventana la cruza y se las lleva.
//! Aquí se decide cuándo sale, por dónde va y qué se lleva. El agua la calcula `undaload-agua` en otro hilo, gota a
//! gota, y el dibujo está en `vista/tsunami.rs`.
//!
//! En cuanto se confirma, el mar se retira: sube una lámina del suelo que corre hacia donde vendrá la ola, y así se
//! está mientras se borra. La ola rompe cuando está hecho, y si no se ha podido borrar, el agua baja sin más.
//!
//! Lo borrado ya está borrado cuando la ola sale: solo se tarda en dejar de enseñarlo, hasta que la cresta le pasa
//! por encima. Para eso, la Biblioteca guarda el índice nuevo sin ponerlo (`retiene`) y Descargas sigue viendo las
//! filas quitadas (`filas_a_la_vista`). Si algo impide ver la ola, todo queda como sin ella.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use rune::image::Pixels;
use rune::{Live, Tx};
use undaload_agua::{CUADROS, Obra, POR_SEGUNDO, Pedido};

use crate::biblioteca::obrero::Indice;
use crate::biblioteca::{Entrada, Sitio};
use crate::state::{Fila, Pantalla, State};
use undaload_voz::Sonido;

/// Con cuántas cosas a la vez sale.
pub const TANDA: usize = 5;
/// Lo que tarda en deshacerse una fila que el agua no ha tocado, en puntos que ha andado la cresta.
pub(crate) const DESHACERSE: f32 = 230.0;
/// Segundos que dura, sin contar lo que tarda en retirarse el mar.
const DURA: f32 = CUADROS as f32 / POR_SEGUNDO;
/// Segundos que tarda en subir la lámina del suelo; al volver, en bajar.
const SUBE: f32 = 0.18;
/// Segundos en que la ola toma el relevo de la lámina.
const RELEVO: f32 = 0.12;
/// Lado de cada punto del dibujo.
pub(crate) const PUNTO: f32 = 5.0;
/// Segundos que la ola espera a que el otro hilo tenga con qué dibujarla.
const SIN_DIBUJO: f32 = 0.8;
/// Volver va algo más deprisa.
const VUELVE: f32 = 1.2;
/// Lo que tarda en darse la vuelta, en segundos.
const GIRA: f32 = 0.09;
/// Segundos que se espera a que vuelva lo deshecho antes de que se retire el agua.
const AGUARDA: f32 = 0.8;
/// Segundos que se guarda el agua de la última, por si se deshace. Son unos megas.
const SE_GUARDA: f64 = 30.0;
/// Y a que se sepa si se ha podido deshacer.
const PACIENCIA: f32 = 5.0;
/// Segundos que se espera a que estén quitadas todas las de una tanda antes de darla por perdida, sin ola: lo que se
/// está quitando ya se ve apagado, y la ola sale cuando está hecho.
const SIN_ESPERAR_MAS: f64 = 120.0;
/// Segundos que una descarga quitada se da por quitada, sin respuesta del motor y con ella.
const SIN_RESPUESTA: f64 = 30.0;
const CONTESTADA: f64 = 1.5;

/// Lo que se va junto.
#[derive(Clone, Debug, Default, PartialEq)]
struct Cosas {
    /// De la Biblioteca.
    ids: HashSet<i64>,
    /// De Descargas.
    descargas: HashSet<String>,
}

impl Cosas {
    /// La pantalla en la que se las ve.
    fn donde(&self) -> Pantalla {
        if self.descargas.is_empty() {
            Pantalla::Biblioteca
        } else {
            Pantalla::Descargas
        }
    }
}

/// El agua de una tanda: la tira que calcula el otro hilo y en qué fotograma se moja cada punto, para sus filas.
#[derive(Clone)]
struct Agua {
    obra: Arc<Obra>,
    mojado: Pixels,
    /// Ya está puesto en `mojado` todo lo que se va a saber.
    entero: Cell<bool>,
}

impl Agua {
    fn nueva(pedido: Pedido) -> Self {
        // En las capturas y las pruebas el reloj no es de verdad: se calcula al momento.
        Self::calculada(pedido, crate::sistema::con_ventana())
    }

    fn calculada(pedido: Pedido, en_otro_hilo: bool) -> Self {
        let obra = Arc::new(Obra::nueva(pedido));
        let suya = Arc::clone(&obra);
        // Si nadie más la tiene, ya no hace falta.
        let calcular = move || suya.calcular(|| Arc::strong_count(&suya) > 1);
        if en_otro_hilo {
            // Sin hilo no hay dibujo: lo borrado se va igual, con la cresta.
            _ = std::thread::Builder::new()
                .name("ola".into())
                .spawn(calcular);
        } else {
            calcular();
        }
        Self {
            obra,
            mojado: Pixels::new(),
            entero: Cell::new(false),
        }
    }

    /// Deja a la vista de las filas lo que ya se sabe de por dónde pasa el agua.
    fn mojar(&self) {
        if self.entero.get() {
            return;
        }
        self.entero.set(self.obra.hechos() >= CUADROS);
        let [ancho, alto] = self.obra.rejilla().map(|v| v as u32);
        let puntos = self
            .obra
            .con_mojado(|m| m.iter().flat_map(|v| [*v, 0, 0, u8::MAX]).collect());
        self.mojado.set(ancho, alto, puntos);
    }
}

/// Unas cuantas cosas y el agua que se las lleva.
struct Tanda {
    cosas: Cosas,
    /// Por qué segundo va la suya. Antes de cero, el mar aún se retira.
    t: f32,
    /// Se han deshecho mientras otra sigue: solo ellas vuelven.
    vuelve: bool,
    /// No se ha borrado nada: es para ver la ola, y al acabar se devuelve.
    de_prueba: bool,
    /// Segundos que lleva parada porque el otro hilo no llega.
    parada: f32,
    agua: Option<Agua>,
    /// Dónde está la cresta y por qué fotograma va.
    paso: Live<[f32; 2]>,
}

impl Tanda {
    fn nueva(cosas: Cosas, t: f32, agua: Option<Agua>) -> Self {
        Self {
            cosas,
            t,
            vuelve: false,
            de_prueba: false,
            parada: 0.0,
            agua,
            paso: Live::new([f32::MIN, 0.0]),
        }
    }

    /// ¿Tiene con qué dibujarse lo que toca ahora? Pasado un rato, sigue igual.
    fn lista(&mut self, dt: f32) -> bool {
        let Some(agua) = &self.agua else {
            return true;
        };
        let falta = agua.obra.hechos() < CUADROS.min(cuadro(self.t) + 2);
        if self.t < 0.0 || !falta || self.parada > SIN_DIBUJO {
            return true;
        }
        self.parada += dt;
        false
    }
}

/// El fotograma del segundo `t`.
fn cuadro(t: f32) -> usize {
    (t.max(0.0) * POR_SEGUNDO) as usize
}

/// Lo que se lleva a algo de una lista.
pub(crate) struct Arrastre<'a> {
    pub paso: &'a Live<[f32; 2]>,
    /// En qué fotograma se moja cada punto de la ventana, si ya hay dibujo.
    pub mojado: Option<&'a Pixels>,
}

/// La ola, mientras se ve.
struct Ola {
    /// Dónde ha salido. En otra pantalla no se ve ni sigue.
    donde: Pantalla,
    /// Hacia delante, 1; retirándose, -1.
    sentido: f32,
    ritmo: f32,
    /// Lo borrado ya no se enseña.
    soltada: bool,
    /// Segundos que aún se espera a que lo deshecho esté otra vez en la lista.
    aguarda: f32,
    /// Lo deshecho ya está en su sitio.
    devuelto: bool,
    /// Segundos que se queda retirada a la espera de saber si se ha podido deshacer.
    paciencia: f32,
}

impl Ola {
    fn que_llega(donde: Pantalla) -> Self {
        Self {
            donde,
            sentido: 1.0,
            ritmo: 1.0,
            soltada: false,
            aguarda: 0.0,
            devuelto: false,
            paciencia: PACIENCIA,
        }
    }

    /// Una que trae de vuelta lo que ya se había llevado.
    fn que_vuelve(donde: Pantalla) -> Self {
        Self {
            sentido: -1.0,
            ritmo: 0.0,
            soltada: true,
            aguarda: AGUARDA,
            ..Self::que_llega(donde)
        }
    }
}

/// Dónde está la cresta a los `t` segundos: algo por detrás del agua, para que lo que ella no toque también se vaya.
fn cresta(t: f32, ancho: f32) -> f32 {
    const SALE: f32 = 0.06;
    const CRUZA: f32 = 0.95;
    (ancho + 2.0 * DESHACERSE) * (t - SALE) / CRUZA - DESHACERSE
}

/// Lo que se llevó la última, por si se deshace.
struct Ultima {
    apuntes: Vec<i64>,
    cosas: Cosas,
    /// Su agua, para verla al revés, y desde cuándo se guarda.
    agua: Option<Agua>,
    desde: Option<f64>,
}

/// Dónde está cada cosa en la ventana, por su nombre en la lista: `x`, `y`, ancho y alto.
pub(crate) type Cajas = HashMap<String, [f32; 4]>;

/// El nombre con el que se apunta dónde está algo de la Biblioteca, y algo de Descargas.
pub(crate) fn de_la_biblioteca(id: i64) -> String {
    format!("e:{id}")
}

pub(crate) fn de_descargas(id: &str) -> String {
    format!("renglon-{id}")
}

/// La ola y lo que se lleva.
pub struct Tsunami {
    /// Lo que se está tirando en la Biblioteca y aún no ha acabado.
    pedidas: Option<HashSet<i64>>,
    /// Lo mismo en Descargas, y desde cuándo.
    quitadas: Option<(HashSet<String>, Option<f64>)>,
    tandas: Vec<Tanda>,
    ola: Option<Ola>,
    ultima: Option<Ultima>,
    /// El índice de después de borrar, sin poner hasta que la ola haya pasado.
    indice: Option<Box<Indice>>,
    /// El índice que se ve ya es de después de la última.
    al_dia: bool,
    /// La lista de la Biblioteca aún no es la de después; y cuando cambie, lo que queda se desliza.
    por_recolocar: bool,
    recolocada: bool,
    /// La lista de antes, durante el fotograma en que las portadas aún se ven donde estaban.
    antes: Option<Arc<Vec<Entrada>>>,
    /// Las filas quitadas de Descargas, como estaban, y hasta cuándo.
    retenidas: Vec<Fila>,
    retenidas_hasta: Option<f64>,
    /// Quitadas de Descargas que el motor puede tardar en soltar: hasta cuándo no se enseñan.
    quitandose: HashMap<String, Option<f64>>,
    contestadas: HashSet<String>,
    /// Cuánto se ha retirado ya el mar mientras se borra, de 0 a 1, dónde, y desde cuándo corre.
    retirado: f32,
    retirado_en: Pantalla,
    corre: f32,
    /// El agua que ya se está calculando para lo que se borra.
    preparada: Option<Agua>,
    /// La hora del último fotograma.
    antes_de_este: Option<f64>,
    /// Lo que se ve, y cuántos puntos tiene a lo ancho y a lo alto.
    lienzo: Pixels,
    medida: Live<[f32; 2]>,
    ventana: Cell<[f32; 2]>,
    /// Dónde empieza en la ventana la lista que se ve, y dónde una de sus filas, si se sabe.
    origen: Cell<(f32, Option<f32>)>,
    /// Dónde está en la ventana lo que se lleva y se ve.
    cajas: RefCell<Cajas>,
    /// Cuántas tandas se han pedido, y con cuántas las buscó la vista por última vez.
    pedidos: u32,
    buscados: Cell<Option<u32>>,
    /// Los sombreadores están compilados.
    listo: Cell<bool>,
}

impl Default for Tsunami {
    fn default() -> Self {
        Self {
            pedidas: None,
            quitadas: None,
            tandas: Vec::new(),
            ola: None,
            ultima: None,
            indice: None,
            al_dia: true,
            por_recolocar: false,
            recolocada: false,
            antes: None,
            retenidas: Vec::new(),
            retenidas_hasta: None,
            quitandose: HashMap::new(),
            contestadas: HashSet::new(),
            retirado: 0.0,
            retirado_en: Pantalla::Biblioteca,
            corre: 0.0,
            preparada: None,
            antes_de_este: None,
            lienzo: Pixels::new(),
            medida: Live::new([1.0; 2]),
            ventana: Cell::new([1120.0, 740.0]),
            origen: Cell::new((0.0, None)),
            cajas: RefCell::default(),
            pedidos: 0,
            buscados: Cell::new(None),
            listo: Cell::new(true),
        }
    }
}

impl Tsunami {
    /// Lo que mide la ventana, dónde empieza la lista que se ve, dónde está lo que se lleva y si hay con qué dibujar
    /// la ola. Lo apunta la vista.
    pub(crate) fn medir(
        &self,
        ventana: [f32; 2],
        origen: (f32, Option<f32>),
        cajas: Cajas,
        listo: bool,
    ) {
        self.ventana.set(ventana);
        *self.cajas.borrow_mut() = cajas;
        self.buscados.set(Some(self.pedidos));
        self.origen.set(origen);
        self.listo.set(listo);
    }

    /// Dónde empieza, en la ventana, una fila que está a `x` del borde de la lista.
    pub(crate) fn empieza(&self, x: Option<f32>) -> f32 {
        let (lista, fila) = self.origen.get();
        match (x, fila) {
            (Some(x), _) => lista + x,
            (None, Some(fila)) => fila,
            (None, None) => lista,
        }
    }

    /// Dónde empieza en la ventana la primera de esas que se haya visto.
    pub(crate) fn esquina(&self, claves: impl IntoIterator<Item = String>) -> Option<[f32; 2]> {
        let cajas = self.cajas.borrow();
        let suya = claves.into_iter().find_map(|clave| cajas.get(&clave));
        suya.map(|[x, y, ..]| [*x, *y])
    }

    /// ¿Hay algo que se lleve, o que se vaya a llevar?
    pub(crate) fn hay_algo(&self) -> bool {
        !self.tandas.is_empty() || self.pedidas.is_some() || self.quitadas.is_some()
    }

    /// ¿Se lleva, o se va a llevar, eso de la Biblioteca?
    pub(crate) fn es_suyo(&self, id: i64) -> bool {
        self.pedidas.as_ref().is_some_and(|ids| ids.contains(&id))
            || self.tandas.iter().any(|t| t.cosas.ids.contains(&id))
    }

    /// Lo mismo, de una descarga.
    pub(crate) fn es_suya(&self, id: &str) -> bool {
        self.quitadas
            .as_ref()
            .is_some_and(|(ids, _)| ids.contains(id))
            || self.tandas.iter().any(|t| t.cosas.descargas.contains(id))
    }

    /// El dibujo del agua y lo que mide, si la hay en esa pantalla: la ola, o el mar que se retira mientras se borra.
    pub(crate) fn agua(&self, en: Pantalla) -> Option<(&Pixels, &Live<[f32; 2]>)> {
        let ola = self.ola.as_ref().is_some_and(|o| o.donde == en);
        let retirada = self.retirado > 0.0 && self.retirado_en == en;
        (ola || retirada).then_some((&self.lienzo, &self.medida))
    }

    /// Hay una ola en esa pantalla.
    pub(crate) fn hay_ola(&self, en: Pantalla) -> bool {
        self.ola.as_ref().is_some_and(|o| o.donde == en)
    }

    fn arrastre(&self, i: usize) -> Arrastre<'_> {
        let tanda = &self.tandas[i];
        Arrastre {
            paso: &tanda.paso,
            mojado: tanda.agua.as_ref().map(|a| &a.mojado),
        }
    }

    /// Lo que se lleva una entrada de la Biblioteca: la última, si es de varias.
    pub(crate) fn se_lleva(&self, ids: &[i64]) -> Option<Arrastre<'_>> {
        if ids.is_empty() {
            return None;
        }
        let suyas = |id: &i64| self.tandas.iter().rposition(|t| t.cosas.ids.contains(id));
        let cuales: Option<Vec<usize>> = ids.iter().map(suyas).collect();
        cuales?.into_iter().max().map(|i| self.arrastre(i))
    }

    /// Lo mismo, de una fila de Descargas, que puede ser de varias.
    pub(crate) fn se_lleva_la_descarga<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Option<Arrastre<'_>> {
        let mut cual = None;
        for id in ids {
            let suya = self
                .tandas
                .iter()
                .rposition(|t| t.cosas.descargas.contains(id))?;
            cual = cual.max(Some(suya));
        }
        cual.map(|i| self.arrastre(i))
    }

    /// Lo borrado se sigue enseñando: el índice nuevo espera.
    pub(crate) fn retiene(&self) -> bool {
        self.pedidas.is_some() || self.ola.as_ref().is_some_and(|o| !o.soltada)
    }

    /// La lista de la Biblioteca va a cambiar de sitio lo que queda.
    pub(crate) fn por_recolocar(&self) -> bool {
        self.por_recolocar
    }

    /// En qué puesto estaba la portada que ahora está en `i`, si acaba de cambiar. Como lo de antes solo ha
    /// perdido o ganado algunas, se busca desde ahí hacia los lados.
    pub(crate) fn puesto_de_antes(&self, clave: &str, i: usize) -> Option<usize> {
        let antes = self.antes.as_ref()?;
        let desde = i.min(antes.len());
        let detras = antes[desde..].iter().position(|e| e.clave == clave);
        detras
            .map(|n| desde + n)
            .or_else(|| antes[..desde].iter().rposition(|e| e.clave == clave))
    }

    /// Hay filas quitadas de Descargas que todavía se ven.
    pub(crate) fn retiene_descargas(&self) -> bool {
        !self.retenidas.is_empty()
    }

    /// ¿Es una de esas?
    pub(crate) fn retiene_la_fila(&self, id: &str) -> bool {
        self.retenidas.iter().any(|f| f.id == id)
    }

    /// ¿Se ven en Descargas filas de más o de menos que las que hay?
    pub(crate) fn cambia_las_filas(&self) -> bool {
        self.retiene_descargas() || !self.quitandose.is_empty()
    }

    /// Deja en el lienzo lo que toca ver: el mar que se retira y, encima, las olas que haya.
    fn poner(&self) {
        let ancho = self.ventana.get()[0];
        for tanda in &self.tandas {
            let t = tanda.t.max(0.0);
            tanda.paso.set([cresta(tanda.t, ancho), t * POR_SEGUNDO]);
            if let Some(agua) = &tanda.agua {
                agua.mojar();
            }
        }
        let suyas = || {
            self.tandas
                .iter()
                .filter_map(|t| Some((t, t.agua.as_ref()?)))
        };
        let Some(pedido) = suyas()
            .map(|(_, a)| a)
            .chain(&self.preparada)
            .map(|a| a.obra.pedido())
            .next_back()
        else {
            return;
        };
        let sube = suyas()
            .map(|(t, _)| (1.0 + t.t.min(0.0) / SUBE) * (1.0 - t.t.max(0.0) / RELEVO))
            .fold(self.retirado, f32::max);
        let mut lienzo = if sube > 0.0 {
            let sube = sube.min(1.0);
            undaload_agua::retirada(pedido, self.corre, sube * sube * (3.0 - 2.0 * sube))
        } else {
            pedido.vacio()
        };
        let medida = pedido.rejilla();
        for (tanda, agua) in suyas() {
            // Si la ventana ha cambiado de medida, la que se calculó para la otra ya no encaja.
            if tanda.t >= 0.0 && agua.obra.rejilla() == medida {
                let fuerza = (tanda.t / RELEVO).min(1.0);
                agua.obra.volcar(cuadro(tanda.t), &mut lienzo, fuerza);
            }
        }
        let [ancho, alto] = medida.map(|v| v as u32);
        self.lienzo.set(ancho, alto, lienzo);
        self.medida.set([ancho as f32, alto as f32]);
    }

    /// Lo que se va a llevar de eso y se ve, para que el agua rompa contra ello. En una fila larga no cuenta el hueco del
    /// medio. Nada, si la vista aún no lo ha buscado.
    fn pedido(&self, ids: &HashSet<i64>, descargas: &HashSet<String>) -> Option<Pedido> {
        if self.buscados.get() != Some(self.pedidos) {
            return None;
        }
        let cajas = self.cajas.borrow();
        let nombres = ids.iter().map(|id| de_la_biblioteca(*id));
        let nombres = nombres.chain(descargas.iter().map(|id| de_descargas(id)));
        let mut suyas: Vec<[f32; 4]> = nombres.filter_map(|n| cajas.get(&n).copied()).collect();
        // Siempre la misma ola para las mismas filas, y un renglón de varias, una vez.
        suyas.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
        suyas.dedup();
        let ventana = self.ventana.get();
        suyas.retain(|[_, y, _, h]| y + h > 0.0 && *y < ventana[1]);
        let mut filas = Vec::new();
        for [x, y, w, h] in suyas {
            if w > 4.0 * h {
                let (hueco, alto) = (24.0_f32.min(0.05 * w), 0.6 * h);
                filas.push([x + hueco, y + 0.2 * h, 0.42 * w, alto]);
                filas.push([x + 0.86 * w, y + 0.2 * h, 0.12 * w, alto]);
            } else {
                filas.push([x, y, w, h]);
            }
        }
        Some(Pedido {
            ventana,
            lado: PUNTO,
            filas,
        })
    }

    /// El de lo que se está borrando.
    fn pedido_de_lo_que_se_borra(&self) -> Option<Pedido> {
        let nada = Cosas::default();
        let ids = self.pedidas.as_ref().unwrap_or(&nada.ids);
        let descargas = self.quitadas.as_ref().map_or(&nada.descargas, |(q, _)| q);
        self.pedido(ids, descargas)
    }

    /// Mientras se borra, el mar se retira y se va calculando la ola. Devuelve si sigue moviéndose.
    fn retirar(&mut self, esperando: Option<Pantalla>, dt: f32) -> bool {
        if let Some(donde) = esperando {
            self.retirado_en = donde;
            if self.preparada.is_none() {
                self.preparada = self.pedido_de_lo_que_se_borra().map(Agua::nueva);
            }
            if self.preparada.is_some() {
                self.retirado = (self.retirado + dt / SUBE).min(1.0);
            }
        } else {
            self.retirado = (self.retirado - dt / SUBE).max(0.0);
        }
        self.corre += dt;
        if self.ola.is_none() && self.retirado > 0.0 {
            self.poner();
        }
        self.retirado > 0.0
    }

    /// Se lleva `cosas`. Si ya hay una ola, esta va detrás.
    fn llevarse(&mut self, cosas: Cosas) {
        let donde = cosas.donde();
        match &mut self.ola {
            // Otra vez hay algo que enseñar hasta que pase.
            Some(ola) if ola.sentido > 0.0 && ola.donde == donde => ola.soltada = false,
            _ => {
                self.tandas.clear();
                self.ola = Some(Ola::que_llega(donde));
            }
        }
        self.al_dia = false;
        self.por_recolocar = true;
        if self.preparada.is_none() {
            self.pedidos += 1;
        }
        // Sigue desde donde estaba el mar.
        let t = SUBE * (std::mem::take(&mut self.retirado) - 1.0);
        self.tandas
            .push(Tanda::nueva(cosas, t, self.preparada.take()));
        self.poner();
    }

    /// Mueve el agua `dt`. Devuelve si sigue a la vista.
    fn mover(&mut self, dt: f32) -> bool {
        // La que ha salido sin que diera tiempo a prepararla.
        for i in 0..self.tandas.len() {
            let tanda = &self.tandas[i];
            if tanda.agua.is_none() && tanda.t < 0.0 {
                let pedido = self.pedido(&tanda.cosas.ids, &tanda.cosas.descargas);
                self.tandas[i].agua = pedido.map(Agua::nueva);
            }
        }
        let Some(ola) = &mut self.ola else {
            return false;
        };
        if ola.sentido < 0.0 && ola.aguarda > 0.0 {
            ola.aguarda -= dt;
            if !ola.devuelto {
                return true;
            }
            ola.aguarda = 0.0;
        }
        let meta = if ola.sentido < 0.0 { -VUELVE } else { 1.0 };
        ola.ritmo += (meta - ola.ritmo) * (1.0 - (-dt / GIRA).exp());
        for tanda in &mut self.tandas {
            let ritmo = if tanda.vuelve { -VUELVE } else { ola.ritmo };
            if ritmo < 0.0 || tanda.lista(dt) {
                tanda.t = (tanda.t + ritmo * dt).clamp(-SUBE, DURA);
            }
        }
        self.tandas.retain(|t| !t.vuelve || t.t > -SUBE);
        let sigue = if ola.sentido < 0.0 {
            let en_el_agua = self.tandas.iter().any(|t| t.t > -SUBE);
            // Hasta que no se sepa que ha vuelto, sigue a la vista lo de antes.
            let en_duda = !ola.soltada && !ola.devuelto && ola.paciencia > 0.0;
            if !en_el_agua {
                ola.paciencia -= dt;
            }
            en_el_agua || en_duda
        } else {
            self.tandas.iter().any(|t| t.t < DURA)
        };
        self.poner();
        sigue
    }

    /// ¿Ha pasado la cresta por encima de todo lo que se lleva?
    fn ha_pasado(&self) -> bool {
        let borde = self.ventana.get()[0] + DESHACERSE + 40.0;
        let mut van = self.tandas.iter().filter(|t| !t.vuelve);
        van.all(|t| t.paso.get()[0] >= borde)
    }
}

/// Algo pide calma, o tapa la ventana.
fn no_es_momento(s: &State) -> bool {
    s.oceano.quieto.get() || s.tranquilo || crate::vista::tapada(s)
}

/// ¿Se puede ver una ola en esa pantalla? Solo si es la que se mira.
fn puede(s: &State, donde: Pantalla) -> bool {
    let en_su_sitio = match donde {
        Pantalla::Biblioteca => {
            !matches!(
                s.biblioteca.sitio,
                Sitio::Papelera | Sitio::Semana | Sitio::Compras
            ) && !crate::musica::en_su_seccion(s)
        }
        Pantalla::Descargas => true,
        _ => false,
    };
    s.pantalla == donde && en_su_sitio && s.tsunami.listo.get() && !no_es_momento(s)
}

/// Se van a tirar esos de la Biblioteca: si son bastantes, se siguen viendo hasta que la ola se los lleve.
pub(crate) fn pedir(s: &mut State, ids: &[i64]) {
    if ids.len() >= TANDA && puede(s, Pantalla::Biblioteca) {
        s.tsunami.pedidas = Some(ids.iter().copied().collect());
        s.tsunami.pedidos += 1;
    }
}

/// De los que se iban a tirar solo se han ido esos: los demás se quedan donde estaban.
pub(crate) fn solo(s: &mut State, idos: &[i64]) {
    let idos: HashSet<i64> = idos.iter().copied().collect();
    let pedidas = &mut s.tsunami.pedidas;
    if let Some(ids) = pedidas {
        ids.retain(|id| idos.contains(id));
    }
    let pocos = pedidas.take_if(|ids| ids.len() < TANDA).is_some();
    if pocos {
        s.tsunami.preparada = None;
    }
    if pocos && !s.tsunami.retiene() {
        poner_el_indice(s);
    }
}

/// Ha acabado lo que se hacía con los archivos. `apunte`, con el que se deshace; nada, si no se ha podido.
pub(crate) fn acabar(s: &mut State, apunte: Option<i64>) {
    let Some(ids) = s.tsunami.pedidas.take() else {
        return;
    };
    let Some(apunte) = apunte.filter(|_| puede(s, Pantalla::Biblioteca)) else {
        s.tsunami.preparada = None;
        if !s.tsunami.retiene() {
            poner_el_indice(s);
        }
        return;
    };
    let cosas = Cosas {
        ids,
        ..Cosas::default()
    };
    s.tsunami.ultima = Some(Ultima {
        apuntes: vec![apunte],
        cosas: cosas.clone(),
        agua: None,
        desde: None,
    });
    crate::sonidos::pedir(s, Sonido::Vacia);
    s.tsunami.llevarse(cosas);
}

/// Se van a quitar esas de Descargas: si son bastantes, se siguen viendo hasta que la ola se las lleve.
pub(crate) fn quitar(s: &mut State, ids: &[String]) {
    if ids.len() < TANDA || !puede(s, Pantalla::Descargas) {
        return;
    }
    let suyas: HashSet<String> = ids.iter().cloned().collect();
    let filas = s.filas();
    let t = &mut s.tsunami;
    t.retenidas
        .extend(filas.into_iter().filter(|f| suyas.contains(&f.id)));
    t.retenidas_hasta = None;
    t.contestadas.retain(|id| !suyas.contains(id));
    t.quitadas = Some((suyas, None));
    t.pedidos += 1;
}

/// Ya están quitadas esas, y lo tirado se puede devolver con esos apuntes.
pub(crate) fn quitadas(s: &mut State, idas: Vec<String>, apuntes: &[i64]) {
    let idas: HashSet<String> = idas.into_iter().collect();
    if s.tsunami.quitadas.is_some() {
        s.tsunami.quitadas = None;
        if idas.len() < TANDA || !puede(s, Pantalla::Descargas) {
            // Casi ninguna se ha podido quitar, o ya no hay quien lo vea.
            s.tsunami.preparada = None;
            s.tsunami.retenidas.clear();
            return;
        }
        // Las que no, siguen en la lista.
        s.tsunami.retenidas.retain(|f| idas.contains(&f.id));
        llevarse_las_descargas(s, idas.clone());
    }
    let suya = |t: &&Tanda| !t.cosas.descargas.is_disjoint(&idas);
    let cosas = s.tsunami.tandas.iter().rfind(suya).map(|t| t.cosas.clone());
    s.tsunami.ultima = (!apuntes.is_empty() && idas.len() >= TANDA).then(|| Ultima {
        apuntes: apuntes.to_vec(),
        cosas: cosas.unwrap_or(Cosas {
            descargas: idas,
            ..Cosas::default()
        }),
        agua: None,
        desde: None,
    });
}

fn llevarse_las_descargas(s: &mut State, descargas: HashSet<String>) {
    crate::sonidos::pedir(s, Sonido::Vacia);
    // Hasta que se sepa con qué se deshace.
    s.tsunami.ultima = None;
    let cosas = Cosas {
        descargas,
        ..Cosas::default()
    };
    s.tsunami.llevarse(cosas);
}

/// El motor ya ha contestado por una.
pub(crate) fn contestada(s: &mut State, id: &str) {
    let t = &mut s.tsunami;
    let pedida = t.quitadas.as_ref().is_some_and(|(ids, _)| ids.contains(id));
    if pedida
        || t.quitandose.contains_key(id)
        || t.tandas.iter().any(|t| t.cosas.descargas.contains(id))
    {
        t.contestadas.insert(id.to_owned());
    }
}

/// Se ha pedido deshacer lo de esos apuntes. Con la ola a medias, el agua se retira ya.
pub(crate) fn deshacer(s: &mut State, apuntes: &[i64]) {
    let t = &mut s.tsunami;
    let (Some(ultima), Some(ola)) = (&t.ultima, &mut t.ola) else {
        return;
    };
    if ultima.apuntes != apuntes || ola.soltada {
        return;
    }
    s.sonidos.pedir(Sonido::Deshace);
    let otras = t.tandas.iter().filter(|x| x.cosas != ultima.cosas).count();
    if otras == 0 {
        ola.sentido = -1.0;
        return;
    }
    for tanda in &mut t.tandas {
        tanda.vuelve |= tanda.cosas == ultima.cosas;
    }
}

/// Lo de esos apuntes ha vuelto a su sitio, o no se ha podido.
pub(crate) fn vuelto(s: &mut State, apuntes: &[i64], bien: bool) {
    if s.tsunami
        .ultima
        .as_ref()
        .is_none_or(|u| u.apuntes != apuntes)
    {
        return;
    }
    if !bien {
        // Sigue borrado: el agua vuelve a avanzar.
        if let Some(ola) = &mut s.tsunami.ola {
            ola.sentido = 1.0;
        }
        for tanda in &mut s.tsunami.tandas {
            tanda.vuelve = false;
        }
        return;
    }
    let Some(ultima) = s.tsunami.ultima.take() else {
        return;
    };
    let donde = ultima.cosas.donde();
    let puede = puede(s, donde);
    let t = &mut s.tsunami;
    for id in &ultima.cosas.descargas {
        t.quitandose.remove(id);
    }
    // El que esperaba es de cuando no estaban.
    t.indice = None;
    match &mut t.ola {
        Some(ola) if !ola.soltada => ola.devuelto = true,
        _ if !puede => {}
        en_curso => {
            // Desde donde vaya la suya, o desde el final si ya pasó.
            let suya = t.tandas.drain(..).find(|x| x.cosas == ultima.cosas);
            let (desde, agua) = match suya {
                Some(suya) if en_curso.is_some() => (suya.t, suya.agua),
                suya => (DURA, ultima.agua.or(suya.and_then(|x| x.agua))),
            };
            *en_curso = Some(Ola::que_vuelve(donde));
            t.al_dia = false;
            t.por_recolocar = true;
            t.tandas = vec![Tanda::nueva(ultima.cosas, desde, agua)];
            t.poner();
        }
    }
}

/// Llega un índice de la Biblioteca. Si lo borrado aún se tiene que ver, espera; si no, lo devuelve.
pub(crate) fn esperar(s: &mut State, indice: Box<Indice>) -> Option<Box<Indice>> {
    let t = &mut s.tsunami;
    if t.retiene() {
        t.indice = Some(indice);
        return None;
    }
    t.al_dia = true;
    Some(indice)
}

/// Pone el índice que esperaba, si había.
fn poner_el_indice(s: &mut State) {
    if let Some(indice) = s.tsunami.indice.take() {
        crate::biblioteca::recibir(s, crate::biblioteca::Noticia::Indice(indice));
    }
}

/// La cresta ha pasado: se deja de enseñar lo borrado.
fn soltar(s: &mut State) {
    let t = &mut s.tsunami;
    if let Some(ola) = &mut t.ola {
        ola.soltada = true;
    }
    t.retenidas.clear();
    let van = t.tandas.iter().filter(|t| !t.vuelve && !t.de_prueba);
    let quitadas = van.flat_map(|t| &t.cosas.descargas);
    t.quitandose.extend(quitadas.map(|id| (id.clone(), None)));
    poner_el_indice(s);
}

/// Lo deshecho, ¿ya está en la lista?
fn ha_vuelto(s: &State) -> bool {
    s.tsunami.tandas.iter().all(|t| {
        let en_la_biblioteca = |id: &i64| s.biblioteca.ficha(*id).is_none_or(|f| f.e.tirado == 0);
        let descargas = &t.cosas.descargas;
        t.cosas.ids.iter().all(en_la_biblioteca)
            && (descargas.is_empty()
                || s.transferencias
                    .iter()
                    .any(|t| descargas.contains(&t.infohash)))
    })
}

/// Lo que queda por quitar de las listas, cuando el motor ya no lo tiene o no ha contestado.
fn repasar(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    let t = &mut s.tsunami;
    if t.quitandose.is_empty() && t.retenidas.is_empty() {
        t.contestadas.clear();
        return false;
    }
    let antes = (t.quitandose.len(), t.retenidas.len());
    for (id, hasta) in &mut t.quitandose {
        let tope = if t.contestadas.remove(id) {
            ahora + CONTESTADA
        } else {
            ahora + SIN_RESPUESTA
        };
        let hasta = hasta.get_or_insert(tope);
        *hasta = hasta.min(tope);
    }
    t.quitandose
        .retain(|_, hasta| hasta.is_none_or(|h| h > ahora));
    let mut falta = t
        .quitandose
        .values()
        .flatten()
        .copied()
        .fold(f64::MAX, f64::min);
    // Al volver, las filas de verdad pueden tardar un momento en estar.
    if t.ola.is_none() && t.quitadas.is_none() && !t.retenidas.is_empty() {
        let hasta = *t.retenidas_hasta.get_or_insert(ahora + CONTESTADA);
        let vivas: HashSet<&str> = s
            .transferencias
            .iter()
            .map(|t| t.infohash.as_str())
            .collect();
        let t = &mut s.tsunami;
        t.retenidas
            .retain(|f| ahora < hasta && !vivas.contains(f.id.as_str()));
        falta = falta.min(hasta);
    }
    if falta < f64::MAX {
        tx.wake_after(Duration::from_secs_f64((falta - ahora).max(0.0)));
    }
    let t = &s.tsunami;
    (t.quitandose.len(), t.retenidas.len()) != antes
}

/// Las que se están quitando de Descargas, mientras no se sabe si han podido irse todas. Si ya no hay quien vea la
/// ola, no se espera a nada. Devuelve si cambia lo que se ve y cuánto falta para volver a mirar.
fn esperar_a_las_quitadas(s: &mut State, ahora: f64, visible: bool) -> (bool, Option<Duration>) {
    let puede = visible && puede(s, Pantalla::Descargas);
    let Some((_, desde)) = &mut s.tsunami.quitadas else {
        return (false, None);
    };
    let falta = SIN_ESPERAR_MAS - (ahora - *desde.get_or_insert(ahora));
    if puede && falta > 0.0 {
        return (false, Some(Duration::from_secs_f64(falta)));
    }
    s.tsunami.quitadas = None;
    s.tsunami.preparada = None;
    s.tsunami.retenidas.clear();
    (true, None)
}

/// Dónde se está borrando algo que se llevará la ola.
fn que_se_borra(s: &State) -> Option<Pantalla> {
    let t = &s.tsunami;
    if t.pedidas.is_some() {
        Some(Pantalla::Biblioteca)
    } else {
        t.quitadas.as_ref().map(|_| Pantalla::Descargas)
    }
}

/// Avanza hasta `ahora`. Devuelve si hay que volver a montar la pantalla.
pub(crate) fn latir(s: &mut State, ahora: f64, visible: bool, tx: &mut Tx) -> bool {
    let mut cambio = repasar(s, ahora, tx);
    if std::mem::take(&mut s.tsunami.recolocada) {
        tx.animated();
        tx.wake_after(Duration::ZERO);
    } else if s.tsunami.antes.take().is_some() {
        // Ya se han visto donde estaban: ahora van a su sitio.
        tx.animated();
        cambio = true;
    }
    let (cambian, falta) = esperar_a_las_quitadas(s, ahora, visible);
    cambio |= cambian;
    if let Some(falta) = falta {
        tx.wake_after(falta);
    }
    let dt = s
        .tsunami
        .antes_de_este
        .replace(ahora)
        .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
    let esperando = que_se_borra(s).filter(|donde| visible && puede(s, *donde));
    let habia = s.tsunami.retirado > 0.0;
    if s.tsunami.retirar(esperando, dt) || esperando.is_some() {
        // Con el mar ya retirado se mueve igual: se ve que se está en ello.
        tx.wake_after(Duration::ZERO);
    }
    // La capa se pone y se quita.
    cambio |= habia != (s.tsunami.retirado > 0.0);
    let Some(ola) = &s.tsunami.ola else {
        if let Some(ultima) = &mut s.tsunami.ultima
            && ahora - *ultima.desde.get_or_insert(ahora) > SE_GUARDA
        {
            ultima.agua = None;
        }
        return cambio;
    };
    if !visible || ola.donde != s.pantalla || no_es_momento(s) {
        // Nadie la ve: queda todo como si ya hubiera pasado.
        s.tsunami.tandas.retain(|t| !t.de_prueba);
        terminar(s);
        return true;
    }
    let vuelve = |o: &Ola| o.sentido < 0.0 && o.soltada && !o.devuelto;
    let devuelto = s.tsunami.ola.as_ref().is_some_and(vuelve) && ha_vuelto(s);
    let t = &mut s.tsunami;
    if let Some(ola) = &mut t.ola {
        ola.devuelto |= devuelto;
    }
    let sigue = t.mover(dt);
    let avanza = t.ola.as_ref().is_some_and(|o| o.sentido > 0.0);
    tx.wake_after(Duration::ZERO);
    if !sigue {
        terminar(s);
        return true;
    }
    if avanza && !t.ola.as_ref().is_some_and(|o| o.soltada) && t.ha_pasado() {
        soltar(s);
        return true;
    }
    cambio
}

/// Se acabó la ola.
fn terminar(s: &mut State) {
    let Some(ola) = s.tsunami.ola.take() else {
        return;
    };
    let t = &mut s.tsunami;
    if ola.sentido < 0.0 {
        t.tandas.clear();
        poner_el_indice(s);
        return;
    }
    if t.tandas.iter().any(|t| t.de_prueba) {
        t.ola = Some(Ola {
            devuelto: true,
            ..Ola::que_vuelve(ola.donde)
        });
        return;
    }
    if !ola.soltada {
        soltar(s);
    }
    let t = &mut s.tsunami;
    if let Some(ultima) = &mut t.ultima
        && let Some(suya) = t.tandas.iter_mut().find(|x| x.cosas == ultima.cosas)
    {
        ultima.agua = suya.agua.take();
    }
    s.tsunami.tandas.retain(|t| !t.cosas.ids.is_empty());
    if s.tsunami.al_dia && !s.biblioteca.sucia && !s.biblioteca.calculando() {
        s.tsunami.tandas.clear();
    }
}

/// La Biblioteca enseña otra lista. Si ya es la de después de borrar, lo que se llevó la ola no está en ella.
pub(crate) fn olvidar(s: &mut State, antes: &Arc<Vec<Entrada>>) {
    let t = &mut s.tsunami;
    if !t.al_dia {
        return;
    }
    if std::mem::take(&mut t.por_recolocar) {
        t.recolocada = true;
        t.antes = Some(Arc::clone(antes));
    }
    if t.ola.is_none() {
        t.tandas.clear();
    }
}

impl State {
    /// Las filas que se ven en Descargas: con las que la ola aún no se ha llevado y sin las que ya, aunque el
    /// motor tarde en soltarlas.
    pub(crate) fn filas_a_la_vista(&self) -> Vec<Fila> {
        let t = &self.tsunami;
        let mut filas = self.filas();
        if !t.quitandose.is_empty() {
            filas.retain(|f| !t.quitandose.contains_key(&f.id));
        }
        if !t.retenidas.is_empty() {
            let estan: HashSet<String> = filas.iter().map(|f| f.id.clone()).collect();
            let faltan = t.retenidas.iter().filter(|f| !estan.contains(&f.id));
            filas.extend(faltan.cloned());
            self.en_su_orden(&mut filas);
        }
        filas
    }
}

#[cfg(debug_assertions)]
pub(crate) use prueba::lanzar;

/// Para verla sin borrar nada: se lleva unas cuantas de las que se ven y las devuelve.
#[cfg(debug_assertions)]
mod prueba {
    use super::{Cosas, State};
    use crate::state::Pantalla;

    pub(crate) fn lanzar(s: &mut State) {
        // Una sí y dos no, para que se vea que lo demás se queda.
        const HASTA: usize = 40;
        let salteadas = |i: usize| i % 3 != 1;
        let mut cosas = Cosas::default();
        match s.pantalla {
            Pantalla::Biblioteca => {
                let entradas = s.biblioteca.entradas.iter().take(HASTA).enumerate();
                cosas.ids = entradas
                    .filter(|(i, _)| salteadas(*i))
                    .flat_map(|(_, e)| e.ids.iter().copied())
                    .collect();
            }
            Pantalla::Descargas => {
                let filas = s.filas().into_iter().take(HASTA).enumerate();
                cosas.descargas = filas
                    .filter(|(i, _)| salteadas(*i))
                    .map(|(_, f)| f.id)
                    .collect();
            }
            _ => s.ir_a(Pantalla::Biblioteca),
        }
        s.tsunami.llevarse(cosas);
        if let Some(tanda) = s.tsunami.tandas.last_mut() {
            tanda.de_prueba = true;
        }
    }
}

#[cfg(test)]
#[path = "tsunami/pruebas.rs"]
mod pruebas;
