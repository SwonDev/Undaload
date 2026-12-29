//! El marco de la ventana: barra superior con el buscador siempre a mano, lateral que cuenta lo que
//! está pasando y, abajo, el muelle de descargas. Todo se adapta: en una ventana estrecha queda una
//! fila de secciones y el muelle.

use std::time::Duration;

use crate::idioma::text;
use rune::{Align, Anim, El, ScrollSpec, Spring, TextStyle, Transition, Tx, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, ProgressCircle, TextInput,
};
use undaload_engines::EstadoDescarga;
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_engines::salud::{Arreglo, Averia};
use undaload_sources::red_privada::{EstadoTor, Via};

use super::brillos::con_haz_barra;
use super::marea::olita;
use super::piezas::{cristal, dato, del_lateral, principal, progreso_tramado};
use super::vidrio::de_vidrio;
use super::{CABECERA, Lienzo, MARCO, Turno, ajustes, mover_seccion, por_turnos, seccion};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::runtime::{self, Orden};
use crate::seguir_webs::Seguido;
use crate::state::{Fila, Pantalla, Paso, State};
use crate::vista::piezas::Dice as _;
use crate::web_escrita;

/// Alto del buscador de la barra y lo que se mete su botón: los dos son cápsulas con el mismo centro,
/// así que el hueco entre sus bordes no cambia en las esquinas.
const PASTILLA: f32 = 36.0;
const HUECO_PASTILLA: f32 = 4.0;
/// Alto del muelle de descargas.
pub const MUELLE: f32 = 62.0;
textos! { /// Búsquedas que se ofrecen a quien aún no ha hecho ninguna.
const IDEAS: [&str; 3] = [t!("Buster Keaton"), t!("Zarzuela"), t!("Ubuntu")]; }

/// ¿Va el buscador en la barra? En la portada está en el centro, y al buscar sube hasta aquí.
pub fn buscador_arriba(s: &State, l: &Lienzo) -> bool {
    !l.compacto && !(s.pantalla == Pantalla::Buscar && s.busqueda.is_none())
}

/// Las teclas del buscador, esté arriba o en su panel: ↓ baja a lo encontrado, sin pasar por las categorías ni el orden.
pub(super) fn tecla(s: &mut State, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    web_escrita::tecla(s, ev)
        || matches!(ev.key, rune::Key::Down)
            && ev.mods == rune::Mods::default()
            && s.busqueda.is_some()
            && super::resultados::al_primero(s, tx)
}

/// Campo de búsqueda en la barra superior: mismo contrato y vuelo (`consulta`) que la portada, con el
/// botón siempre neutro: el lleno es de la pantalla de debajo. Que se busca ya lo dicen el haz y el agua.
fn campo_barra(s: &State, l: &Lienzo) -> El {
    // Mientras llega de la portada conserva su aspecto: a medio cambiar, el rótulo no se leería.
    let llega = s.en_portada.get().1.en_curso();
    let mut boton = Button::new(t!("Buscar"))
        .icon(&icons::LUPA)
        .on_press(|s: &mut State| runtime::buscar(s));
    boton = if llega {
        boton.skin(principal(&l.k, &l.tk))
    } else {
        boton.variant(ButtonVariant::Neutral)
    };
    row()
        .key("campo")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(viaja_lo_escrito(
            TextInput::new(&s.consulta)
                .label(t!("Buscar"))
                .placeholder(super::piezas::ayuda(t!("Título, artista, juego o modelo")))
                .plain()
                .width(None)
                .on_edit(|s: &mut State| &mut s.consulta)
                .on_change(|s: &mut State, _: &mut Tx| {
                    s.brillos.teclear();
                    crate::runtime::al_escribir_en_buscar(s);
                    web_escrita::mirar(s);
                })
                .on_focus_change(|s: &mut State, foco, _| {
                    s.brillos.enfocar(foco);
                    if !foco {
                        web_escrita::quitar(s);
                    }
                })
                .on_submit(|s: &mut State, _: &mut Tx| web_escrita::aceptar(s))
                .on_key_preview(tecla)
                .build(&l.k)
                .key("consulta")
                .grow(1.0)
                .min_w(0.0),
        ))
        .child(viaja_el_boton(
            boton
                .build(&l.k)
                .label(t!("Buscar en las fuentes"))
                .radius(PASTILLA * 0.5 - HUECO_PASTILLA)
                // Por dentro del campo, que si no taparía el haz.
                .focus_ring(2.0, 1.0, l.k.c.border_focus)
                .key("boton-buscar"),
        ))
}

/// El buscador es el mismo en la portada y arriba, y viaja de un sitio a otro. Viaja su caja, vacía, y
/// encima lo suyo.
pub(super) fn viaja_la_caja(caja: El) -> El {
    caja.absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .matched("buscador")
}

/// Apunta cuándo se entra y se sale de la portada, que es cuando la caja echa a volar.
pub(super) fn mirar_portada(s: &State) {
    let ahora = s.pantalla == Pantalla::Buscar && s.busqueda.is_none();
    let paso = match s.en_portada.get() {
        (Some(antes), paso) if antes == ahora => paso,
        (Some(_), _) => Paso::Sale,
        (None, _) => Paso::Quieto,
    };
    s.en_portada.set((Some(ahora), paso));
}

/// Mientras pasa por encima del panel, una caja que no es de vidrio tampoco deja leer lo de debajo.
/// Quieta no tiene nada detrás, y desenfocarlo se pagaría en cada fotograma.
pub(super) fn esmerilada_en_vuelo(s: &State, caja: El) -> El {
    if s.en_portada.get().1.en_curso() {
        caja.backdrop_blur(24.0)
    } else {
        caja
    }
}

/// Lo que el buscador cruza de la portada a la barra: sale cuando la caja ya casi ha pasado.
pub(super) fn tras_el_buscador(s: &State, pieza: El) -> El {
    /// Lo que espera de más. Con 80 ms la caja aún la pillaba medio encendida.
    const CRUZA: f32 = 0.11;
    if s.en_portada.get().1.en_curso() && !s.oceano.quieto.get() {
        pieza.enter_delay(super::SALIR + CRUZA)
    } else {
        pieza
    }
}

/// Lo escrito va dentro, por el mismo camino y siempre a su tamaño.
pub(super) fn viaja_lo_escrito(campo: El) -> El {
    campo.matched("consulta").matched_crop()
}

/// Y su botón, pegado al borde que le toca.
pub(super) fn viaja_el_boton(boton: El) -> El {
    boton.matched("boton-buscar").matched_crop_centered()
}

/// Lo que la caja lleva debajo de lo escrito solo en la portada: se va y llega con ella.
pub(super) fn viaja_lo_de_debajo(pieza: El) -> El {
    pieza.matched("bajo-el-buscador").matched_crop()
}

/// Donde el buscador no lleva nada debajo, el hueco al que aquello se recoge.
pub(super) fn sin_nada_debajo() -> El {
    let hueco = el()
        .key("bajo-el-buscador")
        .pin(Some(16.0), None, Some(16.0), Some(0.0));
    viaja_lo_de_debajo(hueco.h(1.0).inert().a11y_hidden().opacity(0.0))
}

/// Cuánto rato se puede uno salir del lateral asomado sin que se esconda.
const GRACIA: Duration = Duration::from_millis(220);
/// Lo que tarda la hoja en quitarse de la vista.
const SE_ESCONDE: f64 = 0.45;

/// Asoma el lateral o lo esconde.
pub(super) fn asomar(s: &mut State, asomado: bool) {
    s.asomado = asomado;
    s.asomo_sale = None;
    if asomado {
        s.asomo_puesto = Some(f64::INFINITY);
    }
}

/// Vacía la hoja cuando ya no se ve. Dice si ha cambiado algo.
pub(crate) fn latir_asomo(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    // Lo que se ha puesto delante lo ha escondido: al quitarlo no vuelve solo.
    if s.asomo_puesto.is_some() && !deja_asomarse(s) {
        (s.asomado, s.asomo_puesto, s.asomo_sale) = (false, None, None);
        return true;
    }
    let sale = s.asomo_sale.filter(|_| s.asomado && !s.menus.hay());
    if sale.is_some_and(f64::is_infinite) {
        // El menú se acaba de cerrar: si el puntero está dentro, lo dice enseguida.
        s.asomo_sale = Some(ahora + GRACIA.as_secs_f64());
        tx.wake_after(GRACIA + Duration::from_millis(30));
    } else if sale.is_some_and(|hasta| ahora >= hasta) {
        asomar(s, false);
        tx.request_poll();
        return true;
    }
    match s.asomo_puesto {
        Some(hasta) if !s.asomado && hasta.is_infinite() => {
            s.asomo_puesto = Some(ahora + SE_ESCONDE);
            tx.wake_after(Duration::from_secs_f64(SE_ESCONDE + 0.05));
            false
        }
        Some(hasta) if !s.asomado && ahora >= hasta => {
            s.asomo_puesto = None;
            true
        }
        _ => false,
    }
}

/// ¿Va el lateral en la hoja que flota? Con algo delante no se asoma nada.
pub(super) fn va_en_la_hoja(s: &State, l: &Lienzo) -> bool {
    s.asomo_puesto.is_some() && cabe_asomarse(s, l)
}

fn cabe_asomarse(s: &State, l: &Lienzo) -> bool {
    !l.compacto && deja_asomarse(s)
}

/// ¿No hay nada delante, ni está ya sacado?
fn deja_asomarse(s: &State) -> bool {
    !s.lateral.is_open() && s.dialogo.is_none() && !super::tapada(s)
}

/// Escape esconde lo que se ha asomado. Dice si se veía.
pub(super) fn esconder(s: &mut State) -> bool {
    let se_ve = s.asomado && deja_asomarse(s);
    if se_ve {
        asomar(s, false);
    }
    se_ve
}

/// Recogido, el lateral se asoma al llevar el puntero al borde de la ventana: flota sobre el panel, sin mover
/// nada, y se va al apartarse.
///
/// La hoja está siempre puesta, fuera de la ventana, y se mueve. Si se montara y se quitara, al cambiar de idea a
/// medio camino Rune la fundiría, y se leería a la vez lo de debajo.
pub(super) fn asomo(s: &State, l: &Lienzo) -> Vec<El> {
    /// La zona es el marco y poco más: ahí empiezan las casillas y las asas de las filas.
    const ZONA: f32 = MARCO + 1.0;
    /// Lo que se espera: cruzar el borde de paso no lo saca.
    const ESPERA: Duration = Duration::from_millis(110);
    /// Cuánto se puede uno salir sin que se esconda.
    const FUERA: f32 = 14.0;
    if !cabe_asomarse(s, l) {
        return Vec::new();
    }
    let ancho = s.lateral.width();
    let v = &l.solo_colores().en_vidrio();
    let puesta = el().w(ancho).h_full().pt(10.0);
    // Escondida no es de vidrio: aunque no se vea, lo de detrás se desenfocaría en cada fotograma.
    let hoja = if va_en_la_hoja(s, l) {
        de_vidrio(v, l.tk.r_panel, puesta)
    } else {
        puesta
    };
    let hoja = hoja
        .key("hoja-asomada")
        .transition(Transition::none())
        .children(va_en_la_hoja(s, l).then(|| lateral(s, v).transition(Transition::none())));
    let sitio = row()
        .key("lateral-asomado")
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .pl(MARCO)
        .pr(FUERA)
        .pb(MARCO)
        .transition(Transition::none())
        // Con su sombra, que también sobresale.
        .offset(
            if s.asomado {
                0.0
            } else {
                -(ancho + 8.0 * MARCO)
            },
            0.0,
        )
        .child(hoja);
    let sitio = if s.oceano.quieto.get() {
        sitio.offset_motion(Anim::INSTANT)
    } else {
        sitio.offset_motion(Spring::new(0.28, 0.0))
    };
    if s.asomado {
        return vec![sitio.hover_delays(Duration::ZERO, GRACIA).on_hover_change(
            |s: &mut State, dentro, tx| {
                if !dentro && s.menus.hay() {
                    // Va hacia el menú que se ha abierto en él.
                    s.asomo_sale = Some(f64::INFINITY);
                } else {
                    asomar(s, dentro);
                }
                tx.request_poll();
            },
        )];
    }
    let borde = el()
        .key("borde-del-lateral")
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w(ZONA)
        .a11y_hidden()
        .transition(Transition::none())
        .hover_delays(ESPERA, Duration::ZERO)
        .on_hover_change(|s: &mut State, dentro, _| {
            if dentro {
                asomar(s, true);
            }
        });
    vec![sitio.inert().a11y_hidden(), borde]
}

/// Recoge o saca el lateral. Asomado, se queda.
pub(crate) fn alternar_lateral(s: &mut State) {
    asomar(s, false);
    s.asomo_puesto = None;
    s.lateral.toggle();
}

/// La marca recoge y saca el lateral. Su ola da una vuelta: hacia atrás al recogerlo, hacia delante al sacarlo.
fn marca_que_recoge(s: &State, l: &Lienzo) -> El {
    let abierto = s.lateral.is_open();
    let que = if abierto {
        t!("Ocultar el lateral")
    } else {
        t!("Mostrar el lateral")
    };
    let ola = icon(&icons::MARCA, 20.0)
        .color(l.tk.accent)
        .group_scale(1.14)
        .rotate(if abierto { 0.0 } else { -std::f32::consts::TAU });
    let ola = if s.oceano.quieto.get() {
        ola.rotate_motion(Anim::INSTANT)
    } else {
        ola.rotate_motion(Spring::new(0.55, 0.18))
    };
    row()
        .key("recoger-lateral")
        .role("button")
        // El nombre lleva lo que se lee en él: así se le puede llamar también de viva voz.
        .label(crate::idioma::dicho(tf!(
            "Undaload: {}",
            que.to_lowercase()
        )))
        .expanded(abierto)
        .shortcut_hint("⌃⌘S")
        .help(crate::idioma::dicho(format!("{que} (⌃⌘S)")))
        .h(l.k.text_size(30.0))
        // Lo que se señala sobresale un poco; la marca no se mueve de su sitio.
        .ml(-7.0)
        .px(7.0)
        .gap(8.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_group()
        .hover_fill(l.tk.fill[0])
        .press_scale(0.96)
        .on_press(alternar_lateral)
        .on_secondary_press(menus::al_pulsar(Sobre::Marca))
        .child(ola)
        .child(
            text(t!("Undaload"))
                .font(l.k.ty.body_medium)
                .color(l.tk.tinta[0]),
        )
}

/// Barra superior.
pub fn barra(s: &State, l: &Lienzo) -> El {
    let marca_w = s.lateral.shown_width().max(196.0);
    let marca = row()
        .key("marca")
        .w(marca_w)
        .h_full()
        // Los botones de la ventana ocupan la esquina.
        .pl(92.0)
        .items_center()
        .child(marca_que_recoge(s, l));
    let acciones = row()
        .key("acciones-barra")
        .h_full()
        .pr(14.0)
        .gap(6.0)
        .items_center()
        .child(
            // Su sección no está en el lateral: es una sola puerta, y aquí se ve si se está dentro.
            Button::new(t!("Compartir"))
                .icon(&icons::COMPARTIR)
                .variant(ButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Large)
                .pressed(s.pantalla == Pantalla::Compartir)
                .on_press(|s: &mut State| s.ir_a(Pantalla::Compartir))
                .build(&l.k)
                .label(t!("Ir a Compartir"))
                .key("compartir"),
        )
        .child(
            Button::new(t!("Añadir"))
                .icon(&icons::MAS)
                .control_size(rune_kit::ControlSize::Large)
                .on_press(|s: &mut State| runtime::abrir_anadir(s))
                .build(&l.k)
                .key("abrir-anadir"),
        );
    let con_buscador = buscador_arriba(s, l);
    let pastilla = con_buscador.then(|| {
        let caja = esmerilada_en_vuelo(
            s,
            el().key("pastilla-barra")
                .radius(PASTILLA * 0.5)
                .fill(l.tk.relleno_campo())
                .border_gradient(1.0, l.tk.filo()[0], l.tk.filo()[1]),
        );
        let caja = row()
            .key("buscador-barra")
            .w_full()
            .h(PASTILLA)
            .pl(16.0)
            .pr(HUECO_PASTILLA)
            .items_center()
            .child(viaja_la_caja(caja))
            .child(sin_nada_debajo())
            .child(campo_barra(s, l));
        con_haz_barra(l, &s.brillos, PASTILLA * 0.5, caja)
    });
    // Centramos el buscador sobre el panel de trabajo cuando cabe sin tocar la marca ni las
    // acciones; en ventanas estrechas cede sitio y se centra en el hueco libre.
    let izq_panel = if s.lateral.is_open() {
        s.lateral.shown_width()
    } else {
        MARCO
    };
    let ancho_panel = (l.ancho - izq_panel - MARCO).max(0.0);
    let cx_panel = izq_panel + ancho_panel * 0.5;
    let libre_izq = (cx_panel - (marca_w + 12.0)).max(0.0);
    let libre_der = ((l.ancho - l.acciones_barra - 12.0) - cx_panel).max(0.0);
    let max_centrado = libre_izq.min(libre_der) * 2.0;
    let centrado_exacto = max_centrado >= 280.0;
    let mut centro = row().grow(1.0).min_w(0.0).h_full().center();
    let mut buscador_flotante = None;
    if let Some(pastilla) = pastilla {
        if centrado_exacto {
            let ancho_pill = (l.panel * 0.52).clamp(280.0, 560.0).min(max_centrado);
            buscador_flotante = Some(
                row()
                    .absolute(cx_panel - ancho_pill * 0.5, 0.0)
                    .w(ancho_pill)
                    .h_full()
                    .center()
                    .child(pastilla),
            );
        } else {
            centro = centro.child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .max_w((l.ancho * 0.44).clamp(240.0, 560.0))
                    .child(pastilla),
            );
        }
    }
    row()
        .key("barra")
        .w_full()
        .h(CABECERA)
        .items_center()
        .window_drag()
        .child(marca)
        .child(centro)
        .child(acciones)
        .children(buscador_flotante)
}

/// El hueco antes de cada grupo del lateral.
const ENTRE_GRUPOS: f32 = 18.0;
/// Lo menos que mide una fila fija del lateral cuando la ventana es tan baja que no caben todas a su alto.
const FILA_JUSTA: f32 = 22.0;

/// Lo que se apaga del lateral por donde sigue. Más que el hueco entre dos grupos: si el corte cae justo en él, aún coge
/// el renglón de al lado y se nota que hay más.
pub(super) const SE_APAGA: f32 = 44.0;

/// Una fila fija del lateral: a su alto y, si no caben todas, más junta.
fn que_se_junta(l: &Lienzo, fila: El) -> El {
    fila.shrink().min_h(l.k.text_size(FILA_JUSTA))
}
/// Las secciones que van arriba; de la última cuelgan sus apartados.
const DE_ARRIBA: [Pantalla; 4] = [
    Pantalla::Buscar,
    Pantalla::Asistente,
    Pantalla::Descargas,
    Pantalla::Biblioteca,
];
/// Las que van fijas encima del pie: se usan menos, pero tienen que estar siempre.
const DE_ABAJO: [Pantalla; 2] = [Pantalla::Fuentes, Pantalla::Ajustes];

/// Asomado, lo de dentro entra con la hoja: haciéndose sitio, llegaría detrás de ella.
pub(in crate::vista) fn de_una_vez(s: &State) -> bool {
    s.oceano.quieto.get() || s.asomo_puesto.is_some()
}

/// Lateral: secciones y, debajo, lo que está vivo.
pub fn lateral(s: &State, l: &Lienzo) -> El {
    let l = &l.solo_colores();
    let mut grupos: Vec<(&'static str, El)> = Vec::new();
    let quieto = de_una_vez(s);
    let turno = |pieza: El| por_turnos(pieza, Turno::Aparta, quieto);
    let secciones = |clave: &'static str, dichas: &'static str, cuales: &[Pantalla]| {
        col()
            .key(clave)
            .role("navigation")
            .label(crate::idioma::dicho(dichas))
            .w_full()
            .px(8.0)
            .gap(2.0)
            .shrink()
            .min_h(cuales.len() as f32 * (l.k.text_size(FILA_JUSTA) + 2.0) - 2.0)
            .on_key_preview(|_: &mut State, ev, tx| mover_seccion(ev, tx, false))
            .children(cuales.iter().map(|p| {
                let fila = que_se_junta(l, seccion(s, l, *p, true));
                if *p == Pantalla::Biblioteca {
                    super::biblioteca::lateral::con_punta(s, l, fila)
                } else {
                    fila
                }
            }))
    };
    // Las secciones no se mueven, por mucho que haya en la Biblioteca o en lo que se sigue: se desplaza lo de
    // en medio, y el pie se ve siempre entero, también con el muelle abierto.
    let apartados = super::biblioteca::lateral::apartados(s, l);
    // Los apartados cuelgan de su sección; un grupo, en cambio, empieza con el hueco de todos.
    let arriba = if apartados.is_some() {
        2.0
    } else {
        ENTRE_GRUPOS
    };
    let apartados_hay = apartados.is_some();
    let mut cuerpo = col()
        .key(LO_DEL_MEDIO)
        .w_full()
        .grow(1.0)
        // Es lo primero que cede: las filas fijas solo se juntan cuando a esto ya no le queda nada.
        .flex_basis(0.0)
        .min_h(0.0)
        .px(8.0)
        .pb(10.0)
        .gap(ENTRE_GRUPOS)
        .scroll(ScrollSpec::default())
        // Lo que sigue por debajo se ve irse: es lo que dice que hay más. Si cabe entero no se apaga nada.
        .scroll_edge_fade(SE_APAGA)
        // Lo que recibe el foco se para antes de lo que se apaga.
        .scroll_margin(SE_APAGA)
        .children(apartados);
    // Con una máscara, Rune pinta esto en una capa aparte y las letras salen con el trazo que la portada tiene de siempre.
    // Una opaca del todo la quita: esta apaga menos de un punto, abajo, donde solo hay margen.
    if super::buscar::en_portada(s) {
        cuerpo = cuerpo.mask_fade_y(0.0, 0.001);
    }
    // En Descargas ya se ven, y preparar todas para nada se nota al deslizar mil.
    if s.pantalla != Pantalla::Descargas {
        let filas = s.filas_hechas();
        let vivas: Vec<&Fila> = filas
            .iter()
            .filter(|f| f.viva && f.estado == EstadoDescarga::Descargando)
            .filter(|f| crate::candado::deja_ver_la_fila(s, f))
            .take(3)
            .collect();
        // Con una sola, el muelle ya dice lo mismo y deja pausarla.
        if vivas.len() > 1 {
            let suyas = vivas.into_iter().map(|f| turno(viva(l, f)));
            let nombre = t!("En curso");
            grupos.push((nombre, turno(grupo(l, nombre).children(suyas))));
        }
    }
    let series = super::siguiendo::del_lateral(s, l).into_iter().map(turno);
    let gente = s
        .preferencias
        .personas
        .iter()
        .map(|p| turno(persona(s, l, p)));
    let siguiendo = grupo(l, t!("Siguiendo"))
        .children(series)
        .children(gente.collect::<Vec<_>>())
        .child(turno(seguir_a_alguien(l)));
    grupos.push((t!("Siguiendo"), turno(siguiendo)));
    grupos.push(if s.preferencias.recientes.is_empty() {
        let ideas = IDEAS
            .into_iter()
            .map(|idea| reciente(l, idea.to_owned()))
            .collect::<Vec<_>>();
        let nombre = t!("Prueba con");
        (nombre, turno(grupo(l, nombre).children(ideas)))
    } else {
        // Con el candado echado es un grupo como los demás; si no, el suyo, que lleva «Vaciar».
        let nombre = if crate::candado::cerrado(s) {
            t!("Recientes")
        } else {
            RECIENTES
        };
        (nombre, turno(recientes(s, l)))
    });
    let corte = el_que_cae_en_el_corte(l, arriba, apartados_hay, &grupos);
    for (i, (_, suyo)) in grupos.into_iter().enumerate() {
        if let Some((_, hueco)) = corte.filter(|(cual, _)| *cual == i) {
            cuerpo = cuerpo.child(el().key("bajo-el-corte").w_full().h(hueco));
        }
        cuerpo = cuerpo.child(suyo);
    }
    col()
        .key("lateral")
        .w_full()
        .h_full()
        .pb(10.0)
        .child(secciones("secciones", t!("Secciones"), &DE_ARRIBA))
        .child(cuerpo.pt(arriba))
        .child(
            el().w_full()
                .px(18.0)
                .pt(4.0)
                .pb(6.0)
                .child(super::piezas::linea(l)),
        )
        .child(
            col()
                .w_full()
                .px(8.0)
                .pb(2.0)
                .shrink()
                .min_h(l.k.text_size(FILA_JUSTA) + 2.0)
                .child(que_se_junta(l, super::biblioteca::lateral::papelera(s, l))),
        )
        .child(secciones("secciones-abajo", t!("Más secciones"), &DE_ABAJO))
        .child(equipo(s, l).px(18.0).pt(10.0))
}

/// Las últimas búsquedas, que se pueden quitar de una en una o todas.
fn recientes(s: &State, l: &Lienzo) -> El {
    if crate::candado::cerrado(s) {
        return grupo(l, t!("Recientes")).child(
            row().child(
                Button::new(t!("Ver con Touch ID"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut State| {
                        crate::candado::pedir(s, crate::candado::Para::Ver);
                    })
                    .build(&l.k)
                    .label(t!("Ver las búsquedas recientes con Touch ID"))
                    .key("abrir-recientes"),
            ),
        );
    }
    let cabecera = row()
        .key("cabecera-recientes")
        .w_full()
        .items_center()
        .child(titulo_de_grupo(l, t!("Recientes")).grow(1.0))
        .child(
            Button::new(t!("Vaciar"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(runtime::vaciar_recientes)
                .build(&l.k)
                .label(t!("Vaciar las búsquedas recientes"))
                .key("vaciar-recientes"),
        );
    col()
        .key(RECIENTES)
        .w_full()
        .gap(2.0)
        .child(cabecera)
        .children(
            s.preferencias
                .recientes
                .iter()
                .take(5)
                .map(|texto| por_turnos(quitable(l, texto.clone()), Turno::Aparta, de_una_vez(s))),
        )
}

/// Una reciente con su botón de quitarla, que se aclara al pasar por encima.
fn quitable(l: &Lienzo, texto: String) -> El {
    let quitar = IconButton::new(&icons::QUITAR)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .dice(tf!("Quitar «{texto}» de las recientes"));
    let fuera = texto.clone();
    row()
        .key(format!("fila-reciente-{texto}"))
        .w_full()
        .items_center()
        .on_secondary_press(menus::al_pulsar(Sobre::Reciente(texto.clone())))
        .hover_group()
        .child(reciente(l, texto).grow(1.0).flex_basis(0.0).min_w(0.0))
        .child(
            del_lateral(
                quitar
                    .on_press(move |s: &mut State| runtime::olvidar_reciente(s, &fuera))
                    .build(&l.k)
                    .key("quitar-reciente"),
            )
            .group_opacity(0.4, 1.0),
        )
}

fn titulo_de_grupo(l: &Lienzo, nombre: &'static str) -> El {
    text(nombre)
        .role("heading")
        .font(l.k.ty.text_small_medium)
        .color(l.tk.tinta_ventana())
        .px(10.0)
}

/// Lo que se desliza del lateral.
const LO_DEL_MEDIO: &str = "lateral-vivo";
const RECIENTES: &str = "Recientes";

/// El primer grupo cuyo título asoma sin que quepa entera ni su primera fila, y cuánto hay que bajarlo para que no asome:
/// un título solo, con algo casi borrado debajo, no dice nada. Al deslizar sale con lo suyo.
fn el_que_cae_en_el_corte(
    l: &Lienzo,
    arriba: f32,
    con_apartados: bool,
    grupos: &[(&'static str, El)],
) -> Option<(usize, f32)> {
    /// Lo de abajo se va apagando: hasta aquí todavía se lee.
    const SE_LEE: f32 = SE_APAGA * 0.5;
    let alto = |clave: &str| rune::memo::layout_size(clave).map(|[_, alto]| alto);
    let sitio = alto(LO_DEL_MEDIO)?;
    let mut baja = arriba;
    if con_apartados {
        baja += alto("bloque-biblioteca")? + ENTRE_GRUPOS;
    }
    let miden: Option<Vec<f32>> = grupos.iter().map(|(clave, _)| alto(clave)).collect();
    let miden = miden?;
    let todo = baja + miden.iter().sum::<f32>() + ENTRE_GRUPOS * (miden.len() as f32 - 1.0);
    if todo <= sitio {
        return None;
    }
    // El título con su hueco, y una fila.
    let lo_justo = l.k.text_size(18.0) + 6.0 + l.fila(30.0);
    for (i, mide) in miden.iter().enumerate() {
        if baja >= sitio {
            return None;
        }
        if baja + lo_justo.min(*mide) > sitio - SE_LEE {
            return Some((i, (sitio - baja - ENTRE_GRUPOS).max(0.0)));
        }
        baja += mide + ENTRE_GRUPOS;
    }
    None
}

fn grupo(l: &Lienzo, nombre: &'static str) -> El {
    col()
        .key(nombre)
        .w_full()
        .gap(2.0)
        .child(titulo_de_grupo(l, nombre).pb(4.0))
}

/// Fila de lista del lateral, pulsable.
pub(super) fn enlace(l: &Lienzo, clave: String, etiqueta: String) -> El {
    row()
        .key(clave)
        .role("button")
        .label(crate::idioma::dicho(etiqueta))
        .w_full()
        .min_h(l.fila(30.0))
        .px(10.0)
        .py(4.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .press_scale(0.98)
}

fn viva(l: &Lienzo, f: &Fila) -> El {
    let id = f.id.clone();
    let avance = tf!("{:.0} %", f.progreso);
    let mut partes = vec![if f.comprobando {
        tf!("Comprobando · {avance}")
    } else {
        avance
    }];
    partes.extend(f.velocidad.filter(|v| *v > 0).map(formato::velocidad));
    // La etiqueta lleva lo que se lee, para quien la pide por su nombre.
    let visto = format!("{} {}", f.titulo(), partes.join(" · "));
    enlace(l, format!("viva-{}", f.id), visto)
        .on_secondary_press(menus::al_pulsar(Sobre::Descarga(f.id.clone())))
        .on_press(move |s: &mut State| {
            s.pantalla = Pantalla::Descargas;
            runtime::mirar(s, Some(id.clone()));
        })
        .child(
            ProgressCircle::new((f.progreso / 100.0) as f32)
                .size(20.0)
                .thickness(2.5)
                .color(l.tk.accent)
                .track_color(l.tk.fill[3])
                .label(crate::idioma::dicho(tf!("Progreso de {}", f.titulo())))
                .build(&l.k),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(f.titulo())
                        .font(l.k.ty.text_small_medium)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(
                    dato(l, partes.join(" · "))
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta_ventana()),
                ),
        )
}

/// El nombre y, debajo, por qué no hay nada nuevo.
fn con_motivo(l: &Lienzo, nombre: &str, motivo: Option<&crate::motivo::Motivo>) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(nombre.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta_ventana())
                .truncate(),
        )
        .children(motivo.map(|m| {
            // Entero: un porqué cortado no explica nada.
            text(m.frase())
                .font(l.k.ty.text_small)
                .color(l.tk.tinta_ventana())
                .opacity(l.tk.velo(0.7))
                .wrap()
        }))
}

/// Alguien que se sigue: al pulsarlo se busca lo suyo; se deja de seguir desde su botón.
fn persona(s: &State, l: &Lienzo, p: &crate::personas::Persona) -> El {
    let motivo = s.motivos_seguido.get(&p.id);
    let dicho = motivo.map_or_else(
        || format!("{}, {}", p.nombre, crate::personas::dato_dicho(&p.dato)),
        |m| format!("{}. {}", p.nombre, m.frase()),
    );
    let id = p.id.clone();
    let suya = p.id.clone();
    row()
        .key(format!("persona-{}", p.id))
        .w_full()
        .items_center()
        .on_secondary_press(menus::al_pulsar(Sobre::Seguido(p.id.clone())))
        .child(
            enlace(l, format!("buscar-{}", p.id), dicho)
                .grow(1.0)
                .min_w(0.0)
                .on_press(move |s: &mut State| crate::personas::ir_a_lo_suyo(s, &suya))
                .child(icon(icono_de_seguido(&p.id), 16.0).color(l.tk.tinta_ventana()))
                .child(con_motivo(l, &p.nombre, motivo)),
        )
        .child(if crate::personas::se_baja_solo(&p.id) {
            opciones_de_seguido(l, p)
        } else {
            del_lateral(
                IconButton::new(&icons::QUITAR)
                    .variant(IconButtonVariant::GhostMuted)
                    .control_size(ControlSize::Small)
                    .dice(tf!("Dejar de seguir a {}", p.nombre))
                    .on_press(move |s: &mut State| crate::personas::dejar(s, &id))
                    .build(&l.k)
                    .key("dejar"),
            )
        })
}

/// Lo que se puede hacer con un canal, una lista o una búsqueda: bajar solo lo suyo o dejarlo.
fn opciones_de_seguido(l: &Lienzo, p: &crate::personas::Persona) -> El {
    let id = p.id.clone();
    let clave = format!("opciones-{}", p.id);
    let ancla = clave.clone();
    del_lateral(
        IconButton::new(&icons::MAS_OPCIONES)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .dice(tf!("Opciones de {}", p.nombre))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                menus::abrir(s, Sobre::Seguido(id.clone()), ancla.clone(), tx);
            })
            .build(&l.k)
            .key(clave),
    )
}

pub(crate) fn icono_de_seguido(id: &str) -> &'static rune::Icon {
    match Seguido::leer(id) {
        Some(Seguido::Busqueda { .. }) => &icons::LUPA,
        Some(Seguido::Pelicula { .. }) => &icons::PELICULA,
        Some(_) => &icons::CANAL,
        None if crate::personas::se_baja_solo(id) => &icons::CANAL,
        None => &icons::PERSONA,
    }
}

fn seguir_a_alguien(l: &Lienzo) -> El {
    enlace(
        l,
        "seguir-a-alguien".to_owned(),
        t!("Seguir a alguien").to_owned(),
    )
    .on_press(crate::personas::abrir)
    .child(icon(&icons::MAS, 16.0).color(l.tk.tinta_ventana()))
    .child(
        text(t!("Seguir a alguien"))
            .font(l.k.ty.ui)
            .color(l.tk.tinta_ventana())
            .truncate()
            .grow(1.0),
    )
}

fn reciente(l: &Lienzo, texto: String) -> El {
    let buscar = texto.clone();
    enlace(l, format!("reciente-{texto}"), tf!("Buscar {texto}"))
        .on_press(move |s: &mut State| runtime::buscar_texto(s, &buscar))
        .child(icon(&icons::RELOJ, 16.0).color(l.tk.tinta_ventana()))
        .child(
            text(texto)
                .font(l.k.ty.ui)
                .color(l.tk.tinta_ventana())
                .truncate()
                .grow(1.0),
        )
}

textos! { /// Línea pulsable del pie.
/// Qué hace el modo tranquilo, para quien aún no lo ha pulsado.
pub(super) const TRANQUILO: &str =
    t!("Descarga y comparte despacio, para dejar la conexión libre a lo demás"); }

fn linea_pie(
    l: &Lienzo,
    clave: &'static str,
    icono: &'static rune::Icon,
    color: rune::Color,
    texto: String,
) -> El {
    let escrito = dato(l, texto.clone());
    linea_pie_con(l, clave, icono, color, texto, escrito)
}

/// La misma línea, con lo escrito ya hecho.
fn linea_pie_con(
    l: &Lienzo,
    clave: &'static str,
    icono: &'static rune::Icon,
    color: rune::Color,
    dicho: String,
    escrito: El,
) -> El {
    row()
        .key(clave)
        .role("button")
        .label(crate::idioma::dicho(dicho))
        .w_full()
        .min_h(l.k.text_size(24.0))
        .gap(8.0)
        .items_center()
        .press_scale(0.98)
        .child(icon(icono, 16.0).color(color))
        .child(escrito.color(l.tk.tinta_ventana()).grow(1.0))
}

/// Lo que la app está instalando ahora, con su avance y lo que se descarga, si se sabe.
fn preparando(s: &State) -> Option<(&'static str, f32, Option<u64>)> {
    [
        (Componente::Amule, "eD2k"),
        (Componente::Antivirus, t!("el antivirus")),
        (Componente::Firmas, t!("la lista de virus")),
        (Componente::Reproductor, t!("el reproductor")),
        (Componente::Extractor, t!("lo necesario para vídeos")),
        (Componente::Javascript, t!("lo necesario para vídeos")),
        (Componente::Conversor, t!("lo necesario para vídeos")),
        (Componente::Medidor, t!("lo necesario para vídeos")),
        (Componente::Galerias, t!("lo necesario para imágenes")),
        (Componente::Manos, t!("el manejo de otras apps")),
        (Componente::Ojos, t!("lo que lee las webs")),
        (Componente::Apuntes, t!("los apuntes de Undine")),
        (Componente::I2p, t!("el router de I2P")),
    ]
    .into_iter()
    .find_map(|(c, nombre)| match s.componentes.get(&c) {
        Some(EstadoComponente::Preparando { progreso, .. }) => {
            let cuanto = s.entorno.componentes().map(|g| g.lo_que_baja(c));
            Some((nombre, *progreso, cuanto.filter(|b| *b > 0)))
        }
        _ => None,
    })
}

/// Lo que le pasa, entero y en el idioma de la app: el motor dice quién en español y el porqué ya traducido.
pub(super) fn entera(averia: &Averia) -> String {
    match averia
        .que
        .strip_prefix("No va ")
        .and_then(|r| r.split_once(": "))
    {
        Some((quien, motivo)) => tf!("No va {}: {motivo}", undaload_idioma::frase(quien)),
        None => averia.que.clone(),
    }
}

/// Lo que le pasa, en pocas palabras: el detalle está donde lleva al pulsarlo.
fn en_corto(averia: &Averia) -> String {
    let programa = matches!(averia.accion, Some(Arreglo::RepararComponente(_)))
        .then(|| averia.que.strip_prefix("No va ")?.split_once(": "))
        .flatten();
    match programa {
        Some((quien, _)) => tf!(
            "{} no arranca",
            formato::mayuscula(&undaload_idioma::frase(quien))
        ),
        None => averia.que.clone(),
    }
}

/// La que se enseña siempre a la vista. La del antivirus, solo si hay algo suyo que analizar: a quien está charlando o buscando no
/// le quita nada, y en Ajustes está siempre.
fn la_que_toca(s: &State) -> Option<&Averia> {
    use undaload_engines::componentes::Componente::{Antivirus, Firmas};
    let del_antivirus = |a: &&Averia| {
        matches!(
            a.accion,
            Some(Arreglo::RepararComponente(Antivirus | Firmas))
        )
    };
    let otra = s.averias.iter().find(|a| !del_antivirus(a));
    otra.or_else(|| s.averias.first().filter(|_| hay_que_analizar(s)))
}

/// ¿Hay algo que está llegando, o que ha llegado y no se ha podido mirar entero?
fn hay_que_analizar(s: &State) -> bool {
    use crate::state::Verificacion;
    s.filas_hechas().iter().any(|f| {
        let mirada = matches!(
            s.verificaciones.get(&f.id),
            Some(Verificacion::Hecha(r)) if !r.parcial && r.sin_analizar.is_empty()
        );
        !mirada && !s.propias.contains(&f.id)
    })
}

/// Pie del lateral: disco y conexión, lo único técnico que conviene tener a la vista.
fn equipo(s: &State, l: &Lienzo) -> El {
    // Crece hacia arriba: todas sus líneas se mueven a la vez que él.
    let turno = |pieza: El| por_turnos(pieza, Turno::Aupa, de_una_vez(s));
    let mut pie = col()
        .key("equipo")
        .w_full()
        .px(10.0)
        .gap(6.0)
        .on_secondary_press(menus::al_pulsar(Sobre::Conexion));
    if let Some(averia) = la_que_toca(s) {
        pie = pie.child(turno(
            row()
                .key("averia")
                .role("button")
                .label(crate::idioma::dicho(entera(averia)))
                .w_full()
                .min_h(l.k.text_size(24.0))
                .gap(8.0)
                .items_start()
                .press_scale(0.98)
                .on_press(ajustes::abrir_lo_averiado)
                .child(icon(&icons::ALERTA, 16.0).color(l.tk.warn).mt(1.0))
                .child(
                    text(en_corto(averia))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta_ventana())
                        .wrap()
                        .max_lines(3)
                        .min_w(0.0)
                        .grow(1.0),
                ),
        ));
    }
    let errores = s.errores_por_leer();
    if errores > 0 {
        pie = pie.child(turno(
            linea_pie(
                l,
                "errores",
                &icons::ALERTA,
                l.tk.warn,
                tf!("{} por leer", crate::errores::cuantos(errores)),
            )
            .on_press(State::ver_errores),
        ));
    }
    if let Some((nombre, progreso, cuanto)) = preparando(s) {
        let va = progreso * 100.0;
        let dicho = match cuanto {
            Some(bytes) => tf!(
                "Preparando {nombre}, {:.0} % de {}",
                va,
                formato::tamano(bytes)
            ),
            None => tf!("Preparando {nombre}, {:.0} %", va),
        };
        pie = pie.child(turno(
            row()
                .key("preparando")
                .w_full()
                .min_h(l.k.text_size(24.0))
                .gap(8.0)
                .items_center()
                .child(olita(l))
                .child(
                    dato(l, dicho)
                        .color(l.tk.tinta_ventana())
                        .max_lines(3)
                        .min_w(0.0)
                        .grow(1.0),
                ),
        ));
    }
    // Quién lo ha puesto despacio, y cómo se quita.
    let (color, texto) = match (s.tranquilo, s.por_horario) {
        (true, _) => (l.tk.accent, t!("Tranquilo, lo pusiste tú")),
        (false, true) => (l.tk.accent, t!("Tranquilo por el horario")),
        (false, false) => (l.tk.tinta_ventana(), t!("Modo tranquilo")),
    };
    let fila = linea_pie(
        l,
        "tranquilo",
        if s.tranquilo || s.por_horario {
            &icons::lleno::TRANQUILO
        } else {
            &icons::TRANQUILO
        },
        color,
        texto.to_owned(),
    )
    .help(crate::idioma::dicho(
        match s.tope_tranquilo.filter(|_| s.tranquilo) {
            Some(tope) => {
                let tope = crate::formato::tope(u64::from(tope.get()));
                let como =
                    runtime::para_pararlo_todo(s).map_or_else(String::new, |c| format!(". {c}"));
                tf!("Entre todas bajan como mucho a {tope}{como}")
            }
            None => (*TRANQUILO).to_owned(),
        },
    ));
    pie = pie.child(turno(if s.por_horario && !s.tranquilo {
        fila.label(crate::idioma::dicho(tf!("{texto}. Ver cómo quitarlo")))
            .on_press(crate::conexion::explicar)
    } else if s.tranquilo {
        fila.label(crate::idioma::dicho(tf!("{texto}. Pulsa para quitarlo")))
            .on_press(runtime::alternar_tranquilo)
    } else {
        fila.on_press(runtime::alternar_tranquilo)
    }));
    if s.preferencias.privada {
        let puesta = matches!(s.tor, EstadoTor::Lista);
        let (color, texto) = match &s.tor {
            _ if crate::si_tor_falla::por_la_normal(s) => {
                (l.tk.warn, t!("Sin Tor: por tu conexión").to_owned())
            }
            // Lo mismo que dicen el aviso y el navegador.
            _ if matches!(s.via, Via::Avisando | Via::Esperando) => {
                (l.tk.warn, t!("Tor no responde").to_owned())
            }
            EstadoTor::Lista => (l.tk.ok, t!("Búsqueda privada").to_owned()),
            EstadoTor::Conectando(p) => (l.tk.accent, tf!("Conectando con Tor, {p} %")),
            EstadoTor::Volviendo => (l.tk.accent, t!("Reconectando en privado").to_owned()),
            EstadoTor::Fallo(_) | EstadoTor::Apagada => {
                (l.tk.warn, t!("Tor no responde").to_owned())
            }
        };
        // Con la letra grande o el lateral estrecho no cabe, y otro renglón movería todo el pie: entera, al señalarla.
        let escrito = dato(l, texto.clone())
            .help_when_truncated(crate::idioma::dicho(undaload_idioma::frase(&texto)));
        let linea = linea_pie_con(
            l,
            "privada",
            if puesta {
                &icons::lleno::PRIVADA
            } else {
                &icons::PRIVADA
            },
            color,
            texto,
            escrito,
        );
        // Con Ajustes delante, su interruptor también se llama «Búsqueda privada».
        let linea = if puesta && s.via == Via::Tor {
            linea.label(crate::idioma::dicho(
                t!("Búsqueda privada. Abrirla en Ajustes").to_owned(),
            ))
        } else {
            linea
        };
        pie = pie.child(turno(linea.on_press(ajustes::abrir_la_privada)));
    }
    if !crate::percances::sin_abrirlos(s) {
        let conexion = crate::conexion::de(s);
        let color = match conexion.gravedad {
            crate::conexion::Gravedad::Bien => l.tk.ok,
            crate::conexion::Gravedad::Aviso => l.tk.warn,
            crate::conexion::Gravedad::Normal => l.tk.tinta_ventana(),
        };
        pie = pie.child(turno(
            row()
                .key("conexion")
                .role("button")
                .label(crate::idioma::dicho(tf!("{}. Ver por qué", conexion.texto)))
                .w_full()
                .min_h(l.k.text_size(24.0))
                .gap(8.0)
                .items_center()
                .press_scale(0.98)
                .on_press(crate::conexion::explicar)
                .child(icon(&icons::RED, 16.0).color(color))
                // Dos partes que van distinto no caben en un renglón, y cortada la segunda no se sabría cómo está.
                .child(
                    col().grow(1.0).min_w(0.0).children(
                        crate::conexion::renglones(conexion.texto)
                            .into_iter()
                            .map(|r| dato(l, r).color(l.tk.tinta_ventana())),
                    ),
                ),
        ));
    }
    if let Some((libre, total)) = s.disco.filter(|(_, total)| *total > 0) {
        let usado = 1.0 - libre as f32 / total as f32;
        let color = if libre < 20 << 30 {
            l.tk.warn
        } else {
            l.tk.accent
        };
        pie = pie.child(turno(
            col()
                .key("disco")
                .role("button")
                .w_full()
                .gap(6.0)
                .press_scale(0.98)
                .on_press(crate::sitio::hacer)
                .on_secondary_press(menus::al_pulsar(Sobre::Disco))
                .label(crate::idioma::dicho(tf!(
                    "{} libres en el disco. Hacer sitio",
                    formato::tamano(libre)
                )))
                .child(
                    el().w_full().h(4.0).radius(2.0).fill(l.tk.fill[3]).child(
                        el().h(4.0)
                            .w_frac(usado.clamp(0.02, 1.0))
                            .radius(2.0)
                            .fill(color),
                    ),
                )
                .child(
                    dato(l, tf!("{} libres", formato::tamano(libre))).color(l.tk.tinta_ventana()),
                ),
        ));
    }
    pie
}

/// ¿Se ve el muelle? Con algo bajando, menos en Descargas, donde sobra.
pub fn hay_muelle(s: &State) -> bool {
    s.pantalla != Pantalla::Descargas && s.activas() > 0
}

/// Muelle: lo que baja, siempre a mano, como el reproductor de una app de música.
pub fn muelle(s: &State, l: &Lienzo) -> Option<El> {
    if !hay_muelle(s) {
        return None;
    }
    let l = &l.en_vidrio();
    let filas = s.filas_hechas();
    let bajando: Vec<&Fila> = filas
        .iter()
        .filter(|f| f.viva && f.estado == EstadoDescarga::Descargando)
        .collect();
    // Lo que se está comprobando no lleva nada bajado que sumar.
    let midiendo: Vec<&&Fila> = bajando.iter().filter(|f| !f.comprobando).collect();
    let (hechos, total) = midiendo.iter().fold((0.0, 0.0), |(h, t), f| {
        let tamano = f.tamano.unwrap_or(0) as f64;
        (h + tamano * f.progreso / 100.0, t + tamano)
    });
    let fraccion = if total > 0.0 {
        (hechos / total) as f32
    } else {
        0.0
    };
    let titulo = match bajando.first() {
        // Todavía se está dando de alta: puede ser un torrent o un programa de su autor.
        None => s.altas.iter().find(|(_, a)| a.fallo.is_none()).map_or_else(
            || t!("Preparando la descarga").to_owned(),
            |(clave, a)| crate::candado::titulo_del_alta(s, clave, a),
        ),
        Some(primera) => crate::candado::titulo(s, primera),
    };
    // Las que aún se están dando de alta también van en marcha, como cuenta el lateral.
    let otras = s.activas().saturating_sub(1);
    // Con varias, las cifras son del conjunto y no de la que se nombra.
    let conjunto = if otras > 0 { t!(" en total") } else { "" };
    let quedan = midiendo.iter().filter_map(|f| f.restante).max();
    let detalle = match quedan {
        _ if bajando.is_empty() => t!("Preparando la descarga").to_owned(),
        _ if midiendo.is_empty() => t!("Comprobando lo que ya hay en el disco").to_owned(),
        Some(q) => tf!(
            "{:.0} %{conjunto} · {}",
            fraccion * 100.0,
            // En estrecho no cabe la frase entera y lo que falta es lo que no se puede perder.
            if l.compacto {
                formato::duracion(q)
            } else {
                tf!("quedan {}", formato::duracion(q))
            }
        ),
        None => tf!("{:.0} %{conjunto}", fraccion * 100.0),
    };
    // La etiqueta lleva lo que se lee, para quien lo pide por su nombre.
    let mas = if otras > 0 {
        tf!(" y {otras} más")
    } else {
        String::new()
    };
    let visto = format!("{titulo}{mas} {detalle} {}", s.velocidad_dicha());
    let ids: Vec<String> = bajando.iter().map(|f| f.id.clone()).collect();
    let aire = if l.compacto { 12.0 } else { 18.0 };
    // En estrecho el texto se queda con lo que sobre; lo demás no puede salirse.
    let texto = if l.compacto {
        col().grow(1.0).flex_basis(0.0).min_w(0.0)
    } else {
        col().w(230.0)
    };
    let mut fila = row()
        .w_full()
        .h_full()
        .px(aire)
        .gap(aire)
        .items_center()
        // Con el tanto por ciento delante, la olita no diría nada más.
        .children((total <= 0.0).then(|| olita(l)))
        .child(
            texto
                .gap(2.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(
                            text(titulo)
                                .font(l.k.ty.ui_medium)
                                .color(l.tk.tinta[0])
                                .shrink()
                                .truncate(),
                        )
                        // Fuera del nombre: al recortarlo no se pierde cuántas más van.
                        .children((otras > 0).then(|| {
                            text(tf!("y {otras} más"))
                                .font(l.k.ty.ui_medium)
                                .color(l.tk.tinta[1])
                        })),
                )
                .child(
                    dato(l, detalle)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[1]),
                ),
        );
    if !l.compacto {
        fila = fila.child(progreso_tramado(s, l, fraccion, 14.0).grow(1.0));
    }
    // En estrecho no queda sitio al lado: va en su borde de abajo.
    let abajo = (l.compacto && total > 0.0).then(|| {
        progreso_tramado(s, l, fraccion, 8.0)
            .pin(Some(18.0), None, Some(18.0), Some(5.0))
            .inert()
    });
    fila = fila
        .child(
            text(s.velocidad_dicha())
                .font(l.k.text(TextStyle::new(15.0, 450.0)))
                .font_features([(*b"tnum", 1)])
                .color(l.tk.accent)
                .align(Align::End)
                .w(86.0),
        )
        .children((!ids.is_empty()).then(|| {
            IconButton::new(&icons::PAUSAR)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(rune_kit::ControlSize::Large)
                .dice(t!("Pausar lo que se está descargando"))
                .on_press(move |s: &mut State| {
                    for id in &ids {
                        runtime::ordenar(s, Orden::Pausar, id);
                    }
                })
                .build(&l.k)
                .key("pausar-todo")
        }));
    Some(
        cristal(l, el().w_full().h(l.k.text_size(MUELLE)))
            .key("muelle")
            .role("button")
            .label(crate::idioma::dicho(tf!("{visto}. Ver las descargas")))
            .motion_snaps()
            .press_scale(0.995)
            .on_press(|s: &mut State| s.ir_a(Pantalla::Descargas))
            .child(fila.pb(if abajo.is_some() { 9.0 } else { 0.0 }))
            .children(abajo),
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use undaload_engines::componentes::Componente;

    /// Charlando o buscando, que no vaya el antivirus no le quita nada a nadie; con una descarga delante, sí.
    #[test]
    fn el_antivirus_se_avisa_cuando_hay_que_analizar() {
        let averia = |que: &str, accion| Averia {
            que: que.to_owned(),
            arreglada: false,
            accion: Some(accion),
        };
        let suya = averia(
            "No va el antivirus: macOS no le ha dejado arrancar",
            Arreglo::RepararComponente(Componente::Antivirus),
        );
        let mut s = State {
            averias: vec![suya.clone()],
            ..State::default()
        };
        assert_eq!(la_que_toca(&s), None);
        // Lo demás se dice siempre, y antes.
        let otra = averia("eD2k se ha parado", Arreglo::RelanzarAmuled);
        s.averias.push(otra.clone());
        assert_eq!(la_que_toca(&s), Some(&otra));

        let mut s = State::default();
        let mut escenas = crate::escenas::ESCENAS.iter();
        let (_, montar) = escenas
            .find(|(n, _)| *n == "cola-larga")
            .expect("la escena");
        montar(&mut s);
        s.averias = vec![suya.clone()];
        assert_eq!(la_que_toca(&s), Some(&suya));
        let ids: Vec<String> = s.filas().into_iter().map(|f| f.id).collect();
        for id in ids {
            let limpia = undaload_engines::verificacion::Resumen::default();
            s.verificaciones
                .insert(id, crate::state::Verificacion::Hecha(limpia));
        }
        assert_eq!(la_que_toca(&s), None, "ya está todo mirado");
    }
}
