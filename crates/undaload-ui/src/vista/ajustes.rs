//! Ajustes: lo que se puede cambiar y con qué cuenta la app en este Mac.

use std::time::Duration;

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::LoginItemStatus;
use rune::{El, Key, KeyEvent, TextStyle, Tx, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, IconButton, IconButtonVariant, Select, SelectAppearance, Slider, Switch,
    TextInput,
};
use rune_notify::Permission;
use undaload_brain::significado::EstadoSignificado;
use undaload_engines::EngineKind;
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_engines::piezas::{EstadoPieza, Situacion};
use undaload_engines::rqbit::RED_POR_ELEGIR;
use undaload_engines::salud::{Averia, Remedio};
use undaload_sources::red_privada::{EstadoTor, Via};

use super::Lienzo;
use super::bloques::{ENTRE, bloque};
use super::marea::olita;
use super::piezas::{
    DIANA, Desliza, Diana as _, al_borde, avance_largo, cabecera_en, cuerpo, dato, estado,
    letra_grande, margen,
};
use super::trama::{Agua, tramado};
use super::vidrio::{HACIA_ABAJO, desplegar};
use crate::adultos::Adultos;
use crate::al_dia::{self, Gesto};
use crate::bloqueo::Lista;
use crate::desinstalar::Quitable;
use crate::formato;
use crate::icons;
use crate::llegar::{atajos, buscar};
use crate::marcha::{ConAlgo, SinNada};
use crate::modelo::Modelo;
use crate::piezas::Que;
use crate::preferencias::{
    self, A_COMPARTIR, Cuando, Cuantas, CuantoSeComparte, Dias, Horas, Preferencias, Tramo,
};
use crate::runtime;
use crate::sonidos::Prueba;
use crate::state::{Dialogo, Pantalla, State, Tono};
use crate::theme::Tema;
use crate::velocidad::{self, Cual};
use crate::vista::tira;
use undaload_engines::fallos::HaFallado as _;

pub(crate) mod partes;

/// Lo que se desliza.
const CUERPO: &str = "ajustes";

/// Desplegable abierto y lo que ofrecen.
#[derive(Clone, Debug, Default)]
pub struct Selectores {
    /// Clave del que está abierto.
    pub abierto: Option<&'static str>,
    /// Túneles de red disponibles.
    pub tuneles: Vec<undaload_sistema::tuneles::Tunel>,
    /// Si el bloque «Avanzado» está desplegado.
    pub avanzado: Option<bool>,
    /// El apartado que se está leyendo.
    pub apartado: Apartado,
    /// En el índice hay más de los que caben.
    pub indice_sigue: bool,
    /// Al que hay que bajar en cuanto se vea la pantalla.
    pub pedido: Option<Apartado>,
    /// Desde cuándo se espera a que el cuadro que lo pidió deje de leerse.
    pub desde: Option<f64>,
    /// Lo que se escribe para encontrar un ajuste.
    pub filtro: rune::TextEdit,
    /// Lo que se busca no lo dice ninguno. Lo sabe la vista, y de ello depende el agua.
    pub nada_hallado: std::cell::Cell<bool>,
    /// Puerto alternativo que se está escribiendo.
    pub puerto: rune::TextEdit,
    /// Se ha elegido «Otro…» y se está escribiendo cuál.
    pub otro_puerto: bool,
    /// Error al guardar un puerto alternativo.
    pub error_puerto: Option<String>,
    /// Los ajustes con la explicación entera a la vista.
    pub explicados: std::collections::BTreeSet<String>,
    /// Lo que ya está montado de la pantalla.
    pub(crate) partes: partes::Partes,
}

/// Una fila, y las palabras por las que se encuentra.
pub(super) struct Ajuste {
    /// Cómo se llama, si se llega a él por su nombre.
    nombre: String,
    /// Tal como se escribe: solo se prepara para comparar cuando se busca algo.
    dice: String,
    el: El,
}

impl Ajuste {
    pub(super) fn nuevo(dice: &str, el: El) -> Self {
        Self {
            nombre: String::new(),
            dice: dice.to_owned(),
            el,
        }
    }

    /// Con algo más a la vista debajo, dentro de la misma fila.
    fn con_debajo(mut self, dice: &str, debajo: El) -> Self {
        self.dice.push(' ');
        self.dice.push_str(dice);
        self.el = col().w_full().child(self.el).child(debajo.pb(12.0));
        self
    }

    pub(super) fn llamado(mut self, nombre: &str) -> Self {
        nombre.clone_into(&mut self.nombre);
        self
    }

    /// Otras palabras con las que se puede buscar.
    pub(super) fn tambien(mut self, palabras: &str) -> Self {
        self.dice.push(' ');
        self.dice.push_str(palabras);
        self
    }

    pub(super) fn con(mut self, cambio: impl FnOnce(El) -> El) -> Self {
        self.el = cambio(self.el);
        self
    }

    /// Algo más, pegado a la fila: un aviso o un botón que es suyo.
    pub(super) fn debajo(self, mas: Option<El>) -> Self {
        match mas {
            Some(mas) => self.con(|fila| col().w_full().child(fila).child(mas)),
            None => self,
        }
    }
}

/// Con qué se cambia un ajuste, y dónde va en una ventana estrecha.
pub(super) struct Mando {
    pub(super) el: El,
    sitio: Sitio,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sitio {
    /// Siempre a la derecha: es pequeño.
    AlLado,
    /// A la derecha si la explicación es corta; si no, a su lado la dejaría en una tira de palabras.
    SegunQuepa,
    Debajo,
}

impl Mando {
    /// Un interruptor y, si lo hay, su botón: con él al lado ya no es pequeño.
    fn con_boton(boton: Option<El>, interruptor: Self) -> Self {
        let sitio = if boton.is_some() {
            Sitio::SegunQuepa
        } else {
            Sitio::AlLado
        };
        let el = row()
            .gap(12.0)
            .items_center()
            .children(boton)
            .child(interruptor.el);
        Self { el, sitio }
    }

    /// Uno pequeño: siempre a la derecha, y así cae en el mismo sitio en todas las filas de su bloque.
    pub(super) fn pequeno(el: El) -> Self {
        Self {
            el,
            sitio: Sitio::AlLado,
        }
    }

    /// Uno ancho, que en estrecho no deja sitio ni al nombre.
    pub(super) fn ancho(el: El) -> Self {
        Self {
            el,
            sitio: Sitio::Debajo,
        }
    }
}

impl From<El> for Mando {
    fn from(el: El) -> Self {
        Self {
            el,
            sitio: Sitio::SegunQuepa,
        }
    }
}

/// Los ajustes que van juntos.
pub(super) struct Grupo {
    de: Apartado,
    titulo: &'static str,
    ajustes: Vec<Ajuste>,
}

impl Grupo {
    pub(super) fn nuevo(de: Apartado, titulo: &'static str, ajustes: Vec<Ajuste>) -> Self {
        Self {
            de,
            titulo,
            ajustes,
        }
    }

    /// Lo que queda al buscar; con el título, entero. `por_nombre`, los que encuentra la paleta con lo mismo.
    fn que_digan(mut self, buscado: &str, por_nombre: &[&str]) -> Self {
        use crate::llegar::buscar::dice;
        let palabras: Vec<&str> = buscado.split_whitespace().collect();
        let titulo = undaload_idioma::texto(self.titulo);
        let de = formato::llano(&format!(
            "{} {titulo} {}",
            self.titulo,
            self.de.nombres()[1]
        ));
        self.ajustes.retain(|a| {
            por_nombre.contains(&a.nombre.as_str()) || {
                let suyo = formato::llano(&a.dice);
                palabras.iter().all(|p| dice(&de, p) || dice(&suyo, p))
            }
        });
        self
    }
}

/// Los apartados, en el orden en que van uno debajo de otro.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Apartado {
    #[default]
    Aspecto,
    Descargas,
    Conexion,
    Privacidad,
    Seguridad,
    Mac,
    Piezas,
    Avanzado,
}

impl Apartado {
    pub const TODOS: [Self; 8] = [
        Self::Aspecto,
        Self::Descargas,
        Self::Conexion,
        Self::Privacidad,
        Self::Seguridad,
        Self::Mac,
        Self::Piezas,
        Self::Avanzado,
    ];

    /// Como se dice en una lista.
    pub(crate) fn nombre(self) -> &'static str {
        self.nombres()[0]
    }

    /// En el índice, corto; encima de lo suyo, entero.
    fn nombres(self) -> [&'static str; 2] {
        match self {
            Self::Aspecto => [t!("Aspecto"); 2],
            Self::Descargas => [t!("Descargas"); 2],
            Self::Conexion => [t!("Conexión"); 2],
            Self::Privacidad => [t!("Privacidad"); 2],
            Self::Seguridad => [t!("Seguridad"); 2],
            Self::Mac => [t!("En el Mac"), t!("Undaload en el Mac")],
            Self::Piezas => [t!("Undaload"), t!("Undaload se encarga")],
            Self::Avanzado => [t!("Avanzado"); 2],
        }
    }

    fn iconos(self) -> [&'static rune::Icon; 2] {
        use icons::grande;
        match self {
            Self::Aspecto => [&icons::GOTA, &grande::GOTA],
            Self::Descargas => [&icons::DESCARGA, &grande::DESCARGA],
            Self::Conexion => [&icons::RED, &grande::RED],
            Self::Privacidad => [&icons::PRIVADA, &grande::PRIVADA],
            Self::Seguridad => [&icons::SALUD, &grande::SALUD],
            Self::Mac => [&icons::PORTATIL, &grande::PORTATIL],
            // «Undaload» lleva su marca: el escudo es de Seguridad.
            Self::Piezas => [&icons::MARCA, &icons::MARCA],
            Self::Avanzado => [&icons::AJUSTES, &grande::AJUSTES],
        }
    }

    pub(crate) fn clave(self) -> String {
        format!("apartado-{}", self.nombres()[0])
    }
}

/// Abre Ajustes por un apartado, desde cualquier sitio de la app.
pub(crate) fn abrir_por(s: &mut State, cual: Apartado) {
    s.ir_a(crate::state::Pantalla::Ajustes);
    // Con algo escrito en el buscador solo se vería lo que lo dice.
    s.selectores.filtro = rune::TextEdit::new("");
    // Va a un apartado, no a donde se dejó.
    s.donde.ya_dicho();
    s.selectores.pedido = Some(cual);
}

/// Lleva a la búsqueda privada y pone ahí el foco, también si ya se estaba en Ajustes.
pub(crate) fn abrir_la_privada(s: &mut State) {
    s.ir_a(crate::state::Pantalla::Ajustes);
    s.selectores.filtro = rune::TextEdit::new("");
    let nombre = t!("Búsqueda privada");
    let hay_boton = match s.via {
        _ if s.sin_red => false,
        Via::Esperando => true,
        Via::Tor => matches!(s.tor, EstadoTor::Fallo(_)),
        Via::Avisando | Via::Normal => false,
    };
    let foco = if hay_boton {
        OTRA_VEZ_TOR.to_owned()
    } else {
        format!("interruptor-{nombre}")
    };
    s.donde.ensenar(format!("ajuste-{nombre}"), foco);
}

const OTRA_VEZ_TOR: &str = "volver-a-probar-tor";
const SI_TOR_FALLA: &str = "si-tor-falla";

fn si_tor_falla(s: &State) -> Opciones {
    Opciones {
        clave: SI_TOR_FALLA,
        nombre: t!("Si Tor falla"),
        valores: vec![
            t!("Seguir por mi conexión").to_owned(),
            t!("Parar y esperar").to_owned(),
        ],
        actual: usize::from(s.preferencias.si_tor_falla_esperar),
        elegir: |s, i| crate::si_tor_falla::elegir(s, i == 1),
    }
}

/// Lleva a lo que necesita atención, que va encima de los apartados y tiene ahí su botón.
pub(crate) fn abrir_lo_averiado(s: &mut State) {
    s.ir_a(crate::state::Pantalla::Ajustes);
    s.selectores.filtro = rune::TextEdit::new("");
    s.donde.ensenar(ATENCION.to_owned(), "arreglar-0");
}

/// La clave de lo que la app no ha podido arreglar sola.
const ATENCION: &str = "necesita-atencion";

/// Lo mismo desde un cuadro: primero se cierra y, cuando ya no se lee, empieza el viaje.
pub(crate) fn abrir_tras_el_cuadro(s: &mut State, cual: Apartado) {
    s.dialogo = None;
    s.selectores.filtro = rune::TextEdit::new("");
    s.selectores.pedido = Some(cual);
}

/// Lleva al apartado pedido. Devuelve si aún hay que esperar.
pub(crate) fn llevar(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    /// Lo que tarda un cuadro en dejar de leerse.
    const ESPERA: f64 = 0.12;
    let Some(cual) = s.selectores.pedido else {
        return false;
    };
    if s.pantalla != crate::state::Pantalla::Ajustes {
        let desde = *s.selectores.desde.get_or_insert(ahora);
        if ahora - desde < ESPERA && !s.oceano.quieto.get() {
            return true;
        }
        s.ir_a(crate::state::Pantalla::Ajustes);
    }
    s.selectores.desde = None;
    s.selectores.pedido = None;
    ir_al_apartado(s, tx, cual);
    false
}

/// Baja hasta un apartado.
pub(crate) fn ir_al_apartado(s: &mut State, tx: &mut Tx, cual: Apartado) {
    s.selectores.apartado = cual;
    if cual == Apartado::Avanzado {
        s.selectores.avanzado = Some(true);
    }
    s.donde.ya_dicho();
    s.selectores.partes.enteros();
    tx.scroll_key_to(cual.clave(), 0.0);
    tx.scroll_into_view_in(INDICE, format!("ir-a-{}", cual.nombres()[0]));
}

/// Todos los apartados a mano, con el mismo gesto que las categorías de Buscar. El elegido es el que se
/// está leyendo. Empieza donde la columna y, si hay panel a la derecha, sigue por él; si ni así caben, una punta
/// dice que hay más y los trae.
fn indice(s: &State, l: &Lienzo) -> El {
    /// Entre la última que se ve y la punta.
    const AIRE: f32 = 4.0;
    // Hasta cerca del canto del panel, que es una sola línea.
    let sobra = ((l.panel - ANCHO) * 0.5 - 8.0).max(0.0);
    let ancho = (l.panel - 2.0 * margen(l)).min(ANCHO) + sobra;
    let lado = l.k.text_size(26.0);
    let sigue = s.selectores.indice_sigue;
    let fichas = row()
        .key(INDICE)
        .role("group")
        .label(t!("Apartados"))
        .w(if sigue { ancho - lado - AIRE } else { ancho })
        .gap(2.0)
        .pb(10.0)
        .deslizar_de_lado()
        .on_scroll_offset_state(move |s: &mut State, p, tx: &mut Tx| {
            // Sin la punta se vería eso más: si con ello caben, no hace falta.
            let punta = if s.selectores.indice_sigue {
                lado + AIRE
            } else {
                0.0
            };
            let sigue = p.offset[0] + punta + 2.0 < p.max[0];
            if s.selectores.indice_sigue == sigue {
                tx.live_only();
            }
            s.selectores.indice_sigue = sigue;
        })
        .children(Apartado::TODOS.map(|cual| {
            let elegido = s.selectores.apartado == cual;
            let tinta = l.tk.tinta[usize::from(!elegido)];
            let [nombre, _] = cual.nombres();
            let ficha = row()
                .key(format!("ir-a-{cual:?}"))
                .role("button")
                .label(crate::idioma::dicho(tf!("Ir a {nombre}")))
                .checked(elegido)
                .h(l.k.text_size(26.0))
                .px(8.0)
                .gap(6.0)
                .items_center()
                .radius(l.tk.r_chip)
                .press_scale(0.97)
                .on_press(move |s: &mut State, tx: &mut Tx| ir_al_apartado(s, tx, cual))
                .child(icon(cual.iconos()[0], 16.0).color(tinta))
                .child(text(nombre).font(l.k.ty.ui).color(tinta));
            let ficha = super::piezas::anillo_por_dentro(l, ficha);
            if elegido {
                ficha.fill(l.tk.fill[2])
            } else {
                ficha.hover_fill(l.tk.fill[1])
            }
        }));
    let mas = sigue.then(|| {
        row()
            .key("mas-apartados")
            // Con el teclado se llega a cada apartado, y al llegar se ve: esto es para el ratón.
            .label(t!("Ver los demás apartados"))
            .a11y_hidden()
            .focusable(false)
            .absolute(ancho - lado, 0.0)
            .size(lado, lado)
            .center()
            .radius(l.tk.r_chip)
            .hover_fill(l.tk.fill[1])
            .press_scale(0.94)
            .transition(rune::Transition::none())
            .on_press(|_: &mut State, tx: &mut Tx| {
                let ultimo = Apartado::TODOS[Apartado::TODOS.len() - 1].nombres()[0];
                tx.scroll_into_view_in(INDICE, format!("ir-a-{ultimo}"));
            })
            .child(
                icon(&icons::PUNTA_ABAJO, 16.0)
                    .color(l.tk.tinta[0])
                    .rotate(-std::f32::consts::FRAC_PI_2),
            )
    });
    el().w_full().max_w(ANCHO).child(fichas).children(mas)
}

/// La cabecera de un apartado: qué es, con su icono, y en una línea cómo está o para qué sirve.
fn encabezado(s: &State, l: &Lienzo, cual: Apartado) -> El {
    /// Más de lo que mide Ajustes entero, con todo desplegado y la letra más grande.
    const TODO_LO_DE_ARRIBA: f32 = 100_000.0;
    use crate::conexion::Gravedad;
    let normal = (0.5, Agua::Marea);
    let (dicho, agua) = match cual {
        Apartado::Aspecto => (t!("Cómo se ve y cuánto cabe").to_owned(), normal),
        Apartado::Descargas => (
            t!("Dónde quedan, a qué ritmo y lo que se hace solo").to_owned(),
            normal,
        ),
        Apartado::Conexion => {
            let c = crate::conexion::de(s);
            let agua = match c.gravedad {
                Gravedad::Bien => (1.0, Agua::Marea),
                Gravedad::Normal => normal,
                Gravedad::Aviso => (0.3, Agua::De(l.tk.warn)),
            };
            (c.texto.to_owned(), agua)
        }
        Apartado::Privacidad => (
            t!("Qué sale de este Mac y qué se queda en él").to_owned(),
            normal,
        ),
        Apartado::Seguridad => (
            t!("Lo que ya está en tu Mac, haya venido de donde haya venido").to_owned(),
            normal,
        ),
        Apartado::Mac => (este_mac(s), normal),
        Apartado::Piezas => (
            t!("Lo que instala, renueva y vigila por su cuenta").to_owned(),
            normal,
        ),
        Apartado::Avanzado => (t!("Para quien quiera afinar la red").to_owned(), normal),
    };
    let [_, nombre] = cual.nombres();
    let primero = cual == Apartado::TODOS[0];
    row()
        .key(cual.clave())
        .w_full()
        .pt(if primero { 10.0 } else { 44.0 })
        .pb(14.0)
        .gap(14.0)
        .items_center()
        // Un apartado empieza a leerse cuando su cabecera entra en el tercio de arriba, y sigue leyéndose aunque se vaya
        // por encima. Mirando solo ese tercio, un golpe largo de rueda se saltaba las que lo cruzaban de una vez.
        .on_intersection(
            rune::IntersectionSpec::new().root(CUERPO).root_margin([
                TODO_LO_DE_ARRIBA,
                0.0,
                -l.alto * 0.55,
                0.0,
            ]),
            move |s: &mut State, e: rune::IntersectionEntry, _: &mut Tx| {
                let puesto =
                    |a: Apartado| Apartado::TODOS.iter().position(|x| *x == a).unwrap_or(0);
                let (i, ahora) = (puesto(cual), puesto(s.selectores.apartado));
                // De un salto avisan varias, en cualquier orden: manda la última que ya ha pasado.
                if e.is_intersecting {
                    s.selectores.apartado = Apartado::TODOS[ahora.max(i)];
                } else if e.target_rect[1] > e.root_rect[1] + e.root_rect[3] {
                    s.selectores.apartado = Apartado::TODOS[ahora.min(i.saturating_sub(1))];
                }
            },
        )
        .child(tramado(
            s,
            l,
            cual.iconos()[1],
            40.0,
            l.tk.tinta[0],
            agua,
            nombre,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(nombre)
                        .role("heading")
                        .font(l.k.text(TextStyle::new(17.0, 600.0)))
                        .color(l.tk.tinta[0]),
                )
                .child(dato(l, dicho)),
        )
}

/// Con qué cuenta este Mac.
fn este_mac(s: &State) -> String {
    let mut partes = Vec::new();
    if let Some(equipo) = &s.equipo {
        partes.extend(equipo.chip.clone());
        partes.push(tf!("{:.0} GB de memoria", equipo.ram_gib));
    }
    partes.extend(
        s.disco
            .map(|(libre, _)| tf!("{} libres", formato::tamano(libre))),
    );
    if partes.is_empty() {
        t!("Lo que hace fuera de su ventana").to_owned()
    } else {
        partes.join(" · ")
    }
}

/// Va bien, sin alardes: ocho verdes seguidos no destacan nada.
fn listo(l: &Lienzo) -> El {
    row()
        .gap(6.0)
        .items_center()
        .child(icon(&icons::HECHO, 14.0).color(l.tk.ok))
        .child(
            text(t!("Listo"; "ya funciona"))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1]),
        )
}

/// Lo que ocupa a lo ancho: más, y el mando quedaría lejos de lo que manda.
pub(super) const ANCHO: f32 = 720.0;
/// La clave del índice de los apartados.
const INDICE: &str = "indice-de-ajustes";

/// Un ajuste con opciones cerradas: clave, etiqueta, valores y qué hacer con el elegido.
pub(super) struct Opciones {
    pub(super) clave: &'static str,
    pub(super) nombre: &'static str,
    pub(super) valores: Vec<String>,
    pub(super) actual: usize,
    pub(super) elegir: fn(&mut State, usize),
}

pub(super) const VELOCIDADES: [u32; 7] = [0, 512, 1024, 2048, 5120, 10_240, 51_200];
const PUERTOS_DE_ESCUCHA: [u16; 4] = [0, 6881, 51413, 42000];
const LIMITES_DE_PARES: [Option<u16>; 6] =
    [None, Some(32), Some(64), Some(128), Some(256), Some(512)];
/// Las que se ofrecen a las horas en que se va despacio: sin límite no sería ir despacio.
const LENTAS: [u32; 8] = [128, 256, 512, 1024, 2048, 5120, 10_240, 20_480];
const DIA: Duration = Duration::from_secs(24 * 60 * 60);

/// Hasta cuándo se comparte lo que ya ha terminado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Hasta {
    Siempre,
    Devolver(f64),
    Pasar(Duration),
}

const HASTA_CUANDO: [Hasta; 8] = [
    Hasta::Siempre,
    Hasta::Devolver(1.0),
    Hasta::Devolver(1.5),
    Hasta::Devolver(2.0),
    Hasta::Devolver(5.0),
    Hasta::Pasar(DIA),
    Hasta::Pasar(DIA.saturating_mul(7)),
    Hasta::Pasar(DIA.saturating_mul(30)),
];

impl Hasta {
    pub(super) fn nombre(self) -> String {
        const DIAS: u64 = DIA.as_secs();
        let tiempo = match self {
            Self::Siempre => return t!("Nunca").to_owned(),
            Self::Devolver(1.0) => return t!("Al subir tanto como descargó").to_owned(),
            Self::Devolver(2.0) => return t!("Al subir el doble").to_owned(),
            Self::Devolver(veces) => {
                return tf!("Al subir {} veces lo descargado", formato::decimal(veces));
            }
            Self::Pasar(tiempo) => tiempo.as_secs(),
        };
        match tiempo {
            0 => t!("Al terminar").to_owned(),
            DIAS => t!("Un día después").to_owned(),
            t if t == 7 * DIAS => t!("Una semana después").to_owned(),
            t if t == 30 * DIAS => t!("Un mes después").to_owned(),
            t if t % DIAS == 0 => tf!("{} días después", t / DIAS),
            3600 => t!("Una hora después").to_owned(),
            t if t % 3600 == 0 => tf!("{} horas después", t / 3600),
            t => tf!("{} min después", t.div_ceil(60)),
        }
    }
}

/// Las dos cosas por las que se deja de compartir. Con las dos puestas vale la primera que pase.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Topes {
    pub(super) veces: Option<f64>,
    pub(super) tiempo: Option<Duration>,
}

impl Topes {
    fn de_todos(p: &Preferencias) -> Self {
        Self {
            veces: (p.ratio > 0.0).then_some(p.ratio),
            tiempo: (p.dias_compartiendo > 0).then(|| DIA.saturating_mul(p.dias_compartiendo)),
        }
    }

    fn para_todos(self, p: &mut Preferencias) {
        p.ratio = self.veces.unwrap_or_default();
        let dias = self.tiempo.map_or(0, |t| t.as_secs() / DIA.as_secs());
        p.dias_compartiendo = u32::try_from(dias).unwrap_or(u32::MAX);
    }

    /// Lo que se ofrece como lo principal y cuál es lo puesto, que va el último si no es de los de siempre.
    pub(super) fn ofrece(self) -> (Vec<Hasta>, usize) {
        let puesto = match (self.veces, self.tiempo) {
            (Some(veces), _) => Hasta::Devolver(veces),
            (None, Some(tiempo)) => Hasta::Pasar(tiempo),
            (None, None) => Hasta::Siempre,
        };
        con_el_puesto(HASTA_CUANDO.to_vec(), puesto)
    }

    /// Elige lo principal. Lo otro se conserva si sigue siendo lo otro.
    pub(super) fn con(self, elegido: Hasta) -> Self {
        match elegido {
            Hasta::Siempre => Self::default(),
            Hasta::Devolver(veces) => Self {
                veces: Some(veces),
                tiempo: self.tiempo.filter(|_| self.veces.is_some()),
            },
            Hasta::Pasar(tiempo) => Self {
                veces: None,
                tiempo: Some(tiempo),
            },
        }
    }

    /// Lo que se puede sumar a lo principal: tiempo a lo subido, o al revés. [`Hasta::Siempre`] es nada más.
    pub(super) fn ofrece_ademas(self) -> (Vec<Hasta>, usize) {
        let de_tiempo = self.veces.is_some();
        let hay = HASTA_CUANDO
            .into_iter()
            .filter(|h| match h {
                Hasta::Siempre => true,
                Hasta::Devolver(_) => !de_tiempo,
                Hasta::Pasar(_) => de_tiempo,
            })
            .collect();
        let puesto = self.tiempo.filter(|_| de_tiempo).map(Hasta::Pasar);
        con_el_puesto(hay, puesto.unwrap_or(Hasta::Siempre))
    }

    pub(super) fn con_ademas(self, elegido: Hasta) -> Self {
        match elegido {
            Hasta::Siempre if self.veces.is_some() => Self {
                tiempo: None,
                ..self
            },
            Hasta::Siempre => self,
            Hasta::Devolver(veces) => Self {
                veces: Some(veces),
                ..self
            },
            Hasta::Pasar(tiempo) => Self {
                tiempo: Some(tiempo),
                ..self
            },
        }
    }

    /// Con «Nunca» no hay nada a lo que sumar.
    pub(super) fn hay(self) -> bool {
        self != Self::default()
    }
}

fn con_el_puesto(mut hay: Vec<Hasta>, puesto: Hasta) -> (Vec<Hasta>, usize) {
    let i = hay.iter().position(|h| *h == puesto).unwrap_or_else(|| {
        hay.push(puesto);
        hay.len() - 1
    });
    (hay, i)
}

textos! { /// Cómo se llama lo segundo por lo que se deja de compartir, y lo que se lee en su lista.
pub(super) const ADEMAS: &str = t!("O, si llega antes"); }
pub(super) fn nombre_de_ademas(h: Hasta) -> String {
    match h {
        Hasta::Siempre => t!("Nada más").to_owned(),
        otro => otro.nombre(),
    }
}

pub(super) fn velocidades(actual: u32) -> (Vec<u32>, usize) {
    entre(&VELOCIDADES, actual)
}

/// Las que se ofrecen, con la puesta en su sitio: un límite puesto desde el asistente también se enseña.
fn entre(ofrecidas: &[u32], actual: u32) -> (Vec<u32>, usize) {
    let mut valores = ofrecidas.to_vec();
    if !valores.contains(&actual) {
        valores.push(actual);
        valores.sort_unstable();
    }
    let i = valores.iter().position(|v| *v == actual).unwrap_or(0);
    (valores, i)
}

/// Cómo se leen en su lista, y al final la que se escribe a mano.
pub(super) fn con_otra(velocidades: Vec<u32>) -> Vec<String> {
    let mut nombres: Vec<String> = velocidades.into_iter().map(nombre_velocidad).collect();
    nombres.push(t!("Otra…").to_owned());
    nombres
}

/// Se ha elegido la `i` de las que `hay`, o la que se escribe a mano. La puesta está siempre entre ellas.
fn una_velocidad(s: &mut State, cual: Cual, hay: &[u32], i: usize) {
    match hay.get(i) {
        Some(kib) => velocidad::poner(s, &cual, *kib),
        None => {
            let puesto = match cual {
                Cual::Subida => s.preferencias.subida_kib,
                Cual::LentaBajada => s.preferencias.lenta_bajada_kib,
                Cual::LentaSubida => s.preferencias.lenta_subida_kib,
                _ => s.preferencias.bajada_kib,
            };
            velocidad::pedir(s, cual, puesto);
        }
    }
}

pub(crate) fn nombre_velocidad(kib: u32) -> String {
    if kib == 0 {
        t!("Sin límite").to_owned()
    } else {
        formato::tope(u64::from(kib) * 1024)
    }
}

/// Las VPN que se ofrecen: su interfaz y cómo se dicen. La elegida, también si no está.
fn las_vpn(s: &State) -> Vec<(String, String)> {
    let hay = &s.selectores.tuneles;
    let mut suyas: Vec<(String, String)> = hay
        .iter()
        .map(|t| {
            let repetida = hay.iter().filter(|o| o.dicho() == t.dicho()).count() > 1;
            let dicha = if repetida {
                format!("{} ({})", t.dicho(), t.interfaz)
            } else {
                t.dicho().to_owned()
            };
            (t.interfaz.clone(), dicha)
        })
        .collect();
    let p = &s.preferencias;
    if !p.interfaz.is_empty() && !suyas.iter().any(|(i, _)| *i == p.interfaz) {
        suyas.push((p.interfaz.clone(), crate::la_vpn::dicha(p).to_owned()));
    }
    suyas
}

fn opciones(s: &State) -> [Opciones; 14] {
    let p = &s.preferencias;
    let (bajada, ib) = velocidades(p.bajada_kib);
    let (subida, is) = velocidades(p.subida_kib);
    let (hasta, ih) = Topes::de_todos(p).ofrece();
    let (ademas, ia) = Topes::de_todos(p).ofrece_ademas();
    let (lenta_bajada, ilb) = entre(&LENTAS, p.lenta_bajada_kib);
    let (lenta_subida, ils) = entre(&LENTAS, p.lenta_subida_kib);
    let (a_compartir, iac) = entre(&A_COMPARTIR, p.compartiendo_a_la_vez);
    let mut redes = vec![t!("Cualquier conexión").to_owned()];
    let hay = las_vpn(s);
    let red = hay.iter().position(|(i, _)| *i == p.interfaz);
    let red = red.map_or(0, |i| i + 1);
    redes.extend(hay.into_iter().map(|(_, dicha)| dicha));
    [
        Opciones {
            clave: "bajada",
            nombre: t!("Límite de descarga"),
            valores: con_otra(bajada),
            actual: ib,
            elegir: |s, i| {
                let (hay, _) = velocidades(s.preferencias.bajada_kib);
                una_velocidad(s, Cual::Bajada, &hay, i);
            },
        },
        Opciones {
            clave: "subida",
            nombre: t!("Límite de subida"),
            valores: con_otra(subida),
            actual: is,
            elegir: |s, i| {
                let (hay, _) = velocidades(s.preferencias.subida_kib);
                una_velocidad(s, Cual::Subida, &hay, i);
            },
        },
        Opciones {
            clave: "ratio",
            nombre: t!("Dejar de compartir"),
            valores: hasta.into_iter().map(Hasta::nombre).collect(),
            actual: ih,
            elegir: |s, i| {
                let topes = Topes::de_todos(&s.preferencias);
                runtime::preferir(s, |p| topes.con(topes.ofrece().0[i]).para_todos(p));
                runtime::aplicar_limites(s);
            },
        },
        Opciones {
            clave: "red",
            nombre: t!("Descargar solo por"),
            valores: redes,
            actual: red,
            elegir: |s, i| {
                let elegida = i.checked_sub(1).map(|i| las_vpn(s).swap_remove(i).0);
                let ahora = &s.preferencias.interfaz;
                if elegida.as_deref().unwrap_or_default() != ahora
                    && elegida.as_deref() != Some(RED_POR_ELEGIR)
                {
                    match elegida {
                        None => crate::la_vpn::dejar(s),
                        otra => runtime::elegir_red(s, otra),
                    }
                }
            },
        },
        Opciones {
            clave: "horario",
            nombre: t!("Horario de descarga lenta"),
            valores: Horas::TODAS.iter().map(|h| h.nombre().to_owned()).collect(),
            actual: Horas::TODAS
                .iter()
                .position(|h| *h == p.horario)
                .unwrap_or(0),
            elegir: |s, i| {
                runtime::preferir(s, |p| p.horario = Horas::TODAS[i]);
                runtime::aplicar_limites(s);
            },
        },
        Opciones {
            clave: "al-cerrar",
            nombre: t!("Al cerrar la ventana sin nada en marcha"),
            valores: SinNada::TODOS.map(|o| o.nombre().to_owned()).to_vec(),
            actual: SinNada::TODOS
                .iter()
                .position(|o| *o == p.al_cerrar)
                .unwrap_or(0),
            elegir: |s, i| runtime::preferir(s, |p| p.al_cerrar = SinNada::TODOS[i]),
        },
        Opciones {
            clave: "al-salir",
            nombre: t!("Al pulsar ⌘Q con algo en marcha"),
            valores: ConAlgo::TODOS.map(|o| o.nombre().to_owned()).to_vec(),
            actual: ConAlgo::TODOS
                .iter()
                .position(|o| *o == p.al_salir)
                .unwrap_or(0),
            elegir: |s, i| runtime::preferir(s, |p| p.al_salir = ConAlgo::TODOS[i]),
        },
        Opciones {
            clave: "a-la-vez",
            nombre: t!("Cuántas a la vez"),
            valores: Cuantas::OFRECIDAS.iter().map(|c| c.nombre()).collect(),
            actual: Cuantas::OFRECIDAS
                .iter()
                .position(|c| *c == p.a_la_vez)
                .unwrap_or(0),
            elegir: |s, i| {
                runtime::preferir(s, |p| p.a_la_vez = Cuantas::OFRECIDAS[i]);
                runtime::aplicar_cuantas(s);
            },
        },
        Opciones {
            clave: "bajar",
            nombre: t!("Cuándo se descarga"),
            valores: Cuando::TODOS
                .iter()
                .map(|c| c.nombre().to_owned())
                .collect(),
            actual: Cuando::TODOS
                .iter()
                .position(|c| *c == p.bajar)
                .unwrap_or(0),
            elegir: |s, i| {
                runtime::preferir(s, |p| p.bajar = Cuando::TODOS[i]);
                runtime::aplicar_horas(s);
            },
        },
        Opciones {
            clave: "reparto",
            nombre: t!("Cuánto se comparte"),
            valores: CuantoSeComparte::TODOS
                .map(|c| c.nombre().to_owned())
                .to_vec(),
            actual: CuantoSeComparte::TODOS
                .iter()
                .position(|c| *c == p.reparto)
                .unwrap_or(0),
            elegir: |s, i| {
                runtime::preferir(s, |p| p.reparto = CuantoSeComparte::TODOS[i]);
                let reparto = s.preferencias.reparto.para_el_motor();
                s.entorno.motores().fijar_reparto(reparto);
            },
        },
        Opciones {
            clave: "ratio-ademas",
            nombre: *ADEMAS,
            valores: ademas.into_iter().map(nombre_de_ademas).collect(),
            actual: ia,
            elegir: |s, i| {
                let topes = Topes::de_todos(&s.preferencias);
                runtime::preferir(s, |p| {
                    topes.con_ademas(topes.ofrece_ademas().0[i]).para_todos(p);
                });
                runtime::aplicar_limites(s);
            },
        },
        Opciones {
            clave: "lenta-bajada",
            nombre: t!("Descarga en esas horas"),
            valores: con_otra(lenta_bajada),
            actual: ilb,
            elegir: |s, i| {
                let (hay, _) = entre(&LENTAS, s.preferencias.lenta_bajada_kib);
                una_velocidad(s, Cual::LentaBajada, &hay, i);
            },
        },
        Opciones {
            clave: "lenta-subida",
            nombre: t!("Subida en esas horas"),
            valores: con_otra(lenta_subida),
            actual: ils,
            elegir: |s, i| {
                let (hay, _) = entre(&LENTAS, s.preferencias.lenta_subida_kib);
                una_velocidad(s, Cual::LentaSubida, &hay, i);
            },
        },
        Opciones {
            clave: "compartiendo-a-la-vez",
            nombre: t!("Cuántos se comparten a la vez"),
            valores: a_compartir
                .into_iter()
                .map(preferencias::a_compartir)
                .collect(),
            actual: iac,
            elegir: |s, i| {
                let (hay, _) = entre(&A_COMPARTIR, s.preferencias.compartiendo_a_la_vez);
                runtime::preferir(s, |p| p.compartiendo_a_la_vez = hay[i]);
                runtime::aplicar_limites(s);
            },
        },
    ]
}

/// Puerto de escucha, límites de pares por torrent y límite compartido de la sesión.
fn opciones_red_avanzada(s: &State) -> [Opciones; 3] {
    let mut puertos = PUERTOS_DE_ESCUCHA.to_vec();
    if s.preferencias.puerto != 0 && !puertos.contains(&s.preferencias.puerto) {
        puertos.push(s.preferencias.puerto);
    }
    let indices = |puesto: Option<u16>| {
        LIMITES_DE_PARES
            .iter()
            .position(|valor| *valor == puesto)
            .unwrap_or(0)
    };
    let valores_limite = || {
        LIMITES_DE_PARES
            .iter()
            .map(|valor| valor.map_or_else(|| t!("Automático").to_owned(), |n| n.to_string()))
            .collect()
    };
    [
        Opciones {
            clave: "puerto-escucha",
            nombre: t!("Puerto de escucha"),
            valores: puertos
                .iter()
                .map(|p| {
                    if *p == 0 {
                        t!("Automático").to_owned()
                    } else {
                        p.to_string()
                    }
                })
                .chain([t!("Otro…"; "un puerto").to_owned()])
                .collect(),
            actual: if s.selectores.otro_puerto {
                puertos.len()
            } else {
                puertos
                    .iter()
                    .position(|p| *p == s.preferencias.puerto)
                    .unwrap_or(0)
            },
            elegir: |s, i| {
                let mut puertos = PUERTOS_DE_ESCUCHA.to_vec();
                if s.preferencias.puerto != 0 && !puertos.contains(&s.preferencias.puerto) {
                    puertos.push(s.preferencias.puerto);
                }
                // El último es «Otro…»: no cambia nada hasta que se guarda el que se escriba.
                s.selectores.otro_puerto = i == puertos.len();
                if let Some(puerto) = puertos.get(i).copied() {
                    runtime::preferir(s, |p| p.puerto = puerto);
                    crate::a_fondo::aplicar_red(s);
                }
            },
        },
        Opciones {
            clave: "pares-por-torrent",
            nombre: t!("Conexiones por torrent"),
            valores: valores_limite(),
            actual: indices(s.preferencias.conexiones_por_torrent),
            elegir: |s, i| {
                if let Some(limite) = LIMITES_DE_PARES.get(i).copied() {
                    runtime::preferir(s, |p| p.conexiones_por_torrent = limite);
                    crate::a_fondo::aplicar_red(s);
                }
            },
        },
        Opciones {
            clave: "pares-totales",
            nombre: t!("Conexiones entre todos los torrents"),
            valores: valores_limite(),
            actual: indices(s.preferencias.conexiones_totales),
            elegir: |s, i| {
                if let Some(limite) = LIMITES_DE_PARES.get(i).copied() {
                    runtime::preferir(s, |p| p.conexiones_totales = limite);
                    crate::a_fondo::aplicar_red(s);
                }
            },
        },
    ]
}

/// De qué son unas horas puestas por la persona.
#[derive(Clone, Copy)]
enum HorasDe {
    Bajar,
    IrDespacio,
}

impl HorasDe {
    fn tramo(self, p: &mut Preferencias) -> &mut Tramo {
        match self {
            Self::Bajar => &mut p.horas_de_bajar,
            Self::IrDespacio => &mut p.horas_lentas,
        }
    }

    fn cambiar(self, s: &mut State, cambio: impl FnOnce(&mut Tramo)) {
        runtime::preferir(s, |p| cambio(self.tramo(p)));
        match self {
            Self::Bajar => runtime::aplicar_horas(s),
            Self::IrDespacio => runtime::aplicar_limites(s),
        }
    }
}

const EN_PUNTO: u8 = 24;

/// Los tres desplegables de unas horas propias: desde, hasta y qué días.
fn horas_propias(s: &State, de: HorasDe) -> [Opciones; 3] {
    let puesto = *de.tramo(&mut s.preferencias.clone());
    let horas = || (0..EN_PUNTO).map(|h| format!("{h}:00")).collect::<Vec<_>>();
    let dias = Dias::TODOS.iter().map(|d| d.nombre().to_owned()).collect();
    let que_dias = Dias::TODOS.iter().position(|d| *d == puesto.dias);
    macro_rules! las_de {
        ($de:expr, $desde:literal, $hasta:literal, $dias:literal, $nombres:expr) => {
            [
                Opciones {
                    clave: $desde,
                    nombre: $nombres[0],
                    valores: horas(),
                    actual: usize::from(puesto.desde % EN_PUNTO),
                    elegir: |s, i| $de.cambiar(s, |t| t.desde = i as u8),
                },
                Opciones {
                    clave: $hasta,
                    nombre: $nombres[1],
                    valores: horas(),
                    actual: usize::from(puesto.hasta % EN_PUNTO),
                    elegir: |s, i| $de.cambiar(s, |t| t.hasta = i as u8),
                },
                Opciones {
                    clave: $dias,
                    nombre: $nombres[2],
                    valores: dias,
                    actual: que_dias.unwrap_or(0),
                    elegir: |s, i| $de.cambiar(s, |t| t.dias = Dias::TODOS[i]),
                },
            ]
        };
    }
    match de {
        HorasDe::Bajar => las_de!(
            HorasDe::Bajar,
            "bajar-desde",
            "bajar-hasta",
            "bajar-dias",
            [
                t!("Descargar desde las"),
                t!("Descargar hasta las"),
                t!("Qué días descargar")
            ]
        ),
        HorasDe::IrDespacio => {
            las_de!(
                HorasDe::IrDespacio,
                "lento-desde",
                "lento-hasta",
                "lento-dias",
                [
                    t!("Ir despacio desde las"),
                    t!("Ir despacio hasta las"),
                    t!("Qué días ir despacio")
                ]
            )
        }
    }
}

/// Las horas propias, debajo de su fila.
fn poner_horas(s: &State, l: &Lienzo, de: HorasDe) -> El {
    row()
        .w_full()
        .pb(l.aire(10.0))
        .gap(8.0)
        .flex_wrap()
        .children(
            horas_propias(s, de)
                .iter()
                .zip([96.0, 96.0, 160.0])
                .map(|(o, ancho)| selector(s, l, o).width(ancho).build_trigger(&l.k)),
        )
}

/// Lo que completa una fila, debajo de ella: cada mando con lo que es delante.
fn en_linea<const N: usize>(l: &Lienzo, mandos: [(&'static str, El); N]) -> El {
    row()
        .w_full()
        .pb(l.aire(10.0))
        .gap(16.0)
        .flex_wrap()
        .children(mandos.map(|(que, mando)| {
            row()
                .gap(8.0)
                .items_center()
                .child(dato(l, que).a11y_hidden())
                .child(mando)
        }))
}

/// Abre o recoge una lista. Rune la abre con el foco en ella y no en una opción, y las flechas no harían nada.
pub(super) fn alternar_lista(s: &mut State, tx: &mut Tx, clave: &'static str, actual: usize) {
    s.selectores.abierto = (s.selectores.abierto != Some(clave)).then_some(clave);
    if s.selectores.abierto.is_some() {
        tx.focus(format!("option{actual}"), true);
    }
}

pub(super) fn selector(s: &State, l: &Lienzo, o: &Opciones) -> Select {
    let clave = o.clave;
    let elegir = o.elegir;
    let actual = o.actual;
    let valores: Vec<String> = o.valores.iter().map(crate::idioma::dicho).collect();
    let dichos = valores.clone();
    // «El país de este Mac» no cabe en lo que basta para casi todos.
    let largo = |dicho: &String| {
        let de_cada = dicho
            .chars()
            .map(|c| if c >= '\u{2e80}' { 14.0 } else { 6.6 });
        de_cada.sum::<f32>() > 118.0
    };
    let en_estrecho = if valores.iter().any(largo) {
        186.0
    } else {
        156.0
    };
    Select::new(format!("ajuste-{clave}"), &dichos)
        .label(crate::idioma::dicho(o.nombre))
        .appearance(SelectAppearance::Field)
        .width(if l.compacto { en_estrecho } else { 210.0 })
        .current(Some(dichos[o.actual].as_str()))
        .open(s.selectores.abierto == Some(clave))
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| alternar_lista(s, tx, clave, actual))
        .on_close(|s: &mut State| s.selectores.abierto = None)
        .on_choose(move |s: &mut State, valor: &str, _| {
            s.selectores.abierto = None;
            if let Some(i) = valores.iter().position(|v| v == valor) {
                elegir(s, i);
            }
        })
}

/// Listas de los desplegables, por encima de todo.
pub(crate) fn capas(s: &State, l: &Lienzo, capas: &mut Vec<El>) {
    if s.pantalla == Pantalla::Ajustes {
        let horas = [HorasDe::Bajar, HorasDe::IrDespacio].map(|de| horas_propias(s, de));
        for o in opciones(s)
            .into_iter()
            .chain(horas.into_iter().flatten())
            .chain(opciones_red_avanzada(s))
            .chain([
                donde_lo_de_adultos(s),
                que_se_celebra(s),
                de_donde_las_fiestas(s),
                si_tor_falla(s),
            ])
            .chain(de_undine(s))
            .chain(del_cumple(s))
        {
            desplegar(l, capas, HACIA_ABAJO, |k, capas| {
                selector(s, l, &o).build_overlay(k, capas);
            });
        }
    }
}

/// «Abrir al iniciar sesión», como lo tenga apuntado el sistema. En las pruebas no hay sistema
/// que preguntar y la fila se ofrece sin marcar.
fn al_iniciar_sesion(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    textos! { const NOMBRE: &str = t!("Abrir al iniciar sesión"); }
    let estado = s.al_iniciar;
    let (nota, control) = match estado {
        Some(LoginItemStatus::RequiresApproval) => (
            t!("macOS espera que lo permitas en Ajustes del Sistema"),
            Button::new(t!("Permitir"))
                .on_press(|s: &mut State| {
                    if let Err(e) = rune::login_item::open_settings() {
                        undaload_sistema::diario::anotar("inicio de sesión", e);
                        s.avisar(
                            Tono::Mal(Sujeto::LaApp),
                            t!("No se pudieron abrir los Ajustes del Sistema"),
                        );
                    }
                })
                .build(&l.k)
                .key("permitir-inicio")
                .into(),
        ),
        _ => (
            if estado == Some(LoginItemStatus::Unsupported) {
                t!("Este macOS no lo admite")
            } else {
                t!("Para que sigan las descargas y las series después de reiniciar")
            },
            interruptor(l, *NOMBRE, estado == Some(LoginItemStatus::Enabled), |s| {
                let abrir = s.al_iniciar != Some(LoginItemStatus::Enabled);
                match crate::sistema::cambiar_inicio_de_sesion(abrir) {
                    Ok(estado) => s.poner_al_iniciar(estado),
                    Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(*NOMBRE)), motivo),
                }
            }),
        ),
    };
    let mut filas = vec![fila(l, *NOMBRE, nota, control).tambien("arrancar")];
    if estado == Some(LoginItemStatus::Enabled) {
        textos! { const EN_LA_BARRA: &str = t!("Al iniciar sesión, solo en la barra"); }
        filas.push(fila(
            l,
            *EN_LA_BARRA,
            t!("Sin abrir la ventana"),
            interruptor(l, *EN_LA_BARRA, s.preferencias.iniciar_en_la_barra, |s| {
                runtime::preferir(s, |p| p.iniciar_en_la_barra = !p.iniciar_en_la_barra);
            }),
        ));
    }
    filas
}

/// El interruptor de los avisos y, si macOS no deja enviarlos, cómo arreglarlo.
fn avisar_al_terminar(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const NOMBRE: &str = t!("Avisar al terminar"); }
    let permiso = s.permiso_avisos.filter(|_| s.preferencias.avisar);
    let (explicacion, arreglo) = match permiso {
        Some(Permission::Denied) => (
            t!("macOS no deja a Undaload enviar avisos: mientras, salen dentro de la app"),
            Some((
                t!("Abrir Ajustes del Sistema"),
                abrir_ajustes_de_avisos as fn(&mut State),
            )),
        ),
        Some(Permission::NotDetermined) => (
            t!("macOS aún no ha dado permiso: mientras, salen dentro de la app"),
            Some((t!("Permitir avisos"), pedir_avisos as fn(&mut State))),
        ),
        _ => (t!("Si Undaload está en segundo plano"), None),
    };
    fila(
        l,
        *NOMBRE,
        explicacion,
        interruptor(l, *NOMBRE, s.preferencias.avisar, |s| {
            runtime::preferir(s, |p| p.avisar = !p.avisar);
            crate::sistema::pedir_permiso_si_falta(s);
        }),
    )
    .debajo(arreglo.map(|(nombre, hacer)| {
        row()
            .key("arreglar-avisos")
            .w_full()
            .justify_end()
            .pb(10.0)
            .child(
                Button::new(crate::idioma::dicho(nombre))
                    .variant(ButtonVariant::Outline)
                    .on_press(hacer)
                    .build(&l.k)
                    .key("arreglar-avisos-ya"),
            )
    }))
}

/// Al encenderlos, o al soltar el regulador, se oye uno: así se sabe cómo quedan.
fn con_sonidos(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const NOMBRE: &str = t!("Sonidos"); }
    let siempre = super::piezas::casilla(
        s.preferencias.terminar_siempre,
        t!("El de terminar, también de noche y con la ventana oculta"),
    )
    .on_toggle(|s: &mut State| runtime::preferir(s, |p| p.terminar_siempre = !p.terminar_siempre))
    .build(&l.k)
    .key("terminar-siempre");
    let mas = s.preferencias.sonidos.then(|| {
        let volumen = volumen_de(
            l,
            "volumen-sonidos",
            t!("Volumen de los sonidos"),
            s.preferencias.volumen_sonidos,
            |s, v| {
                s.preferencias.volumen_sonidos = v;
                Prueba::Sonidos
            },
        );
        col()
            .w_full()
            .gap(8.0)
            .pb(10.0)
            .child(volumen)
            .child(siempre)
    });
    fila(
        l,
        *NOMBRE,
        t!("Agua y cristal, muy suave, cuando pasa algo"),
        interruptor(l, *NOMBRE, s.preferencias.sonidos, |s| {
            // La voz se queda como estaba: son dos cosas.
            let voz = s.preferencias.voz_undine.unwrap_or(s.preferencias.sonidos);
            runtime::preferir(s, |p| p.elegir_sonidos(!p.sonidos, voz));
            if s.preferencias.sonidos {
                crate::sonidos::probar(s, Prueba::Sonidos);
            }
        }),
    )
    .debajo(mas)
}

/// La voz de Undine, con el aviso de cómo está hecha. El aviso está siempre, también con todo apagado.
fn con_la_voz(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const NOMBRE: &str = t!("Voz de Undine"); }
    let habla = s.preferencias.habla_undine();
    let volumen = habla.then(|| {
        volumen_de(
            l,
            "volumen-voz",
            t!("Volumen de la voz"),
            s.preferencias.volumen_voz,
            |s, v| {
                s.preferencias.volumen_voz = v;
                Prueba::Voz
            },
        )
    });
    let aviso = row()
        .w_full()
        .items_center()
        .justify_between()
        .child(dato(l, t!("Voz y sonidos creados con IA")).max_lines(0))
        .children(s.preferencias.sonidos.then(|| {
            Button::new(t!("Oír la música del principio"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, _: &mut Tx| crate::sonidos::probar(s, Prueba::Entradilla))
                .build(&l.k)
                .key("oir-entradilla")
        }));
    fila(
        l,
        *NOMBRE,
        t!("No dice palabras: suena a la primera frase de lo que contesta"),
        interruptor(l, *NOMBRE, habla, |s| {
            let habla = !s.preferencias.habla_undine();
            runtime::preferir(s, |p| p.elegir_sonidos(p.sonidos, habla));
            if habla {
                crate::sonidos::probar(s, Prueba::Voz);
            }
        }),
    )
    .debajo(Some(
        col()
            .w_full()
            .gap(8.0)
            .pb(10.0)
            .children(crate::sonidos::por_que_calla(s).map(|por| explicacion(l, &por).w_full()))
            .children(volumen)
            .child(aviso),
    ))
}

/// Un volumen del 0 al 100. Al soltarlo se oye cómo queda, y entonces se guarda.
fn volumen_de(
    l: &Lienzo,
    clave: &'static str,
    nombre: &'static str,
    valor: u8,
    poner: fn(&mut State, u8) -> Prueba,
) -> El {
    Slider::new(clave, f32::from(valor) / 100.0)
        .label(nombre)
        .hide_label()
        .keyboard_step(0.05)
        .value_text(format!("{valor} %"))
        .width(if l.compacto { 180.0 } else { 210.0 })
        .on_change(move |s: &mut State, v, hecho| {
            let que = poner(s, (v * 100.0).round() as u8);
            if hecho {
                runtime::preferir(s, |_| {});
                crate::sonidos::probar(s, que);
            }
        })
        .build(&l.k)
}

fn que_se_celebra(s: &State) -> Opciones {
    let p = &s.preferencias;
    Opciones {
        clave: "celebrar",
        nombre: t!("Celebrar los días grandes"),
        valores: [t!("Todos"), t!("Solo los más grandes"), t!("Ninguno")]
            .map(str::to_owned)
            .to_vec(),
        actual: match (p.sin_celebrar, p.solo_las_grandes) {
            (true, _) => 2,
            (_, true) => 1,
            _ => 0,
        },
        elegir: |s, i| {
            runtime::preferir(s, |p| {
                p.sin_celebrar = i == 2;
                // Al volver a encenderlos siguen siendo los que eran.
                if i < 2 {
                    p.solo_las_grandes = i == 1;
                }
            });
        },
    }
}

/// Los días grandes, y una vez cada uno.
fn con_celebraciones(s: &State, l: &Lienzo) -> Ajuste {
    let cuales = que_se_celebra(s);
    fila(
        l,
        cuales.nombre,
        t!(
            "Año Nuevo y las fiestas de tu país, en la portada. Una vez cada una, y se quitan con cualquier tecla"
        ),
        Mando::ancho(selector(s, l, &cuales).build_trigger(&l.k)),
    )
}

/// Lo de Undine que se elige: su ropa y cuánto habla.
fn de_undine(s: &State) -> [Opciones; 2] {
    use super::undine::{self, freno::Habla, vestuario};
    let mut habla: Vec<String> = Habla::TODAS.map(|h| h.nombre().to_owned()).to_vec();
    habla.push(t!("Nada hasta mañana").to_owned());
    let suya = s.preferencias.habla;
    [
        Opciones {
            clave: "undine-ropa",
            nombre: t!("La ropa de Undine"),
            valores: vestuario::PRENDAS
                .iter()
                .map(|(_, nombre, _)| (*nombre).to_owned())
                .collect(),
            actual: vestuario::elegida(s),
            elegir: |s, i| {
                runtime::preferir(s, |p| {
                    vestuario::PRENDAS[i].0.clone_into(&mut p.traje);
                });
            },
        },
        Opciones {
            clave: "undine-habla",
            nombre: t!("Cuánto habla Undine"),
            actual: if undine::esta_callada(s) {
                habla.len() - 1
            } else {
                Habla::TODAS.iter().position(|h| *h == suya).unwrap_or(1)
            },
            valores: habla,
            elegir: |s, i| {
                undine::callar(s, i == Habla::TODAS.len());
                if let Some(h) = Habla::TODAS.get(i) {
                    runtime::preferir(s, |p| p.habla = *h);
                }
            },
        },
    ]
}

/// El mes y el día del cumpleaños. Sin mes no hay día que elegir.
fn del_cumple(s: &State) -> Vec<Opciones> {
    let suyo = crate::celebra::cumple(&s.preferencias.cumple);
    let mut meses = vec![t!("Sin decirlo").to_owned()];
    meses.extend((1..=12).map(undaload_idioma::nombre_del_mes));
    let mes = Opciones {
        clave: "cumple-mes",
        nombre: t!("El mes de tu cumpleaños"),
        valores: meses,
        actual: suyo.map_or(0, |(mes, _)| mes as usize),
        elegir: |s, i| {
            let dia = crate::celebra::cumple(&s.preferencias.cumple).map_or(1, |(_, dia)| dia);
            // El 31 de un mes que no lo tiene es su último día.
            let nuevo = (1..=dia)
                .rev()
                .map(|dia| format!("{i:02}-{dia:02}"))
                .find(|d| crate::celebra::cumple(d).is_some());
            runtime::preferir(s, |p| p.cumple = nuevo.unwrap_or_default());
        },
    };
    let Some((suyo, numero)) = suyo else {
        return vec![mes];
    };
    let hay = (1..=31)
        .filter(|d| crate::celebra::cumple(&format!("{suyo:02}-{d:02}")).is_some())
        .count();
    let dia = Opciones {
        clave: "cumple-dia",
        nombre: t!("El día de tu cumpleaños"),
        valores: (1..=hay).map(|d| d.to_string()).collect(),
        actual: numero as usize - 1,
        elegir: |s, i| {
            if let Some((mes, _)) = crate::celebra::cumple(&s.preferencias.cumple) {
                runtime::preferir(s, |p| p.cumple = format!("{mes:02}-{:02}", i + 1));
            }
        },
    };
    vec![mes, dia]
}

/// Lo que se elige de ella y lo que recuerda. Sin ella, solo el cumpleaños no tendría quien lo felicitara.
fn con_undine(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    use super::undine::costumbres::Olvida;
    let [ropa, habla] = de_undine(s);
    let r = s.undine.costumbres.recuerda();
    let olvidar = |que: Olvida, clave: &'static str, dicho: &'static str| {
        Button::new(t!("Olvidar"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| {
                let ahora = crate::consultor::ahora();
                s.undine.costumbres.olvidar(que, ahora);
            })
            .build(&l.k)
            .label(dicho)
            .key(clave)
    };
    let mut filas = vec![
        fila(
            l,
            ropa.nombre,
            t!("La suya cambia con el día, la estación y lo que esté haciendo"),
            Mando::ancho(selector(s, l, &ropa).build_trigger(&l.k)),
        )
        .tambien(t!("traje gorro disfraz personaje")),
        fila(
            l,
            habla.nombre,
            t!("Sin que le preguntes. Propone tres cosas al día como mucho"),
            Mando::ancho(selector(s, l, &habla).build_trigger(&l.k)),
        )
        .tambien(t!("callar silencio molesta frases")),
        fila(
            l,
            t!("Tu cumpleaños"),
            t!("Para felicitarte. No sale de este Mac"),
            Mando::ancho(
                row().gap(8.0).flex_wrap().children(
                    del_cumple(s)
                        .iter()
                        .map(|o| selector(s, l, o).build_trigger(&l.k)),
                ),
            ),
        )
        .tambien(t!("fecha felicitar edad")),
        fila(
            l,
            t!("Lo que Undine recuerda de ti"),
            &if r.desde > 0 {
                tf!(
                    "Que usas Undaload desde el {}. No guarda nombres ni sale de este Mac",
                    formato::fecha(r.desde)
                )
            } else {
                t!("Nada todavía").to_owned()
            },
            olvidar(
                Olvida::Todo,
                "olvidar-todo",
                t!("Olvidar todo lo que Undine recuerda de ti"),
            ),
        )
        .tambien(t!("memoria privacidad borrar datos")),
    ];
    if r.frases > 0 {
        filas.push(fila(
            l,
            t!("Lo que ya te ha dicho"),
            &match r.frases {
                1 => t!("1 frase, para no repetirla en tres semanas").to_owned(),
                n => tf!("{n} frases, para no repetirlas en tres semanas"),
            },
            olvidar(
                Olvida::Frases,
                "olvidar-frases",
                t!("Olvidar las frases que ya te ha dicho"),
            ),
        ));
    }
    if r.noes > 0 {
        filas.push(fila(
            l,
            t!("Lo que le has dicho que no"),
            &match r.noes {
                1 => t!("1 propuesta que no volverá a hacerte").to_owned(),
                n => tf!("{n} propuestas que no volverá a hacerte"),
            },
            olvidar(
                Olvida::Noes,
                "olvidar-noes",
                t!("Olvidar lo que le has dicho que no"),
            ),
        ));
    }
    if r.noches > 0 {
        filas.push(fila(
            l,
            t!("Las noches que trasnochas"),
            &match r.noches {
                1 => t!("La última madrugada que has estado aquí").to_owned(),
                n => tf!("Las {n} últimas madrugadas seguidas"),
            },
            olvidar(
                Olvida::Noches,
                "olvidar-noches",
                t!("Olvidar las noches que trasnochas"),
            ),
        ));
    }
    filas
}

fn pedir_avisos(s: &mut State) {
    crate::sistema::pedir_permiso(s);
}

fn abrir_ajustes_de_avisos(s: &mut State) {
    if rune_notify::open_settings().ha_fallado("macOS") {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("No se pudo abrir Ajustes del Sistema"),
        );
    }
}

pub(super) fn interruptor(
    l: &Lienzo,
    nombre: &'static str,
    puesto: bool,
    cambiar: fn(&mut State),
) -> Mando {
    let el = Switch::new(puesto)
        .flat()
        .track_on_color(l.tk.accent_fill)
        .on_toggle(cambiar)
        .build(&l.k)
        .min_h(DIANA)
        .label(crate::idioma::dicho(nombre))
        .key(format!("interruptor-{nombre}"));
    Mando {
        el,
        sitio: Sitio::AlLado,
    }
}

fn avanzado_abierto(s: &State) -> bool {
    // Con algo elegido ahí se abre solo, hasta que la persona lo recoja.
    let con_algo = s.preferencias.bloqueo != Lista::Ninguna;
    s.selectores.avanzado.unwrap_or(con_algo)
}

textos! { const MANTENER: &str = t!("Avisar si se cierran los puertos"); }

/// Qué se recoge.
fn recoger(s: &State) -> String {
    tf!(
        "Los .torrent y .magnet que caigan en {} se añaden sin preguntar",
        s.preferencias
            .vigilada
            .file_name()
            .map_or_else(|| t!("Descargas").into(), |n| n.to_string_lossy())
    )
}

/// Lo que no ha podido entrar: el aviso dura unos segundos.
fn sin_recoger(s: &State, l: &Lienzo) -> Option<El> {
    let primero = s.sin_recoger.first().filter(|_| s.preferencias.vigilar)?;
    let nombre = primero.file_name().unwrap_or_default().to_string_lossy();
    let dicho = match s.sin_recoger.len() {
        1 => tf!("«{nombre}» no se ha podido añadir"),
        n => tf!("{n} no se han podido añadir, como «{nombre}»"),
    };
    Some(estado(l, &icons::ALERTA, dicho, l.tk.warn).pb(10.0))
}

/// Lo de Descargas.
fn de_descargas(s: &State, l: &Lienzo) -> Vec<Grupo> {
    let opts = opciones(s);
    let selecto = |i: usize| selector(s, l, &opts[i]).build_trigger(&l.k);
    let de = Apartado::Descargas;
    let mut grupos = Vec::new();
    grupos.extend(
        carpeta_de_descargas(s, l).map(|fila| Grupo::nuevo(de, "Dónde quedan", vec![fila])),
    );
    let velocidad = vec![
        fila(
            l,
            opts[0].nombre,
            t!("Entre todo lo que se descargue a la vez, venga de donde venga"),
            selecto(0),
        ),
        fila(
            l,
            opts[1].nombre,
            t!("Entre todo lo que compartas a la vez"),
            selecto(1),
        ),
        fila_con_mas(
            s,
            l,
            opts[7].nombre,
            t!("Entre torrents, eD2k, webs y vídeos"),
            t!("Las demás esperan su turno, y en Descargas se ordenan arrastrándolas. «Automático» son cinco, \
             y como mucho dos vídeos y tres archivos grandes de webs. Algunas webs no dejan descargar tantos a la vez."),
            selecto(7),
        )
        .tambien(t!("simultáneas cola turno")),
        fila_con_mas(
            s,
            l,
            opts[8].nombre,
            t!("Para dejar la conexión libre a otras horas"),
            t!("Fuera de esas horas las descargas esperan, y lo que añadas también, salvo que le des a «Empezar \
             ya». Compartir sigue."),
            selecto(8),
        )
        .tambien(t!("horario noche programar"))
        .debajo(
            (s.preferencias.bajar == Cuando::MisHoras)
                .then(|| poner_horas(s, l, HorasDe::Bajar)),
        ),
        fila_con_mas(
            s,
            l,
            opts[4].nombre,
            t!("Para no estorbar a ciertas horas"),
            t!("En esas horas no se pasa de las dos velocidades que elijas aquí. Si tu límite es menor, vale el tuyo."),
            selecto(4),
        )
        .tambien(t!("velocidad alternativa limite"))
        .debajo((s.preferencias.horario != Horas::Nunca).then(|| {
            let propias = s.preferencias.horario == Horas::Propias;
            col()
                .w_full()
                .children(propias.then(|| poner_horas(s, l, HorasDe::IrDespacio)))
                .child(en_linea(
                    l,
                    [(t!("Descarga"), &opts[11]), (t!("Subida"), &opts[12])].map(|(que, o)| {
                        // En estrecho, lo justo para que quepan los dos en un renglón.
                        let ancho = if l.compacto { 104.0 } else { 136.0 };
                        (que, selector(s, l, o).width(ancho).build_trigger(&l.k))
                    }),
                ))
        })),
        super::noche::hora_en_ajustes(s, l),
    ];
    grupos.push(Grupo::nuevo(de, "Velocidad y horario", velocidad));
    let compartir = fila_con_mas(
        s,
        l,
        opts[2].nombre,
        t!("Cuándo se deja de subir un torrent ya terminado"),
        t!("Solo afecta a los torrents. Lo que es tuyo y lo de eD2k se comparte siempre."),
        selecto(2),
    )
    .tambien(t!("ratio proporcion dias semilla"))
    .debajo(Topes::de_todos(&s.preferencias).hay().then(|| {
        // En estrecho, el de los demás cortaría «Una semana después».
        let mando = selector(s, l, &opts[10]).width(if l.compacto { 200.0 } else { 210.0 });
        en_linea(l, [(*ADEMAS, mando.build_trigger(&l.k))])
    }));
    let cuanto = fila_con_mas(
        s,
        l,
        opts[9].nombre,
        t!("De los torrents que no tengan su propia regla"),
        t!("Lo justo: a cuatro personas a la vez, y si en una hora nadie pide uno, se deja de compartir. Todo lo \
         posible: además, lo tuyo que aún no tiene nadie entero se da a trozos distintos, para que antes haya \
         otra copia. Con un tope a la vez, los demás esperan su turno, y el que nadie pide en media hora lo deja. \
         Lo tuyo no se para."),
        selecto(9),
    )
    .tambien(t!("supersiembra semilla puestos de subida"))
    .debajo(Some(en_linea(
        l,
        [(
            t!("A la vez, como mucho"),
            selector(s, l, &opts[13]).width(136.0).build_trigger(&l.k),
        )],
    )));
    let compartidas = carpetas_en_ed2k(s, l);
    grupos.push(Grupo::nuevo(
        de,
        "Compartir",
        [super::carpetas::en_ajustes(s, l), compartir, cuanto]
            .into_iter()
            .chain(compartidas)
            .collect(),
    ));
    let mut solo = vec![
        fila(
            l,
            t!("Recoger los .torrent solos"),
            &recoger(s),
            Mando::con_boton(
                s.preferencias.vigilar.then(|| {
                    Button::new(t!("Cambiar carpeta"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(|_: &mut State, tx: &mut Tx| runtime::elegir_vigilada(tx))
                        .build(&l.k)
                        .key("carpeta-vigilada")
                }),
                interruptor(
                    l,
                    t!("Recoger los .torrent solos"),
                    s.preferencias.vigilar,
                    |s| {
                        runtime::preferir(s, |p| p.vigilar = !p.vigilar);
                        runtime::vigilar_descargas(s);
                    },
                ),
            ),
        )
        .debajo(sin_recoger(s, l)),
        fila(
            l,
            t!("Descargar solos los episodios nuevos"),
            t!("De las series que sigues, en cuanto salgan"),
            interruptor(
                l,
                t!("Descargar solos los episodios nuevos"),
                s.preferencias.bajar_series,
                |s| runtime::preferir(s, |p| p.bajar_series = !p.bajar_series),
            ),
        ),
        fila_con_mas(
            s,
            l,
            t!("Cambiar por una copia mejor"),
            t!("Si sale una claramente mejor de algo que sigues"),
            t!("La que tenías va a la Papelera."),
            interruptor(
                l,
                t!("Cambiar por una copia mejor"),
                s.preferencias.mejorar,
                |s| runtime::preferir(s, |p| p.mejorar = !p.mejorar),
            ),
        ),
    ];
    solo.push(
        fila_con_mas(
            s,
            l,
            *COPIADO,
            t!("Al volver a Undaload, por si quieres descargarlo"),
            t!("Lo copiado no se lee hasta que dices que sí: solo se sabe si parece un enlace."),
            interruptor(l, *COPIADO, s.preferencias.avisar_de_copiado, |s| {
                runtime::preferir(s, |p| p.avisar_de_copiado = !p.avisar_de_copiado);
            }),
        )
        .tambien(t!("portapapeles copiar")),
    );
    solo.push(no_bajar_nunca(s, l));
    solo.extend(
        super::seguir::en_ajustes(s, l)
            .map(|el| Ajuste::nuevo(t!("Autores, artistas, canales y juegos que sigues"), el)),
    );
    grupos.push(Grupo::nuevo(de, "Lo que hace solo", solo));
    let al_terminar = vec![
        fila(
            l,
            t!("Quitar los patrocinios de los vídeos"),
            t!("Los tramos que otras personas han marcado en SponsorBlock. Solo en YouTube"),
            interruptor(
                l,
                t!("Quitar los patrocinios de los vídeos"),
                s.preferencias.sin_patrocinios,
                |s| {
                    runtime::preferir(s, |p| p.sin_patrocinios = !p.sin_patrocinios);
                    runtime::aplicar_a_videos(s);
                },
            ),
        )
        .tambien(t!("youtube anuncios")),
        fila(
            l,
            t!("Descomprimir al terminar"),
            t!("Al lado del original y solo si el análisis sale limpio"),
            interruptor(
                l,
                t!("Descomprimir al terminar"),
                s.preferencias.descomprimir,
                |s| runtime::preferir(s, |p| p.descomprimir = !p.descomprimir),
            ),
        )
        .tambien(t!("zip rar 7z")),
        fila(
            l,
            t!("Tirar el comprimido después"),
            t!("A la Papelera, cuando ha salido entero. Lo que se comparte se queda siempre"),
            interruptor(
                l,
                t!("Tirar el comprimido después"),
                s.preferencias.tirar_comprimido,
                |s| runtime::preferir(s, |p| p.tirar_comprimido = !p.tirar_comprimido),
            ),
        )
        .tambien(t!("zip rar 7z borrar")),
        fila_con_mas(
            s,
            l,
            t!("Ordenar lo que llegue"),
            t!("Cada cosa, a su carpeta de la Biblioteca"),
            t!("Solo con el análisis limpio. Se puede deshacer."),
            interruptor(
                l,
                t!("Ordenar lo que llegue"),
                s.preferencias.biblioteca.ordenar_lo_que_llega,
                |s| {
                    crate::biblioteca::gustar(s, |g| {
                        g.ordenar_lo_que_llega = !g.ordenar_lo_que_llega;
                    });
                },
            ),
        ),
    ];
    grupos.push(Grupo::nuevo(de, "Al terminar", al_terminar));
    grupos.push(Grupo::nuevo(
        de,
        "La Biblioteca",
        carpetas_de_la_biblioteca(s, l),
    ));
    grupos.push(Grupo::nuevo(
        de,
        "Dónde va cada cosa",
        super::reglas::en_ajustes(s, l),
    ));
    grupos
}

fn carpeta_de_descargas(s: &State, l: &Lienzo) -> Option<Ajuste> {
    let carpeta = s.entorno.descargas.clone()?;
    // Mientras se mueve, por dónde va importa más que la ruta, y en estrecho no caben las dos.
    let visible = s.mudando.as_ref().map_or_else(
        || formato::ruta_visible(&carpeta),
        crate::torrents::Mudando::dicho,
    );
    let valor = match &s.mudando {
        Some(m) => match m.marcha.parte().filter(|_| !m.marcha.rematando()) {
            Some(parte) => el()
                .w(if l.compacto { 96.0 } else { 180.0 })
                .child(avance_largo(s, l, parte, visible.clone())),
            None => olita(l),
        },
        None => row()
            .gap(8.0)
            .child(
                Button::new(t!("Cambiar"))
                    .on_press(|_: &mut State, tx: &mut Tx| runtime::elegir_general(tx))
                    .build(&l.k)
                    .label(t!("Cambiar la carpeta de descargas"))
                    .key("cambiar-carpeta"),
            )
            .child(
                Button::new(t!("Abrir"))
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        crate::entregar::abrir_carpeta(s, &carpeta, tx);
                    })
                    .build(&l.k)
                    .key("abrir-carpeta"),
            ),
    };
    Some(
        fila(l, t!("Carpeta de descargas"), &visible, valor)
            .tambien(t!("destino ruta guardar dónde quedan")),
    )
}

/// Lo de Conexión: el router y las cuentas.
fn de_conexion(s: &State, l: &Lienzo) -> Vec<Grupo> {
    let (nota, bien, alta) = match &s.puertos {
        Some(p) => (p.texto.clone(), p.bien, p.id_alta),
        None => (
            t!("Con el puerto abierto te encuentra más gente y todo va más rápido").to_owned(),
            true,
            None,
        ),
    };
    let con_guia = s.puertos.as_ref().is_some_and(|p| p.guia.is_some());
    let mudado = s.puertos.as_ref().is_some_and(|p| p.mudanza.is_some());
    let ocupado = !bien
        && s.puertos
            .as_ref()
            .is_some_and(|p| p.partes.ocupado.is_some());
    let boton = if crate::router::solo::dentro(s) {
        row()
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(ver_como_va(l))
    } else if s.comprobando_puertos {
        olita(l)
    } else if ocupado && !mudado {
        Button::new(crate::idioma::dicho(t!("Usar otro puerto")))
            .on_press(|s: &mut State| runtime::usar_otro_puerto(s))
            .build(&l.k)
            .key("usar-otro-puerto")
    } else if con_guia || mudado {
        Button::new(crate::idioma::dicho(if mudado {
            t!("Ver qué hacer")
        } else {
            t!("Ver cómo abrirlos")
        }))
        .on_press(|s: &mut State| s.abrir(Dialogo::Puertos { comprobado: false }))
        .build(&l.k)
        .key("puertos-a-mano")
    } else {
        Button::new(crate::idioma::dicho(match (bien, &s.puertos) {
            // Ya están abiertos.
            (true, Some(_)) => t!("Comprobar otra vez"),
            (true, None) => t!("Comprobar y abrir"),
            (false, _) => t!("Reintentar"),
        }))
        .on_press(|s: &mut State| runtime::abrir_puertos(s))
        .build(&l.k)
        .key("abrir-puertos")
    };
    textos! { const ENTRANTES: &str = t!("Conexiones entrantes"); }
    let en_su_pagina = crate::router::solo::puestas_aqui(s);
    // Con las reglas puestas en su página, el router no deja que se los pidan, pero abiertos están.
    let abiertas = con_guia && !mudado && !en_su_pagina.is_empty() && alta != Some(false);
    // Lo que va bien cabe en una frase; lo que va mal se empieza a contar por la suya.
    let entrantes = match (bien && s.puertos.is_some(), alta) {
        _ if crate::router::solo::dentro(s) => {
            let dice = if crate::router::solo::le_toca_elegir(s) {
                t!("Falta que elijas este Mac en la página de tu router")
            } else if crate::router::solo::quitando(s) {
                t!("Undaload está cerrando los puertos en la página de tu router")
            } else {
                t!("Undaload está abriendo los puertos en la página de tu router")
            };
            fila(l, *ENTRANTES, dice, boton)
        }
        (false, _) if abiertas => {
            let dice = tf!(
                "Abiertas en tu router: {}. Aún no ha entrado nadie",
                crate::router::solo::numeros(&en_su_pagina)
            );
            fila(l, *ENTRANTES, &dice, boton)
        }
        (true, Some(true)) => fila_con_mas(
            s,
            l,
            *ENTRANTES,
            t!("Abiertas: otros pueden llegar a ti"),
            &nota,
            boton,
        ),
        (true, _) => fila_con_mas(s, l, *ENTRANTES, t!("Abiertas"), &nota, boton),
        (false, _) => match partir(&nota) {
            Some((primera, resto)) => fila_con_mas(s, l, *ENTRANTES, primera, resto, boton),
            None => fila(l, *ENTRANTES, &nota, boton),
        },
    };
    let mut red = vec![
        entrantes.tambien(t!("puertos router id alta upnp")),
        del_router(s, l).tambien("upnp"),
    ];
    red.extend(reglas_en_su_pagina(s, l).map(|a| a.tambien(t!("puertos router id alta upnp"))));
    red.push(del_puerto(s, l));
    vec![
        Grupo::nuevo(Apartado::Conexion, "VPN y proxy", por_donde_sale(s, l)),
        Grupo::nuevo(Apartado::Conexion, "Desde fuera", red),
        Grupo::nuevo(
            Apartado::Conexion,
            "Cuentas",
            super::cuentas::en_ajustes(s, l),
        ),
    ]
}

/// Lo que hace la app en el router no se le pone delante: se enseña si lo quiere mirar.
pub(super) fn ver_como_va(l: &Lienzo) -> El {
    Button::new(t!("Ver cómo va"))
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut State| crate::navegador::puente::ver_como_va(s))
        .build(&l.k)
        .key("ver-como-va")
}

/// La primera frase de un aviso, y el resto.
fn partir(nota: &str) -> Option<(&str, &str)> {
    let (corte, _) = nota
        .match_indices(". ")
        .find(|(i, _)| nota[i + 2..].starts_with(char::is_uppercase))?;
    Some((&nota[..corte], &nota[corte + 2..]))
}

/// Los torrents que entran sin que nadie los pida cada vez: no hay a quién decirle antes que no van por Tor. Solo lo que
/// tenga puesto, y nada si no hay nada. Lo que venga de una web va por él.
fn lo_que_entra_solo(s: &State) -> Option<String> {
    let p = &s.preferencias;
    let canales = p.canales.iter().any(|c| c.bajar);
    let series = p
        .series
        .iter()
        .any(|suya| crate::reglas::lo_nuevo_de(s, suya) == crate::reglas::LoNuevo::Bajar);
    let api = s.casa.recuerdo.api_qb_local || s.casa.recuerdo.api_qb_casa;
    let peliculas = p.personas.iter().any(|una| crate::quiero::es_una(&una.id));
    let hay = [
        canales.then(|| t!("los canales que sigues")),
        series.then(|| t!("las series que sigues")),
        peliculas.then(|| t!("las películas que esperas")),
        p.vigilar.then(|| t!("la carpeta vigilada")),
        api.then(|| t!("la API de qBittorrent")),
    ];
    let cuales: Vec<&str> = hay.into_iter().flatten().collect();
    if cuales.is_empty() {
        return None;
    }
    let dichos = formato::enumerar(&cuales);
    Some(tf!("Los torrents de {dichos} van por tu conexión normal"))
}

fn de_privacidad(s: &State, l: &Lienzo) -> Vec<Grupo> {
    textos! { const CANDADO: &str = t!("Pedir Touch ID"); }
    textos! { const PRIVADA: &str = t!("Búsqueda privada"); }
    let mando = interruptor(
        l,
        *PRIVADA,
        s.preferencias.privada,
        runtime::alternar_privada,
    );
    let cambiar = |s: &State| {
        s.preferencias.privada.then(|| {
            Button::new(t!("Cambiar"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    alternar_lista(
                        s,
                        tx,
                        SI_TOR_FALLA,
                        usize::from(s.preferencias.si_tor_falla_esperar),
                    );
                })
                .build(&l.k)
                .label(t!("Cambiar lo que pasa si Tor falla"))
                .key("cambiar-si-tor-falla")
        })
    };
    let esperar_a_tor = || {
        Button::new(t!("Esperar a Tor"))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| {
                crate::si_tor_falla::esperar(s);
                // En su sitio queda «Volver a probar», y el foco pasa a él.
                abrir_la_privada(s);
            })
            .build(&l.k)
            .key("ajustes-esperar-a-tor")
    };
    let otra_vez = || {
        Button::new(t!("Volver a probar"))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| {
                runtime::volver_a_probar_tor(s);
                // El botón ya no está: el foco pasa a su interruptor.
                abrir_la_privada(s);
            })
            .build(&l.k)
            .key(OTRA_VEZ_TOR)
    };
    // Lo que dice es lo que está haciendo, y no puede llevar la contraria a lo elegido en «Si Tor falla».
    let puesta = s.preferencias.privada;
    let privada = match &s.tor {
        _ if puesta && s.sin_red => fila(
            l,
            *PRIVADA,
            t!("Este Mac no tiene conexión. En cuanto la tenga, vuelvo a entrar en Tor"),
            mando,
        ),
        _ if puesta && s.via == Via::Avisando => fila(
            l,
            *PRIVADA,
            t!(
                "Tor no responde. En unos segundos sigo por tu conexión normal, y las webs verán tu dirección"
            ),
            Mando::con_boton(Some(esperar_a_tor()), mando),
        ),
        _ if puesta && s.via == Via::Esperando => fila(
            l,
            *PRIVADA,
            t!("Tor no responde y se le espera: no sale nada hasta que vuelva"),
            Mando::con_boton(Some(otra_vez()), mando),
        ),
        _ if crate::si_tor_falla::por_la_normal(s) => fila(
            l,
            *PRIVADA,
            t!(
                "Tor no responde: vas por tu conexión normal, y las webs ven tu dirección. Se sigue intentando"
            ),
            Mando::con_boton(Some(esperar_a_tor()), mando),
        ),
        EstadoTor::Conectando(_) => fila(
            l,
            *PRIVADA,
            t!("Conectando con Tor; las búsquedas esperan"),
            mando,
        ),
        EstadoTor::Volviendo => fila(
            l,
            *PRIVADA,
            t!("Volviendo a conectar en privado; las búsquedas esperan"),
            mando,
        ),
        EstadoTor::Fallo(motivo) => fila(
            l,
            *PRIVADA,
            &if s.preferencias.si_tor_falla_esperar {
                tf!("Tor no está: {motivo}. Se sigue intentando, y las búsquedas esperan")
            } else {
                tf!(
                    "Tor no está: {motivo}. Se sigue intentando; si tarda, te aviso y sigo por tu conexión"
                )
            },
            Mando::con_boton(Some(otra_vez()), mando),
        ),
        _ => fila_con_mas(
            s,
            l,
            *PRIVADA,
            if !s.preferencias.privada {
                t!("Se busca por Tor: las fuentes no ven tu dirección")
            } else if s.preferencias.si_tor_falla_esperar {
                t!(
                    "Se busca por Tor: las fuentes no ven tu dirección. Si falla, se para y espera a que vuelva"
                )
            } else {
                t!(
                    "Se busca por Tor: las fuentes no ven tu dirección. Si falla, te aviso y sigo por tu conexión"
                )
            },
            t!(
                "Cada fuente recibe lo que buscas, y tu operador solo ve que usas Tor. Que preguntas con Undaload solo lo saben las que exigen un nombre para contestar. Las webs que abres ven la hora en UTC y no la de tu Mac; el idioma sí lo ven, para que no salgan en inglés. Si una web o una fuente no deja entrar por Tor, se te dice cuál y eliges tú: otra salida, o tu conexión solo para ella. Es más lento. A los servidores de eD2k se les pregunta también por Tor; a Kad, la otra red de eD2k, no se puede. Los archivos y los vídeos que descargas también van por Tor, vengan de donde vengan. Los torrents y eD2k no pueden, ni los que pides ni los que entran solos: de los canales y las series que sigues, de la carpeta vigilada o de otros programas. Tampoco va por Tor lo que Undaload descarga para funcionar. Quien controle tu red puede cortar Tor a propósito: si prefieres que entonces no salga nada, elige «Parar y esperar». Mientras está puesta tampoco se apunta lo que ves, lees o escuchas, ni por dónde ibas. Las notas que escribas y lo que marques como visto sí se guardan, solo en este Mac. Undaload tampoco deja en el disco lo que le preguntas a Undine; si contesta otro programa de modelos, lo que guarde él no depende de Undaload."
            ),
            Mando::con_boton(cambiar(s), mando),
        ),
    };
    let solo = lo_que_entra_solo(s).filter(|_| puesta);
    let privada = match &solo {
        Some(dice) => {
            let debajo = super::piezas::estado(l, &icons::ALERTA, dice.clone(), l.tk.warn);
            privada.con_debajo(dice, debajo.key("lo-que-entra-solo"))
        }
        None => privada,
    };
    let si_falla = s.preferencias.privada.then(|| {
        fila(
            l,
            t!("Si Tor falla"),
            t!("Primero se avisa. Quien controle tu red puede cortarlo a propósito"),
            selector(s, l, &si_tor_falla(s)).build_trigger(&l.k),
        )
        .tambien(t!("tor conexión normal parar esperar"))
    });
    let kad = (s.preferencias.privada && s.preferencias.ed2k).then(|| {
        textos! { const KAD: &str = t!("Buscar también en Kad"); }
        fila(
            l,
            *KAD,
            t!("Por Tor no puede ir: allí ven tu dirección y lo que buscas"),
            interruptor(l, *KAD, s.preferencias.kad_en_privado, |s: &mut State| {
                let siempre = !s.preferencias.kad_en_privado;
                crate::kad::recordar(s, siempre);
            }),
        )
        .tambien(t!("tor ed2k emule kademlia"))
    });
    let mut busquedas = vec![
        privada.tambien(t!("tor anónimo")),
        fila_con_mas(
            s,
            l,
            t!("Guardar las búsquedas recientes"),
            t!("Salen en el lateral para repetirlas"),
            t!("En privado no se guarda ninguna."),
            interruptor(
                l,
                t!("Guardar las búsquedas recientes"),
                s.preferencias.recordar_busquedas,
                |s| runtime::preferir(s, |p| p.recordar_busquedas = !p.recordar_busquedas),
            ),
        ),
        fila_con_mas(
            s,
            l,
            *CANDADO,
            t!("Para ver lo de adultos y las búsquedas recientes"),
            t!("Sin Touch ID, la contraseña del Mac. Se vuelve a pedir si la ventana pasa dos minutos sin verse. En el \
             Finder tus archivos siguen a la vista."),
            interruptor(l, *CANDADO, s.preferencias.con_candado, crate::candado::alternar),
        )
        .tambien(t!("contraseña bloquear huella candado")),
    ];
    let identidad = s.preferencias.privada.then(|| {
        fila(
            l,
            t!("Identidad nueva"),
            t!("Buscar y navegar por otros caminos de Tor. Cierra las pestañas del navegador"),
            Button::new(t!("Cambiar"))
                .variant(ButtonVariant::Neutral)
                .on_press(crate::navegador::puente::pedir_identidad_nueva)
                .build(&l.k)
                .label(t!("Cambiar de identidad"))
                .key("ajustes-identidad-nueva"),
        )
        .tambien(t!("tor identidad circuito anónimo"))
    });
    let cortadas = {
        use crate::corte::{Quiere, elegir, quiere};
        textos! { const CORTADAS: &str = t!("Si mi operador corta una web, abrirla por Tor"); }
        fila(
            l,
            *CORTADAS,
            if quiere(s) == Quiere::Preguntar {
                t!("Al buscar en Internet, leer una web o abrirla en el navegador. La primera vez se te pregunta")
            } else {
                t!("Al buscar en Internet, leer una web o abrirla en el navegador. Va sin tus sesiones ni tus claves")
            },
            interruptor(l, *CORTADAS, quiere(s) == Quiere::Si, |s: &mut State| {
                let si = quiere(s) != Quiere::Si;
                elegir(s, si);
            }),
        )
        .tambien(t!("tor bloqueo bloqueada operador censura"))
    };
    for (i, suya) in [
        si_falla,
        kad,
        identidad,
        Some(cortadas),
        Some(invisible(s, l)),
    ]
    .into_iter()
    .flatten()
    .enumerate()
    {
        busquedas.insert(1 + i, suya);
    }
    let usado = buscar::hay_usos(s).then(|| {
        fila_con_mas(
            s,
            l,
            t!("Lo que más usas en Acciones"),
            t!("Sale delante en ⌘K. Se aprende y se queda en este Mac"),
            t!("Se apunta qué abres o haces, nunca lo que escribes. En privado no se apunta nada."),
            Button::new(t!("Olvidar"))
                .on_press(buscar::olvidar)
                .build(&l.k)
                .label(t!("Olvidar lo que más usas en Acciones"))
                .key("olvidar-usos"),
        )
        .tambien(t!("paleta historial borrar"))
    });
    let busquedas = busquedas.into_iter().chain(usado).collect();
    let mando = interruptor(l, t!("Buscar carátulas"), s.preferencias.caratulas, |s| {
        runtime::preferir(s, |p| p.caratulas = !p.caratulas);
        crate::caratulas::volver_a_intentar(s);
    });
    let caratulas = fila_con_mas(
        s,
        l,
        t!("Carátulas"),
        t!("Se piden por el título de lo que descargas y de lo que dejas a medias"),
        t!(
            "Las de lo que ya tenías no se buscan. La de un juego o un modelo la da su fuente. Cuando no hay, sale un fotograma o un dibujo."
        ),
        mando,
    );
    let datos = fila_con_mas(
        s,
        l,
        t!("Datos públicos de lo que buscas"),
        t!("Para saber qué temporadas, discos o libros hay y qué falta"),
        t!("Con el título se pregunta a TVmaze, Wikidata, Wikipedia, MusicBrainz y Open Library. Con la búsqueda privada va por Tor o no va, y no se guarda."),
        interruptor(
            l,
            t!("Preguntar a fichas públicas"),
            s.preferencias.datos_publicos,
            |s| {
                runtime::preferir(s, |p| p.datos_publicos = !p.datos_publicos);
                if !s.preferencias.datos_publicos {
                    crate::entera::fichas::olvidar(s);
                }
            },
        ),
    )
    .tambien(t!("tvmaze wikidata wikipedia musicbrainz open library temporadas"));
    let internet = fila_con_mas(
        s,
        l,
        t!("Undine mira en internet"),
        t!("Para contestarte con lo que dicen las webs, y decirte de dónde sale"),
        t!("Lo que hay que buscar va a DuckDuckGo, Wikipedia, Internet Archive y GitHub y, si dan poco, a tu buscador, Startpage y Brave. Después abre las páginas que hacen falta, sin tu sesión ni tus cookies. Con la búsqueda privada va por Tor o no va."),
        interruptor(
            l,
            t!("Dejar que Undine mire en internet"),
            s.preferencias.internet_de_undine,
            |s| runtime::preferir(s, |p| p.internet_de_undine = !p.internet_de_undine),
        ),
    )
    .tambien(t!("undine buscar webs paginas duckduckgo startpage brave"));
    // Sin internet para Undine, su modelo no lee ninguna web.
    let con_la_web = s.preferencias.internet_de_undine.then(|| {
        fila_con_mas(
        s,
        l,
        t!("Completar fichas con la web"),
        t!("Si ninguna ficha dice de qué va lo que has abierto, se busca"),
        t!("Se busca su título, su autor y su año en DuckDuckGo, Wikipedia, Internet Archive y GitHub. Si dan poco, también en tu buscador, Startpage y Brave. Tu modelo señala la frase y la app comprueba que está en esa página; si has elegido uno de Internet, se le manda lo que dice la página. Nunca con lo de Adultos. Con la búsqueda privada va por Tor o no va."),
        interruptor(
            l,
            t!("Buscar en la web lo que falte en una ficha"),
            s.preferencias.completar_fichas,
            |s| runtime::preferir(s, |p| p.completar_fichas = !p.completar_fichas),
        ),
    )
    .tambien(t!("internet buscador modelo de que va sinopsis"))
    });
    let de_firecrawl = con_firecrawl(s, l);
    let de_casa = fila_con_mas(
        s,
        l,
        t!("Fichas de tu Biblioteca"),
        t!("De qué va cada serie y película, y qué episodios te faltan"),
        t!("Con su título se pregunta a TVmaze, Wikidata y la Wikipedia. Nada más sale de tu Mac: ni archivos, ni carpetas, ni lo de Adultos, ni lo que pediste en privado, ni tus propios vídeos. Con la búsqueda privada va por Tor o no va, y no se guarda."),
        interruptor(
            l,
            t!("Preguntar por las obras de la Biblioteca"),
            s.preferencias.fichas_de_casa,
            |s| {
                runtime::preferir(s, |p| p.fichas_de_casa = !p.fichas_de_casa);
                if s.preferencias.fichas_de_casa {
                    crate::biblioteca::averiguar::seguir(s);
                } else {
                    crate::biblioteca::averiguar::olvidar(s);
                }
            },
        ),
    )
    .tambien(t!("tvmaze wikidata wikipedia sinopsis episodios series peliculas"));
    let de_lo_mio = s.preferencias.fichas_de_casa.then(|| {
        fila(
            l,
            t!("También de lo que ya tenías"),
            t!("Las series y películas de tus carpetas que no ha descargado Undaload"),
            interruptor(
                l,
                t!("Preguntar por las que ya tenías"),
                s.preferencias.fichas_de_lo_mio == Some(true),
                |s| {
                    let si = s.preferencias.fichas_de_lo_mio != Some(true);
                    crate::biblioteca::averiguar::permitir_las_mias(s, si);
                },
            ),
        )
        .tambien(t!("fichas tvmaze wikidata wikipedia biblioteca"))
    });
    let por_la_vpn = por_la_vpn(s, l)
        .map(|fila| Grupo::nuevo(Apartado::Privacidad, "Por dónde sale", vec![fila]));
    let mut grupos: Vec<Grupo> = por_la_vpn.into_iter().collect();
    grupos.extend([
        Grupo::nuevo(Apartado::Privacidad, "Búsquedas", busquedas),
        Grupo::nuevo(
            Apartado::Privacidad,
            "Lo que Undine recuerda de ti",
            super::apuntes::en_ajustes(s, l),
        ),
        Grupo::nuevo(
            Apartado::Privacidad,
            "Lo que Undine hace sola",
            vec![super::citas::en_ajustes(s, l)],
        ),
        Grupo::nuevo(
            Apartado::Privacidad,
            "Contenido para adultos",
            de_adultos(s, l),
        ),
        Grupo::nuevo(
            Apartado::Privacidad,
            "Lo que se pregunta por ti",
            [
                caratulas.debajo(Some(de_donde_son(l))).tambien("portadas"),
                datos,
                internet,
                de_firecrawl,
            ]
            .into_iter()
            .chain(con_la_web)
            .chain([de_casa])
            .chain(de_lo_mio)
            .collect(),
        ),
    ]);
    grupos
}

fn de_donde_las_fiestas(s: &State) -> Opciones {
    let hay = &crate::celebra::CON_REYES;
    let suyo = &s.preferencias.fiestas_de;
    Opciones {
        clave: "fiestas-de",
        nombre: t!("Fiestas de"),
        valores: std::iter::once(t!("El país de este Mac").to_owned())
            .chain(hay.iter().map(|(_, nombre)| (*nombre).to_owned()))
            .collect(),
        actual: hay
            .iter()
            .position(|(pais, _)| pais == suyo)
            .map_or(0, |i| i + 1),
        elegir: |s, i| {
            let elegido = i.checked_sub(1).map(|i| crate::celebra::CON_REYES[i].0);
            runtime::preferir(s, |p| p.fiestas_de = elegido.unwrap_or_default().to_owned());
        },
    }
}

/// Quien vive fuera también puede celebrar lo suyo.
fn fiestas_de(s: &State, l: &Lienzo) -> Ajuste {
    let cuales = de_donde_las_fiestas(s);
    fila(
        l,
        cuales.nombre,
        t!("Elige otro si celebras las de fuera de donde vives"),
        selector(s, l, &cuales).build_trigger(&l.k),
    )
}

fn donde_lo_de_adultos(s: &State) -> Opciones {
    Opciones {
        clave: "adultos",
        nombre: t!("Dónde se ve"),
        valores: Adultos::TODOS.map(|a| a.nombre().to_owned()).to_vec(),
        actual: Adultos::TODOS
            .iter()
            .position(|a| *a == s.preferencias.adultos)
            .unwrap_or(0),
        elegir: |s, i| crate::adultos::elegir(s, Adultos::TODOS[i]),
    }
}

/// Dónde sale lo de adultos, dentro y fuera de la app.
fn de_adultos(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    textos! { const FUERA: &str = t!("Nombrarlo fuera de Undaload"); }
    let donde = donde_lo_de_adultos(s);
    vec![
        fila_con_mas(
            s,
            l,
            donde.nombre,
            match s.preferencias.adultos {
                Adultos::EnSuSeccion => t!("En «Adultos», y donde tú lo pongas"),
                Adultos::ConLoDemas => t!("Mezclado, como una cosa más"),
                Adultos::NoEnsenarlo => t!("En ningún sitio de la app"),
            },
            t!("Vale para Buscar, la Biblioteca, Descargas, «Continuar viendo» y Undine. Si eliges no enseñarlo, tus archivos siguen en su carpeta y las descargas en marcha no se paran."),
            selector(s, l, &donde).build_trigger(&l.k),
        )
        .tambien(t!("adultos nsfw porno sección mezclar ocultar")),
        fila_con_mas(
            s,
            l,
            *FUERA,
            t!("En Spotlight, Siri, el widget, los avisos del Mac y el móvil"),
            t!("Apagado, ahí sale como «Una de tus descargas» o no sale. Con «Pedir Touch ID» puesto no se nombra fuera aunque lo enciendas, y lo que pides con la búsqueda privada, nunca."),
            interruptor(
                l,
                *FUERA,
                s.preferencias.adultos_fuera,
                crate::adultos::alternar_fuera,
            ),
        )
        .tambien(t!("adultos nsfw spotlight siri widget notificaciones móvil discreto")),
    ]
}

/// Mirar lo que ya está en el Mac, haya venido de donde haya venido.
fn de_seguridad(s: &State, l: &Lienzo) -> Grupo {
    let e = &s.llegar.examen;
    let (nota, boton) = match (&e.en_marcha, e.informe()) {
        (Some(m), _) => (
            tf!("Mirando {}", crate::llegar::examen::nombre(&m.que)),
            t!("Ver"),
        ),
        (None, Some(i)) => (
            format!(
                "{}: {}",
                formato::fecha(i.acabo),
                formato::minuscula(&crate::llegar::examen::resumen(i))
            ),
            t!("Ver el informe"),
        ),
        (None, None) => (
            t!("Un archivo, una carpeta o un disco, aunque no viniera de aquí").to_owned(),
            t!("Analizar…"),
        ),
    };
    let arranca = Button::new(t!("Ver"))
        .on_press(crate::llegar::arranque::abrir)
        .build(&l.k)
        .label(t!("Ver qué arranca solo en tu Mac"))
        .key("ver-arranque");
    Grupo::nuevo(
        Apartado::Seguridad,
        "Lo que hay en tu Mac",
        vec![
            fila(
                l,
                t!("Analizar lo que quieras"),
                &nota,
                Button::new(crate::idioma::dicho(boton))
                    .on_press(crate::llegar::examen::abrir)
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("{boton}: analizar lo que quieras")))
                    .key("abrir-analisis"),
            )
            .tambien(t!("virus malware antivirus escanear disco carpeta cada semana a su hora excluir informe")),
            fila(
                l,
                t!("Qué arranca solo"),
                t!("Qué se pone en marcha al encender, quién lo firma y qué hay nuevo"),
                arranca,
            )
            .tambien(t!("inicio launchagents launchdaemons filevault cortafuegos firewall actualizaciones")),
        ],
    )
}

textos! { /// Lo que hace una VPN elegida. Se lee al elegirla y con ella puesta, y tiene que ser lo mismo.
pub(super) const CON_VPN: &str = t!("También las búsquedas, las imágenes, la descarga de Undine y los nombres de las webs. eD2k y los vídeos de páginas no pueden ir solo por ella y se quedan parados. Lo de tu casa va directo: el router, la tele y un indexador tuyo. Lo que abras en el navegador va por donde vaya él."); }

textos! { /// Lo mismo del proxy.
const CON_PROXY: &str = t!("Van por él las búsquedas, las fichas, las descargas directas, el navegador y lo que la app descarga para sí misma, y los nombres de las webs se preguntan por dentro. eD2k y los vídeos de páginas no saben ir por un proxy y se quedan parados. Con una VPN elegida, al proxy se llega por ella; y Tor va por dentro del proxy. El proxy y la VPN no se saltan: si falla uno, no sale nada. Si falla Tor, se hace lo que hayas elegido en «Si Tor falla»."); }

/// El proxy de la persona: cuál es, cómo va y si está puesto.
fn del_proxy(s: &State, l: &Lienzo) -> Ajuste {
    let p = &s.preferencias.proxy;
    let boton = Button::new(crate::idioma::dicho(if p.hay() {
        t!("Cambiar…")
    } else {
        t!("Poner un proxy…")
    }))
    .on_press(crate::proxy::abrir)
    .build(&l.k)
    .label(crate::idioma::dicho(if p.hay() {
        t!("Cambiar el proxy")
    } else {
        t!("Poner un proxy")
    }))
    .key("poner-proxy");
    let mandos = row()
        .gap(10.0)
        .items_center()
        .child(boton)
        .children(p.hay().then(|| {
            interruptor(
                l,
                t!("Salir por el proxy"),
                p.encendido,
                crate::proxy::alternar,
            )
            .el
        }));
    fila_con_mas(
        s,
        l,
        t!("Salir por un proxy"),
        &crate::proxy::como_va(s),
        *CON_PROXY,
        mandos,
    )
    .tambien(t!("proxy socks socks5 http servidor intermediario"))
}

/// Con una VPN elegida, qué va por ella y qué no.
fn por_la_vpn(s: &State, l: &Lienzo) -> Option<Ajuste> {
    let red = &s.preferencias.interfaz;
    if red.is_empty() || red == RED_POR_ELEGIR {
        return None;
    }
    let cambiar = Button::new(t!("Cambiar"))
        .on_press(|s: &mut State, tx: &mut Tx| ir_al_apartado(s, tx, Apartado::Conexion))
        .build(&l.k)
        .label(t!("Cambiar la VPN elegida"))
        .key("cambiar-vpn");
    let red = crate::la_vpn::dicha(&s.preferencias);
    let fila = fila_con_mas(
        s,
        l,
        t!("Todo va por tu VPN"),
        &tf!("Sale solo por {red}; si se cae, no sale nada"),
        *CON_VPN,
        cambiar,
    );
    Some(fila.tambien(t!("vpn red túnel interfaz")))
}

fn del_mac(s: &State, l: &Lienzo) -> Vec<Grupo> {
    let de = Apartado::Mac;
    let opts = opciones(s);
    let mut a_mano = vec![fila_con_mas(
        s,
        l,
        t!("Icono en la barra de menús"),
        t!("Las descargas y sus mandos, también con la ventana abierta"),
        t!("Y un sitio donde soltar enlaces y archivos. Con la ventana cerrada, está siempre."),
        interruptor(
            l,
            t!("Icono en la barra de menús"),
            s.preferencias.barra,
            |s| runtime::preferir(s, |p| p.barra = !p.barra),
        ),
    )];
    a_mano.push(
        fila(
            l,
            t!("Abrir con doble clic"),
            t!("Qué vídeos, libros, fotos y comprimidos del Finder abre Undaload"),
            Button::new(t!("Elegir…"))
                .on_press(crate::llegar::por_defecto::abrir)
                .build(&l.k)
                .label(t!("Elegir qué se abre con doble clic"))
                .key("elegir-abrir-con"),
        )
        .tambien(t!(
            "finder predeterminada por defecto abrir con app música pdf cómics"
        )),
    );
    let tecla = &s.preferencias.atajo_global;
    let nota = if tecla.is_empty() {
        t!("Una combinación de teclas abre las acciones encima de lo que estés haciendo").to_owned()
    } else if s.llegar.desde_fuera.sin_tecla {
        tf!(
            "{} la tiene cogida otra app: elige otra",
            atajos::visible(tecla)
        )
    } else {
        tf!(
            "Con {}, encima de lo que estés haciendo",
            atajos::visible(tecla)
        )
    };
    a_mano.push(
        fila(
            l,
            t!("Desde cualquier app"),
            &nota,
            Button::new(crate::idioma::dicho(if tecla.is_empty() {
                t!("Elegir tecla…")
            } else {
                t!("Cambiar…")
            }))
            .on_press(crate::llegar::desde_fuera::elegir)
            .build(&l.k)
            .label(t!(
                "Elegir la tecla que llama a Undaload desde cualquier app"
            ))
            .key("elegir-desde-fuera"),
        )
        .tambien(t!(
            "atajo global tecla teclado acciones paleta spotlight raycast"
        )),
    );
    a_mano.push(
        fila_con_mas(
            s,
            l,
            t!("Conectar programas de descargas"),
            t!("Pueden mandar enlaces y archivos a Undaload"),
            t!("Sonarr, Radarr, Prowlarr, nzb360 y tus scripts pueden enviar enlaces o archivos .torrent. Undaload los examina y aplica sus avisos y límites antes de descargarlos. La dirección y la clave solo se enseñan aquí."),
            interruptor(
                l,
                t!("Permitir desde este Mac"),
                s.casa.recuerdo.api_qb_local,
                |s| {
                    let si = !s.casa.recuerdo.api_qb_local;
                    crate::casa::encender_api_qb_local(s, si);
                },
            ),
        )
        .tambien(t!("qbittorrent api descargas arr scripts")),
    );
    a_mano.push(
        fila_con_mas(
            s,
            l,
            t!("También desde la red de casa"),
            t!("Deja entrar a esos programas desde otro aparato de tu wifi"),
            t!("La conexión sigue protegida con clave y cifrado. Esta opción abre la API en las redes de casa que tiene este Mac."),
            interruptor(
                l,
                t!("Permitir desde la red de casa"),
                s.casa.recuerdo.api_qb_casa,
                |s| {
                    let si = !s.casa.recuerdo.api_qb_casa;
                    crate::casa::encender_api_qb_casa(s, si);
                },
            ),
        )
        .tambien(t!("qbittorrent api red local lan")),
    );
    a_mano.push(
        fila_con_mas(
            s,
            l,
            t!("Datos para conectar"),
            if s.casa.recuerdo.api_qb_local || s.casa.recuerdo.api_qb_casa {
                t!("En Sonarr o Radarr se añade como qBittorrent, con SSL")
            } else {
                t!("Aparecen al encender la API")
            },
            t!("En Sonarr o Radarr añade el cliente qBittorrent y marca «Use SSL». En «Host» va la dirección sin «https://» ni el número del final, que va en «Port». Si está en otro aparato, desactiva allí la validación de certificados para direcciones locales. El usuario y la contraseña son únicos de esta instalación y se guardan en el Llavero."),
            Mando::ancho(el()),
        )
        .tambien(t!("qbittorrent copiar usuario contraseña dirección"))
        .debajo(acceso_qb(s, l)),
    );
    a_mano.push(
        fila(
            l,
            t!("Atajos de teclado"),
            t!("Pulsa uno en la ayuda y escribe otro"),
            Button::new(t!("Ver y cambiar"))
                .on_press(|s: &mut State| s.abrir(Dialogo::Ayuda))
                .build(&l.k)
                .label(t!("Ver y cambiar los atajos de teclado"))
                .key("ver-atajos"),
        )
        .tambien(t!("teclas a medida personalizar")),
    );
    a_mano.extend(al_iniciar_sesion(s, l));
    let faltan = s.biblioteca.textos.faltan;
    let leyendo = match faltan {
        0 if s.recuerdos.resumen.bytes_en_disco > 0 => tf!(
            "Para encontrarlos por lo que dicen · {}",
            crate::formato::tamano(s.recuerdos.resumen.bytes_en_disco)
        ),
        0 => t!("Para encontrarlos por lo que dicen").to_owned(),
        1 => t!("Leyendo el último").to_owned(),
        n => tf!("Leyéndolos: faltan {}", crate::formato::cantidad(n as u64)),
    };
    a_mano.push(
        fila_con_mas(
            s,
            l,
            t!("Leer por dentro libros y fotos"),
            &leyendo,
            t!("También tus documentos, los subtítulos y lo que hablas con Undine. Se leen aquí, cuando no estás delante. De una foto se mira cuándo se hizo y qué se ve: con «playa» salen las de la playa. Nada sale de tu Mac, y al apagarlo se borra lo leído."),
            interruptor(
                l,
                t!("Leer por dentro libros y fotos"),
                s.preferencias.leer_por_dentro,
                |s| {
                    let si = !s.preferencias.leer_por_dentro;
                    crate::biblioteca::textos::encender(s, si);
                },
            ),
        )
        .tambien(t!("buscar dentro pdf epub texto biblioteca fotos imagenes subtitulos significado vaciar borrar indice")),
    );
    let al_salir = vec![
        fila_con_mas(
            s,
            l,
            opts[5].nombre,
            t!("Con algo en marcha, sigue siempre en la barra"),
            t!("Cuenta lo que se descarga, se comparte, suena o está a medias."),
            Mando::ancho(selector(s, l, &opts[5]).build_trigger(&l.k)),
        ),
        fila(
            l,
            opts[6].nombre,
            t!("Apagar o reiniciar el Mac no espera nunca: se guarda y se sale"),
            Mando::ancho(selector(s, l, &opts[6]).build_trigger(&l.k)),
        ),
    ];
    let paginas = t!("Abrir las páginas en Undaload");
    let navegador = vec![
        fila(
            l,
            paginas,
            t!("La página de un resultado, su código o de dónde salen sus datos: en el navegador de Undaload, sin anuncios y por donde vaya la app"),
            interruptor(l, paginas, s.preferencias.paginas_aqui, |s| {
                runtime::preferir(s, |p| p.paginas_aqui = !p.paginas_aqui);
            }),
        )
        .tambien(t!("web internet safari enlaces anuncios")),
        fila(
            l,
            t!("Navegador"),
            t!("Pestañas, marcadores y todo lo que se pueda descargar de una página, a un toque"),
            Mando::pequeno(
                Button::new(t!("Abrir"))
                    .on_press(|s: &mut State| crate::navegador::puente::abrir(s, None))
                    .build(&l.k)
                    .label(t!("Abrir el navegador de Undaload"))
                    .key("abrir-navegador"),
            ),
        )
        .tambien(t!("web internet safari")),
    ];
    let mientras = vec![
        avisar_al_terminar(s, l).tambien("notificaciones"),
        con_sonidos(s, l),
        con_la_voz(s, l).tambien(t!("Sonidos")),
        con_celebraciones(s, l),
        fiestas_de(s, l),
        fila(
            l,
            t!("No dormir con descargas en marcha"),
            t!("Ni mientras mandas algo o alguien se lo lleva. La pantalla sí puede apagarse"),
            interruptor(
                l,
                t!("No dormir con descargas en marcha"),
                s.preferencias.desvelar,
                |s| runtime::preferir(s, |p| p.desvelar = !p.desvelar),
            ),
        )
        .tambien(t!("reposo energía")),
    ];
    let mut copia = vec![
        fila_con_mas(
            s,
            l,
            t!("Llevarte Undaload"),
            t!("Todo lo que has hecho y puesto, en un solo archivo"),
            t!("Antes de guardarla ves qué va y qué no. No lleva lo descargado ni tus claves."),
            Mando::ancho(
                row()
                    .gap(8.0)
                    .flex_wrap()
                    .child(
                        Button::new(t!("Guardar una copia"))
                            .on_press(crate::copia::preguntar_guardar)
                            .build(&l.k)
                            .key("guardar-copia"),
                    )
                    .child(
                        Button::new(t!("Traer una copia"))
                            .variant(ButtonVariant::Ghost)
                            .on_press(|_: &mut State, tx: &mut rune::Tx| crate::copia::elegir(tx))
                            .build(&l.k)
                            .key("traer-copia"),
                    ),
            ),
        )
        .tambien(t!("copia de seguridad otro mac")),
    ];
    copia.insert(0, en_otro_disco(s, l));
    if !s.copias_de_antes.is_empty() {
        let ocupan = s.copias_de_antes.iter().map(|x| x.ocupa).sum();
        let ocupan = crate::formato::tamano(ocupan);
        copia.push(fila(
            l,
            t!("Lo que tenías antes de traer una copia"),
            &match s.copias_de_antes.len() {
                1 => tf!("1 copia, {ocupan}. No se borra sola"),
                n => tf!("{n} copias, {ocupan}. No se borran solas"),
            },
            Button::new(t!("Verlas"))
                .variant(ButtonVariant::Ghost)
                .on_press(crate::copia::de_antes::abrir)
                .build(&l.k)
                .key("copias-de-antes"),
        ));
    }
    copia.extend(s.lo_guardado.as_ref().map(|g| lo_guardado(l, g)));
    for (i, canal) in s.preferencias.canales_por_terminar.iter().enumerate() {
        copia.push(fila(
            l,
            &canal.nombre,
            t!("Canal de tu copia: falta pegar su dirección"),
            row()
                .gap(8.0)
                .child(
                    Button::new(t!("Terminar"))
                        .on_press(move |s: &mut State| runtime::terminar_canal(s, i))
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!(
                            "Terminar de añadir {}",
                            canal.nombre
                        )))
                        .key(format!("terminar-canal-{i}")),
                )
                .child(
                    Button::new(t!("Olvidar"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| {
                            runtime::preferir(s, |p| {
                                if i < p.canales_por_terminar.len() {
                                    p.canales_por_terminar.remove(i);
                                }
                            });
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!("Olvidar {}", canal.nombre)))
                        .key(format!("olvidar-canal-{i}")),
                ),
        ));
    }
    let mut grupos = vec![
        Grupo::nuevo(de, "A mano", a_mano),
        Grupo::nuevo(de, "Al cerrar y al salir", al_salir),
        Grupo::nuevo(de, "Mientras trabaja", mientras),
        Grupo::nuevo(de, "Páginas web", navegador),
    ];
    grupos.extend(super::fuera::en_ajustes(s, l));
    grupos.push(Grupo::nuevo(de, "Copia y mudanza", copia));
    grupos.push(Grupo::nuevo(
        de,
        "Apps de tu Mac",
        vec![
            fila(
                l,
                t!("Quitar apps del todo"),
                t!("Cualquiera menos las de Apple, con lo que ha guardado, y los restos de otras"),
                Button::new(t!("Elegir…"))
                    .on_press(crate::llegar::apps::abrir)
                    .build(&l.k)
                    .label(t!("Elegir una app que quitar del todo"))
                    .key("quitar-apps"),
            )
            .tambien(t!("desinstalar borrar eliminar programas restos")),
        ],
    ));
    grupos.extend(programas(s, l));
    grupos.push(Grupo::nuevo(
        de,
        "Quitar Undaload",
        vec![
            fila(
                l,
                t!("Desinstalar Undaload"),
                t!("La app, sus datos y sus claves. Lo que has descargado se queda"),
                Button::new(t!("Desinstalar…"))
                    .on_press(crate::despedida::preguntar)
                    .build(&l.k)
                    .key("desinstalar-undaload"),
            )
            .tambien(t!("quitar borrar eliminar desinstalar papelera")),
        ],
    ));
    grupos
}

fn acceso_qb(s: &State, l: &Lienzo) -> Option<El> {
    let local = s.casa.recuerdo.api_qb_local;
    let casa = s.casa.recuerdo.api_qb_casa;
    let mut filas = Vec::new();
    for (ip, puerto) in &s.casa.web.direcciones {
        let es_local = ip.is_loopback();
        if (es_local && !local) || (!es_local && !casa) {
            continue;
        }
        let direccion = format!("https://{ip}:{puerto}");
        let copia = direccion.clone();
        let donde = if es_local {
            t!("En este Mac")
        } else {
            t!("En la red de casa")
        };
        filas.push(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(donde).font(l.k.ty.text_small).color(l.tk.tinta[2]))
                        .child(
                            text(direccion)
                                .font(l.k.ty.text_small)
                                .color(l.tk.tinta[0])
                                .selectable(true)
                                .wrap_anywhere(),
                        ),
                )
                .child(
                    Button::new(t!("Copiar"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            tx.copy(copia.clone());
                            s.avisar(Tono::Bien, t!("Dirección copiada"));
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!(
                            "Copiar la dirección {}",
                            formato::minuscula(donde)
                        )))
                        .key(format!("copiar-direccion-qb-{ip}")),
                ),
        );
    }
    if !local && !casa {
        // Que salen al encenderla ya lo dice su nota.
        return None;
    }
    let cuerpo = if filas.is_empty() {
        let dicho = s
            .casa
            .web
            .fallo
            .clone()
            .unwrap_or_else(|| t!("Undaload está preparando la dirección").to_owned());
        col().w_full().pb(12.0).gap(8.0).child(
            text(dicho)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap(),
        )
    } else {
        col()
            .w_full()
            .pb(12.0)
            .gap(8.0)
            .items_start()
            .children(filas)
            .child(copiar_qb(
                l,
                t!("Usuario"),
                &s.casa.api_usuario,
                "usuario",
                None,
            ))
            .child(copiar_qb(
                l,
                t!("Contraseña"),
                &s.casa.api_clave,
                t!("contraseña"),
                Some(s.casa.api_clave_a_la_vista),
            ))
            .child(
                text(if s.casa.web.api_visitas.is_empty() {
                    t!("Todavía no ha entrado ningún programa.")
                } else {
                    t!("Quién ha entrado")
                })
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[1])
                .wrap(),
            )
            .children(s.casa.web.api_visitas.iter().map(|visita| {
                text(format!(
                    "{} · {} · {}",
                    visita.programa,
                    visita.ip,
                    hace_cuanto(visita.cuando)
                ))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
                .selectable(true)
                .wrap_anywhere()
            }))
            .child(if s.casa.api_cambiando_clave {
                // En el sitio del botón, y con el teclado si lo tenía: al acabar vuelve a ser él.
                text(t!("Guardando la nueva clave…"))
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .role("status")
                    .key("cambiar-clave-api-qb")
                    .focusable(true)
            } else {
                Button::new(t!("Cambiar la clave"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(crate::casa::cambiar_clave_api_qb)
                    .build(&l.k)
                    .label(t!("Cambiar la clave de acceso de qBittorrent"))
                    .key("cambiar-clave-api-qb")
                    .ml(-12.0)
            })
    };
    Some(cuerpo)
}

/// Un dato de acceso con su «Copiar». Lo que es secreto, `a_la_vista` solo si se pide: tapado, tampoco lo lee nadie más.
fn copiar_qb(
    l: &Lienzo,
    nombre: &'static str,
    valor: &str,
    clave: &'static str,
    a_la_vista: Option<bool>,
) -> El {
    let copia = valor.to_owned();
    let tapado = a_la_vista == Some(false);
    let dicho = if tapado {
        text("••••••••••••").label(t!("Tapada"))
    } else {
        text(valor.to_owned()).selectable(true).wrap_anywhere()
    };
    let ver = a_la_vista.map(|se_ve| {
        IconButton::new(&icons::OJO)
            .variant(if se_ve {
                IconButtonVariant::Neutral
            } else {
                IconButtonVariant::GhostMuted
            })
            .label(crate::idioma::dicho(if se_ve {
                t!("Tapar la contraseña")
            } else {
                t!("Ver la contraseña")
            }))
            .on_press(|s: &mut State| {
                s.casa.api_clave_a_la_vista = !s.casa.api_clave_a_la_vista;
            })
            .build(&l.k)
            .key("ver-api-qb-contraseña")
    });
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(text(nombre).font(l.k.ty.text_small).color(l.tk.tinta[2]))
                .child(dicho.font(l.k.ty.text_small).color(l.tk.tinta[0])),
        )
        .children(ver)
        .child(
            Button::new(t!("Copiar"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.copy(copia.clone());
                    let copiado = if clave == "usuario" {
                        "copiado"
                    } else {
                        "copiada"
                    };
                    s.avisar(Tono::Bien, format!("{nombre} {copiado}"));
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Copiar {nombre}")))
                .key(format!("copiar-api-qb-{clave}")),
        )
}

fn hace_cuanto(segundos: u64) -> String {
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let segundos = ahora.saturating_sub(segundos);
    if segundos < 60 {
        "ahora".to_owned()
    } else if segundos < 3600 {
        tf!("hace {} min", segundos / 60)
    } else if segundos < 86_400 {
        tf!("hace {} h", segundos / 3600)
    } else {
        tf!("hace {} días", segundos / 86_400)
    }
}

/// Lo técnico.
/// La VPN por la que sale todo, y el proxy.
fn por_donde_sale(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    let opts = opciones(s);
    // En estrecho, el de los demás cortaría «Cualquier conexión».
    let red = selector(s, l, &opts[3]).width(if l.compacto { 200.0 } else { 210.0 });
    let sin_elegir = matches!(&*s.preferencias.interfaz, "" | RED_POR_ELEGIR);
    let dice = match &s.la_vpn.propuesta {
        Some(vpn) if sin_elegir => tf!(
            "Tienes «{vpn}» conectada: si la eliges, todo sale por ella; si se corta, no sale nada"
        ),
        _ => t!("Si eliges una VPN, todo sale por ella; si se corta, no sale nada").to_owned(),
    };
    vec![
        fila_con_mas(
            s,
            l,
            opts[3].nombre,
            &dice,
            *CON_VPN,
            red.build_trigger(&l.k),
        )
        .tambien(t!("red interfaz")),
        del_proxy(s, l),
    ]
}

/// El puerto por el que entran los torrents: cuál se usa ahora, y cuál se quiere.
fn del_puerto(s: &State, l: &Lienzo) -> Ajuste {
    let puerto_personal = TextInput::new(&s.selectores.puerto)
        .label(t!("Puerto propio"))
        .placeholder(t!("Entre 1 y 65535"))
        .width(None)
        .on_edit(|s: &mut State| {
            s.selectores.error_puerto = None;
            &mut s.selectores.puerto
        })
        .on_submit(|s: &mut State, _: &mut Tx| guardar_puerto_personal(s))
        .build(&l.k)
        .key("puerto-personalizado");
    let error_puerto = s
        .selectores
        .error_puerto
        .as_ref()
        .map(|error| text(error).font(l.k.ty.text_small).color(l.tk.bad).wrap());
    let red_opts = opciones_red_avanzada(s);
    // Si el motor aún no lo dice, el que ha abierto el router.
    let ahora = s.entorno.motores().puerto_escucha().or_else(|| {
        let abiertos = s.abiertos.as_ref()?;
        let (_, suyos) = abiertos.iter().find(|(para, _)| *para == "torrents")?;
        suyos.puertos.first().map(|(puerto, _)| *puerto)
    });
    let nota = match ahora {
        Some(puerto) => {
            tf!("Ahora se usa el {puerto}. Al cambiarlo, los torrents se paran un momento y siguen")
        }
        None => {
            t!("Por él llegan otros a tus torrents. Al cambiarlo, se paran un momento y siguen")
                .to_owned()
        }
    };
    fila(
        l,
        t!("Puerto de escucha"),
        &nota,
        selector(s, l, &red_opts[0]).build_trigger(&l.k),
    )
    // El hueco para escribirlo, solo si se ha pedido otro: con uno de la lista no hace falta.
    .debajo(s.selectores.otro_puerto.then(|| {
        col()
            .w_full()
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(puerto_personal.grow(1.0).min_w(0.0))
                    .child(
                        Button::new(t!("Guardar"))
                            .on_press(guardar_puerto_personal)
                            .build(&l.k)
                            .key("guardar-puerto"),
                    ),
            )
            .children(error_puerto)
    }))
    .tambien(t!("torrent entrada conexiones"))
}

/// I2P, contado como Tor: qué tapa y cómo va.
fn invisible(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const I2P: &str = t!("Torrents por I2P"); }
    let mando = interruptor(l, *I2P, s.preferencias.i2p, |s: &mut State| {
        let puesto = !s.preferencias.i2p;
        crate::invisible::poner(s, puesto);
    });
    fila_con_mas(
        s,
        l,
        *I2P,
        &crate::invisible::como_va(s),
        t!(
            "Tor tapa lo que buscas y las webs, pero no los torrents. I2P es otra red, y solo sirve para los torrents que están en ella, que son pocos. Los que también están fuera siguen por tu conexión. Tu operador ve que usas I2P, no qué descargas. Es más lenta. Va por la VPN o el proxy de tus torrents y se corta con ellos. No abre puertos ni lleva lo de otros. Si ya tienes un router de I2P encendido y no usas VPN ni proxy, se usa el tuyo. Al cambiarlo, los torrents se paran un momento y siguen. Al apagarlo se borra lo que descargó, y los torrents que solo están en I2P esperan: no salen por tu conexión."
        ),
        mando,
    )
    .tambien(t!("red anónima oculta router SAM"))
}

fn de_avanzado(s: &State, l: &Lienzo) -> Vec<Grupo> {
    let red_opts = opciones_red_avanzada(s);
    let red = vec![
        fila(
            l,
            t!("Conexiones por torrent"),
            t!("Automático deja el que trae Undaload"),
            selector(s, l, &red_opts[1]).build_trigger(&l.k),
        )
        .tambien(t!("pares límite")),
        fila(
            l,
            t!("Conexiones entre todos los torrents"),
            t!("Automático deja que lo ajuste Undaload"),
            selector(s, l, &red_opts[2]).build_trigger(&l.k),
        )
        .tambien(t!("pares total límite")),
        fila_con_mas(
            s,
            l,
            *MANTENER,
            t!("Sin ellos llegan menos conexiones, y en eD2k esperas más en las colas"),
            t!("Pasa al cambiar de red o de dirección. Undaload lo nota y te dice qué hacer; no cambia nada de tu red."),
            interruptor(l, *MANTENER, s.preferencias.mantener_id_alta, |s| {
                runtime::preferir(s, |p| p.mantener_id_alta = !p.mantener_id_alta);
            }),
        )
        .tambien(t!("mantener id alta ed2k kad router")),
        rastreadores(s, l),
        fila_con_mas(
            s,
            l,
            *PRIVADOS,
            t!("Solo se conoce a la gente por sus rastreadores"),
            t!("Solo se pregunta a los rastreadores de cada torrent: ni a la red DHT, ni a quien ya lo tiene, ni en tu casa. Y siempre cifrado. Con los privados ya se hace así aunque no lo enciendas. Encontrarás a menos gente."),
            interruptor(
                l,
                *PRIVADOS,
                s.preferencias.solo_rastreadores,
                crate::a_fondo::alternar_privados,
            ),
        )
        .tambien(t!("dht pex lsd cifrado")),
        fila(
            l,
            t!("Direcciones que Undaload evita"),
            &crate::bloqueo::resumen(s),
            Mando::con_boton(
                (s.preferencias.bloqueo != Lista::Ninguna).then(|| {
                    if s.sin_clave.contains_key(crate::bloqueo::CUENTA) {
                        return Button::new(t!("Reintentar"))
                            .on_press(runtime::releer_llavero)
                            .build(&l.k)
                            .label(t!("Volver a leer la dirección de la lista"))
                            .key("releer-bloqueo");
                    }
                    Button::new(t!("Cambiar"))
                        .on_press(crate::bloqueo::abrir)
                        .build(&l.k)
                        .label(t!("Cambiar la lista de direcciones que se evitan"))
                        .key("cambiar-bloqueo")
                }),
                interruptor(
                    l,
                    t!("Direcciones que Undaload evita"),
                    s.preferencias.bloqueo != Lista::Ninguna,
                    crate::bloqueo::alternar,
                ),
            ),
        )
        .tambien(t!("bloqueo ip lista")),
    ];
    let traer = fila(
        l,
        t!("Traer de otro programa"),
        t!(
            "Tus torrents y lo de eMule; por dónde ibas, lo visto, lo subrayado y los pódcast de tus otras apps"
        ),
        Button::new(t!("Ver qué hay"))
            .on_press(crate::torrents::abrir_traer)
            .build(&l.k)
            .key("traer-de-otro"),
    )
    .tambien(t!(
        "amule emule qbittorrent transmission deluge utorrent bittorrent iina mpv vlc kodi calibre koreader kindle libros podcasts trakt simkl letterboxd imdb importar migrar"
    ));
    vec![
        Grupo::nuevo(Apartado::Avanzado, "Red", red),
        Grupo::nuevo(Apartado::Avanzado, "Otros programas", vec![traer]),
    ]
}

/// Las carpetas de la persona que se comparten en eD2k.
fn carpetas_en_ed2k(s: &State, l: &Lienzo) -> Option<Ajuste> {
    if !s.preferencias.ed2k && s.carpetas_ed2k.is_empty() {
        return None;
    }
    let mando = if s.compartiendo_carpeta {
        olita(l)
    } else {
        Button::new(t!("Añadir una carpeta"))
            .on_press(crate::a_fondo::compartir_carpeta)
            .build(&l.k)
            .label(t!("Añadir una carpeta a eD2k"))
            .key("compartir-carpeta-ed2k")
    };
    let suyas =
        (!s.carpetas_ed2k.is_empty()).then(|| {
            col().w_full().pb(l.aire(8.0)).gap(4.0).children(
                s.carpetas_ed2k.iter().enumerate().map(|(i, carpeta)| {
                    let ruta = carpeta.clone();
                    let nombre = formato::ruta_visible(carpeta);
                    row()
                        .key(format!("carpeta-ed2k-{i}"))
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(dato(l, nombre.clone()).elide_middle().grow(1.0).min_w(0.0))
                        .child(
                            Button::new(t!("Dejar de compartir"))
                                .variant(ButtonVariant::Ghost)
                                .control_size(rune_kit::ControlSize::Small)
                                .disabled(s.compartiendo_carpeta)
                                .on_press(move |s: &mut State| {
                                    crate::a_fondo::soltar_carpeta(s, ruta.clone());
                                })
                                .build(&l.k)
                                .label(crate::idioma::dicho(tf!("Dejar de compartir {nombre}")))
                                .key(format!("soltar-carpeta-{i}")),
                        )
                }),
            )
        });
    Some(
        fila_con_mas(
            s,
            l,
            t!("Carpetas tuyas en eD2k"),
            t!("Cualquiera podrá encontrar y descargar lo que tengan dentro"),
            t!("Los archivos se quedan donde están y nadie puede cambiarlos. Las carpetas de dentro no se comparten."),
            mando,
        )
        .debajo(suyas),
    )
}

textos! { const COPIADO: &str = t!("Avisar si has copiado un enlace"); }
textos! { const PRIVADOS: &str = t!("Como piden los rastreadores privados"); }

fn puerto_personal(texto: &str) -> Result<u16, &'static str> {
    let puerto = texto
        .trim()
        .parse::<u16>()
        .map_err(|_| t!("Escribe un número entre 1 y 65535."))?;
    if puerto == 0 {
        return Err(t!(
            "El puerto 0 significa Automático; elige esa opción en la lista."
        ));
    }
    Ok(puerto)
}

fn guardar_puerto_personal(s: &mut State) {
    match puerto_personal(&s.selectores.puerto.text) {
        Ok(puerto) => {
            runtime::preferir(s, |p| p.puerto = puerto);
            crate::a_fondo::aplicar_red(s);
            s.selectores.puerto = rune::TextEdit::new("");
            s.selectores.error_puerto = None;
            s.selectores.otro_puerto = false;
        }
        Err(error) => s.selectores.error_puerto = Some(error.to_owned()),
    }
}

/// Lo que no se baja de ningún torrent, escrito.
fn no_bajar_nunca(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const NOMBRE: &str = t!("No descargar nunca"); }
    let campo = rune_kit::TextInput::new(&s.nunca_escrito)
        .label(crate::idioma::dicho(*NOMBRE))
        .placeholder(super::piezas::ayuda(".nfo, .url, sample"))
        .width(None)
        .on_edit(|s: &mut State| &mut s.nunca_escrito)
        .on_submit(|s: &mut State, _: &mut Tx| crate::a_fondo::guardar_nunca(s))
        .build(&l.k)
        .key("no-bajar-nunca");
    let sin_guardar = crate::a_fondo::leer_nunca(&s.nunca_escrito.text) != s.preferencias.nunca;
    fila(
        l,
        *NOMBRE,
        t!("Los archivos de un torrent que lleven esto en el nombre. Sepáralos con comas"),
        el(),
    )
    .tambien(t!("excluir extensión muestra"))
    .debajo(Some(
        row()
            .w_full()
            .pb(l.aire(10.0))
            .gap(8.0)
            .items_center()
            .child(campo.grow(1.0))
            .children(sin_guardar.then(|| {
                Button::new(t!("Guardar"))
                    .on_press(crate::a_fondo::guardar_nunca)
                    .build(&l.k)
                    .key("guardar-nunca")
            })),
    ))
}

fn rastreadores(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const NOMBRE: &str = t!("Rastreadores públicos"); }
    let mando = interruptor(
        l,
        *NOMBRE,
        s.preferencias.rastreadores_publicos,
        crate::torrents::alternar_publicos,
    );
    if s.preferencias.torrents_por_proxy() {
        return fila(
            l,
            *NOMBRE,
            t!(
                "Con los torrents por el proxy no se añaden, y de los suyos solo se usan los de webs"
            ),
            mando,
        );
    }
    if !s.preferencias.interfaz.is_empty() {
        return fila(
            l,
            *NOMBRE,
            t!(
                "Con una VPN elegida no se añaden. Los que ya trae cada torrent sí se usan, por ella"
            ),
            mando,
        );
    }
    fila_con_mas(
        s,
        l,
        *NOMBRE,
        t!("Ayudan a encontrar más gente"),
        t!(
            "Se ponen en los torrents que añadas y no sean privados. La lista es pública y se renueva cada día."
        ),
        mando,
    )
}

/// El botón que enseña o recoge lo técnico.
fn plegar_avanzado(l: &Lienzo, abierto: bool) -> El {
    let dicho = if abierto {
        t!("Ocultar los ajustes técnicos")
    } else {
        t!("Mostrar los ajustes técnicos")
    };
    row()
        .key("toggle-avanzado")
        .role("button")
        .label(crate::idioma::dicho(dicho))
        .w_full()
        .min_h(l.k.text_size(36.0))
        .gap(6.0)
        .items_center()
        .hover_fill(l.tk.fill[0])
        .radius(l.tk.r_ctl)
        .on_press(|s: &mut State| {
            s.selectores.avanzado = Some(!avanzado_abierto(s));
            s.selectores.abierto = None;
        })
        .child(
            icon(&icons::DESPLEGAR, 14.0)
                .color(l.tk.tinta[1])
                .rotate(if abierto {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                }),
        )
        .child(text(dicho).font(l.k.ty.ui).color(l.tk.tinta[1]))
}

/// Por qué no va un motor, y qué pasará.
pub(super) fn sin_motor(kind: EngineKind, motivo: &str) -> String {
    let motivo = formato::minuscula(motivo.trim_end_matches('.'));
    tf!("{}: {motivo}. Se volverá a intentar solo", motor(kind))
}

/// Nombre visible de un motor.
pub fn motor(kind: EngineKind) -> &'static str {
    match kind {
        EngineKind::Rqbit => "BitTorrent",
        EngineKind::Directa => t!("Descarga directa"),
        EngineKind::Video => t!("Vídeo"),
        EngineKind::Amule => t!("eD2k y Kad"),
    }
}

fn de_aspecto(s: &State, l: &Lienzo) -> Vec<Grupo> {
    let de = Apartado::Aspecto;
    let tonos = tira::elegir(
        l,
        t!("Apariencia"),
        &[t!("Automática"), t!("Oscura"), t!("Clara")],
        None,
        Some(s.tema.indice()),
        para_el_mando(l),
        |s, i, _| {
            s.tema = Tema::ALL[i];
            let id = s.tema.id().to_owned();
            runtime::preferir(s, |p| p.tema = id);
        },
    );
    let apariencia = fila_con(l, t!("Apariencia"), None, Mando::ancho(tonos), false);
    let colores = vec![
        Ajuste::nuevo(
            t!("Apariencia automática oscura clara modo oscuro claro negro blanco noche día"),
            apariencia,
        ),
        super::aspecto::temas(s, l),
    ];
    let filas = vec![
        super::aspecto::idioma(s, l),
        super::aspecto::letra(s, l),
        super::aspecto::ampliacion(s, l),
        super::aspecto::densidad(s, l),
        fila(
            l,
            t!("Tapar los títulos de lo que no he visto"),
            t!("En las series se lee «Episodio 5» hasta que lo señalas"),
            interruptor(
                l,
                t!("Tapar los títulos de lo que no he visto"),
                s.preferencias.tapar_titulos,
                |s| runtime::preferir(s, |p| p.tapar_titulos = !p.tapar_titulos),
            ),
        ),
    ];
    let ventana = vec![
        super::aspecto::efectos(s, l),
        super::aspecto::transparencia(s, l),
        super::aspecto::iconos(s, l),
    ];
    let teclado = vec![fila(
        l,
        t!("Teclas de una letra"),
        t!("Las que van sin ⌘: F, M, los números… Apágalas si dictas o las pulsas sin querer"),
        interruptor(
            l,
            t!("Teclas de una letra"),
            s.preferencias.letras_sueltas,
            |s| runtime::preferir(s, |p| p.letras_sueltas = !p.letras_sueltas),
        ),
    )];
    let mut grupos = vec![
        Grupo::nuevo(de, "Colores", colores),
        Grupo::nuevo(de, "Texto y filas", filas),
        Grupo::nuevo(de, "Ventana e icono", ventana),
        Grupo::nuevo(de, "Teclado", teclado),
    ];
    // Solo si tiene alguna: hasta entonces Ajustes está como siempre.
    let suyas = super::extensiones::en_ajustes(s, l);
    if !suyas.is_empty() {
        grupos.push(Grupo::nuevo(de, "Tus extensiones", suyas));
    }
    grupos
}

/// Los ajustes a los que se llega por su nombre desde la paleta, y otras palabras con las que se buscan.
/// Lo que no está aquí lo dice la prueba.
const POR_SU_NOMBRE: &[(&str, &str)] = &[
    (
        "Tapar los títulos de lo que no he visto",
        "destripar spoiler spoilers episodios series capítulos ocultar",
    ),
    (
        "Teclas de una letra",
        "teclado atajos letras sueltas dictar voz accesibilidad",
    ),
    ("Idioma", "language español inglés english chino 中文"),
    (
        "Salir por un proxy",
        "socks socks5 http servidor intermediario",
    ),
    ("Cuántas a la vez", "cola descargas simultáneas"),
    ("Cuándo se descarga", "bajar horario horas"),
    ("Cuánto se comparte", "reparto subida"),
    ("Límite de descarga", "velocidad bajada bajar"),
    ("Límite de subida", "velocidad compartir"),
    ("Puerto de escucha", "torrent router abrir entrada número"),
    ("Conexiones por torrent", "pares gente máximo límite"),
    (
        "Conexiones entre todos los torrents",
        "pares gente total máximo límite",
    ),
    ("Horario de descarga lenta", "horas despacio"),
    ("«Esta noche», a las", "hora"),
    ("Carpetas que compartes", ""),
    ("Carpetas tuyas en eD2k", "compartir amule emule"),
    ("Dejar de compartir", "ratio días"),
    ("Avisar si has copiado un enlace", "portapapeles"),
    ("No descargar nunca", "bajar excluir extensión"),
    ("Recoger los .torrent solos", "carpeta vigilada"),
    ("Descargar solos los episodios nuevos", "bajar series"),
    ("Cambiar por una copia mejor", "calidad resolución 1080p 4k"),
    (
        "Quitar los patrocinios de los vídeos",
        "sponsorblock publicidad",
    ),
    ("Descomprimir al terminar", "zip rar"),
    ("Tirar el comprimido después", "papelera espacio disco"),
    ("Ordenar lo que llegue", "carpetas"),
    ("Más carpetas", "biblioteca"),
    ("Tu Jellyfin o tu Emby", "servidor biblioteca"),
    ("Entrar desde la tele", "dlna upnp televisión"),
    ("La semana", "resumen"),
    ("Reglas", "siempre"),
    ("Conexiones entrantes", "puertos"),
    ("Abrir los puertos del router automáticamente", "upnp"),
    ("Reglas en la página de tu router", "puertos"),
    ("Hugging Face", "cuenta modelos"),
    ("Civitai", "cuenta modelos"),
    ("VirusTotal", "cuenta antivirus otra opinión"),
    ("Webs de vídeos", "cuentas youtube"),
    ("Búsqueda privada", "tor anónimo"),
    (
        "Si mi operador corta una web, abrirla por Tor",
        "tor bloqueo bloqueada operador censura",
    ),
    ("Torrents por I2P", "red anónima oculta router SAM"),
    ("Dónde se ve", "adultos nsfw porno sección mezclar ocultar"),
    (
        "Nombrarlo fuera de Undaload",
        "adultos nsfw spotlight siri widget notificaciones discreto",
    ),
    ("Pedir Touch ID", "candado huella contraseña bloquear"),
    ("Guardar las búsquedas recientes", "historial"),
    ("Carátulas", "portadas"),
    ("Datos públicos de lo que buscas", "fichas"),
    ("Fichas de tu Biblioteca", "sinopsis"),
    ("También de lo que ya tenías", "fichas"),
    ("Que Undine te recuerde", "memoria recuerdos engram"),
    ("Lo que recuerda de ti", "memoria recuerdos borrar"),
    ("Analizar lo que quieras", "virus malware antivirus disco"),
    ("Qué arranca solo", "inicio cortafuegos filevault"),
    ("Icono en la barra de menús", "bandeja menubar"),
    ("Quitar apps del todo", "desinstalar borrar restos"),
    (
        "Abrir con doble clic",
        "finder predeterminada por defecto app",
    ),
    ("Desde cualquier app", "atajo global tecla"),
    ("Atajos de teclado", "teclas a medida"),
    ("Abrir al iniciar sesión", "arrancar inicio"),
    ("Al cerrar la ventana sin nada en marcha", "salir"),
    ("Al pulsar ⌘Q con algo en marcha", "salir"),
    ("Avisar al terminar", "notificaciones"),
    ("Sonidos", ""),
    (
        "Celebrar los días grandes",
        "fiestas año nuevo fuegos artificiales efectos undine",
    ),
    ("La ropa de Undine", "traje gorro disfraz"),
    ("Cuánto habla Undine", "callar silencio frases"),
    ("Tu cumpleaños", "fecha felicitar"),
    ("Lo que Undine recuerda de ti", "memoria olvidar borrar"),
    ("Fiestas de", "reyes navidad país región días grandes"),
    ("No dormir con descargas en marcha", "bajar reposo energía"),
    ("Tu Biblioteca en Spotlight", ""),
    ("Atajos y Siri", "automatizar"),
    ("Abrir las páginas en Undaload", "web enlaces anuncios"),
    ("Navegador", "web internet pestañas"),
    ("Widget y Centro de control", "escritorio"),
    (
        "Tu Biblioteca, copiada en otro disco",
        "copia de seguridad respaldo disco externo versiones",
    ),
    (
        "Llevarte Undaload",
        "copia de seguridad respaldo exportar importar sincronizar icloud mudanza",
    ),
    ("Desinstalar Undaload", "quitar borrar"),
    ("Licencias", ""),
    ("Asistente", "ia modelo"),
    ("Ver a Undine", "personaje avatar asistente"),
    ("Más herramientas para Undine", "mcp servidor ia"),
    (
        "Desde la Terminal y otros asistentes",
        "mcp servidor ia consola comandos",
    ),
    ("Encárgate de todo", "asistente permiso preguntar solo"),
    (
        "Manejar otras apps",
        "undine asistente accesibilidad permisos control mac",
    ),
    (
        "Claves guardadas",
        "undine contraseña router web asistente llavero",
    ),
    ("Orden por significado", "ia"),
    (
        "Leer por dentro libros y fotos",
        "documentos pdf epub texto imágenes buscar",
    ),
    ("Torrents", ""),
    ("eD2k y Kad", "amule emule"),
    ("Antivirus", "malware clamav"),
    ("Lista de virus", "malware firmas"),
    ("Reproductor", "mpv"),
    ("Vídeos de páginas", "yt-dlp"),
    ("Descargar solo por", "vpn red interfaz"),
    ("Avisar si se cierran los puertos", "id alta"),
    ("Rastreadores públicos", "trackers"),
    ("Como piden los rastreadores privados", "trackers"),
    ("Direcciones que Undaload evita", "lista de bloqueo"),
    (
        "Traer de otro programa",
        "amule emule qbittorrent transmission deluge utorrent bittorrent iina vlc kodi calibre kindle trakt letterboxd subrayados importar",
    ),
    (
        "Conectar programas de descargas",
        "sonarr radarr prowlarr qbittorrent api",
    ),
    ("También desde la red de casa", "sonarr radarr api lan"),
    (
        "Datos para conectar",
        "sonarr radarr usuario contraseña clave dirección",
    ),
];

/// Lo que manda a Ajustes sin decir el nombre del ajuste, y cuál es. Con sus huecos, como está escrito.
const DE_LOS_AVISOS: &[(&str, &str)] = &[
    (
        "Tu clave de {} ya no vale: conéctala otra vez en Ajustes",
        CUENTAS,
    ),
    (
        "{nombre} no reconoce tu clave: conecta la cuenta otra vez en Ajustes",
        CUENTAS,
    ),
    (
        "{nombre} ya no reconoce tu clave. Conéctala otra vez en Ajustes",
        CUENTAS,
    ),
    (
        "Con una VPN o un proxy elegidos en Ajustes no se puede entrar: esa ventana iría por fuera",
        POR_DONDE,
    ),
    (
        "Los vídeos no se pueden descargar con una VPN o un proxy elegidos en Ajustes: no hay forma de garantizar que todo pase por ahí",
        POR_DONDE,
    ),
    (
        "Los vídeos no se pueden bajar con una VPN o un proxy elegidos en Ajustes: no hay forma de garantizar que todo pase por ahí",
        POR_DONDE,
    ),
    (
        "Las galerías no se pueden leer con una VPN o un proxy elegidos en Ajustes: no hay forma de garantizar que todo pase por ahí",
        POR_DONDE,
    ),
    (
        "Elige antes en Ajustes si descargas por una VPN: mientras tanto no entra ningún torrent",
        POR_DONDE,
    ),
    (
        "La VPN del otro Mac no está aquí: nada se descargará hasta que elijas una en Ajustes",
        POR_DONDE,
    ),
    (
        "No se ha podido comprobar. Mira en Ajustes por qué red descarga Undaload",
        POR_DONDE,
    ),
    (
        "Solo se descarga {}, como elegiste en Ajustes. Lo que esperas empezará solo.",
        POR_DONDE,
    ),
    (
        "He vuelto a los que tenías antes del último cambio. Mira en Ajustes que la VPN y la búsqueda privada estén como quieres.",
        POR_DONDE,
    ),
    (
        "Mientras, no sale nada. Lo elegiste así en Ajustes.",
        "Búsqueda privada",
    ),
    (
        "Este Mac ha cambiado de red o de dirección, y las reglas irían a otro aparato. Comprueba otra vez los puertos en Ajustes",
        "Conexiones entrantes",
    ),
    (
        "Pongo las reglas hacia este Mac y las guardo. Se quitan con «Deshacer» o en Ajustes; se llaman Undaload.",
        "Conexiones entrantes",
    ),
    (
        "La carpeta de descargas ya no existe; vuelve a crearla o elige otra en Ajustes.",
        CARPETA,
    ),
    (
        "No hay permiso para escribir en la carpeta; cambia los permisos o elige otra en Ajustes.",
        CARPETA,
    ),
    (
        "«{nombre}» está en solo lectura; cambia los permisos o elige otra carpeta en Ajustes.",
        CARPETA,
    ),
    (
        "Aquí no hay nada grande que quitar: lo que ocupa está fuera de tu Biblioteca o son muchos archivos pequeños. Puedes elegir otra carpeta u otro disco en Ajustes.",
        CARPETA,
    ),
    (
        "Mi modelo ya no está donde estaba. Mira en Ajustes, Asistente, cuál quieres usar.",
        "Asistente",
    ),
    // Como lo decía una versión anterior: puede estar en una conversación guardada.
    (
        "El modelo del asistente ya no está donde estaba. Mira en Ajustes, Asistente, cuál quieres usar.",
        "Asistente",
    ),
    (
        "El programa que tiene el modelo en este Mac no me deja usarlo. Puedes elegir calidad en Ajustes, Asistente, y usaré el mío.",
        "Asistente",
    ),
    (
        "El modelo que has elegido para Undine no está en este Mac, y lo que lees no sale de él. Elige el de la app en Ajustes.",
        "Asistente",
    ),
    (
        "{quien} no me deja usar ese modelo: pide una clave, o un plan que lo incluya, y desde Undaload no se le puede dar. Elige otro servidor o vuelve al motor de Undaload en Ajustes, Asistente.",
        "Asistente",
    ),
    (
        "{quien} no me deja usarlo: pide una clave, y desde Undaload no se le puede dar. Quítasela en ese servidor, o vuelve al motor de Undaload en Ajustes, Asistente.",
        "Asistente",
    ),
    (
        "{quien} dice que no tiene ese modelo. Mira cómo se llama allí y escríbelo en Ajustes, Asistente.",
        "Asistente",
    ),
    (
        "{quien} ha fallado y no me ha contestado. Vuelve a preguntármelo; si sigue igual, el fallo está allí: elige otro o vuelve al motor de Undaload en Ajustes, Asistente.",
        "Asistente",
    ),
    (
        "En este Mac Undine contesta despacio. Si tienes un ordenador más capaz en casa, en Ajustes puedes usar el suyo",
        "Asistente",
    ),
    (
        "En este Mac Undine contesta despacio. Hay una calidad más ligera, que va más deprisa: ponla en Ajustes",
        "Asistente",
    ),
    (
        "Eso no lo puedo hacer sin mi modelo, que en este Mac no puede ir. Sí puedo buscar lo que me digas por su nombre, decirte cuánto les queda a tus descargas o qué ocupa más. Para lo demás, en Ajustes puedes poner el modelo de otro ordenador de casa.",
        "Asistente",
    ),
    (
        "Descargando {nombre} en una versión más ligera, porque a la recomendada le falta sitio. Se cambia en Ajustes.",
        "Asistente",
    ),
    (
        "Undine usa {}, que ya tenías en este Mac: no hay que descargar otro. Se cambia en Ajustes",
        "Asistente",
    ),
    (
        "Es el modelo que va bien en este Mac. Si en casa tienes otro ordenador con más memoria, en Ajustes puedes usar el suyo.",
        "Asistente",
    ),
    (
        "En este Mac el modelo grande iría lento, así que Undine lleva el pequeño. El grande sigue en Ajustes, por si lo prefieres",
        "Asistente",
    ),
    (
        "eD2k no arranca y no se le ha preguntado: en Ajustes dice por qué.",
        "eD2k y Kad",
    ),
    ("No arranca: en Ajustes dice por qué", "eD2k y Kad"),
    ("Es de I2P: enciéndelo en Ajustes", "Torrents por I2P"),
    (
        "Encendido. La primera vez tarda uno o dos minutos en entrar; cómo va se ve en Ajustes, en Privacidad.",
        "Torrents por I2P",
    ),
    (
        "Pide volver a entrar. Hazlo en Ajustes, en la Biblioteca",
        "Tu Jellyfin o tu Emby",
    ),
    (
        "Hecho. Desde ahora solo vale ese certificado; se cambia en Ajustes, en la Biblioteca",
        "Tu Jellyfin o tu Emby",
    ),
    (
        "Enseña otro certificado y no se le ha dicho nada. Míralo en Ajustes, en la Biblioteca",
        "Tu Jellyfin o tu Emby",
    ),
    (
        "Su certificado no vale. Míralo en Ajustes, en la Biblioteca",
        "Tu Jellyfin o tu Emby",
    ),
    (
        "No veo {} en tu Biblioteca. Si los guardas en otra carpeta, añádela en Ajustes.",
        "Más carpetas",
    ),
    (
        "Tienes puesto un límite de descarga de {tope} en Ajustes.",
        "Límite de descarga",
    ),
    (
        "Va despacio por el horario que elegiste en Ajustes, «{}».",
        "Horario de descarga lenta",
    ),
    (
        "Has elegido no enseñar lo de adultos. Se cambia en Ajustes, en «Privacidad»",
        "Dónde se ve",
    ),
    (
        "Es una web para adultos, y ahora tienes puesto que lo de adultos no se vea. Cámbialo en Ajustes, en «Contenido para adultos», y la añado.",
        "Dónde se ve",
    ),
];

/// El título del bloque de las cuentas, que se encuentra entero.
const CUENTAS: &str = "Cuentas";
const POR_DONDE: &str = "Descargar solo por";
const CARPETA: &str = "Carpeta de descargas";
/// Las que tienen la suya.
const CON_CUENTA: &[&str] = &["Hugging Face", "Civitai", "VirusTotal"];

/// El ajuste del que habla un texto que manda a Ajustes, en el idioma en que esté puesta la app.
pub(crate) fn del_que_habla(texto: &str) -> Option<&'static str> {
    let suyo = DE_LOS_AVISOS
        .iter()
        .find(|(dice, _)| es_ese(texto, undaload_idioma::texto(dice)))
        .map(|(_, ajuste)| *ajuste);
    let entre_comillas = |nombre: &str| {
        [("«", "»"), ("“", "”")]
            .iter()
            .any(|(abre, cierra)| texto.contains(&format!("{abre}{nombre}{cierra}")))
    };
    match suyo {
        Some(CUENTAS) => {
            let cual = CON_CUENTA.iter().copied().find(|c| texto.contains(c));
            Some(cual.unwrap_or(CUENTAS))
        }
        Some(ajuste) => Some(ajuste),
        None => POR_SU_NOMBRE
            .iter()
            .map(|(nombre, _)| *nombre)
            .chain([CUENTAS, CARPETA])
            .find(|nombre| entre_comillas(undaload_idioma::texto(nombre))),
    }
}

/// ¿Es ese texto, con algo en cada hueco? Puede ir dentro de otro, y sin su punto.
fn es_ese(texto: &str, plantilla: &str) -> bool {
    let mut resto = texto;
    let trozos = plantilla.trim_end_matches(['.', '。']).split(['{', '}']);
    trozos.step_by(2).all(|trozo| match resto.find(trozo) {
        Some(i) => {
            resto = &resto[i + trozo.len()..];
            true
        }
        None => false,
    })
}

/// Los que dicen lo escrito.
pub(super) fn que_digan(escrito: &str) -> impl Iterator<Item = &'static str> {
    POR_SU_NOMBRE
        .iter()
        .filter(move |(nombre, mas)| {
            // En su idioma, y también en español, que es como se escribieron.
            let suyo = [undaload_idioma::texto(nombre), undaload_idioma::texto(mas)].join(" ");
            crate::llegar::buscar::casa(&format!("{nombre} {mas} {suyo}"), escrito)
        })
        .map(|(nombre, _)| *nombre)
}

/// Abre Ajustes con uno a la vista.
pub(crate) fn abrir_uno(s: &mut State, nombre: &'static str) {
    s.ir_a(Pantalla::Ajustes);
    s.selectores.filtro = rune::TextEdit::new(undaload_idioma::texto(nombre));
}

/// Todos los ajustes, en el orden en que se enseñan.
fn todos(s: &State, l: &Lienzo) -> Vec<Grupo> {
    let todos = Apartado::TODOS.into_iter();
    todos.flat_map(|cual| los_de(s, l, cual)).collect()
}

/// Los de un apartado.
fn los_de(s: &State, l: &Lienzo, cual: Apartado) -> Vec<Grupo> {
    match cual {
        Apartado::Aspecto => de_aspecto(s, l),
        Apartado::Descargas => de_descargas(s, l),
        Apartado::Conexion => de_conexion(s, l),
        Apartado::Privacidad => de_privacidad(s, l),
        Apartado::Seguridad => vec![de_seguridad(s, l)],
        Apartado::Mac => del_mac(s, l),
        Apartado::Piezas => piezas_propias(s, l),
        Apartado::Avanzado => de_avanzado(s, l),
    }
}

pub(crate) fn pantalla(s: &State, l: &Lienzo) -> El {
    let buscado = formato::llano(s.selectores.filtro.text.trim());
    let (barra_ext, barra) = cabecera_en(l, t!("Ajustes"), ANCHO);
    let mut lista = col().key("lista-de-ajustes").w_full().max_w(ANCHO);
    let mut ninguno = None;
    let arriba = if buscado.is_empty() {
        lista = lista.children(atencion(s, l)).children(enteros(s, l));
        indice(s, l)
    } else {
        let hay = hallados(s, l, &buscado);
        ninguno = hay.is_empty().then(|| ningun_ajuste(s, l));
        lista = lista.children(hay);
        el()
    };
    s.selectores.nada_hallado.set(ninguno.is_some());
    // En estrecho no cabe al lado del título.
    let (al_lado, debajo) = if l.compacto {
        (None, Some(buscador(s, l).w_full().mb(10.0)))
    } else {
        (Some(buscador(s, l).w(l.k.text_size(210.0))), None)
    };
    col()
        .w_full()
        .h_full()
        .child(barra_ext.child(barra.children(al_lado)))
        .child(
            col()
                .w_full()
                .px(margen(l))
                .items_center()
                .children(debajo)
                .child(arriba),
        )
        .child(ninguno.unwrap_or_else(|| {
            cuerpo(l, CUERPO)
                .scroll_anchor()
                .items_center()
                .child(lista)
        }))
}

/// Lo buscado no lo dice ningún ajuste.
fn ningun_ajuste(s: &State, l: &Lienzo) -> El {
    super::piezas::vacio(
        s,
        l,
        &tf!("Ningún ajuste dice «{}»", s.selectores.filtro.text.trim()),
        t!("Prueba con otra palabra."),
        Some(
            Button::new(t!("Ver todos"))
                .on_press(|s: &mut State| {
                    s.selectores.filtro = rune::TextEdit::new("");
                })
                .build(&l.k)
                .key("ver-todos-los-ajustes"),
        ),
    )
    .key("ningun-ajuste")
    .live_region(rune::LiveRegion::Polite)
}

/// El agua que cabe debajo de eso; con ajustes a la vista, ninguna.
pub(super) fn orilla(s: &State, l: &Lienzo) -> super::marea::Mar {
    if s.selectores.nada_hallado.get() {
        super::marea::bajo_el_mensaje(l, if l.compacto { 134.0 } else { 106.0 })
    } else {
        super::marea::Mar::Bajamar
    }
}

fn buscador(s: &State, l: &Lienzo) -> El {
    let filtro = &s.selectores.filtro;
    let campo = TextInput::new(filtro)
        .label(t!("Buscar un ajuste"))
        .placeholder(super::piezas::ayuda(t!("Buscar un ajuste")))
        .width(None)
        .on_edit(|s: &mut State| &mut s.selectores.filtro)
        .build(&l.k);
    el().child(super::campo::de_aqui(
        s,
        campo,
        "filtro-de-ajustes",
        filtro,
        None,
    ))
    // Antes que el campo, que con Escape solo se suelta.
    .on_key_preview(|s: &mut State, tecla: &KeyEvent, _: &mut Tx| {
        let vacia = matches!(tecla.key, Key::Escape) && !s.selectores.filtro.text.is_empty();
        if vacia {
            s.selectores.filtro = rune::TextEdit::new("");
        }
        vacia
    })
}

/// Lo que la app no ha podido arreglar sola.
fn atencion(s: &State, l: &Lienzo) -> Option<El> {
    (!s.averias.is_empty()).then(|| {
        let filas = s.averias.iter().enumerate();
        bloque(
            l,
            t!("Necesita tu atención"),
            filas.map(|(i, averia)| por_arreglar(s, l, i, averia)),
        )
        .key(ATENCION)
        .mt(10.0)
    })
}

/// Los apartados enteros, uno debajo de otro.
fn enteros(s: &State, l: &Lienzo) -> Vec<El> {
    let abierto = avanzado_abierto(s);
    let huecos = s.selectores.partes.huecos(s, l, abierto);
    let mut lista = Vec::new();
    for (i, (cual, hueco)) in Apartado::TODOS.into_iter().zip(huecos).enumerate() {
        lista.push(encabezado(s, l, cual));
        if let Some(alto) = hueco {
            let falta = el().key(format!("falta-{}", cual.clave())).w_full();
            lista.push(falta.h(alto).a11y_hidden());
            continue;
        }
        let mut dentro = col()
            .key(format!("dentro-{}", cual.clave()))
            .w_full()
            .gap(ENTRE)
            .on_layout_tx(move |s: &mut State, [_, _, _, alto], tx: &mut Tx| {
                s.selectores.partes.mide(i, alto);
                // En reposo no habría quien trajera lo que falta.
                tx.request_poll();
                tx.live_only();
            });
        if cual == Apartado::Aspecto {
            dentro = dentro.child(super::aspecto::previa(s, l));
        }
        if cual == Apartado::Avanzado {
            dentro = dentro.child(plegar_avanzado(l, abierto));
        }
        if cual != Apartado::Avanzado || abierto {
            let suyos = los_de(s, l, cual).into_iter();
            dentro = dentro.children(suyos.map(|g| en_bloque(l, g)));
        }
        lista.push(dentro);
    }
    lista
}

fn en_bloque(l: &Lienzo, g: Grupo) -> El {
    let titulo = undaload_idioma::texto(g.titulo);
    bloque(l, titulo, g.ajustes.into_iter().map(|a| a.el)).key(format!("bloque-{}", g.titulo))
}

/// Los que dicen lo buscado, con el apartado del que son.
fn hallados(s: &State, l: &Lienzo, buscado: &str) -> Vec<El> {
    // Aquí y en la paleta se encuentra lo mismo: también con las palabras que el ajuste no dice.
    let por_nombre: Vec<&str> = que_digan(buscado).map(undaload_idioma::texto).collect();
    let grupos = todos(s, l)
        .into_iter()
        .map(|g| g.que_digan(buscado, &por_nombre));
    let mut lista = Vec::new();
    let mut ultimo = None;
    for g in grupos.filter(|g| !g.ajustes.is_empty()) {
        if ultimo != Some(g.de) {
            ultimo = Some(g.de);
            let [_, nombre] = g.de.nombres();
            lista.push(
                text(nombre)
                    .role("heading")
                    .font(l.k.text(TextStyle::new(17.0, 600.0)))
                    .color(l.tk.tinta[0])
                    .pt(if lista.is_empty() { 10.0 } else { 32.0 })
                    .pb(12.0),
            );
        } else {
            lista.push(el().h(ENTRE));
        }
        lista.push(en_bloque(l, g));
    }
    lista
}

/// Qué se ve en la Biblioteca además de lo que se baja.
fn carpetas_de_la_biblioteca(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    use crate::biblioteca::acciones;
    let mut filas = vec![fila_con_mas(
        s,
        l,
        t!("Más carpetas"),
        t!("Lo que ya tienes en este Mac o en otro disco"),
        t!("Se ve en la Biblioteca y sigue donde está."),
        Button::new(t!("Añadir"))
            .on_press(acciones::elegir_carpeta)
            .build(&l.k)
            .label(t!("Añadir una carpeta a la Biblioteca"))
            .key("anadir-carpeta-biblioteca"),
    )];
    for (i, (carpeta, fuera)) in s.biblioteca.carpetas.iter().enumerate() {
        let nombre = carpeta.file_name().unwrap_or(carpeta.as_os_str());
        let nombre = nombre.to_string_lossy().into_owned();
        let nota = match fuera {
            Some(disco) => tf!("Está en el disco «{disco}», que no está conectado"),
            None => formato::ruta_visible(carpeta),
        };
        let suya = carpeta.clone();
        let quitar = Button::new(t!("Quitar"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| {
                acciones::quitar_carpeta(s, &suya);
                s.avisar(
                    Tono::Bien,
                    t!("Ya no se ve en tu Biblioteca. Sus archivos siguen en su sitio"),
                );
            })
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Quitar «{nombre}» de la Biblioteca"
            )))
            .key(format!("quitar-carpeta-{i}"));
        // Solo si se entra desde alguno: sin móvil ni tele no hay a quién enseñársela.
        let teles = s.casa.recuerdo.teles;
        let movil = (s.casa.recuerdo.movil || teles).then(|| {
            let (suya, se_ve) = (
                carpeta.clone(),
                !s.preferencias.biblioteca.solo_aqui.contains(carpeta),
            );
            Button::new(crate::idioma::dicho(match (se_ve, teles) {
                (true, _) => t!("Solo en este Mac"),
                (false, false) => t!("Ver desde el móvil"),
                (false, true) => t!("Ver en otros aparatos"),
            }))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| acciones::desde_el_movil(s, &suya, !se_ve))
            .build(&l.k)
            .label(crate::idioma::dicho(match (se_ve, teles) {
                (true, false) => tf!("Que «{nombre}» no se vea desde el móvil"),
                (false, false) => tf!("Que «{nombre}» se vea también desde el móvil"),
                (true, true) => tf!("Que «{nombre}» no se vea en el móvil ni en la tele"),
                (false, true) => tf!("Que «{nombre}» se vea también en el móvil y en la tele"),
            }))
            .key(format!("carpeta-movil-{i}"))
        });
        let vieja = carpeta.clone();
        let mandos = row()
            .gap(2.0)
            .children(fuera.is_some().then(|| {
                Button::new(t!("Buscarla…"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |_: &mut State, tx: &mut Tx| {
                        acciones::buscar_carpeta(tx, vieja.clone());
                    })
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Buscar «{nombre}» en otro sitio")))
                    .key(format!("buscar-carpeta-{i}"))
            }))
            .children(movil)
            .child(quitar);
        filas.push(
            fila(l, &nombre, &nota, mandos).con(|fila| fila.key(format!("carpeta-biblioteca-{i}"))),
        );
    }
    filas.extend(servidores_de_casa(s, l));
    filas.push(
        fila_con_mas(
            s,
            l,
            t!("Entrar desde la tele"),
            &crate::casa::teles::como_esta(s),
            t!(
                "Undaload sale en el menú de fuentes de la tele, con tus películas, series, vídeos, música y fotos. Vale \
                 cualquiera con DLNA, como las de Samsung, LG, Sony o Panasonic, y programas como VLC. Se ve lo mismo \
                 que desde el móvil: no sale lo de adultos ni las carpetas que sean solo de este Mac. DLNA no tiene \
                 clave, así que entra quien esté en tu wifi, y solo puede mirar. Si la tele no puede con un formato, \
                 mándaselo desde Undaload, que lo prepara para ella."
            ),
            interruptor(
                l,
                t!("Entrar desde la tele"),
                s.casa.recuerdo.teles,
                |s| {
                    let si = !s.casa.recuerdo.teles;
                    crate::casa::teles::encender(s, si);
                },
            ),
        )
        .tambien(t!("dlna upnp televisión samsung lg sony servidor multimedia")),
    );
    filas.push(fila_con_mas(
        s,
        l,
        t!("La semana"),
        t!("Qué ha llegado, qué tienes sin ver y qué estrena lo que sigues"),
        t!("No avisa ni sale de este Mac."),
        interruptor(
            l,
            t!("Enseñar la semana en la Biblioteca"),
            s.preferencias.semana,
            crate::biblioteca::semana::alternar,
        ),
    ));
    filas
}

/// Los Jellyfin y los Emby en los que se ha entrado, y cómo está cada uno.
fn servidores_de_casa(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    use crate::servidores::{self, Como};
    use undaload_engines::servidores::Pega;
    let mut filas = vec![fila_con_mas(
        s,
        l,
        t!("Tu Jellyfin o tu Emby"),
        t!("Lo que hay en el servidor de tu casa"),
        t!(
            "Sus películas y series se ven en la Biblioteca sin copiarlas, y lo visto consta en los dos sitios. \
         No sale de tu red."
        ),
        Button::new(t!("Añadir"))
            .on_press(servidores::anadir)
            .build(&l.k)
            .label(t!("Añadir tu Jellyfin o tu Emby a la Biblioteca"))
            .key("anadir-servidor"),
    )];
    for (i, x) in s.servidores.suyos.iter().enumerate() {
        let (de, id, otro) = (&x.de, x.de.id.clone(), x.de.id.clone());
        let nota = match x.como {
            Como::Preguntando => t!("Preguntando si está…").to_owned(),
            Como::Listo => tf!(
                "{} de {} · {}",
                de.tipo.nombre(),
                de.usuario_nombre,
                match x.cosas {
                    1 => t!("1 vídeo").to_owned(),
                    n => tf!("{} vídeos", formato::cantidad(n as u64)),
                }
            ),
            Como::NoContesta => t!("No contesta. Lo suyo vuelve cuando se encienda").to_owned(),
            Como::SinPermiso => t!("Pide volver a entrar").to_owned(),
            Como::Anulado => (*servidores::ANULADO).to_owned(),
            Como::Certificado => match &x.certificado {
                Some(c) if c.pega == Pega::HaCambiado => {
                    t!("Enseña otro certificado: no se le dice nada hasta que lo mires").to_owned()
                }
                _ => t!("Su certificado no vale: no se le dice nada hasta que lo mires").to_owned(),
            },
        };
        // Lo que se ha dado por bueno se ve, y se puede deshacer.
        let fiado = de.huella.is_some() && !matches!(x.como, Como::Certificado | Como::Anulado);
        let nota = if fiado {
            tf!("{nota} · te fías de su certificado")
        } else {
            nota
        };
        let hacer = match x.como {
            Como::SinPermiso => Some(
                Button::new(t!("Entrar"))
                    .on_press(move |s: &mut State| servidores::volver_a_entrar(s, &otro))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!(
                        "Volver a entrar en «{}»",
                        de.nombre
                    )))
                    .key(format!("entrar-servidor-{i}")),
            ),
            Como::NoContesta | Como::Anulado => Some(
                Button::new(t!("Probar"; "otra vez"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(servidores::preguntar_ya)
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!(
                        "Probar otra vez con «{}»",
                        de.nombre
                    )))
                    .key(format!("probar-servidor-{i}")),
            ),
            Como::Certificado => Some(
                Button::new(t!("Mirarlo"))
                    .on_press(move |s: &mut State| servidores::ver_el_certificado(s, &otro))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!(
                        "Mirar el certificado de «{}»",
                        de.nombre
                    )))
                    .key(format!("certificado-servidor-{i}")),
            ),
            Como::Preguntando | Como::Listo => None,
        };
        let de_quien = x.de.id.clone();
        let deshacer = fiado.then(|| {
            Button::new(t!("Dejar de confiar"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| servidores::dejar_de_confiar(s, &de_quien))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!(
                    "Dejar de confiar en el certificado de «{}»",
                    de.nombre
                )))
                .key(format!("desconfiar-servidor-{i}"))
        });
        let quitar = Button::new(t!("Quitar"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| {
                servidores::quitar(s, &id);
                s.avisar(
                    Tono::Bien,
                    t!("Ya no se ve en tu Biblioteca. En el servidor sigue todo igual"),
                );
            })
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Quitar «{}» de la Biblioteca",
                de.nombre
            )))
            .key(format!("quitar-servidor-{i}"));
        let botones = row()
            .gap(4.0)
            .items_center()
            .children(hacer)
            .children(deshacer)
            .child(quitar);
        let mut suya = fila(l, &de.nombre, &nota, botones)
            .con(|fila| fila.key(format!("servidor-biblioteca-{i}")));
        // Se encuentran buscando lo mismo que para añadir uno.
        suya.dice.push_str(t!(" jellyfin emby servidor"));
        filas.push(suya);
    }
    filas
}

/// Un servicio de otros que ayuda a Undine a buscar. Viene apagado: encenderlo es aceptar sus condiciones, que están debajo.
fn con_firecrawl(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const NOMBRE: &str = t!("Ayuda de Firecrawl"); }
    let condiciones = Button::new(crate::idioma::dicho(t!("Condiciones de Firecrawl")))
        .variant(ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small)
        .on_press(|s: &mut State, tx: &mut Tx| {
            crate::navegador::puente::abrir_web(s, undaload_sources::firecrawl::CONDICIONES, tx);
        })
        .build(&l.k)
        .key("condiciones-de-firecrawl");
    fila_con_mas(
        s,
        l,
        *NOMBRE,
        t!("Un servicio gratis de otros, para cuando Undine no encuentra algo. Al encenderlo aceptas sus condiciones"),
        t!("Undaload no es de Firecrawl ni gana nada con ello. Le llegan las palabras que se buscan o la dirección de la página, y la de tu conexión. Tiene un tope al día y no pide cuenta. Con la búsqueda privada no se usa."),
        interruptor(l, *NOMBRE, s.preferencias.firecrawl, |s| {
            runtime::preferir(s, |p| p.firecrawl = !p.firecrawl);
        }),
    )
    .debajo(Some(
        // El botón lleva 12 de aire a cada lado: así su texto cae justo debajo de la explicación.
        row().w_full().ml(-12.0).pb(8.0).child(condiciones).into(),
    ))
    .tambien(t!("undine buscar webs internet"))
}

/// De quién son las carátulas: lo piden quienes las dejan usar.
fn de_donde_son(l: &Lienzo) -> El {
    textos! { const SITIOS: [(&str, &str); 3] = [
        ("TVmaze", "https://www.tvmaze.com"),
        (t!("Open Library"), "https://openlibrary.org"),
        (t!("Wikimedia Commons"), "https://commons.wikimedia.org"),
    ]; }
    row()
        .key("caratulas-de")
        .w_full()
        .pb(8.0)
        .gap(2.0)
        .items_center()
        .flex_wrap()
        .child(dato(l, t!("Gracias a")))
        .children(SITIOS.map(|(nombre, url)| {
            Button::new(crate::idioma::dicho(nombre))
                .variant(ButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Small)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::navegador::puente::abrir_web(s, url, tx);
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Abrir la web de {nombre}")))
                .key(format!("web-{nombre}"))
        }))
}

/// La copia de la Biblioteca: en qué disco, cómo va y lo que se puede hacer con ella.
fn en_otro_disco(s: &State, l: &Lienzo) -> Ajuste {
    use crate::respaldo;
    let titulo = t!("Tu Biblioteca, copiada en otro disco");
    let resto = t!(
        "Queda como archivos corrientes, que se abren sin Undaload. Lo que cambies o borres aquí se guarda allí en \
         «Versiones anteriores», y solo se tira lo de hace más de un mes, y si falta sitio. Con ella va lo que has hecho \
         en Undaload. Lo privado y lo que el análisis no ha dado por bueno se quedan fuera."
    );
    let mandos = row().gap(8.0).flex_wrap();
    let Some(r) = &s.preferencias.respaldo else {
        let elegir = Button::new(t!("Elegir disco…"))
            .on_press(|_: &mut State, tx: &mut rune::Tx| respaldo::elegir(tx))
            .build(&l.k)
            .key("respaldo-elegir");
        let corta = t!("Lo nuevo se copia solo cada vez que lo conectes");
        let fila = fila_con_mas(
            s,
            l,
            titulo,
            corta,
            resto,
            Mando::ancho(mandos.child(elegir)),
        );
        return fila.tambien(t!("copia de seguridad respaldo disco externo versiones"));
    };
    let (dicho, mal) = respaldo::como_va(s, r);
    let mandos = if s.respaldo.marcha.is_some() {
        mandos.child(
            Button::new(t!("Parar"))
                .on_press(|s: &mut State| respaldo::parar(s))
                .build(&l.k)
                .key("respaldo-parar"),
        )
    } else {
        let ya = s.respaldo.puesta.then(|| {
            Button::new(t!("Copiar ahora"))
                .on_press(|s: &mut State| respaldo::ya(s))
                .build(&l.k)
                .key("respaldo-ya")
        });
        let ver = s.respaldo.puesta.then(|| {
            Button::new(t!("Ver en el Finder"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, tx: &mut rune::Tx| respaldo::ver(s, tx))
                .build(&l.k)
                .key("respaldo-ver")
        });
        mandos.children(ya).children(ver).child(
            Button::new(t!("Dejar de copiar"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| respaldo::dejar(s))
                .build(&l.k)
                .help(t!("Lo copiado se queda en su disco"))
                .key("respaldo-dejar"),
        )
    };
    let (corta, aviso) = if mal {
        let corta = t!("Lo nuevo se copia solo cada vez que lo conectes").to_owned();
        (corta, Some(estado(l, &icons::ALERTA, dicho, l.tk.warn)))
    } else {
        (dicho, None)
    };
    let mando = col().gap(8.0).children(aviso).child(mandos);
    fila_con_mas(s, l, titulo, &corta, resto, Mando::ancho(mando))
        .tambien(t!("copia de seguridad respaldo disco externo versiones"))
}

/// La copia de seguridad que se hizo al estrenar la app. No se borra sola: se pregunta.
fn lo_guardado(l: &Lienzo, g: &crate::herencia::LoGuardado) -> Ajuste {
    use crate::herencia::{COPIA, preguntar};
    let ocupa = crate::formato::tamano(g.ocupa);
    fila(
        l,
        *COPIA,
        &tf!("Ocupa {ocupa}. Se hizo al estrenar Undaload"),
        if g.yendo {
            dato(l, t!("Llevándola a la Papelera…"))
        } else {
            Button::new(t!("A la Papelera…"))
                .variant(ButtonVariant::Ghost)
                .on_press(preguntar)
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("A la Papelera: {COPIA}")))
                .key("lo-guardado")
        },
    )
}

/// Los programas que ha instalado la app, para quitarlos aunque su descarga ya no esté, y los juegos que ha
/// preparado.
fn programas(s: &State, l: &Lienzo) -> Option<Grupo> {
    let suyos = crate::desinstalar::todo(s);
    let de_windows = suyos.iter().any(|q| matches!(q, Quitable::DeWindows(_)));
    let hay_juegos = de_windows || suyos.iter().any(|q| matches!(q, Quitable::Juego(_)));
    if suyos.is_empty() {
        return None;
    }
    let titulo = if hay_juegos {
        "Programas y juegos que ha instalado Undaload"
    } else {
        "Programas que ha instalado Undaload"
    };
    let mut filas = Vec::new();
    for (i, que) in suyos.into_iter().enumerate() {
        let nombre = que.nombre().to_owned();
        let (detalle, dicho) = match &que {
            Quitable::Programa(_) => (
                que.version().unwrap_or(t!("Sin versión")).to_owned(),
                tf!("Quitar {nombre} de Aplicaciones"),
            ),
            Quitable::Juego(_) => (
                t!("Juego que se abre con ScummVM").to_owned(),
                tf!("Quitar el juego {nombre}"),
            ),
            Quitable::DeWindows(juego) => (
                match crate::de_windows::como_esta(s, &juego.clave) {
                    Some(dicho) => tf!("Juego de Windows · {dicho}"),
                    None => t!("Juego de Windows").to_owned(),
                },
                tf!("Quitar el juego {nombre}"),
            ),
        };
        // Se puede jugar aunque lo que se bajó ya no esté.
        let jugar = match &que {
            Quitable::DeWindows(juego) => {
                let clave = juego.clave.clone();
                Some(
                    Button::new(t!("Jugar"))
                        .on_press(move |s: &mut State| crate::de_windows::jugar(s, &clave))
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!("Jugar a {nombre}")))
                        .key(format!("jugar-programa-{i}")),
                )
            }
            _ => None,
        };
        let quitar = Button::new(t!("Quitar"))
            .on_press(move |s: &mut State| crate::desinstalar::preguntar(s, que.clone()))
            .build(&l.k)
            .label(crate::idioma::dicho(dicho))
            .key(format!("quitar-programa-{i}"));
        // Con dos botones al lado, en estrecho el nombre se cortaba.
        let mando = match jugar {
            Some(jugar) => Mando::ancho(row().gap(8.0).items_center().child(jugar).child(quitar)),
            None => quitar.into(),
        };
        filas.push(fila(l, &nombre, &detalle, mando));
    }
    if let Some(como) = crate::de_windows::estado_de_mast(s).filter(|_| de_windows) {
        let ocupado = *como == crate::de_windows::EstadoDeMast::Poniendo;
        filas.push(fila(
            l,
            t!("Mast"),
            &tf!("Abre los juegos de Windows. {}", como.dicho()),
            Button::new(t!("Comprobar y reparar"))
                .disabled(ocupado)
                .on_press(crate::de_windows::reparar_mast)
                .build(&l.k)
                .label(t!("Comprobar Mast y arreglar lo que esté mal"))
                .key("reparar-mast"),
        ));
    }
    if de_windows {
        filas.push(fila(
            l,
            t!("Caché gráfica de los juegos de Windows"),
            t!(
                "La comparten todos. Vaciarla no toca partidas: cada juego tarda más la próxima vez"
            ),
            Button::new(t!("Vaciar"))
                .on_press(crate::de_windows::vaciar_la_grafica)
                .build(&l.k)
                .label(t!("Vaciar la caché gráfica de los juegos de Windows"))
                .key("vaciar-grafica"),
        ));
    }
    Some(Grupo::nuevo(Apartado::Mac, titulo, filas))
}

/// Si la app abre sola los puertos del router, cuáles tiene abiertos y desde cuándo.
fn del_router(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const NOMBRE: &str = t!("Abrir los puertos del router automáticamente"); }
    let solo = s.preferencias.abrir_puerto;
    let hay = s.abiertos.as_ref().is_some_and(|a| !a.is_empty());
    // Encendido se volverían a abrir: para cerrarlos se apaga.
    let cerrar = (hay && !solo).then(|| {
        Button::new(t!("Cerrarlos"))
            .variant(ButtonVariant::Ghost)
            .on_press(crate::router::cerrar)
            .build(&l.k)
            .label(t!(
                "Cerrar los puertos que Undaload ha abierto en el router"
            ))
            .key("cerrar-puertos")
    });
    let mando = Mando::con_boton(
        cerrar,
        interruptor(l, *NOMBRE, solo, crate::router::alternar),
    );
    let resumen = crate::router::resumen(s);
    match crate::router::en_corto(s) {
        Some(corto) => fila_con_mas(s, l, *NOMBRE, &corto, &resumen, mando),
        None => fila(l, *NOMBRE, &resumen, mando),
    }
    .con(|fila| fila.key("ajuste-router"))
}

/// Las reglas que ha puesto la app en la página de un router, y con qué se quitan.
fn reglas_en_su_pagina(s: &State, l: &Lienzo) -> Option<Ajuste> {
    let todas = &s.preferencias.reglas_del_router;
    if todas.is_empty() {
        return None;
    }
    let aqui = crate::router::solo::puestas_aqui(s);
    let nombre = t!("Reglas en la página de tu router");
    if aqui.is_empty() {
        let todas: Vec<_> = todas.iter().map(|r| r.sobra().puerto).collect();
        let dice = tf!(
            "En el router de otra red: {}. Se quitan desde ella",
            crate::router::solo::numeros(&todas)
        );
        return Some(fila(l, nombre, &dice, el()));
    }
    let cuales: Vec<String> = aqui.iter().map(|p| p.dicho()).collect();
    let dice = tf!(
        "Puestas por Undaload: {}. Quitarlas apaga también que se abran solos",
        cuales.join(", ")
    );
    let boton = if crate::router::solo::quitando(s) {
        olita(l)
    } else {
        Button::new(t!("Quitarlas"))
            .variant(ButtonVariant::Ghost)
            .on_press(crate::router::solo::deshacer)
            .build(&l.k)
            .label(t!("Quitarlas de la página del router"))
            .key("quitar-reglas")
    };
    Some(fila(l, nombre, &dice, boton).con(|fila| fila.key("ajuste-reglas-router")))
}

/// El modelo que conversa, cómo está y cómo cambiarlo.
fn asistente(s: &State, l: &Lienzo) -> Ajuste {
    let asistente = if s.preferencias.motor_asistente_elegido {
        estado(l, &icons::HECHO, t!("Servidor elegido"), l.tk.tinta[1])
    } else {
        match &s.modelo {
            Modelo::Listo => listo(l),
            Modelo::EnReposo => estado(l, &icons::HECHO, t!("En reposo"), l.tk.tinta[1]),
            Modelo::Desconocido => dato(l, t!("Comprobando")),
            Modelo::Arrancando => dato(l, t!("Arrancando")),
            Modelo::Bajando(d) => dato(l, tf!("Descargando, {} %", (d.fraccion() * 100.0) as u32)),
            Modelo::Comprobando => dato(l, t!("Comprobando la descarga")),
            Modelo::Falta(bytes) | Modelo::FaltaLigera(bytes) => Button::new(crate::idioma::dicho(
                tf!("Descargar, {}", formato::tamano(*bytes)),
            ))
            .on_press(runtime::instalar_modelo)
            .build(&l.k)
            .key("instalar-asistente"),
            Modelo::Impedido(_) => estado(l, &icons::ALERTA, t!("No disponible"), l.tk.warn),
            Modelo::Fallo(_) => Button::new(t!("Reintentar"))
                .on_press(runtime::instalar_modelo)
                .build(&l.k)
                .key("instalar-asistente"),
        }
    };
    // Donde el modelo no cabe es donde más falta hace poder elegir el de otro ordenador.
    let ajustar = s.preferencias.motor_asistente_elegido || s.modelo != Modelo::Desconocido;
    let asistente = row()
        .gap(12.0)
        .items_center()
        .children(ajustar.then(|| {
            Button::new(t!("Ajustar"; "unos ajustes"))
                .variant(ButtonVariant::Ghost)
                .on_press(crate::calidad::abrir)
                .build(&l.k)
                .label(t!("Ajustes de Undine"))
                .key("ajustar-asistente")
        }))
        .child(asistente);
    let detalle = if s.preferencias.motor_asistente_elegido {
        tf!(
            "El servidor {} recibe lo que escribas, el contexto de la conversación, el texto de los archivos y las \
             páginas que le pidas leer, y la descripción de las herramientas de Undaload. Si la dirección empieza por \
             http://, la conexión no va cifrada. A un servidor de Internet se le habla por la VPN que tengas elegida \
             y, con la búsqueda privada puesta, por Tor. Si el modelo no admite herramientas, podrá conversar, pero no buscar \
             ni mandar descargas o cambiar ajustes.",
            s.preferencias.direccion_asistente
        )
    } else {
        match &s.modelo {
            Modelo::Impedido(motivo) | Modelo::Fallo(motivo) => motivo.clone(),
            _ => t!("Lo que le escribes no sale de este Mac; la búsqueda pregunta a las fuentes. No se niega a hablar de ningún tema: lo que puede hacer en tu Mac lo decides tú").to_owned(),
        }
    };
    fila(l, t!("Asistente"), &detalle, asistente).tambien(t!("inteligencia artificial modelo ia"))
}

/// Que haga lo que se le pide sin preguntar cada cosa. Para una sola vez o un rato, se le dice en la conversación.
fn encargarse(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const NOMBRE: &str = t!("Encárgate de todo"); }
    fila_con_mas(
        s,
        l,
        *NOMBRE,
        // Lo que va a poder hacer y lo que no, a la vista antes de encenderlo.
        t!("Lo hace sin preguntarte cada vez, menos pagar, mandar algo a otros o borrar para siempre"),
        t!(
            "Descarga, instala, abre, ordena y configura, y al acabar te cuenta qué ha hecho y cómo deshacerlo. También te \
             pregunta antes de quitar protecciones del Mac. Para una sola vez, díselo: «encárgate de todo»"
        ),
        interruptor(
            l,
            *NOMBRE,
            s.preferencias.encargarse,
            crate::agente::encargarse::alternar,
        ),
    )
    .tambien(t!("undine asistente permiso preguntar solo automático"))
}

/// Que el asistente use otras apps, y cuáles. Apagado de serie: no se descarga nada hasta que se enciende.
fn otras_apps(s: &State, l: &Lienzo) -> Ajuste {
    use crate::agente::manos;
    textos! { const NOMBRE: &str = t!("Manejar otras apps"); }
    let quitar = || {
        Button::new(t!("Quitar"))
            .variant(ButtonVariant::Ghost)
            .on_press(manos::apagar)
            .build(&l.k)
            .label(t!("Que Undine deje de manejar otras apps"))
            .key("quitar-manos")
    };
    let encender = |texto: String| {
        Button::new(crate::idioma::dicho(texto))
            .on_press(manos::encender)
            .build(&l.k)
            .label(t!("Que Undine pueda manejar otras apps"))
            .key("encender-manos")
    };
    let nota = t!(
        "Undine usa por ti el Finder, el navegador o la app que haga falta, por detrás. \
         Pregunta la primera vez y se para con Escape"
    );
    let (nota, mando) = match s.componentes.get(&Componente::Manos) {
        None => {
            let ocupa = undaload_engines::componentes::bytes_de_manos();
            let dice = tf!("Encender, {}", formato::tamano(ocupa));
            (nota.to_owned(), encender(dice))
        }
        Some(EstadoComponente::Listo) if s.agente.manos.permiso => (
            nota.to_owned(),
            row()
                .gap(12.0)
                .items_center()
                .child(quitar())
                .child(listo(l)),
        ),
        Some(EstadoComponente::Listo) => (
            crate::manejo::falta_para_ajustes(crate::manejo::como_se_da(s)),
            row().gap(12.0).items_center().child(quitar()).child(
                Button::new(t!("Dar permiso"))
                    .on_press(|_: &mut State| manos::pedir_permiso())
                    .build(&l.k)
                    .label(t!("Dar permiso para manejar otras apps"))
                    .key("permiso-manos"),
            ),
        ),
        Some(EstadoComponente::Fallo { motivo, .. }) => {
            let motivo = format!("{}.", formato::mayuscula(motivo));
            (motivo, encender(t!("Reintentar").to_owned()))
        }
        Some(EstadoComponente::NoCompatible { motivo }) => (
            motivo.clone(),
            estado(l, &icons::ALERTA, t!("No disponible"), l.tk.warn),
        ),
        Some(_) => (nota.to_owned(), componente_de(s, l, Componente::Manos)),
    };
    let encendido = s.componentes.get(&Componente::Manos) == Some(&EstadoComponente::Listo);
    let suyas = &s.preferencias.apps_de_undine;
    let nombres: Vec<&str> = suyas.iter().map(|d| d.nombre.as_str()).collect();
    let mut todo = fila(l, *NOMBRE, &nota, mando)
        .tambien(t!(
            "undine asistente accesibilidad ajustes del sistema control"
        ))
        .tambien(&nombres.join(" "));
    if encendido {
        todo.el = col()
            .w_full()
            .gap(10.0)
            .pb(12.0)
            .child(todo.el)
            .children(suyas.iter().map(|d| una_app(l, d)))
            .child(
                row().w_full().child(
                    Button::new(t!("Elegir una app…"))
                        .on_press(|_: &mut State, tx: &mut Tx| crate::agente::apps::elegir(tx))
                        .build(&l.k)
                        .label(t!("Elegir una app que Undine pueda usar siempre o nunca"))
                        .key("elegir-app-de-undine"),
                ),
            );
    }
    todo
}

/// Una de las apps de las que ya ha dicho si se usan: siempre o nunca. Al quitarla, se vuelve a preguntar.
fn una_app(l: &Lienzo, d: &crate::agente::apps::Dicha) -> El {
    let app = undaload_brain::agente::ventana::App {
        paquete: d.paquete.clone(),
        nombre: d.nombre.clone(),
    };
    let (deja, paquete) = (d.deja, d.paquete.clone());
    row()
        .key(format!("app-de-undine-{}", d.paquete))
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(d.nombre.clone())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        )
        .child(dato(l, if deja { t!("Siempre") } else { t!("Nunca") }))
        .child(
            Button::new(t!("Quitar"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| crate::agente::apps::olvidar(s, &paquete))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!(
                    "Que vuelva a preguntar por «{}»",
                    d.nombre
                )))
                .key(format!("olvidar-app-{}", d.paquete)),
        )
        .child(
            Switch::new(deja)
                .flat()
                .track_on_color(l.tk.accent_fill)
                .on_toggle(move |s: &mut State| crate::agente::apps::decir(s, &app, !deja))
                .build(&l.k)
                .min_h(DIANA)
                .label(crate::idioma::dicho(tf!(
                    "Que Undine pueda usar «{}»",
                    d.nombre
                )))
                .key(format!("dejar-app-{}", d.paquete)),
        )
}

/// Los servidores de herramientas que la persona ha añadido al asistente.
fn servidores(s: &State, l: &Lienzo) -> Ajuste {
    let anadir = Button::new(t!("Añadir…"))
        .on_press(crate::agente::mcp::abrir_cuadro)
        .build(&l.k)
        .label(t!("Añadir herramientas a Undine"))
        .key("anadir-mcp");
    let cabeza = fila(
        l,
        t!("Más herramientas para Undine"),
        t!(
            "Deja que use otros programas tuyos. Te pide permiso cada vez y te enseña qué les manda"
        ),
        anadir,
    );
    let suyos = &s.preferencias.servidores_mcp;
    if suyos.is_empty() {
        return cabeza.tambien(t!("mcp servidor herramientas conectar"));
    }
    let filas = suyos.iter().map(|x| {
        let (id, otra) = (x.id.clone(), x.id.clone());
        row()
            .key(format!("mcp-{}", x.id))
            .w_full()
            .gap(12.0)
            .items_center()
            .child(
                text(x.nombre.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .min_w(0.0)
                    .grow(1.0),
            )
            .child(
                Button::new(t!("Quitar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| crate::agente::mcp::quitar(s, &id))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Quitar «{}»", x.nombre)))
                    .key(format!("quitar-mcp-{}", x.id)),
            )
            .child(
                Switch::new(x.encendido)
                    .flat()
                    .track_on_color(l.tk.accent_fill)
                    .on_toggle(move |s: &mut State| crate::agente::mcp::alternar(s, &otra))
                    .build(&l.k)
                    .min_h(DIANA)
                    .label(crate::idioma::dicho(tf!("Usar «{}»", x.nombre)))
                    .key(format!("usar-mcp-{}", x.id)),
            )
    });
    let nombres: Vec<&str> = suyos.iter().map(|x| x.nombre.as_str()).collect();
    let dice = tf!("mcp servidor herramientas {}", nombres.join(" "));
    let mut todo = cabeza.tambien(&dice);
    todo.el = col()
        .w_full()
        .gap(10.0)
        .pb(12.0)
        .child(todo.el)
        .children(filas);
    todo
}

/// Usar la app desde la Terminal y desde otro asistente: si se puede, cómo se la llama y a quién se le deja.
fn puerta(s: &State, l: &Lienzo) -> Ajuste {
    const PALABRAS: &str = "mcp servidor ia consola comandos";
    let puesta = s.preferencias.puerta;
    let cabeza = fila(
        l,
        t!("Desde la Terminal y otros asistentes"),
        t!(
            "Otros programas de este Mac pueden buscar, descargar y ordenar con Undaload, igual que Undine y con los mismos permisos. Lo que hagan se ve en su conversación"
        ),
        interruptor(
            l,
            t!("Desde la Terminal y otros asistentes"),
            puesta,
            crate::puerta::alternar,
        ),
    );
    if !puesta {
        return cabeza.tambien(PALABRAS);
    }
    let copiar = |nombre: &'static str, clave: &'static str, orden: &'static str| {
        Button::new(nombre)
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                tx.copy(crate::puerta::como_se_llama(orden));
                s.avisar(Tono::Bien, t!("Copiado"));
            })
            .build(&l.k)
            .key(clave)
    };
    let ordenes = row()
        .w_full()
        .flex_wrap()
        .gap(8.0)
        .child(copiar(t!("Copiar para la Terminal"), "copiar-usa", "usa"))
        .child(copiar(
            t!("Copiar para otro asistente"),
            "copiar-mcp",
            "mcp",
        ));
    let suyos = &s.preferencias.puerta_de;
    // Dos pueden llamarse igual y no ser el mismo.
    let filas = suyos.iter().enumerate().map(|(n, d)| {
        let suyo = d.clave.clone();
        row()
            .key(format!("deja-{n}"))
            .w_full()
            .gap(12.0)
            .items_center()
            .child(
                text(d.nombre.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .min_w(0.0)
                    .grow(1.0),
            )
            .child(
                Switch::new(d.entra)
                    .flat()
                    .track_on_color(l.tk.accent_fill)
                    .on_toggle(move |s: &mut State| crate::puerta::dejar(s, &suyo))
                    .build(&l.k)
                    .min_h(DIANA)
                    .label(crate::idioma::dicho(tf!("Dejar entrar a «{}»", d.nombre)))
                    .key(format!("dejar-{n}")),
            )
    });
    let nadie = suyos.is_empty().then(|| {
        dato(
            l,
            t!("Aún no ha llamado ninguno. El que llame sale aquí, sin dejarle entrar hasta que lo digas."),
        )
        .max_lines(0)
    });
    let nombres: Vec<&str> = suyos.iter().map(|d| d.nombre.as_str()).collect();
    let mut todo = cabeza.tambien(&format!("{PALABRAS} {}", nombres.join(" ")));
    todo.el = col()
        .w_full()
        .gap(10.0)
        .pb(12.0)
        .child(todo.el)
        .child(ordenes)
        .children(nadie)
        .children(filas);
    todo
}

/// La versión de la app, cómo va la siguiente y si se pone al día sola.
fn version(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    let (nota, gesto) = al_dia::resumen(s);
    let boton = |texto: &str, que: fn(&mut State)| {
        Button::new(crate::idioma::dicho(texto))
            .on_press(move |s: &mut State| que(s))
            .build(&l.k)
            .key("version-gesto")
    };
    let accion = match gesto {
        Gesto::Buscar => Some(boton(t!("Buscar ahora"), al_dia::buscar)),
        Gesto::Estrenar => Some(boton(t!("Estrenarla ya"), al_dia::estrenar_ya)),
        Gesto::Colocar => Some(boton(
            t!("Pasar a Aplicaciones"),
            al_dia::pasar_a_aplicaciones,
        )),
        Gesto::PonerMacos => Some(boton(
            t!("Actualizar macOS"),
            super::de_windows::actualizar_macos,
        )),
        Gesto::Esperar => Some(olita(l)),
        Gesto::Nada => None,
    };
    let valor = row()
        .gap(12.0)
        .items_center()
        .child(
            Button::new(t!("Novedades"))
                .variant(ButtonVariant::Ghost)
                .on_press(al_dia::abrir_novedades)
                .build(&l.k)
                .label(t!("Ver las novedades de esta versión"))
                .key("ver-novedades"),
        )
        .children(accion);
    let nombre = tf!("Undaload {}", al_dia::version_entera());
    let suya = fila_con(
        l,
        &nombre,
        (!nota.is_empty()).then(|| explicacion(l, &nota)),
        valor,
        true,
    );
    let mut filas = vec![
        Ajuste::nuevo(&tf!("{nombre} {nota} versión novedades actualizar"), suya)
            .con(|fila| fila.key("ajuste-version")),
    ];
    // Sin un sitio del que bajarlas, encenderlo no haría nada.
    if !matches!(
        s.al_dia.estado,
        None | Some(undaload_actualizar::Estado::SinOrigen)
    ) {
        filas.push(fila_con_mas(
            s,
            l,
            t!("Ponerse al día sola"),
            t!("Descarga las versiones nuevas y las estrena al cerrarla"),
            t!("Nunca mientras la usas."),
            interruptor(
                l,
                t!("Ponerse al día sola"),
                s.preferencias.al_dia_sola,
                al_dia::alternar,
            ),
        ));
    }
    filas.push(fila(
        l,
        t!("Licencias"),
        t!("El trabajo de otros en el que se apoya Undaload"),
        Button::new(t!("Ver"))
            .on_press(super::dialogos::abrir_licencias)
            .build(&l.k)
            .label(t!("Ver las licencias"))
            .key("ver-licencias"),
    ));
    filas
}

/// Lo que la app trae y mantiene sola. Se enseña para dar confianza, no para que haya que tocarlo.
fn piezas_propias(s: &State, l: &Lienzo) -> Vec<Grupo> {
    let de = Apartado::Piezas;
    let pieza = |cual, nombre, nota| {
        let mando = componente_de(s, l, cual);
        // La que aún no está lo cuenta con una frase, y en estrecho taparía el nombre.
        let falta = !s.componentes.contains_key(&cual);
        let mando = if falta && cual == Componente::Extractor {
            Mando::ancho(mando)
        } else {
            mando.into()
        };
        fila(l, nombre, nota, mando)
    };
    let significado = match &s.significado {
        EstadoSignificado::Falta => dato(l, t!("En espera")),
        EstadoSignificado::Preparando(p) => row()
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, tf!("{:.0} %", p * 100.0))),
        EstadoSignificado::Listo => listo(l),
        EstadoSignificado::NoCompatible(motivo) => dato(l, motivo.clone()).max_lines(0),
        EstadoSignificado::Fallo(_) => dato(l, t!("Lo volverá a intentar solo")),
    };
    let mut inteligencia = vec![
        asistente(s, l),
        encargarse(s, l),
        otras_apps(s, l),
        fila(
            l,
            t!("Ver a Undine"),
            t!("El espíritu del agua, a la vista, con cara de lo que está haciendo. Si no la ves, te ayuda igual"),
            interruptor(l, t!("Ver a Undine"), s.preferencias.undine, |s| {
                runtime::preferir(s, |p| p.undine = !p.undine);
            }),
        )
        .tambien(t!("personaje avatar mascota asistente")),
        servidores(s, l),
        puerta(s, l),
        fila_con_mas(
            s,
            l,
            t!("Orden por significado"),
            t!("Encuentra lo que describes aunque el título diga otra cosa"),
            t!("Con EmbeddingGemma 2, en este Mac."),
            significado,
        ),
    ];
    // Detrás de lo que puede hacer, con qué entra.
    inteligencia.splice(3..3, super::cuentas::claves(s, l));
    let (nota, valor) = ed2k(s, l);
    let redes = vec![
        torrents(s, l),
        fila(l, t!("eD2k y Kad"), &nota, valor).tambien(t!("emule amule servidores")),
    ];
    let mut seguridad = vec![
        pieza(
            Componente::Antivirus,
            t!("Antivirus"),
            t!("Analiza todo lo que descargas antes de darlo por bueno"),
        ),
        pieza(
            Componente::Firmas,
            t!("Lista de virus"),
            crate::lista_de_virus::sin_tor(s).unwrap_or(t!("Se renueva sola cada día")),
        ),
    ];
    // Sin nada apartado no hay nada que ver.
    let apartados = s.apartados.as_ref().map_or(0, Vec::len);
    if apartados > 0 {
        let cuantos = if apartados == 1 {
            t!("1 archivo que el análisis tomó por malware").to_owned()
        } else {
            tf!("{apartados} archivos que el análisis tomó por malware")
        };
        seguridad.push(fila(
            l,
            t!("Cuarentena"),
            &cuantos,
            al_borde(
                Button::new(t!("Ver"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(crate::cuarentena::abrir)
                    .build(&l.k),
            )
            .label(t!("Ver lo que hay en la cuarentena"))
            .key("ver-cuarentena"),
        ));
    }
    let video = vec![
        pieza(
            Componente::Reproductor,
            t!("Reproductor"),
            t!("Para ver un vídeo mientras se descarga"),
        ),
        pieza(
            Componente::Extractor,
            t!("Vídeos de páginas"),
            t!("Se pone al día solo (es yt-dlp)"),
        ),
    ];
    let de_dentro = programas_de_dentro(s, l);
    let mut grupos = vec![
        Grupo::nuevo(de, "Esta versión", version(s, l)),
        Grupo::nuevo(de, "Inteligencia", inteligencia),
        Grupo::nuevo(de, "Undine", con_undine(s, l)),
        Grupo::nuevo(de, "Redes", redes),
        Grupo::nuevo(de, "Seguridad", seguridad),
        Grupo::nuevo(de, "Vídeo", video),
    ];
    // Recién instalada aún no hay ninguno, y quedaba el título solo.
    if !de_dentro.is_empty() {
        grupos.push(Grupo::nuevo(de, "Programas que usa por dentro", de_dentro));
    }
    grupos
}

/// Cada programa ajeno con su versión y lo que se puede hacer con él. Al día no hay nada que tocar.
fn programas_de_dentro(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    let instaladas = || {
        let hay = s.piezas.estados.iter();
        hay.filter(|e| e.situacion != Situacion::SinInstalar)
    };
    if instaladas().next().is_none() {
        return Vec::new();
    }
    let cuando = i64::try_from(s.piezas.mirado).unwrap_or_default();
    let nota = match (s.piezas.sin_lista, cuando) {
        (Some(dias), _) => tf!("Hace {dias} días que no llegan versiones nuevas"),
        (None, 0) => t!("Undaload los pone al día y los arregla solo").to_owned(),
        (None, _) => tf!(
            "Undaload los pone al día y los arregla solo. Miró por última vez el {}",
            formato::fecha(cuando)
        ),
    };
    let buscar: El = if s.piezas.ocupada {
        olita(l)
    } else {
        Button::new(t!("Buscar ahora"))
            .on_press(crate::piezas::buscar)
            .build(&l.k)
            .label(t!("Buscar ahora versiones nuevas de los programas"))
            .key("buscar-piezas")
    };
    let cabeza = fila(l, t!("Versiones"), &nota, buscar)
        .tambien(t!("actualizar versiones programas componentes"));
    std::iter::once(cabeza)
        .chain(instaladas().map(|e| programa_de_dentro(s, l, e)))
        .collect()
}

fn programa_de_dentro(s: &State, l: &Lienzo, e: &EstadoPieza) -> Ajuste {
    let pieza = e.pieza;
    let boton = |dice: String, clave: &str, que: Que| {
        Button::new(crate::idioma::dicho(dice.clone()))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| crate::piezas::pedir(s, que, pieza))
            .build(&l.k)
            .label(crate::idioma::dicho(format!("{}: {dice}", pieza.nombre())))
            .key(format!("{clave}-{}", pieza.id()))
    };
    // Lo que se ofrece es una cosa: arreglarla, ponerla al día, o cambiar de versión.
    let accion = match (&e.situacion, &e.anterior, &e.apartada) {
        _ if s.piezas.ocupada => None,
        (Situacion::Averiada(_), ..) => {
            Some(boton(t!("Reparar").to_owned(), "reparar", Que::Reparar))
        }
        (Situacion::HayNueva(v), ..) => Some(boton(tf!("Poner la {v}"), "poner", Que::Actualizar)),
        (_, Some(_), _) => Some(boton(
            t!("Volver a la anterior").to_owned(),
            "volver",
            Que::Volver,
        )),
        (_, None, Some(v)) => Some(boton(
            tf!("Probar otra vez la {v}"),
            "poner",
            Que::Actualizar,
        )),
        _ => None,
    };
    let en_ello = || {
        row()
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Preparando")))
    };
    let como = match &e.situacion {
        _ if s.piezas.con == Some(pieza) => en_ello(),
        Situacion::AlDia | Situacion::SinInstalar => dato(l, t!("Al día")),
        Situacion::HayNueva(_) => dato(l, t!("Hay una nueva")),
        Situacion::Preparando => en_ello(),
        Situacion::Averiada(_) => estado(l, &icons::ALERTA, t!("No funciona"), l.tk.warn),
        Situacion::Esperando(_) => dato(l, t!("En espera")),
        Situacion::NoCompatible(_) => dato(l, t!("No disponible")),
    };
    // Lo que va mal o a qué espera se lee debajo, que en un lado no cabe.
    let nota = match e.situacion.motivo() {
        Some(motivo) => formato::mayuscula(motivo),
        None => crate::piezas::para_que(pieza).to_owned(),
    };
    let nombre = match &e.version {
        Some(v) => format!("{} {v}", pieza.nombre()),
        None => pieza.nombre().to_owned(),
    };
    let ancho = accion.is_some();
    let mando = row().gap(12.0).items_center().children(accion).child(como);
    // Con un botón, en estrecho no deja sitio ni al nombre.
    let mando = if ancho {
        Mando::ancho(mando)
    } else {
        mando.into()
    };
    fila(l, &nombre, &nota, mando).tambien(crate::piezas::para_que(pieza))
}

/// Que haya motor no quiere decir que funcione: antes se mira si ha dado algún fallo.
fn torrents(s: &State, l: &Lienzo) -> Ajuste {
    textos! { const NOMBRE: &str = t!("Torrents"); }
    let fallo = s.fallos_motor.iter().find(|(m, _)| *m == EngineKind::Rqbit);
    if let Some((_, motivo)) = fallo {
        let nota = tf!("{}. Se volverá a intentar solo", formato::mayuscula(motivo));
        return fila(
            l,
            *NOMBRE,
            &nota,
            estado(l, &icons::ALERTA, t!("Parados"), l.tk.warn),
        );
    }
    fila(
        l,
        *NOMBRE,
        t!("Descargas que se reparten entre muchas personas"),
        if s.motores.contains(&EngineKind::Rqbit) {
            listo(l)
        } else {
            dato(l, t!("Arrancando"))
        },
    )
}

/// Lo que dice el botón de una avería.
pub(crate) fn nombre_de(remedio: &Remedio) -> &'static str {
    match remedio {
        Remedio::Arreglar => t!("Arreglar"),
        Remedio::OtraCarpeta => t!("Elegir otra carpeta"),
        Remedio::VerCarpeta(_) => t!("Ver la carpeta"),
        Remedio::HacerSitio => t!("Hacer sitio"),
    }
}

/// Una avería y lo que se puede hacer con ella: la app ya lo ha intentado sola.
fn por_arreglar(s: &State, l: &Lienzo, i: usize, averia: &Averia) -> El {
    let remedio = averia.remedio();
    let nombre = nombre_de(&remedio);
    let boton = match remedio {
        Remedio::Arreglar if s.arreglando => row()
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Arreglando"))),
        Remedio::Arreglar => Button::new(crate::idioma::dicho(nombre))
            .on_press(|s: &mut State| runtime::arreglar_ya(s))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Arreglar: {}",
                super::marco::entera(averia)
            )))
            .key(format!("arreglar-{i}")),
        Remedio::OtraCarpeta => Button::new(crate::idioma::dicho(nombre))
            .on_press(|_: &mut State, tx: &mut Tx| runtime::elegir_general(tx))
            .build(&l.k)
            .key(format!("arreglar-{i}")),
        Remedio::HacerSitio => Button::new(crate::idioma::dicho(nombre))
            .on_press(crate::sitio::hacer)
            .build(&l.k)
            .label(t!("Hacer sitio en el disco"))
            .key(format!("arreglar-{i}")),
        Remedio::VerCarpeta(carpeta) => Button::new(crate::idioma::dicho(nombre))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if tx.reveal_path(&carpeta).ha_fallado("macOS") {
                    s.avisar(Tono::Mal(Sujeto::LaApp), t!("No se pudo abrir el Finder"));
                }
            })
            .build(&l.k)
            .key(format!("arreglar-{i}")),
    };
    let dice = estado(l, &icons::ALERTA, super::marco::entera(averia), l.tk.warn);
    if l.compacto {
        col()
            .w_full()
            .py(6.0)
            .gap(6.0)
            .items_start()
            .child(dice)
            .child(boton)
    } else {
        row()
            .w_full()
            .py(6.0)
            .gap(16.0)
            .items_center()
            .child(dice.grow(1.0))
            .child(boton)
    }
}

fn componente_de(s: &State, l: &Lienzo, componente: Componente) -> El {
    match s.componentes.get(&componente) {
        None if componente == Componente::Extractor => {
            dato(l, t!("Se instala con el primer vídeo que pidas"))
        }
        None => dato(l, t!("En espera")),
        Some(EstadoComponente::Listo) => listo(l),
        Some(EstadoComponente::Preparando { progreso, .. }) => row()
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, tf!("{:.0} %", progreso * 100.0))),
        Some(EstadoComponente::Esperando { por_que }) => dato(l, por_que.clone()),
        Some(EstadoComponente::NoCompatible { motivo }) => dato(l, motivo.clone()).max_lines(0),
        Some(EstadoComponente::Fallo { motivo, .. }) => row()
            .gap(8.0)
            .items_center()
            .child(
                dato(l, t!("Lo volverá a intentar solo"))
                    .help(crate::idioma::dicho(motivo.clone())),
            )
            .child(
                Button::new(t!("Reintentar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| runtime::arreglar_ya(s))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!(
                        "Reintentar {}",
                        componente.nombre()
                    )))
                    .key(format!("reintentar-{componente:?}")),
            ),
    }
}

/// eD2k y Kad con el aMule de la app, que no toca el que pueda tener la persona.
fn ed2k(s: &State, l: &Lienzo) -> (String, El) {
    let en_marcha = crate::runtime::ed2k_a_mano(s);
    let nota = if !s.preferencias.ed2k || en_marcha || s.amule.is_some() {
        t!("La red de eMule y aMule: mucho cine, música y libros en español").to_owned()
    } else if s.preferencias.sale_por_algo() {
        t!("Encendida, pero parada: no puede ir solo por la VPN o el proxy elegidos. Volverá al quitarlos")
            .to_owned()
    } else if let Some(motivo) = &s.fallo_ed2k {
        tf!("Encendida, pero no arranca: {}", formato::minuscula(motivo))
    } else {
        t!("Encendida, a punto de arrancar").to_owned()
    };
    let valor = match &s.amule {
        Some(paso) => row()
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, paso.clone())),
        None => row()
            .gap(12.0)
            .items_center()
            .children(
                (s.preferencias.ed2k && !en_marcha && !s.preferencias.sale_por_algo()).then(|| {
                    Button::new(t!("Reintentar"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| runtime::activar_ed2k(s))
                        .build(&l.k)
                        .label(t!("Volver a arrancar eD2k"))
                        .key("reintentar-ed2k")
                }),
            )
            .children(en_marcha.then(|| {
                Button::new(t!("Ver la red"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| runtime::abrir_red_ed2k(s))
                    .build(&l.k)
                    .key("red-ed2k")
            }))
            .child(
                interruptor(l, t!("Usar eD2k y Kad"), s.preferencias.ed2k, |s| {
                    if s.preferencias.ed2k {
                        runtime::apagar_ed2k(s);
                    } else {
                        runtime::activar_ed2k(s);
                    }
                })
                .el,
            ),
    };
    (nota, valor)
}

/// Si en una ventana estrecha no deja sitio al mando. Una letra china ocupa como dos.
fn es_larga(nota: &str) -> bool {
    let ancho = |c: char| if c >= '\u{2e80}' { 2 } else { 1 };
    nota.chars().map(ancho).sum::<usize>() > 60
}

/// Un ajuste: su nombre, qué hace y su mando.
pub(super) fn fila(l: &Lienzo, nombre: &str, nota: &str, mando: impl Into<Mando>) -> Ajuste {
    let textos = (!nota.is_empty()).then(|| explicacion(l, nota));
    Ajuste::nuevo(
        &format!("{nombre} {nota}"),
        fila_con(l, nombre, textos, mando, es_larga(nota)),
    )
    .llamado(nombre)
}

/// Lo mismo con algo más que contar: se lee la frase corta y el resto se abre al lado.
pub(super) fn fila_con_mas(
    s: &State,
    l: &Lienzo,
    nombre: &str,
    corta: &str,
    resto: &str,
    mando: impl Into<Mando>,
) -> Ajuste {
    let abierta = s.selectores.explicados.contains(nombre);
    let (dicho, cual) = (
        if abierta { t!("Menos") } else { t!("Más") },
        nombre.to_owned(),
    );
    let boton = row()
        .key(format!("explicar-{nombre}"))
        .role("button")
        .label(crate::idioma::dicho(tf!(
            "{dicho} sobre {}",
            formato::minuscula(nombre)
        )))
        .expanded(abierta)
        .diana()
        .gap(3.0)
        .items_center()
        .radius(l.tk.r_chip)
        .on_press(move |s: &mut State| {
            if !s.selectores.explicados.remove(&cual) {
                s.selectores.explicados.insert(cual.clone());
            }
        })
        .child(
            text(dicho)
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[1]),
        )
        .child(
            icon(&icons::PUNTA_ABAJO, 12.0)
                .color(l.tk.tinta[1])
                .rotate(if abierta { std::f32::consts::PI } else { 0.0 }),
        );
    let corta_y_boton = if l.compacto || letra_grande(l) {
        // La frase puede ocupar dos renglones: al lado, el botón quedaría suelto.
        col().gap(2.0).items_start()
    } else {
        row().gap(8.0).items_center()
    };
    let textos = col()
        .w_full()
        .gap(4.0)
        .child(
            corta_y_boton
                .w_full()
                .child(explicacion(l, corta).min_w(0.0).shrink())
                .child(boton),
        )
        .children(abierta.then(|| explicacion(l, resto)));
    Ajuste::nuevo(
        &format!("{nombre} {corta} {resto}"),
        fila_con(l, nombre, Some(textos), mando, es_larga(corta)),
    )
    .llamado(nombre)
}

fn explicacion(l: &Lienzo, nota: &str) -> El {
    text(nota.to_owned())
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[2])
        .wrap()
}

/// Lo que hay para un mando ancho: el bloque entero si va debajo del nombre, y algo más de la mitad si va a su lado.
pub(super) fn para_el_mando(l: &Lienzo) -> tira::Cabida {
    /// Lo que le quitan al ancho el marco del bloque y su aire.
    const MARCO: f32 = 28.0;
    let bloque = (l.panel - 2.0 * margen(l)).min(ANCHO) - MARCO;
    tira::Cabida::Hasta(if l.compacto { bloque } else { bloque * 0.6 })
}

/// `larga` es que la explicación no cabe en un par de renglones de media ventana estrecha.
fn fila_con(
    l: &Lienzo,
    nombre: &str,
    nota: Option<El>,
    mando: impl Into<Mando>,
    larga: bool,
) -> El {
    let Mando { el: valor, sitio } = mando.into();
    let textos = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(nombre)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .max_lines(0),
        )
        .children(nota);
    let debajo = match sitio {
        Sitio::AlLado => false,
        Sitio::SegunQuepa => larga || letra_grande(l),
        Sitio::Debajo => true,
    };
    if l.compacto && debajo {
        return col()
            .key(format!("ajuste-{nombre}"))
            .w_full()
            .py(l.aire(12.0))
            .gap(10.0)
            .items_start()
            .child(textos.w_full())
            .child(valor);
    }
    row()
        .key(format!("ajuste-{nombre}"))
        .w_full()
        .min_h(l.fila(52.0))
        .py(l.aire(8.0))
        .gap(16.0)
        .items_center()
        .child(textos)
        .child(valor)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn los_selectores_de_red_conservan_el_automatico_y_un_puerto_personalizado() {
        let mut s = State::default();
        let opciones = opciones_red_avanzada(&s);
        assert_eq!(opciones[0].valores[0], "Automático");
        assert_eq!(opciones[1].valores[0], "Automático");
        assert_eq!(opciones[2].valores[0], "Automático");
        assert_eq!(opciones[0].valores[1], "6881");

        s.preferencias.puerto = 32001;
        let opciones = opciones_red_avanzada(&s);
        assert_eq!(
            opciones[0].valores[opciones[0].actual], "32001",
            "el suyo sale entre los demás"
        );
        // «Otro…» no cambia nada: solo saca el hueco para escribirlo.
        let otro = opciones[0].valores.len() - 1;
        assert_eq!(opciones[0].valores[otro], "Otro…");
        (opciones[0].elegir)(&mut s, otro);
        assert!(s.selectores.otro_puerto && s.preferencias.puerto == 32001);
        assert_eq!(opciones_red_avanzada(&s)[0].actual, otro);
    }

    #[test]
    fn el_puerto_personal_acepta_el_rango_y_explica_entradas_invalidas() {
        assert_eq!(puerto_personal(" 51413 "), Ok(51413));
        for invalido in ["", "0", "65536", "muchos"] {
            assert!(puerto_personal(invalido).is_err(), "{invalido:?}");
        }
    }

    /// Lo que solo sale en algún caso, o ya se encuentra como otra cosa.
    const APARTE: &[&str] = &[];

    /// Un ajuste nuevo tiene que poder encontrarse desde la paleta. La llama una prueba con ventana.
    pub(in crate::vista) fn se_llega_a_todos(s: &State, l: &Lienzo) -> Vec<String> {
        todos(s, l)
            .into_iter()
            .flat_map(|g| g.ajustes)
            .map(|a| a.nombre)
            .filter(|n| !n.is_empty() && !APARTE.contains(&n.as_str()))
            .filter(|n| !POR_SU_NOMBRE.iter().any(|(x, _)| x == n))
            .collect()
    }

    pub(in crate::vista) fn los_que_ya_no_estan(s: &State, l: &Lienzo) -> Vec<&'static str> {
        let hay: Vec<String> = todos(s, l)
            .into_iter()
            .flat_map(|g| g.ajustes)
            .map(|a| a.nombre)
            .collect();
        POR_SU_NOMBRE
            .iter()
            .map(|(n, _)| *n)
            .filter(|n| !hay.iter().any(|h| h == n))
            .collect()
    }

    /// Los «en Ajustes, en «X»» que mandan a algo que no se llama así: ni apartado, ni grupo, ni ajuste.
    pub(in crate::vista) fn los_que_mandan_a_nada(s: &State, l: &Lienzo) -> Vec<String> {
        const DICE: &str = "en Ajustes, en «";
        let mut hay: Vec<String> = Apartado::TODOS
            .into_iter()
            .flat_map(Apartado::nombres)
            .map(str::to_owned)
            .collect();
        for grupo in todos(s, l) {
            hay.push(grupo.titulo.to_owned());
            hay.extend(grupo.ajustes.into_iter().map(|a| a.nombre));
        }
        let po = include_str!("../../../undaload-idioma/textos/en.po");
        let mandan: Vec<&str> = po
            .lines()
            .filter(|l| l.starts_with("msgid"))
            .flat_map(|l| l.split(DICE).skip(1))
            .filter_map(|resto| Some(resto.split_once('»')?.0))
            .collect();
        assert!(mandan.len() >= 5, "se leen mal: {mandan:?}");
        mandan
            .into_iter()
            .filter(|a| !hay.iter().any(|h| h == a))
            .map(str::to_owned)
            .collect()
    }

    /// Los que se leen y no son avisos: lo cuentan en su sitio o hablan de Ajustes en general.
    const SOLO_SE_LEEN: &[&str] = &[
        "Como en Ajustes",
        "Lo que haya que cambiar en Ajustes",
        "Lo puedes volver a cambiar en Ajustes",
        "Entiende lo que le pides y lo hace por ti",
        "1 canal esperará en Ajustes",
        "{n} canales esperarán en Ajustes",
        "Vídeos para adultos. Salen en Adultos",
        // En el navegador, que no puede llevar a ellos.
        "Puede que la corte tu operador",
        // La novedad de la voz, que lleva su interruptor al lado.
        "No dice palabras: suena a lo que se lee",
        // El del lateral, que ya abre su ajuste al pulsarlo.
        "Búsqueda privada. Abrirla en Ajustes",
        // En las novedades, que llevan su botón para oírla.
        "No dice palabras: suena a lo que se lee",
    ];

    /// «Ir a Ajustes» abría Aspecto, con sus colores, y había que adivinar cuál de los ocho apartados era.
    #[test]
    fn cada_texto_que_manda_a_ajustes_lleva_a_uno() {
        use undaload_idioma::Idioma;
        let po = include_str!("../../../undaload-idioma/textos/en.po");
        let todos: Vec<String> = po
            .split("\n\n")
            .filter_map(|b| b.split_once("msgid ")?.1.split_once("\nmsgstr"))
            .map(|(id, _)| id.lines().map(|l| l.trim().trim_matches('"')).collect())
            .collect();
        let manda = |t: &&String| t.contains("en Ajustes") && !t.contains("Ajustes del Sistema");
        let mandan: Vec<&String> = todos.iter().filter(manda).collect();
        assert!(mandan.len() > 30, "se leen mal: {}", mandan.len());
        let perdidos: Vec<_> = mandan
            .iter()
            .filter(|t| !SOLO_SE_LEEN.iter().any(|x| t.starts_with(x)))
            .filter(|t| del_que_habla(t).is_none())
            .collect();
        assert!(
            perdidos.is_empty(),
            "no se sabe a cuál llevan: {perdidos:#?}"
        );
        // En los otros idiomas también se reconocen, y ninguno se confunde con otro.
        for idioma in [Idioma::Ingles, Idioma::Chino] {
            undaload_idioma::con(idioma, || {
                for (dice, ajuste) in DE_LOS_AVISOS {
                    let dicho = undaload_idioma::texto(dice);
                    assert_ne!(dicho, *dice, "sin traducir");
                    assert_eq!(del_que_habla(dicho), Some(*ajuste), "{dicho}");
                }
            });
        }
        for (dice, ajuste) in [
            (
                "Tu clave de Civitai ya no vale: conéctala otra vez en Ajustes",
                Some("Civitai"),
            ),
            (
                "Enciende «Manejar otras apps» en Ajustes para poder devolverlo",
                Some("Manejar otras apps"),
            ),
            ("Falta algo: míralo en Ajustes", None),
        ] {
            assert_eq!(del_que_habla(dice), ajuste);
        }
    }

    /// Por su nombre y por lo que se ve ese día, con la app en cualquiera de los tres.
    #[test]
    fn las_celebraciones_se_encuentran_en_los_tres_idiomas() {
        use undaload_idioma::Idioma;
        let nombre = "Celebrar los días grandes";
        for (idioma, buscados) in [
            (Idioma::Espanol, ["celebrar", "fiestas", "año nuevo"]),
            (Idioma::Ingles, ["celebrate", "holidays", "fireworks"]),
            (Idioma::Chino, ["庆祝", "节日", "烟花"]),
        ] {
            undaload_idioma::con(idioma, || {
                for buscado in buscados.into_iter().chain([undaload_idioma::texto(nombre)]) {
                    assert!(que_digan(buscado).any(|n| n == nombre), "{buscado}");
                }
            });
        }
    }

    /// Quien no entiende el que hay puesto escribe el suyo.
    #[test]
    fn el_idioma_se_encuentra_escrito_en_cualquiera() {
        for buscado in ["idioma", "language", "中文"] {
            assert!(que_digan(buscado).any(|n| n == "Idioma"), "{buscado}");
        }
    }
}
