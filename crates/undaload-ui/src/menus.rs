//! Los menús: el del botón derecho, el de «…» y cualquier lista de órdenes que se abra sobre algo.
//!
//! Hay una tabla ([`tabla`]) que dice de cada orden su dibujo, su tecla y en qué grupo va, y una pieza
//! ([`crate::vista::menu`]) que los pinta todos. Quien abre uno solo dice sobre qué ([`Sobre`]) o qué líneas lleva.
//!
//! Todos pasan por `Tx::popup_menu`, también los que abre Rune por su cuenta (campos de texto, texto elegido,
//! enlaces). La app se los queda ([`atender`]) y los pinta con su vidrio; sin eso saldrían los de macOS, con las
//! mismas órdenes.

pub(crate) mod abierto;
pub(crate) mod apretar;
pub(crate) mod fuera;
pub(crate) mod sobre;
pub(crate) mod tabla;

use rune::{
    Icon, KeyEvent, PointerButton, PopupAnchor, PopupEntry, PopupItem, PopupMenu, PopupMenuRequest,
    Tx, WakeKey,
};

use abierto::{Abierto, Pide};
pub(crate) use sobre::{Sobre, abrir, al_pulsar, hacer, hoja};

use crate::state::State;

/// Lo que se ve de una orden en un menú.
#[derive(Clone, Debug)]
pub(crate) struct Linea {
    pub id: String,
    pub nombre: String,
    pub icono: Option<&'static Icon>,
    /// Su tecla, como se escribe en un Mac.
    pub tecla: String,
    /// Para lo que se pone y se quita: si está puesto.
    pub marcada: Option<bool>,
    /// Por qué ahora no se puede. Sale apagada y lo dice debajo.
    pub no: Option<String>,
    /// Quita o borra algo.
    pub quita: bool,
    /// Lo que se abre a su lado.
    pub dentro: Option<Hoja>,
}

impl Linea {
    pub fn nueva(id: impl Into<String>, nombre: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            nombre: nombre.into(),
            icono: None,
            tecla: String::new(),
            marcada: None,
            no: None,
            quita: false,
            dentro: None,
        }
    }

    pub fn icono(mut self, icono: &'static Icon) -> Self {
        self.icono = Some(icono);
        self
    }

    pub fn marcada(mut self, puesta: bool) -> Self {
        self.marcada = Some(puesta);
        self
    }

    pub fn se_puede(&self) -> bool {
        self.no.is_none()
    }

    fn para_macos(&self) -> PopupItem {
        let mut item = PopupItem::new(&self.id, &self.nombre)
            .enabled(self.se_puede())
            .checked(self.marcada == Some(true))
            .destructive(self.quita);
        if let Some(no) = &self.no {
            item = item.badge(no);
        }
        match crate::llegar::atajos::leida(&self.tecla) {
            Some(tecla) => item.key_equivalent(tecla),
            None => item,
        }
    }
}

/// Un menú, o lo que se abre al lado de una de sus líneas: grupos separados por una raya.
#[derive(Clone, Debug, Default)]
pub(crate) struct Hoja {
    pub cabecera: Option<Cabecera>,
    pub grupos: Vec<Vec<Linea>>,
}

impl Hoja {
    pub fn de(lineas: Vec<Linea>) -> Self {
        Self::con_grupos(vec![lineas])
    }

    pub fn con_grupos(grupos: Vec<Vec<Linea>>) -> Self {
        Self {
            cabecera: None,
            grupos: grupos.into_iter().filter(|g| !g.is_empty()).collect(),
        }
    }

    pub fn vacia(&self) -> bool {
        self.grupos.is_empty()
    }

    /// Todas sus líneas, sin las de dentro.
    pub fn lineas(&self) -> impl Iterator<Item = &Linea> {
        self.grupos.iter().flatten()
    }

    /// La línea con ese identificador, también dentro de otra.
    #[cfg(test)]
    pub fn buscar(&self, id: &str) -> Option<&Linea> {
        self.lineas().find_map(|l| match &l.dentro {
            Some(dentro) => dentro.buscar(id),
            None => (l.id == id).then_some(l),
        })
    }

    /// Lo mismo, como lo entiende Rune.
    pub fn para_macos(&self) -> PopupMenu {
        let mut menu = PopupMenu::new();
        if let Some(c) = &self.cabecera {
            menu = menu
                .item(PopupItem::new(CABECERA, &c.titulo).enabled(false))
                .separator();
        }
        for (i, grupo) in self.grupos.iter().enumerate() {
            if i > 0 {
                menu = menu.separator();
            }
            for l in grupo {
                menu = match &l.dentro {
                    Some(dentro) => menu.submenu(&l.nombre, dentro.para_macos()),
                    None => menu.item(l.para_macos()),
                };
            }
        }
        menu
    }

    /// Uno que viene hecho: los de los campos de texto, el texto elegido y los enlaces, que abre Rune.
    fn de_macos(menu: &PopupMenu) -> Self {
        let mut grupos = vec![Vec::new()];
        for entrada in menu.entries() {
            let linea = match entrada {
                PopupEntry::Item(i) => {
                    let mut l = Linea::nueva(i.id(), i.title());
                    l.icono = tabla::icono_de(i.id());
                    l.marcada = i.is_checked().then_some(true);
                    l.quita = i.is_destructive();
                    l.tecla = i
                        .key_equivalent_shortcut()
                        .map(|t| crate::llegar::atajos::visible(&t.to_string()))
                        .unwrap_or_default();
                    if !i.is_enabled() {
                        l.no = Some(i.badge_text().unwrap_or_default().to_owned());
                    }
                    l
                }
                PopupEntry::Submenu {
                    title,
                    menu,
                    enabled,
                    ..
                } => {
                    let mut l = Linea::nueva(format!("dentro-{title}"), title);
                    if *enabled {
                        l.dentro = Some(Self::de_macos(menu));
                    } else {
                        l.no = Some(String::new());
                    }
                    l
                }
                _ => {
                    grupos.push(Vec::new());
                    continue;
                }
            };
            if let Some(ultimo) = grupos.last_mut() {
                ultimo.push(linea);
            }
        }
        Self::con_grupos(grupos)
    }
}

/// Despierta para cambiar de línea cuando el puntero se para de camino a lo abierto.
const GRACIA: WakeKey = WakeKey::new(0x6d65_6e75);

/// Con qué va el nombre de lo elegido cuando el menú lo pinta macOS.
const CABECERA: &str = "cabecera";

/// Sobre qué se actúa: su miniatura, su nombre y qué es.
#[derive(Clone, Debug)]
pub(crate) struct Cabecera {
    pub titulo: String,
    pub que_es: String,
    pub dibujo: Dibujo,
}

#[derive(Clone, Debug)]
pub(crate) enum Dibujo {
    Icono(&'static Icon),
    /// Una descarga de la lista.
    Descarga(String),
    /// Algo de la Biblioteca.
    Suyo(i64),
    /// Algo encontrado.
    Resultado(Box<crate::state::Resultado>),
    /// Una obra de la que solo se sabe el título.
    Obra(undaload_sources::Category, String),
}

#[derive(Clone, Copy, Debug)]
enum Gesto {
    Tecla,
    /// Con el botón derecho abajo todavía, y dónde.
    Apretado([f32; 2]),
}

/// Los de una app: el que se está formando y el que está abierto.
#[derive(Debug, Default)]
pub(crate) struct Menus {
    /// El que se acaba de pedir, con todo lo que Rune no lleva: la cabecera, los dibujos y los porqués.
    pedido: Option<Hoja>,
    /// Con qué se ha pedido, si lo dice algo.
    gesto: Option<Gesto>,
    pub abierto: Option<Abierto>,
}

impl Menus {
    /// ¿Hay uno a la vista?
    pub fn hay(&self) -> bool {
        self.abierto.as_ref().is_some_and(Abierto::sigue)
    }

    /// El botón ya se ha soltado: lo que se abra después es de otro gesto.
    fn soltado(&mut self) {
        if matches!(self.gesto, Some(Gesto::Apretado(_))) {
            self.gesto = None;
        }
    }
}

/// Una pantalla con su menú en lo que queda vacío. El texto que se puede elegir sigue teniendo el suyo.
pub(crate) fn con_fondo(pieza: rune::El, sobre: Sobre) -> rune::El {
    rune::el()
        .key("fondo-con-menu")
        .w_full()
        .h_full()
        .on_secondary_press(al_pulsar(sobre))
        .child(con_su_texto(pieza))
}

/// Lo que hay dentro sigue teniendo su menú de copiar lo elegido, aunque esté en algo que tiene otro.
pub(crate) fn con_su_texto(pieza: rune::El) -> rune::El {
    pieza.selection_menu(|_: &State, _, menu| menu, |_: &mut State, _, _, _| {})
}

/// Encima de sus palabras sale lo de copiar lo elegido y, detrás, el menú de lo que son: en un mensaje corto no hay otro
/// sitio donde pulsar.
pub(crate) fn con_su_texto_y(pieza: rune::El, sobre: Sobre) -> rune::El {
    let suyo = sobre.clone();
    pieza.selection_menu(
        move |s: &State, _, menu| {
            let mut menu = menu.separator();
            for l in hoja(s, &sobre).lineas() {
                menu = menu.item(l.para_macos());
            }
            menu
        },
        move |s: &mut State, orden, _, tx| hacer(s, &suyo, orden, tx),
    )
}

/// Abre un menú con esas líneas.
pub(crate) fn abrir_hoja(
    s: &mut State,
    hoja: Hoja,
    ancla: impl Into<PopupAnchor>,
    tx: &mut Tx,
    al_elegir: impl FnOnce(&mut State, &str, &mut Tx) + 'static,
) {
    if hoja.vacia() {
        return;
    }
    let suyo = hoja.para_macos();
    s.menus.pedido = Some(hoja);
    tx.popup_menu(suyo, ancla, move |s: &mut State, elegido, tx| {
        s.menus.abierto = None;
        // Si lo ha pintado macOS, nadie lo ha recogido.
        s.menus.pedido = None;
        // Con el menú encima no se ha escondido lo que estaba asomado.
        tx.request_poll();
        if let Some(elegido) = elegido {
            al_elegir(s, elegido, tx);
        }
    });
}

/// Uno abierto, para las escenas, con esas líneas señaladas o abiertas.
pub(crate) fn de_muestra(s: &mut State, sobre: Sobre, donde: [f32; 2], por: &[&str]) {
    let hoja = hoja(s, &sobre);
    let mut suyo = Abierto::de_muestra(hoja, donde, por);
    suyo.muestra = Some(sobre);
    s.menus.abierto = Some(suyo);
}

/// Se ha pedido un menú en esta ventana: lo pinta la app.
pub(crate) fn atender(s: &mut State, pedido: PopupMenuRequest, tx: &mut Tx) {
    let guardado = s.menus.pedido.take();
    let hoja = guardado
        .filter(|h| h.para_macos() == *pedido.menu())
        .unwrap_or_else(|| Hoja::de_macos(pedido.menu()));
    let mut nuevo = Abierto::nuevo(hoja, pedido, tx);
    let m = &mut s.menus;
    match m.gesto.take() {
        Some(Gesto::Tecla) => nuevo.empezar(),
        Some(Gesto::Apretado(donde)) => nuevo.apretar(donde),
        None => {}
    }
    m.abierto = Some(nuevo);
}

/// El abierto, si aún espera respuesta.
fn vivo(s: &mut State) -> Option<&mut Abierto> {
    s.menus.abierto.as_mut().filter(|a| a.sigue())
}

/// Hace lo que pide una tecla o un clic.
pub(crate) fn pide(s: &mut State, que: Pide, tx: &mut Tx) {
    let Some(a) = vivo(s) else { return };
    if a.fuera.get() && a.ventana.as_deref() != tx.window_key() {
        return fuera::contestar(que);
    }
    responder(s, que, tx);
}

/// Lo contesta la ventana que pidió el menú.
fn responder(s: &mut State, que: Pide, tx: &mut Tx) {
    let Some(a) = vivo(s) else { return };
    if let Some(sobre) = a.muestra.clone().filter(|_| que != Pide::Nada) {
        s.menus.abierto = None;
        if let Pide::Elegir(id) = que {
            hacer(s, &sobre, &id, tx);
        }
        return;
    }
    match que {
        Pide::Nada => {}
        Pide::Elegir(id) => tx.resolve_popup_menu(Some(&id)),
        Pide::Cerrar => tx.resolve_popup_menu(None),
    }
}

/// Una tecla. Mientras hay un menú, son todas suyas; las demás veces solo se apunta que se ha usado el teclado.
pub(crate) fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let ahora = tx.clock();
    let Some(a) = vivo(s) else {
        // Si esta tecla abre uno, se empieza en su primera línea.
        s.menus.gesto = Some(Gesto::Tecla);
        return false;
    };
    let que = a.tecla(ev, ahora);
    pide(s, que, tx);
    true
}

/// Se ha pulsado un botón del ratón: lo que se abra ahora no viene del teclado, ni de otro clic de antes.
pub(crate) fn con_el_raton(s: &mut State, boton: PointerButton) {
    let gesto = &mut s.menus.gesto;
    let sigue = matches!(gesto, Some(Gesto::Apretado(_))) && boton == PointerButton::Secondary;
    if !sigue {
        *gesto = None;
    }
}

/// Se ha apretado el botón derecho: el menú sale ya, y al soltarlo se elige.
fn apretado(s: &mut State, donde: [f32; 2]) {
    let m = &mut s.menus;
    m.gesto = Some(Gesto::Apretado(donde));
    // Lo que tardara en llegar a la ventana no importa: si ya se ha abierto, lo sabe igual.
    if let Some(a) = m.abierto.as_mut().filter(|a| a.sigue()) {
        a.apretar(donde);
    }
}

pub(crate) fn mover(s: &mut State, p: [f32; 2], tx: &mut Tx) {
    let ahora = tx.clock();
    if let Some(hasta) = vivo(s).and_then(|a| a.mover(p, ahora)) {
        tx.wake_at_key(GRACIA, hasta);
    }
}

pub(crate) fn pulsar(s: &mut State, p: [f32; 2], tx: &mut Tx) {
    if let Some(que) = vivo(s).map(|a| a.pulsar(p)) {
        pide(s, que, tx);
    }
}

/// Se suelta el botón con el que se abrió.
pub(crate) fn soltar(s: &mut State, p: [f32; 2], tx: &mut Tx) {
    let ahora = tx.clock();
    if let Some(que) = vivo(s).map(|a| a.soltar(p, ahora)) {
        pide(s, que, tx);
    }
}

pub(crate) fn elegir_la(s: &mut State, n: usize, i: usize, tx: &mut Tx) {
    if let Some(que) = vivo(s).map(|a| a.elegir_la(n, i)) {
        pide(s, que, tx);
    }
}

pub(crate) fn rodar(s: &mut State, n: usize, cuanto: f32) {
    if let Some(a) = vivo(s) {
        a.rodar(n, cuanto);
    }
}

/// Lo que pasa con el tiempo. Dice si algo ha cambiado.
pub(crate) fn latir(s: &mut State, ahora: f64) -> bool {
    if let Some(a) = vivo(s) {
        return a.latir(ahora);
    }
    // Lo ha cerrado Rune: se ha ido a otra app, o ya no está lo que lo abrió.
    s.menus.abierto.take().is_some()
}

/// Lo que se puede elegir en un menú, también dentro de otra línea y en el orden en que se ve.
#[cfg(test)]
pub(crate) fn elegibles(menu: &PopupMenu) -> Vec<String> {
    let mut hay = Vec::new();
    for entrada in menu.entries() {
        match entrada {
            PopupEntry::Item(i) if i.is_enabled() => hay.push(i.title().to_owned()),
            PopupEntry::Submenu { menu, .. } => hay.extend(elegibles(menu)),
            _ => {}
        }
    }
    hay
}

#[cfg(test)]
mod pruebas;
