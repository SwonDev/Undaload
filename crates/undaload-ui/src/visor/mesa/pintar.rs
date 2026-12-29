//! Cómo se ve la mesa y cómo contesta al ratón, al trackpad y a los pellizcos.

use std::f32::consts::FRAC_PI_2;
use std::sync::LazyLock;

use crate::idioma::text;
use rune::{
    Color, ColorMatrix, Drag, El, ElementShader, GesturePhase, ImageFilter, MagnifyEvent, Phase,
    Pixels, ShaderSpec, ShaderUniforms, SurfaceFit, Tx, WheelEvent, col, el,
};

use super::super::hojear::{self, Marco, Parte, cuando};
use super::super::{Pase, Visor, sin_despertar};
use super::{ENTRE_PAGINAS, Mesa, Puesto, Tablero, en_el_tablero};
use crate::icons;
use crate::state::State;
use crate::vista::trama::{Agua, tramado_quieto};
use crate::vista::{Lienzo, Mar, Oceano, bajo_la_hoja, marea_en, olita};

/// A partir de cuántas veces su tamaño se ven los puntos de una foto uno a uno.
const PUNTO_A_PUNTO: f32 = 4.0;
/// Lo que hay que mover los dedos para pasar cuando no arrastran nada: de viñeta en viñeta.
const UN_SALTO: f32 = 60.0;
/// Lado del cristal de la lupa, y veces que amplía.
pub(super) const LUPA: f32 = 260.0;
pub(super) const AUMENTO: f32 = 2.4;
/// Casi negro, como el fondo de los visores.
fn fondo() -> Color {
    Color::srgb_u8(7, 10, 12)
}
/// Lo que se puede mover el ratón y seguir siendo una pulsación.
const QUIETO: f32 = 4.0;
/// Lo que se acerca de un toque doble.
const DE_UN_TOQUE: f32 = 2.5;
/// Lado de un cuadro del damero que se ve por lo transparente.
const DAMERO: f32 = 8.0;

/// Un visor que tiene una mesa.
pub(in crate::visor) trait Gestos: Visor {
    fn mesa(&mut self) -> &mut Mesa;

    /// Se recorre de arriba abajo, sin páginas.
    fn corrida(&self) -> bool {
        false
    }

    /// Va a saltos: los dedos no arrastran la página, dicen hacia dónde.
    fn a_saltos(&self) -> bool {
        false
    }

    /// Pasa a lo siguiente (1) o a lo anterior (-1). Dice si lo había.
    fn pasar(&mut self, s: &mut State, pase: &mut Pase, hacia: i32, tx: &mut Tx) -> bool;

    /// Se ha pulsado en ese punto de la ventana, sin arrastrar, tantas veces seguidas.
    fn pulsar(&mut self, s: &mut State, pase: &mut Pase, donde: [f32; 2], veces: u32, tx: &mut Tx);
}

/// Lo que se le hace al color y al grano de lo que se mira.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Filtro {
    pub color: ColorMatrix,
    /// De -1 a 1: junta los puntos de la trama o perfila la línea.
    pub nitidez: f32,
    /// El papel amarillento o gris de un escaneo, blanco; y la tinta, negra.
    pub limpio: bool,
}

/// Brillo, contraste, calidez, noche, nitidez y limpieza.
pub(crate) static LUZ: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("luz.wgsl")));

/// Lo que pone en una hoja: cuál es, y cada texto con su sitio.
pub(in crate::visor) type Leidos = (usize, Vec<(String, [f32; 4])>);

/// Lo que se añade a las hojas.
#[derive(Default)]
pub(in crate::visor) struct Extras {
    /// Las páginas van una al lado de otra mientras la cámara pasa de una a la siguiente.
    pub en_fila: bool,
    /// Lo que se ha leído en cada hoja, para quien no la ve: qué pone y dónde, de cero a uno.
    pub textos: Vec<Leidos>,
    /// Dos páginas juntas son un libro abierto: se ve el doblez.
    pub lomo: bool,
    /// Color del canto de lo enfocado.
    pub canto: Option<Color>,
}

/// Cómo se llama cada hoja, y el agua de la app, para la que no se pueda leer.
pub(in crate::visor) struct Rotulos<'a> {
    nombre: &'a dyn Fn(usize) -> String,
    oceano: &'a Oceano,
}

impl<'a> Rotulos<'a> {
    pub fn nuevos(s: &'a State, nombre: &'a dyn Fn(usize) -> String) -> Self {
        Self {
            nombre,
            oceano: &s.oceano,
        }
    }
}

/// La mesa entera, que ocupa la ventana.
pub(in crate::visor) fn pintar<V: Gestos>(
    m: &Mesa,
    l: &Lienzo,
    extras: &Extras,
    rotulos: &Rotulos<'_>,
) -> El {
    m.ventana.set([l.ancho, l.alto]);
    m.pintado_en.set(m.camara.visible()[1]);
    m.de_camino.set(m.camara.se_mueve());
    let ahora = m.ahora();
    let ventana = [l.ancho, l.alto];
    let pinta = |cual: i32, parte: Parte| {
        let t = &m.tableros[(cual + 1) as usize];
        if t.puestos.is_empty() && cual != 0 {
            return None;
        }
        // La que se lee primero está a la izquierda, salvo en un manga.
        let suya = match (parte, m.al_reves) {
            (Parte::Entera, _) => None,
            (Parte::Primera, false) | (Parte::Segunda, true) => Some(0),
            _ => Some(1),
        };
        let mut hojas = tablero(m, l, t, suya, rotulos, cual == 0);
        if extras.lomo && t.puestos.len() == 2 {
            hojas = hojas.child(lomo(t.puestos[0].donde[2], t.mide[1], suya));
        }
        let hoja = el().absolute(0.0, 0.0).size(l.ancho, l.alto);
        Some(if cual == 0 {
            if extras.en_fila && m.camara.se_mueve() && m.hojeo.lejos() == 0.0 {
                hojas = hojas.children(en_fila(m, l, rotulos));
            }
            if m.foco.puesto() {
                hojas = hojas.children(a_oscuras(m, extras.canto));
            }
            hojas = hojas.children(leido(t, &extras.textos));
            hoja.key("hojas").child(
                hojas
                    .absolute(0.0, 0.0)
                    .origin(0.0, 0.0)
                    .live_offset(&m.camara.sitio)
                    .live_scale(&m.camara.escala),
            )
        } else {
            hoja.key(if cual < 0 {
                "hojas-antes"
            } else {
                "hojas-despues"
            })
            .child(hojas.absolute(
                (l.ancho - t.mide[0]) / 2.0,
                ((l.alto - t.mide[1]) / 2.0).max(0.0),
            ))
        })
    };
    let marco = Marco {
        ventana,
        desde: (l.ancho - ahora.mide[0]) / 2.0,
        ancho: ahora.mide[0],
        doble: m.en_doble(),
        papel: Color::srgb_u8(236, 234, 228),
        oscuro: false,
    };
    let mut mesa = el()
        .key("mesa")
        .w_full()
        .h_full()
        .clip_rounded(0.0)
        .children(hojear::capas(&m.hojeo, m.como_pasa(), &marco, &pinta));
    if let Some((otra, raya)) = &m.encima {
        let x = l.ancho * raya;
        let hojas = tablero(m, l, otra, None, rotulos, true)
            .absolute(0.0, 0.0)
            .origin(0.0, 0.0)
            .live_offset(&m.camara.sitio)
            .live_scale(&m.camara.escala);
        // Tapa lo de debajo aunque la foto no llene su sitio.
        mesa = mesa.child(
            el().key("encima")
                .absolute(x, 0.0)
                .size((l.ancho - x).max(0.0), l.alto)
                .clip_rounded(0.0)
                .inert()
                .fill(fondo())
                .child(el().absolute(-x, 0.0).size(l.ancho, l.alto).child(hojas)),
        );
    }
    if m.lupa {
        mesa = mesa.child(lupa(m, l, rotulos));
    }
    if let Some(filtro) = m.filtro {
        // `El::color_matrix` no alcanza a las superficies, que es lo que son las páginas.
        let [r, g, b, _] = filtro.color.to_rows();
        let suyos = [r, g, b]
            .into_iter()
            .flatten()
            .chain([filtro.nitidez, f32::from(u8::from(filtro.limpio))]);
        mesa = mesa.shader(
            ElementShader::new(&*LUZ)
                .uniforms(suyos.fold(ShaderUniforms::new(), |todo, x| todo.f32(x))),
        );
    }
    if m.lupa {
        mesa = mesa.on_pointer_move_local(|s: &mut State, p, tx: &mut Tx| {
            sin_despertar::<V>(s, tx, |v, _, _, _| v.mesa().mover_lupa([p.x, p.y]));
            tx.live_only();
        });
    }
    mesa.on_wheel(|s: &mut State, ev: WheelEvent, tx: &mut Tx| {
        a_mano::<V>(s, tx, |v, s, pase, tx| rueda(v, s, pase, ev, tx));
        true
    })
    .on_magnify(|s: &mut State, ev: MagnifyEvent, tx: &mut Tx| {
        a_mano::<V>(s, tx, |v, _, _, _| {
            let m = v.mesa();
            m.sin_paso();
            m.acercar((1.0 + ev.delta).max(0.2), Some([ev.x, ev.y]), true);
        });
        true
    })
    .on_smart_magnify(|s: &mut State, x, y, tx: &mut Tx| {
        a_mano::<V>(s, tx, |v, s, _, _| de_un_toque(v.mesa(), s, [x, y]));
        true
    })
    .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
        let (fase, donde, veces) = (d.phase, [d.x, d.y], d.clicks);
        let [antes_x, antes_y] = d.data_xy();
        let (dx, dy) = (d.dx - antes_x, d.dy - antes_y);
        a_mano::<V>(s, tx, |v, s, pase, tx| match fase {
            Phase::Down => {}
            Phase::Move if v.a_saltos() => {}
            Phase::Move => {
                if d.dx.hypot(d.dy) > QUIETO {
                    coger(v);
                }
                arrastrar(v, dx, dy, tx.clock());
            }
            Phase::Up if d.dx.hypot(d.dy) <= QUIETO && !d.cancelled() => {
                v.mesa().sin_paso();
                v.pulsar(s, pase, donde, veces, tx);
            }
            Phase::Up if v.a_saltos() => {
                if d.dx.abs() > UN_SALTO && !d.cancelled() {
                    let hacia = if (d.dx < 0.0) == v.mesa().al_reves {
                        -1
                    } else {
                        1
                    };
                    v.pasar(s, pase, hacia, tx);
                }
            }
            Phase::Up if d.cancelled() => v.mesa().hojeo.dejar(),
            Phase::Up => soltar(v, s, pase, d.velocity(), tx),
        });
        d.set_data_xy([d.dx, d.dy]);
    })
}

/// Trabaja con el visor sin enseñar los controles: pasar páginas a mano no los despierta.
fn a_mano<V: Gestos>(
    s: &mut State,
    tx: &mut Tx,
    hacer: impl FnOnce(&mut V, &mut State, &mut Pase, &mut Tx),
) {
    sin_despertar::<V>(s, tx, hacer);
    // Lo que cambia se ve sin volver a montar nada; si hace falta, lo dice la siguiente vuelta.
    tx.instant();
    tx.request_poll();
}

/// Hay algo que no se ve: moverse lo enseña.
fn se_sale(m: &Mesa) -> [bool; 2] {
    let ([_, _, vw, vh], [w, h]) = (m.visible(), m.ahora().mide);
    [w > vw + 1.0, h > vh + 1.0]
}

fn rueda<V: Gestos>(v: &mut V, s: &mut State, pase: &mut Pase, ev: WheelEvent, tx: &mut Tx) {
    let (dx, dy) = (ev.dx, ev.dy);
    if ev.mods.cmd {
        v.mesa()
            .acercar((dy * 0.01).exp(), Some([ev.x, ev.y]), ev.precise);
        return;
    }
    let quieto = s.oceano.quieto.get();
    if v.a_saltos() {
        a_saltos(v, s, pase, ev, tx);
        return;
    }
    if se_recorre(v) {
        // Una rueda de muescas va a saltos: un muelle los une.
        v.mesa().mover(dx, dy, ev.precise || quieto);
        return;
    }
    if !ev.precise {
        // Cabe entera: cada muesca es una página.
        if ev.phase == GesturePhase::Moved && dy.abs() + dx.abs() > 0.5 {
            let hacia = if dy + dx < 0.0 { 1 } else { -1 };
            v.pasar(s, pase, hacia, tx);
        }
        return;
    }
    if ev.momentum {
        return;
    }
    let m = v.mesa();
    match ev.phase {
        GesturePhase::Began => m.hojeo.coger(),
        // Hay ruedas finas que no dicen cuándo empiezan ni cuándo acaban.
        GesturePhase::Moved if !m.hojeo.cogida() => a_saltos(v, s, pase, ev, tx),
        GesturePhase::Moved => {
            if dx.abs() > dy.abs() * 0.8 || m.hojeo.lejos() != 0.0 {
                arrastrar(v, dx, 0.0, cuando(&ev, tx));
            }
        }
        GesturePhase::Ended if ev.cancelled => m.hojeo.dejar(),
        GesturePhase::Ended => {
            let hacia = m.hojeo.soltar(cuando(&ev, tx));
            pasar_si(v, s, pase, hacia, tx);
        }
    }
}

/// Los dedos dicen hacia dónde y no arrastran nada: una vez por gesto.
fn a_saltos<V: Gestos>(v: &mut V, s: &mut State, pase: &mut Pase, ev: WheelEvent, tx: &mut Tx) {
    if ev.momentum {
        return;
    }
    let va = if ev.dx.abs() > ev.dy.abs() {
        ev.dx
    } else {
        ev.dy
    };
    let m = v.mesa();
    if ev.phase != GesturePhase::Moved || m.rueda * va < 0.0 {
        (m.rueda, m.ha_pasado) = (0.0, false);
    }
    m.rueda += va;
    if ev.precise && m.rueda.abs() < UN_SALTO * if m.ha_pasado { 5.0 } else { 1.0 } || va == 0.0 {
        return;
    }
    // De lado, en un manga, adelante es al revés; de arriba abajo, no.
    let de_lado = ev.dx.abs() > ev.dy.abs() && m.al_reves;
    let hacia = if (m.rueda < 0.0) == de_lado { -1 } else { 1 };
    (m.rueda, m.ha_pasado) = (0.0, true);
    v.pasar(s, pase, hacia, tx);
}

/// Lo que hay no cabe, o no tiene páginas: los dedos lo recorren.
fn se_recorre<V: Gestos>(v: &mut V) -> bool {
    let corrida = v.corrida();
    let m = v.mesa();
    let [de_lado, de_alto] = se_sale(m);
    (corrida || de_lado || de_alto) && m.hojeo.lejos() == 0.0
}

fn coger<V: Gestos>(v: &mut V) {
    if !se_recorre(v) && !v.mesa().hojeo.cogida() {
        v.mesa().hojeo.coger();
    }
}

fn arrastrar<V: Gestos>(v: &mut V, dx: f32, dy: f32, ahora: f64) {
    if se_recorre(v) {
        v.mesa().mover(dx, dy, true);
        return;
    }
    let m = v.mesa();
    if m.hojeo.cogida() {
        let tableros = &m.tableros;
        m.hojeo.arrastrar(dx, ahora, |hacia| {
            !tableros[(hacia + 1) as usize].puestos.is_empty()
        });
    }
}

fn soltar<V: Gestos>(v: &mut V, s: &mut State, pase: &mut Pase, [vx, vy]: [f32; 2], tx: &mut Tx) {
    let m = v.mesa();
    if m.hojeo.cogida() {
        let hacia = m.hojeo.soltar_a(vx);
        pasar_si(v, s, pase, hacia, tx);
    } else if !s.oceano.quieto.get() && vx.hypot(vy) > 60.0 {
        // Sigue un poco con el impulso que llevaba.
        m.mover(vx * 0.12, vy * 0.12, false);
    }
}

fn pasar_si<V: Gestos>(v: &mut V, s: &mut State, pase: &mut Pase, hacia: Option<i32>, tx: &mut Tx) {
    if let Some(hacia) = hacia {
        v.pasar(s, pase, hacia, tx);
    }
}

/// Dos toques: de cerca, o entera si ya lo estaba.
pub(in crate::visor) fn de_un_toque(m: &mut Mesa, s: &State, punto: [f32; 2]) {
    let quieto = s.oceano.quieto.get();
    if m.de_cerca() {
        m.encajar(false, quieto);
    } else {
        m.acercar(DE_UN_TOQUE, Some(punto), quieto);
    }
}

fn tablero(
    m: &Mesa,
    l: &Lienzo,
    t: &Tablero,
    solo: Option<usize>,
    rotulos: &Rotulos<'_>,
    se_mira: bool,
) -> El {
    let ve = m.camara.visible();
    // Fuera de la vista no se monta nada, con margen para lo que se mueva hasta la próxima vez.
    let cerca = |p: &&Puesto| {
        !se_mira
            || (p.donde[1] < ve[1] + ve[3] * 2.5 && p.donde[1] + p.donde[3] > ve[1] - ve[3] * 1.5)
    };
    el().size(t.mide[0], t.mide[1]).children(
        t.puestos
            .iter()
            .enumerate()
            .filter(|(i, _)| solo.is_none_or(|s| s == *i))
            .map(|(_, p)| p)
            .filter(cerca)
            .map(|p| hoja(m, l, p, rotulos)),
    )
}

fn hoja(m: &Mesa, l: &Lienzo, p: &Puesto, rotulos: &Rotulos<'_>) -> El {
    let [x, y, w, h] = p.donde;
    let nombre = (rotulos.nombre)(p.hoja);
    let caja = el()
        .key(format!("hoja-{}", p.hoja))
        .role("img")
        .label(crate::idioma::dicho(nombre.clone()))
        .absolute(x, y)
        .size(w, h)
        .clip_rounded(0.0);
    let suya = m.hojas.get(p.hoja);
    if let Some(motivo) = suya.and_then(|h| h.fallo.as_deref()) {
        return caja
            .fill(l.tk.fill[1])
            .child(aviso(l, rotulos.oceano, nombre, motivo, h));
    }
    let mut hay: Vec<_> = m.puestas.iter().filter(|x| x.hoja == p.hoja).collect();
    if hay.is_empty() {
        return caja.fill(l.tk.fill[1]).child(
            col()
                .w_full()
                .h_full()
                .center()
                .child(olita(l))
                .a11y_hidden(),
        );
    }
    hay.sort_by(|a, b| (b.zona[2] * b.zona[3]).total_cmp(&(a.zona[2] * a.zona[3])));
    let punto_a_punto = !suya.is_some_and(|h| h.trazos)
        && m.tamano().is_some_and(|t| t >= PUNTO_A_PUNTO)
        && m.ahora().puestos.iter().any(|a| a.hoja == p.hoja);
    // La hoja tal como está guardada; de girarla se ocupa la tarjeta gráfica.
    let (fw, fh) = if p.giro % 2 == 1 { (h, w) } else { (w, h) };
    let mut marco = el().absolute((w - fw) / 2.0, (h - fh) / 2.0).size(fw, fh);
    for x in hay {
        let k = [fw / p.zona[2], fh / p.zona[3]];
        let mut imagen = el()
            .absolute(
                (x.zona[0] - p.zona[0]) * k[0],
                (x.zona[1] - p.zona[1]) * k[1],
            )
            .size(x.zona[2] * k[0], x.zona[3] * k[1])
            .native_surface(x.imagen.superficie(), SurfaceFit::Stretch)
            .inert();
        if punto_a_punto {
            imagen = imagen.image_filter(ImageFilter::Nearest);
        }
        if x.imagen.transparente {
            let fondo = m.damero.get_or_init(damero);
            marco = marco.child(
                el().absolute(0.0, 0.0)
                    .size(fw, fh)
                    .pixels_tile(fondo, [DAMERO * 2.0; 2])
                    .image_filter(ImageFilter::Nearest)
                    .inert(),
            );
        }
        marco = marco.child(imagen);
    }
    if p.espejo {
        marco = marco.scale_xy(-1.0, 1.0);
    }
    if !p.giro.is_multiple_of(4) {
        // Primero el espejo y luego el giro: el giro va por fuera.
        marco = el()
            .absolute(0.0, 0.0)
            .size(w, h)
            .rotate(f32::from(p.giro % 4) * FRAC_PI_2)
            .child(marco);
    }
    caja.child(marco)
}

/// Dos grises que se notan tanto con la app en claro como en oscuro.
fn damero() -> Pixels {
    let (a, b) = ([92, 98, 100, 255], [70, 76, 78, 255]);
    Pixels::from_rgba(2, 2, [a, b, b, a].concat())
}

/// En el sitio de una página que no se puede leer: las demás siguen. Como todo lo que falla, con su dibujo a medias y
/// el mar al pie, si la hoja da para ello.
fn aviso(l: &Lienzo, oceano: &Oceano, nombre: String, motivo: &str, alto: f32) -> El {
    /// En una más baja no quedaría sitio para las letras.
    const CON_DIBUJO: f32 = 260.0;
    let mar = bajo_la_hoja(alto * 0.5 - l.k.text_size(90.0));
    let dibujo = (alto >= CON_DIBUJO).then(|| {
        tramado_quieto(
            l,
            &icons::grande::IMAGEN,
            l.k.text_size(56.0),
            l.tk.tinta[0],
            (0.5, Agua::De(l.tk.warn)),
        )
        .a11y_hidden()
    });
    let dentro = col()
        .w_full()
        .h_full()
        .center()
        .px(20.0)
        .gap(6.0)
        .children(dibujo)
        .child(
            text(nombre)
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .align(rune::Align::Center)
                .wrap_anywhere(),
        )
        .child(
            text(tf!("No se puede ver: {motivo}"))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .align(rune::Align::Center)
                .wrap(),
        );
    el().w_full()
        .h_full()
        .children((mar != Mar::Bajamar).then(|| marea_en(l, oceano, mar)))
        .child(el().absolute(0.0, 0.0).w_full().h_full().child(dentro))
}

/// La sombra del doblez entre dos páginas; de una sola, su mitad.
fn lomo(x: f32, alto: f32, solo: Option<usize>) -> El {
    const ANCHO: f32 = 18.0;
    let negro = |a| Color { a, ..Color::BLACK };
    let media = |cual: usize, x: f32, de: f32, a: f32| {
        solo.is_none_or(|s| s == cual).then(|| {
            el().absolute(x, 0.0)
                .size(ANCHO / 2.0, alto)
                .linear_gradient(FRAC_PI_2, [(0.0, negro(de)), (1.0, negro(a))])
                .inert()
        })
    };
    el().absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .a11y_hidden()
        .children(media(0, x - ANCHO / 2.0, 0.0, 0.32))
        .children(media(1, x, 0.32, 0.0))
}

/// Todo menos lo alumbrado, a oscuras, y su canto.
fn a_oscuras(m: &Mesa, canto: Option<Color>) -> Vec<El> {
    const CLAVES: [&str; 4] = [
        "oscuro-arriba",
        "oscuro-abajo",
        "oscuro-izquierda",
        "oscuro-derecha",
    ];
    let sombra = Color { a: 0.8, ..fondo() };
    let suelto = |clave: &'static str| {
        el().key(clave)
            .absolute(0.0, 0.0)
            .size(1.0, 1.0)
            .inert()
            .a11y_hidden()
    };
    let mut hay: Vec<El> = CLAVES
        .into_iter()
        .zip(&m.foco.oscuro)
        .map(|(clave, donde)| suelto(clave).live_rect(donde).fill(sombra))
        .collect();
    hay.extend(canto.map(|color| {
        suelto("canto-vineta")
            .live_rect(&m.foco.canto)
            .border(1.0, color)
    }));
    hay
}

/// La página de antes y la de después, a los lados de la que se mira.
fn en_fila(m: &Mesa, l: &Lienzo, rotulos: &Rotulos<'_>) -> Vec<El> {
    let [antes, ahora, despues] = &m.tableros;
    let (izquierda, derecha) = if m.al_reves {
        (despues, antes)
    } else {
        (antes, despues)
    };
    let poner = |t: &Tablero, x: f32, clave: &'static str| {
        (!t.puestos.is_empty()).then(|| {
            tablero(m, l, t, None, rotulos, false)
                .key(clave)
                .inert()
                .a11y_hidden()
                .absolute(x, (ahora.mide[1] - t.mide[1]) / 2.0)
        })
    };
    [
        poner(
            izquierda,
            -izquierda.mide[0] - ENTRE_PAGINAS,
            "fila-izquierda",
        ),
        poner(derecha, ahora.mide[0] + ENTRE_PAGINAS, "fila-derecha"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Lo que pone en las viñetas, donde lo pone: no se ve, y VoiceOver lo lee en su orden.
fn leido(t: &Tablero, textos: &[Leidos]) -> Vec<El> {
    let mut hay = Vec::new();
    for p in &t.puestos {
        let suyos = textos.iter().find(|(cual, _)| *cual == p.hoja);
        for (i, (dice, donde)) in suyos.into_iter().flat_map(|(_, x)| x.iter().enumerate()) {
            let [x, y, w, h] = en_el_tablero(p, *donde);
            hay.push(
                rune::text(dice.clone())
                    .key(format!("dice-{}-{i}", p.hoja))
                    .absolute(x, y)
                    .size(w, h)
                    .clip_rounded(0.0)
                    .wrap()
                    .color(Color::TRANSPARENT),
            );
        }
    }
    hay
}

/// Un cristal redondo que sigue al puntero y enseña la página con todos sus puntos.
fn lupa(m: &Mesa, l: &Lienzo, rotulos: &Rotulos<'_>) -> El {
    let ahora = m.ahora();
    let k = m.camara.escala.get() * AUMENTO;
    let mut dentro = tablero(m, l, ahora, None, rotulos, true);
    for p in &ahora.puestos {
        let suya = m.enteras.iter().find(|(cual, _)| *cual == p.hoja);
        // Girada o en espejo ya la pone bien la de debajo; aquí solo cambia lo fina que es.
        if let Some((_, Some(c))) = suya
            && p.giro == 0
            && !p.espejo
        {
            let [x, y, w, h] = p.donde;
            dentro = dentro.child(
                el().absolute(x, y)
                    .size(w, h)
                    .native_surface(c.superficie(), SurfaceFit::Stretch),
            );
        }
    }
    el().key("lupa")
        .absolute(0.0, 0.0)
        .size(LUPA, LUPA)
        .live_offset(&m.cristal)
        .radius(LUPA / 2.0)
        .clip_rounded(LUPA / 2.0)
        .fill(fondo())
        .border(2.0, l.tk.tinta[1])
        .inert()
        .a11y_hidden()
        .child(
            dentro
                .absolute(0.0, 0.0)
                .origin(0.0, 0.0)
                .live_offset(&m.por_el_cristal)
                .scale(k),
        )
}
