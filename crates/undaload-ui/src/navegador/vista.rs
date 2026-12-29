//! La ventana del navegador: pestañas, la barra y la página, que ocupa lo demás. La página es de WebKit y va
//! debajo de lo que pinta Rune.

use crate::idioma::text;
use rune::{Align, Color, Cx, El, LiveRegion, SurfaceFit, SystemMaterial, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextInput};
use undaload_navega::dicho::{Corte, Para, Por, Tor};
use undaload_navega::direccion;
use undaload_navega::motor::{Fallo, Pregunta};
use undaload_navega::puerta::Puerta;

use super::estado::{Busca, Cifrado, Filtro, Nav, Panel, Pestana, TIRA, Tono, Ventana};
use super::router::{self, Fase, Guia};
use super::{libro, mandos, paneles};
use crate::icons;
use crate::theme::{self, Tokens};
use crate::vista::piezas::Dice as _;
use crate::vista::piezas::{Desliza as _, cristal, dato, estado, principal};
use crate::vista::trama::{Agua, tramado_quieto};
use crate::vista::{Lienzo, Mar, marea_en, olita};

/// Alto de la barra de la dirección y de su cápsula, las mismas de la app.
const BARRA: f32 = 48.0;
const PASTILLA: f32 = 36.0;
/// Alto de la fila de pestañas.
const PESTANAS: f32 = 44.0;
/// Marco alrededor de la página.
const MARCO: f32 = 8.0;
/// Lo que mide un panel al lado de la página.
pub const PANEL: f32 = 340.0;

/// Lo que se hace desde una ventana lleva su nombre: hay varias.
pub(super) fn en(
    clave: &str,
    hacer: impl Fn(&mut Nav, Option<&str>) + 'static,
) -> impl Fn(&mut Nav) + 'static {
    let clave = clave.to_owned();
    move |n: &mut Nav| hacer(n, Some(&clave))
}

/// La ventana.
pub fn view(n: &Nav, cx: &mut Cx<Nav>) -> El {
    cx.no_focus_rescue();
    cx.web_focus();
    let clave = cx.window_key().unwrap_or(super::estado::PRIMERA).to_owned();
    let (ancho, alto) = cx.window_size();
    let vista = theme::Vista {
        opaca: n.aspecto.efectos.reduce(cx.system_reduced_transparency()),
        contraste: cx.system_increased_contrast(),
    };
    n.aspecto.en_el_mac(cx.system_text_scale());
    let Some(v) = n.de(Some(&clave)) else {
        return el();
    };
    if cx.window_focused() {
        n.delante.borrow_mut().clone_from(&clave);
    }
    // La del router tampoco deja rastro, pero no es para navegar: va como la app.
    let privada = v.privada.is_some() && v.guia.is_none();
    // Una ventana privada va siempre en oscuro, y sin dejar ver lo de detrás: se distingue sin leer nada.
    let vista = theme::Vista {
        opaca: vista.opaca || privada,
        ..vista
    };
    let oscuro = privada || n.tema.oscuro(cx.system_dark());
    let aspecto = n.aspecto.aspecto(oscuro, cx.window_focused());
    let [theme::Juego { tk, k }, _] = theme::juegos(oscuro, vista, aspecto);
    crate::vista::piezas::foco_y_ayudas(cx, &k, &tk);
    let l = Lienzo::de_navegador(k, tk, (ancho, alto), n.aspecto.densidad.factor());
    let quieto = n.aspecto.efectos.reduce(cx.is_reduced_motion());
    n.quieto.set(quieto);
    n.agua.quieto.set(quieto);
    n.agua.en_foco.set(cx.window_focused());
    n.agua.listos.set(
        crate::vista::marea::sombreadores()
            .iter()
            .all(|s| cx.is_shader_ready(s)),
    );
    let botones = cx.titlebar_inset();
    let entera = cx.is_full_screen();

    let mut raiz = col()
        .key("navegador")
        .w_full()
        .h_full()
        .system_material_with(SystemMaterial::Backdrop, l.tk.trasluz())
        .children(crate::vista::escritorio::detras(&l, 0.0))
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .inert()
                .fill(l.tk.pagina()),
        );
    if l.compacto {
        raiz = raiz
            .child(arriba_estrecha(n, v, &l, botones))
            .child(abajo_estrecha(n, v, &l));
    } else {
        raiz = raiz.child(pestanas(v, &l, botones)).child(barra(n, v, &l));
    }
    raiz = raiz
        .children(presentacion(n, v, &l))
        .children(asistente(v, &l))
        .children(guia(v, &l))
        .children(le_toca_a_ella(n, v, &l).or_else(|| no_deja_entrar(n, v, &l)))
        .children(pregunta(v, &l))
        .children(busca(v, &l));
    let pagina = pagina(n, v, &l);
    // Con sitio, las pestañas están arriba: su panel es solo de la ventana estrecha.
    let lado = v
        .panel
        .filter(|cual| l.compacto || *cual != Panel::Pestanas)
        .map(|cual| paneles::panel(n, v, &l, cual));
    let cuerpo = if l.compacto {
        // En estrecho el panel ocupa el sitio de la página, que sigue debajo tal como estaba.
        el().key("cuerpo")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(lado.unwrap_or(pagina))
    } else {
        row()
            .key("cuerpo")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(MARCO)
            .pb(MARCO)
            .gap(MARCO)
            .child(pagina)
            .children(lado)
    };
    raiz = raiz.child(cuerpo);
    if l.tk.translucido() && !entera {
        raiz = raiz.child(crate::vista::canto(&l, "canto-ventana", 1.0));
    }
    raiz.children(propuestas(n, v, &l, botones))
        .children(aviso_de_tor(n, v, &l).or_else(|| aviso(v, &l)))
        .children(
            (!entera)
                .then(|| crate::vista::escritorio::botones(super::SEMAFOROS))
                .flatten(),
        )
}

// ---------------------------------------------------------------------------------------------- pestañas

fn pestanas(v: &Ventana, l: &Lienzo, botones: f32) -> El {
    let clave = v.clave.clone();
    let mut tira = row()
        .key(TIRA)
        .role("tablist")
        .label(t!("Pestañas"))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(4.0)
        .items_center()
        .deslizar_de_lado();
    for (i, p) in v.pestanas.iter().enumerate() {
        tira = tira.child(pestana(v, l, p, i == v.elegida));
    }
    row()
        .key("pestanas")
        .w_full()
        .h(l.k.text_size(PESTANAS))
        .pl(botones.max(MARCO) + 6.0)
        .pr(MARCO + 4.0)
        .gap(6.0)
        .items_center()
        .window_drag()
        .child(tira)
        .child(
            IconButton::new(&icons::MAS)
                .variant(IconButtonVariant::Ghost)
                .dice(t!("Nueva pestaña (⌘T)"))
                .on_press(en(&clave, |n, c| n.otra_pestana(c, None)))
                .build(&l.k)
                .key("nueva-pestana"),
        )
}

fn pestana(v: &Ventana, l: &Lienzo, p: &Pestana, elegida: bool) -> El {
    let (id, titulo) = (p.id, p.titulo());
    let tinta = l.tk.tinta[usize::from(!elegida)];
    let alto = l.k.text_size(30.0);
    let senal = if p.asistida {
        icon(&icons::ASISTENTE, 14.0).color(l.tk.accent)
    } else if p.fallo.is_some() || p.caida {
        icon(&icons::ALERTA, 14.0).color(l.tk.warn)
    } else {
        icon(&icons::MUNDO, 14.0).color(tinta)
    };
    let mut caja = row()
        .key(format!("pestana-{id}"))
        .h(alto)
        .min_w(120.0)
        .max_w(280.0)
        .grow(1.0)
        .shrink()
        .pl(10.0)
        .pr(4.0)
        .gap(6.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .child(
            row()
                .key(format!("ir-a-{id}"))
                .role("tab")
                .a11y_selected(elegida)
                .label(crate::idioma::dicho(titulo.clone()))
                .help_when_truncated(titulo.clone())
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .gap(7.0)
                .items_center()
                .on_press(en(&v.clave, move |n, c| n.elegir(c, id)))
                .child(senal)
                .child(
                    text(titulo.clone())
                        .font(l.k.ty.ui)
                        .color(tinta)
                        .truncate()
                        .shrink(),
                ),
        )
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .dice(tf!("Cerrar «{titulo}»"))
                .on_press({
                    let clave = v.clave.clone();
                    move |n: &mut Nav, tx: &mut Tx| n.cerrar(Some(&clave), id, tx)
                })
                .build(&l.k)
                .key(format!("cerrar-{id}")),
        );
    caja = if elegida {
        caja.fill(l.tk.panel()).border(1.0, l.tk.line[0])
    } else {
        caja.hover_fill(l.tk.fill[1])
    };
    caja
}

// ------------------------------------------------------------------------------------------------- barra

fn redondo(
    l: &Lienzo,
    icono: &'static rune::Icon,
    nombre: impl Into<String>,
    clave: &'static str,
    activo: bool,
    hacer: impl Fn(&mut Nav) + 'static,
) -> El {
    IconButton::new(icono)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .dice(nombre)
        .disabled(!activo)
        .on_press(hacer)
        .build(&l.k)
        .key(clave)
}

fn ir_y_volver(v: &Ventana, l: &Lienzo) -> [El; 2] {
    let e = v.actual().map(|p| &p.estado);
    [
        redondo(
            l,
            &icons::VOLVER,
            t!("Atrás (⌘[)"),
            "atras",
            e.is_some_and(|e| e.atras),
            en(&v.clave, |n, c| n.con_la_pagina(c, |p| p.atras())),
        ),
        redondo(
            l,
            &icons::ADELANTE,
            t!("Adelante (⌘])"),
            "adelante",
            e.is_some_and(|e| e.adelante),
            en(&v.clave, |n, c| n.con_la_pagina(c, |p| p.adelante())),
        ),
    ]
}

fn cargar(v: &Ventana, l: &Lienzo) -> El {
    let carga = v.actual().is_some_and(|p| p.estado.progreso.is_some());
    if carga {
        redondo(
            l,
            &icons::QUITAR,
            t!("Dejar de cargar"),
            "cargar",
            true,
            en(&v.clave, |n, c| {
                n.con_la_pagina(c, |p| p.parar());
            }),
        )
    } else {
        let hay = v.actual().is_some_and(|p| !p.en_blanco());
        redondo(
            l,
            &icons::RECARGAR,
            t!("Volver a cargar (⌘R)"),
            "cargar",
            hay,
            en(&v.clave, |n, c| {
                n.recargar(c);
            }),
        )
    }
}

fn barra(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    row()
        .key("barra")
        .w_full()
        .h(l.k.text_size(BARRA))
        .px(MARCO + 2.0)
        .pb(MARCO)
        .gap(4.0)
        .items_center()
        .window_drag()
        .children(ir_y_volver(v, l))
        .child(cargar(v, l))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .px(4.0)
                .justify_center()
                .child(capsula(n, v, l).max_w(760.0)),
        )
        .children(v.guia.is_none().then(|| hueco_de_bajar(n, v, l)))
        .child(boton_de_mas(l))
}

/// «Bajar» con su sitio guardado aunque no esté, para que la dirección no se corra al llegar una página.
fn hueco_de_bajar(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    /// Su icono, sus márgenes y la separación.
    const LO_DEMAS: f32 = 48.0;
    let c = 88;
    let el_mas_ancho = tf!("Descargar {c}");
    let mide = rune::text::measure(&el_mas_ancho, &[], l.k.ty.ui_medium, None).0;
    row()
        .key("hueco-de-bajar")
        .min_w((mide + LO_DEMAS).ceil())
        .justify_end()
        .children(con_pagina(n, v).then(|| boton_de_bajar(n, v, l)))
}

fn boton_de_mas(l: &Lienzo) -> El {
    IconButton::new(&icons::MAS_OPCIONES)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .dice(t!("Más opciones"))
        .on_press(|_: &mut Nav, tx: &mut Tx| mandos::abrir_mas(tx))
        .build(&l.k)
        .key(mandos::MAS_OPCIONES)
}

/// Con una cosa, la baja; con más, las enseña. Es el botón de la app: el único lleno, y solo cuando hay algo.
fn boton_de_bajar(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let cuantas = v.actual().map_or(0, Pestana::cuantas);
    let abierto = v.panel == Some(Panel::Bajar);
    // Por Tor se pasa siempre por el panel, que avisa de por dónde sale lo que se baja.
    let directo = cuantas == 1 && n.por != Por::Tor;
    let (rotulo, dice) = match cuantas {
        0 => (
            t!("Descargar").to_owned(),
            t!("No se ha visto nada que descargar en esta página").to_owned(),
        ),
        1 => (
            t!("Descargar").to_owned(),
            t!("Descargar lo que hay en esta página").to_owned(),
        ),
        c => (
            tf!("Descargar {c}"),
            tf!("Ver las {c} cosas que se pueden descargar de esta página"),
        ),
    };
    let mut boton = Button::new(crate::idioma::dicho(rotulo))
        .icon(&icons::DESCARGA)
        .control_size(ControlSize::Large)
        .on_press(en(&v.clave, move |n, c| {
            if directo {
                n.bajar_todo(c);
            } else if let Some(v) = n.de_mut(c) {
                v.alternar(Panel::Bajar);
            }
        }));
    // En estrecho, lo que se propone al escribir cae encima, y el acento se vería a través del vidrio.
    let tapado = l.compacto && v.escribiendo;
    boton = if cuantas > 0 && !abierto && !tapado {
        boton.skin(principal(&l.k, &l.tk))
    } else {
        boton.variant(ButtonVariant::Neutral)
    };
    boton
        .build(&l.k)
        .label(crate::idioma::dicho(dice))
        .key("bajar")
}

/// La dirección. Sin escribir en ella enseña solo el sitio, que es lo que dice dónde se está de verdad.
fn capsula(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let alto = l.k.text_size(PASTILLA);
    if let Some(g) = &v.guia {
        // Aquí no se escribe ninguna dirección: de esta ventana no se sale.
        return row()
            .key("capsula")
            .w_full()
            .h(alto)
            .radius(alto / 2.0)
            .px(14.0)
            .gap(8.0)
            .items_center()
            .fill(l.tk.relleno_campo())
            .border(1.0, l.tk.line[1])
            .child(icon(&icons::PRIVADA, 15.0).color(l.tk.accent))
            .child(
                text(tf!("Tu router, {}", g.encargo.ip))
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .truncate(),
            )
            .child(el().grow(1.0))
            .children((!l.compacto).then(|| dato(l, t!("Esta ventana solo llega a él"))));
    }
    let p = v.actual();
    let hay = p.is_some_and(|p| !p.en_blanco());
    let clave = v.clave.clone();
    let mut caja = row()
        .key("capsula")
        .w_full()
        .h(alto)
        .radius(alto / 2.0)
        .clip_rounded(alto / 2.0)
        .pl(4.0)
        .pr(6.0)
        .gap(4.0)
        .items_center()
        .fill(l.tk.relleno_campo())
        .border(
            1.0,
            if v.escribiendo {
                l.tk.accent
            } else {
                l.tk.line[1]
            },
        );
    // El agua entra por la izquierda y llena la cápsula según llega la página.
    if let Some(parte) = p.and_then(|p| p.estado.progreso) {
        caja = caja.child(
            el().key("agua-de-carga")
                .absolute(0.0, 0.0)
                .w_frac((parte as f32).clamp(0.06, 1.0))
                .h_full()
                .inert()
                .a11y_hidden()
                .fill(Color {
                    a: 0.20,
                    ..l.tk.accent
                }),
        );
    }
    caja = caja.child(boton_del_sitio(n, v, l));
    let editable = clave.clone();
    let (foco, cambia, tecla) = (clave.clone(), clave.clone(), clave.clone());
    let propuestas = if v.escribiendo {
        n.proponer(&v.barra.text).len()
    } else {
        0
    };
    // Sin escribir en ella solo se enseña el sitio, y de uno largo importa el final: es de quién es.
    let corta = (!v.escribiendo)
        .then(|| por_el_final(&v.barra.text, l, aviso_de_cifrado(v)))
        .flatten();
    caja = caja.child(
        TextInput::new(corta.as_ref().unwrap_or(&v.barra))
            .label(t!("Dirección o búsqueda"))
            .placeholder(crate::vista::piezas::ayuda(if l.compacto {
                t!("Dirección o búsqueda")
            } else {
                t!("Escribe una dirección o lo que buscas")
            }))
            .plain()
            .width(None)
            .on_edit(move |n: &mut Nav| barra_de(n, &editable))
            .on_change(move |n: &mut Nav, _: &mut Tx| {
                if let Some(v) = n.de_mut(Some(&cambia)) {
                    v.propuesta = None;
                }
            })
            .on_focus_change(move |n: &mut Nav, dentro, _| {
                if dentro {
                    n.empezar_a_escribir(Some(&foco));
                } else {
                    n.dejar_de_escribir(Some(&foco));
                }
            })
            .on_key_preview(move |n: &mut Nav, ev, _| {
                let paso = match ev.key {
                    rune::Key::Down => 1_isize,
                    rune::Key::Up => -1,
                    _ => return false,
                };
                let Some(v) = n.de_mut(Some(&tecla)) else {
                    return false;
                };
                if propuestas == 0 {
                    return false;
                }
                // «Ninguna» también es una parada: es lo escrito.
                let ahora = v.propuesta.map_or(0, |i| i as isize + 1);
                let nueva = (ahora + paso).rem_euclid(propuestas as isize + 1);
                v.propuesta = (nueva > 0).then(|| nueva as usize - 1);
                true
            })
            .on_submit(|n: &mut Nav, tx: &mut Tx| n.ir_a_lo_escrito(tx))
            .build(&l.k)
            .key("direccion")
            .active_descendant(
                v.propuesta
                    .map_or_else(String::new, |i| format!("propuesta-{i}")),
            )
            .grow(1.0)
            .min_w(0.0),
    );
    // Con el teclado se pasa por la barra para llegar a lo que lleva al lado: solo se va al escribir otra cosa.
    if v.escribiendo && p.is_none_or(|p| v.barra.text != p.url()) {
        return caja;
    }
    if con_pagina(n, v) && p.is_some_and(|p| p.se_lee || p.leyendo) {
        let leyendo = p.is_some_and(|p| p.leyendo);
        let clave = clave.clone();
        caja = caja.child(
            IconButton::new(&icons::LIBRO)
                .variant(if leyendo {
                    IconButtonVariant::Neutral
                } else {
                    IconButtonVariant::Ghost
                })
                .dice(if leyendo {
                    t!("Volver a la página")
                } else {
                    t!("Leer sin distracciones (⇧⌘R)")
                })
                .on_press(move |n: &mut Nav| {
                    let estilo = estilo_de_lectura(n);
                    n.leer(Some(&clave), &estilo);
                })
                .build(&l.k)
                .key("leer"),
        );
    }
    if hay && p.is_some_and(|p| p.fallo.is_none()) {
        let marcada = p.is_some_and(|p| n.libro.marcada(p.url()));
        caja = caja.child(
            IconButton::new(if marcada {
                &icons::lleno::MARCADOR
            } else {
                &icons::MARCADOR
            })
            .variant(IconButtonVariant::Ghost)
            .dice(if marcada {
                t!("Quitar de Marcadores (⌘D)")
            } else {
                t!("Marcar esta página (⌘D)")
            })
            .on_press(en(&clave, |n, c| n.marcar(c)))
            .build(&l.k)
            .key("marcar"),
        );
    }
    caja
}

/// El sitio, por su final si entero no cabe: «…banco.example.org» no se puede hacer pasar por otro. Sin el teclado, el
/// campo se enseña desde el principio y corta por detrás: lo que se le da tiene que caber, y se mide.
fn por_el_final(sitio: &str, l: &Lienzo, aviso: Option<&str>) -> Option<rune::TextEdit> {
    /// Lo que ocupan los botones de la cápsula y sus márgenes.
    const LO_DEMAS: f32 = 150.0;
    let ancho = if l.compacto {
        l.ancho - 90.0
    } else {
        (l.ancho - 420.0).min(760.0)
    };
    // Lo que se dice delante también ocupa, con su separación.
    let aviso = aviso.map_or(0.0, |a| {
        rune::text::measure(a, &[], l.k.ty.text_small, None).0 + 6.0
    });
    let hueco = (ancho - LO_DEMAS - aviso).max(80.0);
    let cabe = |t: &str| rune::text::measure(t, &[], l.k.ty.ui_compact, None).0 <= hueco;
    if cabe(sitio) {
        return None;
    }
    // Desde qué letra cabe: a la mitad cada vez, que esto se hace al pintar.
    let letras: Vec<usize> = sitio.char_indices().map(|(i, _)| i).collect();
    let desde = letras.partition_point(|i| !cabe(&format!("…{}", &sitio[*i..])));
    let cola = letras.get(desde).map_or("", |i| &sitio[*i..]);
    Some(rune::TextEdit::new(format!("…{cola}")))
}

fn barra_de<'a>(n: &'a mut Nav, clave: &str) -> &'a mut rune::TextEdit {
    match n.ventanas.iter().position(|v| v.clave == clave) {
        Some(i) => &mut n.ventanas[i].barra,
        None => &mut n.suelta,
    }
}

/// Lo que se escribe junto al triángulo si de la web que se ve no hay que fiarse.
fn aviso_de_cifrado(v: &Ventana) -> Option<&'static str> {
    match v.actual().filter(|p| !p.en_blanco())?.cifrado() {
        Cifrado::No => Some(t!("Sin cifrar")),
        Cifrado::SinComprobar => Some(t!("Sin comprobar")),
        Cifrado::Si | Cifrado::NoSeSabe => None,
    }
}

/// Lo primero de la cápsula: por dónde se va y si está cifrado. Abre lo que se puede decidir de esa web.
fn boton_del_sitio(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let p = v.actual().filter(|p| !p.en_blanco());
    let sin_tor = n.por == Por::Tor
        && matches!(
            n.tor,
            Some(Tor::No(_) | Tor::Avisando | Tor::Esperando | Tor::Normal)
        );
    let (icono, color, cifrado) = match p.map(Pestana::cifrado) {
        _ if sin_tor => (&icons::PRIVADA_ABIERTA, l.tk.warn, ""),
        // Aún no ha llegado nada: ni cifrado ni sin cifrar.
        Some(_) if p.is_some_and(|p| n.espera_a_tor(p)) => (&icons::MUNDO, l.tk.tinta[1], ""),
        None => (&icons::LUPA, l.tk.tinta[2], ""),
        Some(Cifrado::No) => (&icons::ALERTA, l.tk.warn, t!("Sin cifrar. ")),
        Some(Cifrado::SinComprobar) => (&icons::ALERTA, l.tk.warn, t!("Sin comprobar. ")),
        Some(Cifrado::NoSeSabe) => (&icons::MUNDO, l.tk.tinta[1], ""),
        Some(Cifrado::Si) => (&icons::PRIVADA, l.tk.tinta[1], t!("Cifrada. ")),
    };
    let aviso = aviso_de_cifrado(v);
    let va_suya = v.actual().is_some_and(Pestana::por_mi_conexion);
    let cortada = v.actual().is_some_and(Pestana::por_tor);
    // En estrecho, lo largo no deja sitio al nombre de la web, que es lo que no se puede cortar.
    let por_la_suya = || {
        if l.compacto {
            t!("Sin Tor")
        } else {
            t!("Sin Tor: tu conexión")
        }
    };
    let por = match (&n.por, v.privada.is_some()) {
        (Por::Tor, _) if va_suya => Some(por_la_suya().to_owned()),
        (Por::Tor, _) => Some(match &n.tor {
            Some(Tor::Conectando(va)) => tf!("Tor, {va} %"),
            Some(Tor::Volviendo) => t!("Tor, volviendo").to_owned(),
            Some(Tor::No(_) | Tor::Avisando | Tor::Esperando) => t!("Sin Tor").to_owned(),
            Some(Tor::Normal) => por_la_suya().to_owned(),
            Some(Tor::Listo) | None => t!("Tor").to_owned(),
        }),
        (Por::Vpn(_), false) => Some("VPN".to_owned()),
        (Por::Vpn(_), true) => Some(t!("VPN, privada").to_owned()),
        (Por::Proxy, false) => Some(t!("Proxy").to_owned()),
        (Por::Proxy, true) => Some(t!("Proxy, privada").to_owned()),
        (Por::Normal, _) if cortada => Some(t!("Tor").to_owned()),
        (Por::Normal, true) => Some(t!("Privada").to_owned()),
        (Por::Normal, false) => None,
    };
    let dice = tf!(
        "{cifrado}{}. Opciones de esta web",
        match (&n.por, v.privada.is_some()) {
            // Lo que se ve al lado tiene que oírse también.
            (Por::Tor, _) if va_suya => t!("Sin Tor: tu conexión").to_owned(),
            (Por::Tor, _) => match &n.tor {
                Some(Tor::Conectando(va)) => tf!("Vas por Tor, {va} %"),
                Some(Tor::Volviendo) => t!("Vas por Tor, volviendo").to_owned(),
                Some(Tor::No(_) | Tor::Avisando | Tor::Esperando) => t!("Sin Tor").to_owned(),
                Some(Tor::Normal) => t!("Sin Tor: tu conexión").to_owned(),
                Some(Tor::Listo) | None => t!("Vas por Tor").to_owned(),
            },
            (Por::Vpn(_), _) => t!("Vas por tu VPN").to_owned(),
            (Por::Proxy, _) => t!("Vas por tu proxy").to_owned(),
            (Por::Normal, _) if cortada => {
                t!("La corta tu operador: esta web va por Tor").to_owned()
            }
            (Por::Normal, true) => t!("Ventana privada").to_owned(),
            (Por::Normal, false) => t!("Vas por tu conexión").to_owned(),
        }
    );
    row()
        .key("sitio")
        .role("button")
        .label(crate::idioma::dicho(dice.clone()))
        .help(crate::idioma::dicho(dice))
        .h(l.k.text_size(28.0))
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(l.k.text_size(14.0))
        .hover_fill(l.tk.fill[1])
        .press_scale(0.97)
        .on_press(en(&v.clave, |n, c| {
            if let Some(v) = n.de_mut(c) {
                v.alternar(Panel::Sitio);
            }
        }))
        .child(icon(icono, 15.0).color(color))
        .children(aviso.map(|a| text(a).font(l.k.ty.text_small).color(l.tk.warn)))
        .children(por.map(|por| {
            let color = if sin_tor { l.tk.warn } else { l.tk.accent };
            text(por).font(l.k.ty.text_small).color(color)
        }))
}

// ------------------------------------------------------------------------------------------- en estrecho

fn arriba_estrecha(n: &Nav, v: &Ventana, l: &Lienzo, botones: f32) -> El {
    row()
        .key("barra")
        .w_full()
        .h(l.k.text_size(BARRA + 4.0))
        .pl(botones.max(MARCO))
        .pr(MARCO)
        .items_center()
        .window_drag()
        .child(capsula(n, v, l))
}

fn abajo_estrecha(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let cuantas = v.pestanas.len();
    row()
        .key("mandos")
        .w_full()
        .px(MARCO)
        .pb(MARCO)
        .gap(2.0)
        .items_center()
        .children(ir_y_volver(v, l))
        .child(cargar(v, l))
        .child(el().grow(1.0))
        .children((v.guia.is_none() && con_pagina(n, v)).then(|| boton_de_bajar(n, v, l)))
        .child(
            Button::new(crate::idioma::dicho(cuantas.to_string()))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .icon(&icons::COLUMNAS)
                .on_press(en(&v.clave, |n, c| {
                    if let Some(v) = n.de_mut(c) {
                        v.alternar(Panel::Pestanas);
                    }
                }))
                .build(&l.k)
                .label(crate::idioma::dicho(if cuantas == 1 {
                    t!("1 pestaña abierta: verla").to_owned()
                } else {
                    tf!("{cuantas} pestañas abiertas: verlas")
                }))
                .key("ver-pestanas"),
        )
        .child(boton_de_mas(l))
}

// --------------------------------------------------------------------------------------- tiras de encima

fn tira(l: &Lienzo, clave: &'static str) -> El {
    row()
        .key(clave)
        .w_full()
        .px(if l.compacto { 16.0 } else { MARCO + 12.0 })
        .pb(MARCO)
        .gap(10.0)
        .items_center()
}

/// La primera vez, qué tiene de distinto y por dónde sale.
fn presentacion(n: &Nav, v: &Ventana, l: &Lienzo) -> Option<El> {
    if !n.presenta || v.guia.is_some() || v.privada.is_some() {
        return None;
    }
    // Hasta que el filtro completo está puesto, solo se promete lo que ya se corta.
    let sin = if n.filtro == Filtro::Puesto {
        t!("Sin anuncios y sin rastreadores.")
    } else {
        t!("Los rastreadores más corrientes se quedan fuera.")
    };
    let por = match &n.por {
        Por::Normal => t!("Sales por tu conexión de siempre.").to_owned(),
        Por::Vpn(_) => t!("Sales por tu VPN.").to_owned(),
        Por::Proxy => t!("Sales por tu proxy.").to_owned(),
        Por::Tor => return None,
    };
    Some(
        tira(l, "presentacion")
            .role("status")
            .child(icon(&icons::SALUD, 16.0).color(l.tk.accent))
            .child(
                text(format!("{sin} {por}"))
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                IconButton::new(&icons::QUITAR)
                    .variant(IconButtonVariant::GhostMuted)
                    .dice(t!("Entendido"))
                    .on_press(|n: &mut Nav| n.presenta = false)
                    .build(&l.k)
                    .key("presentado"),
            ),
    )
}

/// ¿Hay una página de verdad a la vista? En una nueva, en un error o en una caída no hay nada que bajar ni que leer.
fn con_pagina(n: &Nav, v: &Ventana) -> bool {
    let a_la_vista =
        |p: &Pestana| !p.en_blanco() && p.fallo.is_none() && !p.caida && !n.espera_a_tor(p);
    n.impedido.is_none() && v.actual().is_some_and(a_la_vista)
}

/// El asistente lleva la página: se ve siempre y se para con un toque.
fn asistente(v: &Ventana, l: &Lienzo) -> Option<El> {
    v.actual().filter(|p| p.asistida)?;
    Some(
        tira(l, "asistente")
            .role("status")
            .live_region(LiveRegion::Polite)
            .child(olita(l))
            .child(
                text(t!(
                    "Undine está usando esta página. Haz clic en ella para seguir tú"
                ))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap()
                .grow(1.0)
                .min_w(0.0),
            )
            .child(
                Button::new(t!("Parar"))
                    .on_press(|n: &mut Nav| n.parar_al_asistente())
                    .build(&l.k)
                    .label(t!("Parar a Undine (Escape)"))
                    .key("parar-asistente"),
            ),
    )
}

/// Lo que se espera de la persona en esa página, si se espera algo: entrar en una fuente, o pasar lo que el asistente no
/// puede.
fn le_toca_a_ella(n: &Nav, v: &Ventana, l: &Lienzo) -> Option<El> {
    let id = v.actual().filter(|p| p.pregunta.is_none())?.id;
    let boton = |que: &'static str, clave: &'static str, lleno: bool, hacer: fn(&mut Nav, u64)| {
        let b = Button::new(que).on_press(move |n: &mut Nav| hacer(n, id));
        if lleno {
            b.skin(principal(&l.k, &l.tk))
        } else {
            b.variant(ButtonVariant::Ghost)
        }
        .build(&l.k)
        .key(clave)
    };
    if let Some(que) = n.entrada(id) {
        let nombre = &que.nombre;
        let (dice, hecho) = match que.para {
            Para::Entrar => (
                tf!(
                    "Entra en tu cuenta de {nombre}. La contraseña la escribes tú: Undine no ve esta página, y Undaload no la guarda"
                ),
                t!("Ya he entrado"),
            ),
            Para::Comprobar => (
                tf!(
                    "{nombre} quiere comprobar que eres una persona. Cuando lo hayas hecho, seguimos"
                ),
                t!("Ya está"),
            ),
        };
        return Some(franja(
            l,
            dice,
            vec![boton(hecho, "ya-he-entrado", true, Nav::ya_ha_entrado)],
        ));
    }
    let t = n.turno(id)?;
    let sitio = &t.sitio;
    let dice = match t.para {
        Puerta::Entrar => tf!(
            "{sitio} pide entrar con tu cuenta. Hazlo tú, que Undine no lo ve; en cuanto estés dentro, sigue ella"
        ),
        Puerta::Comprobar => {
            tf!("{sitio} quiere comprobar que eres una persona. En cuanto pases, Undine sigue sola")
        }
    };
    // Se nota solo. El de seguir es para cuando no: una web que acaba en otra, o que no se entiende.
    let botones = vec![
        boton(t!("Dejarlo"), "dejar-el-turno", false, |n, id| {
            n.acabar_turno(id, false)
        }),
        boton(t!("Seguir aquí"), "seguir-el-turno", false, |n, id| {
            n.acabar_turno(id, true)
        }),
    ];
    Some(franja(l, dice, botones))
}

/// Los dos caminos que quedan cuando una web no deja entrar por Tor. A mano los dos, y cada uno solo para esa web.
fn otros_caminos(v: &Ventana, l: &Lienzo) -> Vec<El> {
    vec![
        Button::new(t!("Abrir por mi conexión"))
            .variant(ButtonVariant::Ghost)
            .on_press(en(&v.clave, |n, c| {
                n.pulsar_si(c, Nav::pedir_mi_conexion);
            }))
            .build(&l.k)
            .label(t!("Abrir por mi conexión: la web verá tu dirección"))
            .key("abrir-por-mi-conexion"),
        Button::new(t!("Otra salida"))
            .on_press(en(&v.clave, |n, c| n.pedir_otra_salida(c)))
            .build(&l.k)
            .label(t!("Otra salida de Tor para esta web"))
            .key("otra-salida"),
    ]
}

/// Una web que ha contestado que no a quien va por Tor. Lo que haya mandado se sigue viendo debajo.
fn no_deja_entrar(n: &Nav, v: &Ventana, l: &Lienzo) -> Option<El> {
    let p = v.actual().filter(|p| p.pregunta.is_none() && !p.asistida)?;
    let codigo = p.rechaza?.codigo;
    if !n.puede_cambiar_de_salida(p) {
        return None;
    }
    let sitio = direccion::sitio(p.url())?;
    let dice = if codigo == 429 {
        tf!("{sitio} no atiende ahora a quien llega por esta salida de Tor. Prueba con otra")
    } else {
        tf!(
            "{sitio} no te deja entrar por Tor, o no a esta página. Por tu conexión verá tu dirección"
        )
    };
    Some(franja(l, dice, otros_caminos(v, l)))
}

/// Un renglón encima de la página: lo que le toca hacer a la persona, y con qué dice que ya está.
fn franja(l: &Lienzo, dice: String, botones: Vec<El>) -> El {
    let dicho = row()
        .role("status")
        .live_region(LiveRegion::Polite)
        .min_w(0.0)
        .gap(10.0)
        .items_center()
        .child(icon(&icons::PERSONA, 16.0).color(l.tk.accent))
        .child(
            text(dice)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap()
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        );
    let botones = row().gap(8.0).children(botones);
    if l.compacto {
        col()
            .key("le-toca-a-ella")
            .w_full()
            .px(16.0)
            .pb(MARCO + 4.0)
            .gap(10.0)
            .items_end()
            .child(dicho.w_full())
            .child(botones.w_full().flex_wrap().justify_end())
    } else {
        tira(l, "le-toca-a-ella")
            .child(dicho.grow(1.0).flex_basis(0.0))
            .child(botones)
    }
}

/// Un botón de la guía del router. El último es el que hace avanzar, y el único lleno.
#[derive(Clone, Copy)]
struct Toca(&'static str, &'static str, fn(&mut Nav));

/// Lo que se dice en cada paso y lo que se puede hacer.
fn que_dice(g: &Guia) -> (String, Vec<Toca>) {
    textos! { const SOLA: Toca = Toca(t!("Que lo haga Undaload"), "router-sola", |n| {
        n.router_sola(true)
    }); }
    textos! { const YO: Toca = Toca(t!("Sigo yo"), "router-yo", |n| n.router_sola(false)); }
    textos! { const SEGUIR: Toca = Toca(t!("Seguir"), "router-seguir", Nav::router_seguir); }
    textos! { const PUESTAS: Toca = Toca(t!("Ya están puestas"), "router-puestas", Nav::router_comprobar); }
    // Vuelve a mirar igual que «Seguir», pero donde lo que toca es otra cosa.
    textos! { const MIRAR: Toca = Toca(t!("Mirar otra vez"), "router-seguir", Nav::router_seguir); }
    textos! { const NO: Toca = Toca(t!("No"), "router-no", Nav::router_no); }
    let mac = g.encargo.mac;
    let puertos = g.puertos();
    match &g.fase {
        Fase::Abriendo => (t!("Mirando la página de tu router").to_owned(), vec![]),
        Fase::Entrar if g.entra_sola() => {
            (t!("Entro con la clave que guardaste").to_owned(), vec![])
        }
        Fase::Entrar if g.no_vale() => (
            t!("La clave que guardaste no abre este router. Escríbela tú, y cámbiala después en Ajustes, en «Claves guardadas»")
                .to_owned(),
            vec![],
        ),
        Fase::Entrar => (
            t!("Entra con la clave de tu router: suele venir en una pegatina, debajo. La escribes tú, y Undaload ni la lee \
             ni la guarda")
                .to_owned(),
            vec![],
        ),
        Fase::Ir(m) if g.sola => (tf!("Voy a «{}»", m.nombre), vec![*YO]),
        Fase::Ir(m) => (
            tf!(
                "Hay que abrir {puertos} hacia este Mac, {mac}. Se llega por «{}». Si lo hace Undaload, te pregunta antes \
                 de guardar",
                m.nombre
            ),
            vec![*SOLA],
        ),
        Fase::Encender => (
            t!("Tu router tiene apagada la redirección de puertos. Enciéndela donde está señalado").to_owned(),
            vec![],
        ),
        Fase::Elegir(lista) => (
            tf!("Elige este Mac, {mac}, en «{lista}» y pulsa Seguir"),
            vec![*SEGUIR],
        ),
        Fase::Regla(r) => (
            tf!("Aquí va una regla: {} hacia {mac}. ¿La relleno?", r.puerto.dicho()),
            vec![*NO, *SOLA, Toca(t!("Rellenar"), "router-rellenar", Nav::router_rellenar)],
        ),
        Fase::Rellena(r) => {
            let regla = tf!("{} hacia este Mac, {mac}", r.puerto.dicho());
            match (&r.elige, &r.guardar) {
                (Some(m), _) if m.elegida > 0 && m.elegida < m.opciones.len() => (
                    tf!(
                        "Rellenada: {} hacia «{}». Si ese no es este Mac, {mac}, elige otro antes de guardar",
                        r.puerto.dicho(),
                        m.opciones[m.elegida]
                    ),
                    vec![*GUARDAR],
                ),
                (Some(m), _) => (
                    tf!(
                        "Rellenada: {regla}. Falta que elijas este Mac en «{}», y después se guarda",
                        router::como_se_llama(m)
                    ),
                    vec![*GUARDAR],
                ),
                (None, Some(_)) => (tf!("Rellenada: {regla}. ¿La guardo en el router?"), vec![*NO, *GUARDAR]),
                (None, None) => (tf!("Rellenada: {regla}. Mira que esté bien y guárdala tú"), vec![]),
            }
        }
        Fase::Cambiada(r) => (
            tf!(
                "Algo ha cambiado en la página desde que rellené la del {}, y no la he guardado. ¿La pongo otra vez?",
                r.puerto.dicho()
            ),
            vec![*NO, Toca(t!("Ponerla otra vez"), "router-rellenar", Nav::router_rellenar)],
        ),
        Fase::Guardando => (t!("Guardando en el router").to_owned(), vec![]),
        Fase::Quitando(p) => (tf!("Quitando la regla de antes, la del {}", p.puerto), vec![]),
        Fase::SinGuardar => (
            t!("No la veo en la lista del router. Mira si la página se queja de algo o pide otra confirmación").to_owned(),
            vec![Toca(t!("Ya está guardada"), "router-puestas", Nav::router_comprobar), *SEGUIR],
        ),
        Fase::Ocupado(p) => (
            tf!(
                "El {} ya lo usa otro aparato de tu casa. Undaload puede usar otro en este Mac, o quita tú la regla de \
                 ese y pulsa Seguir",
                p.puerto
            ),
            vec![*SEGUIR, Toca(t!("Usar otro puerto"), "router-otro-puerto", Nav::router_otro_puerto)],
        ),
        Fase::Cambiando(p) => (
            tf!("El {} es de otro aparato de tu casa. Cambiando el de este Mac", p.puerto),
            vec![],
        ),
        Fase::Aplicar(m) => (
            tf!("Ya están en la lista. Falta «{0}» para que el router las use. ¿Lo pulso?", m.nombre),
            vec![*NO, Toca(t!("Sí, púlsalo"), "router-guardar", Nav::router_guardar)],
        ),
        Fase::Comprobando => (
            t!("Puestas. Mirando si llegan desde fuera; tarda hasta un minuto").to_owned(),
            vec![],
        ),
        Fase::Fin { bien: true, .. } => (
            t!("Los puertos se ven desde fuera. Ya puedes cerrar esta ventana").to_owned(),
            vec![],
        ),
        Fase::Fin { dice, .. } => (
            dice.clone(),
            vec![Toca(t!("Comprobar otra vez"), "router-puestas", Nav::router_comprobar)],
        ),
        Fase::Perdida => (
            tf!(
                "Aquí no encuentro dónde se abren los puertos. Busca «Redirección de puertos», «NAT» o «Servidores \
                 virtuales» y pon {puertos} hacia {mac}, con el mismo número fuera y dentro"
            ),
            vec![*MIRAR, *PUESTAS],
        ),
        Fase::SiguesTu => (
            tf!("Sigues tú. Lo que hay que poner: {puertos} hacia {mac}, con el mismo número fuera y dentro"),
            vec![*MIRAR, *PUESTAS],
        ),
        Fase::NoContesta(dice) => (
            (*dice).to_owned(),
            vec![Toca(t!("Volver a probar"), "router-recargar", Nav::router_recargar)],
        ),
        Fase::NoAbre(motivo) => (
            tf!("{motivo}. Entra con tu navegador de siempre: los datos están en Undaload"),
            vec![],
        ),
    }
}

textos! { const GUARDAR: Toca = Toca(t!("Guardar"), "router-guardar", Nav::router_guardar); }

/// La guía del router: dónde se está, qué toca y qué se va a poner.
fn guia(v: &Ventana, l: &Lienzo) -> Option<El> {
    let g = v.guia.as_ref().filter(|g| !g.a_solas())?;
    // Si el router pide la clave en un cuadro, el cuadro ya lo dice.
    if v.actual().is_some_and(|p| p.pregunta.is_some()) {
        return None;
    }
    let (dice, botones) = que_dice(g);
    let espera = matches!(
        g.fase,
        Fase::Abriendo
            | Fase::Guardando
            | Fase::Cambiando(_)
            | Fase::Quitando(_)
            | Fase::Comprobando
    ) || g.sola && matches!(g.fase, Fase::Ir(_));
    let senal = match &g.fase {
        _ if espera => olita(l),
        Fase::Fin { bien: true, .. } => icon(&icons::HECHO, 16.0).color(l.tk.ok),
        Fase::Fin { .. }
        | Fase::SinGuardar
        | Fase::Ocupado(_)
        | Fase::Perdida
        | Fase::Cambiada(_)
        | Fase::NoContesta(_)
        | Fase::NoAbre(_) => icon(&icons::ALERTA, 16.0).color(l.tk.warn),
        _ => icon(&icons::ASISTENTE, 16.0).color(l.tk.accent),
    };
    let copiar = matches!(
        g.fase,
        Fase::Perdida | Fase::SiguesTu | Fase::NoContesta(_) | Fase::NoAbre(_)
    )
    .then(|| {
        let datos = g.datos();
        Button::new(t!("Copiar los datos"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |_: &mut Nav, tx: &mut Tx| tx.copy(datos.clone()))
            .build(&l.k)
            .key("router-copiar")
    });
    let ultimo = botones.len().saturating_sub(1);
    let botones = botones
        .into_iter()
        .enumerate()
        .map(|(i, Toca(que, clave, hacer))| {
            let boton =
                Button::new(crate::idioma::dicho(que)).on_press(move |n: &mut Nav| hacer(n));
            // Mientras trabaja sola, el que hay es para pararla.
            let boton = if i == ultimo && !espera {
                boton.skin(principal(&l.k, &l.tk))
            } else {
                boton.variant(ButtonVariant::Ghost)
            };
            boton.build(&l.k).key(clave)
        });
    // En estrecho van debajo, como lo que pregunta una web.
    let botones = row().gap(8.0).children(copiar).children(botones);
    let botones = if l.compacto {
        botones.w_full().flex_wrap().justify_end()
    } else {
        botones
    };
    let dicho = row()
        .role("status")
        .live_region(LiveRegion::Polite)
        .min_w(0.0)
        .gap(10.0)
        .items_center()
        .child(senal)
        .child(
            text(dice)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap()
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        );
    Some(if l.compacto {
        col()
            .key("guia-router")
            .w_full()
            .px(16.0)
            .pb(MARCO + 4.0)
            .gap(10.0)
            .items_end()
            .child(dicho.w_full())
            .child(botones)
    } else {
        tira(l, "guia-router")
            .child(dicho.grow(1.0).flex_basis(0.0))
            .child(botones)
    })
}

/// Un campo de la pestaña que se ve en esa ventana.
fn campo_de(
    clave: &str,
    cual: for<'a> fn(&'a mut Pestana) -> &'a mut rune::TextEdit,
) -> impl for<'a> Fn(&'a mut Nav) -> &'a mut rune::TextEdit + 'static {
    let clave = clave.to_owned();
    move |n| match n.ventanas.iter().position(|v| v.clave == clave) {
        Some(i) if n.ventanas[i].actual().is_some() => {
            let elegida = n.ventanas[i].elegida;
            cual(&mut n.ventanas[i].pestanas[elegida])
        }
        _ => &mut n.suelta,
    }
}

/// Lo que pregunta la web, con su nombre delante: es ella quien habla, no Undaload.
fn pregunta(v: &Ventana, l: &Lienzo) -> Option<El> {
    let p = v.actual()?;
    let que = p.pregunta.as_ref()?;
    let sitio = if p.quien_pregunta.is_empty() {
        t!("Esta página").to_owned()
    } else {
        p.quien_pregunta.clone()
    };
    let (dice, debajo, si, no) = match que {
        Pregunta::Aviso(t) => (tf!("{sitio} dice:"), t.clone(), t!("Vale"), None),
        Pregunta::Confirma(t) => (
            tf!("{sitio} pregunta:"),
            t.clone(),
            t!("Sí"),
            Some(t!("No")),
        ),
        Pregunta::Escribe(t, _) => (
            tf!("{sitio} pregunta:"),
            t.clone(),
            t!("Contestar"),
            Some(t!("No contestar")),
        ),
        Pregunta::Entrar { otra_vez } => (
            t!("Tu router pide su usuario y su clave").to_owned(),
            if *otra_vez {
                t!("Esos no valen. Suelen venir en una pegatina, debajo del router")
            } else {
                t!("Suelen venir en una pegatina, debajo. Se los das a él: Undaload no los guarda")
            }
            .to_owned(),
            t!("Entrar"),
            Some(t!("No entrar")),
        ),
        Pregunta::Reenvia => (
            t!("¿Mandar otra vez el formulario?").to_owned(),
            t!("Para ver esa página hay que mandarlo de nuevo, y puede repetirse el pedido o el mensaje")
                .to_owned(),
            t!("Volver a mandarlo"),
            Some(t!("Dejarla como está")),
        ),
        Pregunta::Guarda(nombre) => (
            tf!("¿Descargar «{nombre}»?"),
            tf!("Lo da {sitio}. Undaload lo analiza antes de guardarlo"),
            t!("Descargar"),
            Some(t!("No descargar")),
        ),
    };
    let campo = matches!(que, Pregunta::Escribe(..)).then(|| {
        TextInput::new(&p.respuesta)
            .label(t!("Tu respuesta"))
            .width(None)
            .on_edit(campo_de(&v.clave, |p| &mut p.respuesta))
            .on_submit({
                let clave = v.clave.clone();
                move |n: &mut Nav, _: &mut Tx| n.contestar(Some(&clave), true)
            })
            .build(&l.k)
            .key("respuesta")
            .w_full()
    });
    let entrar = matches!(que, Pregunta::Entrar { .. });
    let campos = entrar.then(|| {
        let manda = v.clave.clone();
        row()
            .w_full()
            .gap(8.0)
            .child(
                TextInput::new(&p.respuesta)
                    .label(t!("Usuario del router"))
                    .placeholder(crate::vista::piezas::ayuda(t!("Usuario")))
                    .width(None)
                    .on_edit(campo_de(&v.clave, |p| &mut p.respuesta))
                    .build(&l.k)
                    .key("usuario-del-router")
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                TextInput::new(&p.clave)
                    .label(t!("Clave del router"))
                    .placeholder(crate::vista::piezas::ayuda(t!("Clave")))
                    .width(None)
                    .on_edit(campo_de(&v.clave, |p| &mut p.clave))
                    .on_submit(move |n: &mut Nav, _: &mut Tx| n.contestar(Some(&manda), true))
                    .build(&l.k)
                    .key("clave-del-router")
                    .grow(1.0)
                    .min_w(0.0),
            )
    });
    // Lo que se da por bueno va el último y es el que se ve como botón: casi siempre el sí.
    let mejor_no = *que == Pregunta::Reenvia;
    // A lo que hay que escribir no se contesta sin querer.
    let se_da = !matches!(
        que,
        Pregunta::Aviso(_) | Pregunta::Escribe(..) | Pregunta::Entrar { .. }
    );
    let boton = |dice: &'static str, si: bool| {
        let boton = Button::new(crate::idioma::dicho(dice));
        let boton = if si == mejor_no {
            boton.variant(ButtonVariant::Ghost)
        } else {
            boton
        };
        boton
            .on_press(en(&v.clave, move |n, c| {
                if si && se_da {
                    n.pulsar_si(c, |n, c| n.contestar(c, true));
                } else {
                    n.contestar(c, si);
                }
            }))
            .build(&l.k)
            .key(if si { "pregunta-si" } else { "pregunta-no" })
    };
    let mut en_orden: Vec<El> = no.map(|no| boton(no, false)).into_iter().collect();
    en_orden.push(boton(si, true));
    if mejor_no {
        en_orden.reverse();
    }
    let botones = row().gap(8.0).children(en_orden);
    // En estrecho los botones van debajo: al lado no dejarían leer un nombre largo.
    let caja = if l.compacto {
        col()
            .key("pregunta")
            .w_full()
            .px(16.0)
            .pb(MARCO + 4.0)
            .gap(10.0)
            .items_end()
    } else {
        tira(l, "pregunta").items_start()
    };
    let ancho = |e: El| if l.compacto { e.w_full() } else { e.grow(1.0) };
    Some(
        caja.role("group")
            .label(crate::idioma::dicho(dice.clone()))
            .child(
                ancho(col())
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        text(dice)
                            .font(l.k.ty.ui_medium)
                            .color(l.tk.tinta[0])
                            .wrap_anywhere(),
                    )
                    .child(
                        text(debajo)
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[1])
                            .wrap_anywhere()
                            .max_lines(6),
                    )
                    .children(campo)
                    .children(campos),
            )
            .child(botones),
    )
}

fn busca(v: &Ventana, l: &Lienzo) -> Option<El> {
    let b: &Busca = v.busca.as_ref()?;
    let (editable, cambia, manda) = (v.clave.clone(), v.clave.clone(), v.clave.clone());
    let falta = b.esta == Some(false) && !b.texto.text.is_empty();
    Some(
        tira(l, "buscar")
            .role("search")
            .label(t!("Buscar en la página"))
            .justify_end()
            .children(falta.then(|| {
                let dice = if l.compacto {
                    t!("No está")
                } else {
                    t!("No está en la página")
                };
                dato(l, dice).live_region(LiveRegion::Polite)
            }))
            .child(
                TextInput::new(&b.texto)
                    .label(t!("Buscar en la página"))
                    .placeholder(crate::vista::piezas::ayuda(t!("Buscar en la página")))
                    .width(None)
                    .on_edit(move |n: &mut Nav| {
                        match n.ventanas.iter().position(|v| v.clave == editable) {
                            Some(i) if n.ventanas[i].busca.is_some() => {
                                &mut n.ventanas[i].busca.get_or_insert_default().texto
                            }
                            _ => &mut n.suelta,
                        }
                    })
                    .on_change(move |n: &mut Nav, _: &mut Tx| n.buscar(Some(&cambia), false))
                    .on_submit(move |n: &mut Nav, _: &mut Tx| n.buscar(Some(&manda), false))
                    .build(&l.k)
                    .key("buscar-en-la-pagina")
                    .w(if l.compacto { 170.0 } else { 280.0 })
                    .shrink(),
            )
            .child(redondo(
                l,
                &icons::PUNTA_ARRIBA,
                t!("El anterior (⇧⌘G)"),
                "busca-antes",
                true,
                en(&v.clave, |n, c| {
                    n.buscar(c, true);
                }),
            ))
            .child(redondo(
                l,
                &icons::PUNTA_ABAJO,
                t!("El siguiente (⌘G)"),
                "busca-despues",
                true,
                en(&v.clave, |n, c| {
                    n.buscar(c, false);
                }),
            ))
            .child(redondo(
                l,
                &icons::QUITAR,
                t!("Dejar de buscar"),
                "busca-fuera",
                true,
                en(&v.clave, |n, c| {
                    n.cerrar_busca(c);
                }),
            )),
    )
}

// ---------------------------------------------------------------------------------------------- la página

fn pagina(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let radio = if l.compacto { 0.0 } else { l.tk.r_card };
    let caja = el()
        .key("pagina")
        .grow(1.0)
        .min_w(0.0)
        .w_full()
        .h_full()
        .radius(radio)
        .clip_rounded(radio);
    let Some(p) = v.actual() else { return caja };
    let sobre = |dentro: El, mar: Mar| {
        caja.clone()
            .fill(l.tk.panel())
            .border(1.0, l.tk.line[0])
            .child(marea_en(l, &n.agua, mar))
            .child(dentro)
    };
    if let Some(motivo) = &n.impedido {
        let dentro = mensaje(
            l,
            alerta(l),
            t!("El navegador no se puede abrir"),
            motivo,
            None,
        );
        return sobre(dentro, Mar::Calma);
    }
    if p.caida {
        let otra = Button::new(t!("Volver a cargarla"))
            .skin(principal(&l.k, &l.tk))
            .on_press(en(&v.clave, |n, c| n.recargar(c)))
            .build(&l.k)
            .key("recargar-caida");
        let dentro = mensaje(
            l,
            alerta(l),
            t!("La página se ha cerrado sola"),
            t!("Suele ser por falta de memoria. Las demás pestañas siguen como estaban."),
            Some(otra),
        );
        return sobre(dentro, Mar::Calma);
    }
    if let Some(fallo) = p.fallo {
        return sobre(de_un_fallo(n, v, p, l, fallo), Mar::Calma);
    }
    if n.espera_a_tor(p) {
        return sobre(a_la_espera_de_tor(n, v, l), Mar::Calma);
    }
    if p.en_blanco() {
        // El agua no pasa por detrás de lo que se lee: con una lista larga, se retira.
        let mar = if paneles::cabe_el_agua(n, v) {
            Mar::Calma
        } else {
            Mar::Bajamar
        };
        return sobre(paneles::inicio(n, v, l), mar);
    }
    if let Some(muestra) = &n.muestra {
        return caja
            .fill(Color::WHITE)
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .role("img")
                    .label(t!("La página"))
                    .pixels_fit(muestra, SurfaceFit::Fill),
            )
            .children(p.senalado.map(|donde| senal(l, donde)));
    }
    caja.role("document")
        .label(crate::idioma::dicho(p.titulo()))
        .native_view_under(&p.hueco)
        .children(p.senalado.map(|donde| senal(l, donde)))
}

/// Un marco alrededor de lo que el asistente va a tocar.
fn senal(l: &Lienzo, [x, y, ancho, alto]: [f64; 4]) -> El {
    const AIRE: f32 = 5.0;
    el().key("senal")
        .absolute(x as f32 - AIRE, y as f32 - AIRE)
        .w(ancho as f32 + 2.0 * AIRE)
        .h(alto as f32 + 2.0 * AIRE)
        .radius(l.tk.r_ctl)
        .border(3.0, l.tk.accent_fill)
        .inert()
        .a11y_hidden()
}

/// El dibujo de algo que no va, como en los visores y en el reproductor.
fn alerta(l: &Lienzo) -> El {
    let agua = (0.5, Agua::De(l.tk.warn));
    tramado_quieto(l, &icons::grande::ALERTA, 48.0, l.tk.tinta[0], agua)
}

pub(super) fn mensaje(l: &Lienzo, dibujo: El, titulo: &str, dice: &str, accion: Option<El>) -> El {
    col()
        .key("mensaje")
        .w_full()
        .h_full()
        .px(24.0)
        .pb(90.0)
        .gap(8.0)
        .center()
        .child(dibujo)
        .child(
            text(titulo)
                .role("heading")
                .font(l.k.ty.body_medium)
                .color(l.tk.tinta[0])
                .align(Align::Center)
                .wrap_anywhere()
                .max_w(460.0)
                .mt(6.0),
        )
        .child(
            text(dice)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .align(Align::Center)
                .wrap_anywhere()
                .max_w(430.0),
        )
        .children(accion.map(|a| a.mt(12.0)))
}

/// Una página que espera a que entre Tor: por dónde va, y qué pasa si no puede.
fn a_la_espera_de_tor(n: &Nav, v: &Ventana, l: &Lienzo) -> El {
    let otra_vez = || {
        Button::new(t!("Probar otra vez"))
            .skin(principal(&l.k, &l.tk))
            .on_press(en(&v.clave, |n, _| n.otra_vez_tor()))
            .build(&l.k)
            .key("tor-otra-vez")
    };
    let esperar = || {
        Button::new(t!("Esperar a Tor"))
            .on_press(en(&v.clave, |n, _| n.esperar_a_tor()))
            .build(&l.k)
            .key("esperar-a-tor")
    };
    match &n.tor {
        Some(Tor::Avisando) => {
            return mensaje(
                l,
                alerta(l),
                t!("Tor no responde. Sigo por tu conexión normal"),
                t!(
                    "En unos segundos se abre la página, y la web verá tu dirección. Va con una sesión nueva: nada de lo que has hecho por Tor."
                ),
                Some(esperar()),
            );
        }
        Some(Tor::Esperando) => {
            return mensaje(
                l,
                alerta(l),
                t!("Esperando a Tor"),
                t!("No responde, y se sigue intentando. La página se abre en cuanto vuelva."),
                Some(otra_vez()),
            );
        }
        // Lo demás ya se abre por la normal.
        Some(Tor::Normal) => {
            return mensaje(
                l,
                alerta(l),
                t!("Esta web solo está dentro de Tor"),
                t!(
                    "Tor no responde ahora, y por tu conexión no se llega a ella. Se abre en cuanto vuelva."
                ),
                Some(otra_vez()),
            );
        }
        _ => {}
    }
    if let Some(Tor::No(motivo)) = &n.tor {
        let dice =
            tf!("Motivo: {motivo}. Se sigue intentando, y la página se abre en cuanto entre.");
        return mensaje(
            l,
            alerta(l),
            t!("No se puede entrar en Tor"),
            &dice,
            Some(otra_vez()),
        );
    }
    let titulo = match &n.tor {
        Some(Tor::Volviendo) => t!("Volviendo a conectar con Tor").to_owned(),
        Some(Tor::Conectando(va)) if *va > 0 => tf!("Conectando con Tor, {va} %"),
        _ => t!("Conectando con Tor").to_owned(),
    };
    let dice = if n.tor_tarda {
        t!(
            "Tarda más de lo normal: puede que esta red no deje entrar en Tor. La página se abre en cuanto entre."
        )
    } else {
        t!("La página se abre en cuanto entre. La primera vez puede tardar un minuto.")
    };
    mensaje(l, olita(l), &titulo, dice, n.tor_tarda.then(otra_vez))
}

/// La que puede estar cortando el operador: qué se está haciendo o qué se le pregunta a la persona.
fn de_un_corte(v: &Ventana, l: &Lienzo, sitio: &str, corte: &Corte) -> Option<El> {
    let titulo = tf!("{sitio} no contesta");
    Some(match corte {
        Corte::Probando => mensaje(
            l,
            olita(l),
            &titulo,
            t!("Parece que la corta tu operador. Pruebo por Tor, y puede tardar unos segundos."),
            None,
        ),
        Corte::Preguntar => {
            let boton = |dice: &'static str, clave: &'static str, si: bool| {
                Button::new(crate::idioma::dicho(dice))
                    .on_press(en(&v.clave, move |n, c| n.quiere_cortadas(c, si)))
                    .build(&l.k)
                    .key(clave)
            };
            let abrir = Button::new(t!("Abrirla por Tor"))
                .skin(principal(&l.k, &l.tk))
                .on_press(en(&v.clave, |n, c| n.quiere_cortadas(c, true)))
                .build(&l.k)
                .key("cortada-si");
            let botones = row()
                .gap(8.0)
                .flex_wrap()
                .justify_center()
                .child(abrir)
                .child(boton(t!("No, gracias"), "cortada-no", false));
            mensaje(
                l,
                alerta(l),
                &titulo,
                t!(
                    "Puede que la corte tu operador. Por Tor va sin sesiones ni claves. Lo que digas vale siempre. Se cambia en Ajustes de Undaload."
                ),
                Some(botones),
            )
        }
        Corte::TorNoPuede(motivo) => mensaje(
            l,
            alerta(l),
            &tf!("Tu operador corta {sitio}"),
            &tf!("Por Tor tampoco se ha podido: {motivo}."),
            Some(
                Button::new(t!("Probar otra vez"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(en(&v.clave, |n, c| n.recargar(c)))
                    .build(&l.k)
                    .key("probar-otra-vez"),
            ),
        ),
        Corte::PorTor | Corte::No => return None,
    })
}

fn de_un_fallo(n: &Nav, v: &Ventana, p: &Pestana, l: &Lienzo, fallo: Fallo) -> El {
    let sitio = direccion::sitio(p.url()).unwrap_or_else(|| t!("Esa web").to_owned());
    if let Some(dicho) = p.corte.as_ref().and_then(|c| de_un_corte(v, l, &sitio, c)) {
        return dicho;
    }
    let puede = n.por != Por::Tor && v.privada.is_none();
    let sin_cifrar = |rotulo: &'static str| {
        Button::new(crate::idioma::dicho(rotulo))
            .on_press(en(&v.clave, |n, c| n.pulsar_si(c, Nav::sin_cifrar)))
            .build(&l.k)
            .key("entrar-sin-cifrar")
    };
    let otra_vez = Button::new(t!("Probar otra vez"))
        .skin(principal(&l.k, &l.tk))
        .on_press(en(&v.clave, |n, c| n.recargar(c)))
        .build(&l.k)
        .key("probar-otra-vez");
    let (titulo, dice, accion) = match fallo {
        Fallo::SinRed => (
            t!("Tu Mac no tiene conexión").to_owned(),
            t!("En cuanto vuelva, prueba otra vez.").to_owned(),
            Some(otra_vez),
        ),
        Fallo::NoContesta => (
            if n.puede_cambiar_de_salida(p) {
                tf!("{sitio} no contesta por Tor")
            } else {
                tf!("{sitio} no contesta")
            },
            match &n.por {
                Por::Tor if p.por_mi_conexion() => {
                    t!("Puede estar caída, o la dirección mal escrita.").to_owned()
                }
                Por::Normal if p.por_tor() => {
                    t!("La corta tu operador, y por Tor tampoco contesta.").to_owned()
                }
                Por::Normal => t!("Puede estar caída, o la dirección mal escrita.").to_owned(),
                Por::Tor if n.relevado() => {
                    t!("Puede estar caída, o la dirección mal escrita.").to_owned()
                }
                Por::Vpn(_) => t!(
                    "Puede estar caída, o haberse cortado tu VPN. Por fuera de ella no se intenta."
                )
                .to_owned(),
                Por::Proxy => t!("Puede estar caída, o no dejarte ir tu proxy. Por fuera de él no se \
                               intenta.")
                    .to_owned(),
                Por::Tor => t!("Puede estar caída, o no dejar entrar a quien va por Tor. Por tu conexión no se intenta sin que \
                             lo digas, y la web vería tu dirección.")
                    .to_owned(),
            },
            Some(
                row()
                    .gap(8.0)
                    .flex_wrap()
                    .justify_center()
                    .children(if n.puede_cambiar_de_salida(p) {
                        otros_caminos(v, l)
                    } else {
                        Vec::new()
                    })
                    .child(otra_vez)
                    // Una web antigua no contesta a lo cifrado, y no hay otra forma de saberlo.
                    .children(puede.then(|| sin_cifrar(t!("Probar sin cifrar")))),
            ),
        ),
        Fallo::Certificado => (
            tf!("No está claro que sea {sitio}"),
            t!("Su certificado no vale: puede estar caducado, o puede haber alguien en medio haciéndose pasar por \
             ella. No se abre.")
                .to_owned(),
            Some(otra_vez),
        ),
        Fallo::SinCifrar => {
            let accion = puede.then(|| sin_cifrar(t!("Entrar sin cifrar")));
            let dice = if puede {
                t!("Sin cifrar, quien esté en tu red puede ver lo que lees y cambiar lo que recibes. No escribas \
                 ahí nada que no dirías en alto.")
            } else {
                t!("Sin cifrar lo leería quien lleva tu salida, y por eso aquí no se abre.")
            };
            (tf!("{sitio} no se abre cifrada"), dice.to_owned(), accion)
        }
    };
    mensaje(l, alerta(l), &titulo, &dice, accion)
}

// ------------------------------------------------------------------------------------------- lo que flota

/// Lo que se propone al escribir: lo marcado y por donde ya se ha pasado.
fn propuestas(n: &Nav, v: &Ventana, l: &Lienzo, botones: f32) -> Option<El> {
    if !v.escribiendo || v.barra.selected().len() == v.barra.text.len() {
        return None;
    }
    let salen = n.proponer(&v.barra.text);
    if salen.is_empty() {
        return None;
    }
    let lv = l.en_vidrio();
    let mut lista = col()
        .key("propuestas")
        .role("listbox")
        .active_descendant(format!("propuesta-{}", v.propuesta.unwrap_or(0)))
        .label(t!("Páginas que ya conoces"))
        .padding(6.0)
        .gap(2.0);
    for (i, p) in salen.into_iter().enumerate() {
        let (clave, url) = (v.clave.clone(), p.url.clone());
        let elegida = v.propuesta == Some(i);
        let mut fila = row()
            .key(format!("propuesta-{i}"))
            .role("option")
            .a11y_selected(elegida)
            .label(crate::idioma::dicho(format!(
                "{}, {}",
                p.titulo,
                libro::visible(&p.url)
            )))
            .w_full()
            .h(l.fila(34.0))
            .px(10.0)
            .gap(10.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .tab_index(-1)
            // La pulsación no le quita el teclado a la barra: al perderlo, la lista se iría antes de abrirse nada.
            .keeps_text_selection()
            .on_press(move |n: &mut Nav| n.ir(Some(&clave), &url))
            .child(
                icon(
                    if p.marcada {
                        &icons::MARCADOR
                    } else {
                        &icons::RELOJ
                    },
                    15.0,
                )
                .color(lv.tk.tinta[1]),
            )
            .child(
                text(if p.titulo.is_empty() {
                    libro::visible(&p.url)
                } else {
                    p.titulo
                })
                .font(l.k.ty.ui)
                .color(lv.tk.tinta[0])
                .truncate()
                .shrink(),
            )
            .child(
                text(libro::visible(&p.url))
                    .font(l.k.ty.text_small)
                    .color(lv.tk.tinta[1])
                    .truncate()
                    .grow(1.0)
                    .min_w(60.0),
            );
        fila = if elegida {
            fila.fill(lv.tk.fill[2])
        } else {
            fila.hover_fill(lv.tk.fill[1])
        };
        lista = lista.child(fila);
    }
    let (x, y, ancho) = if l.compacto {
        (MARCO, l.k.text_size(BARRA + 4.0), l.ancho - 2.0 * MARCO)
    } else {
        let ancho = (l.ancho - 420.0).clamp(320.0, 760.0);
        (
            ((l.ancho - ancho) / 2.0).max(botones),
            l.k.text_size(PESTANAS) + l.k.text_size(BARRA) - 2.0,
            ancho,
        )
    };
    Some(cristal(&lv, lista.w(ancho)).absolute(x, y))
}

/// Encima de una página que ya se ve: lo que falta para seguir por la conexión normal, y con qué pararlo.
fn aviso_de_tor(n: &Nav, v: &Ventana, l: &Lienzo) -> Option<El> {
    let ya_lo_dice = v.actual().is_some_and(|p| n.espera_a_tor(p));
    if n.por != Por::Tor || n.tor != Some(Tor::Avisando) || ya_lo_dice {
        return None;
    }
    let la = l.en_vidrio();
    let ancho = (l.ancho - 32.0).min(420.0);
    let pieza = cristal(
        &la,
        row()
            .w(ancho)
            .pl(14.0)
            .pr(8.0)
            .py(9.0)
            .gap(10.0)
            .items_center()
            .child(icon(&icons::ALERTA, 16.0).color(la.tk.warn))
            .child(
                text(t!("Tor no responde. Sigo por tu conexión normal"))
                    .font(la.k.ty.ui_medium)
                    .color(la.tk.tinta[0])
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                Button::new(t!("Esperar a Tor"))
                    .on_press(en(&v.clave, |n, _| n.esperar_a_tor()))
                    .build(&la.k)
                    .key("esperar-a-tor"),
            ),
    )
    .key("aviso-de-tor")
    .role("alert")
    .live_region(LiveRegion::Assertive);
    Some(pieza.pin(Some((l.ancho - ancho) / 2.0), None, None, Some(22.0)))
}

fn aviso(v: &Ventana, l: &Lienzo) -> Option<El> {
    let a = v.aviso.as_ref()?;
    let la = l.en_vidrio();
    let (icono, color) = match a.tono {
        Tono::Bien => (&icons::HECHO, la.tk.ok),
        Tono::Mal => (&icons::ALERTA, la.tk.bad),
    };
    let ancho = (l.ancho - 32.0).min(380.0);
    let pieza = cristal(
        &la,
        row()
            .w(ancho)
            .pl(14.0)
            .pr(8.0)
            .py(11.0)
            .gap(10.0)
            .items_center()
            .child(icon(icono, 16.0).color(color))
            .child(
                text(a.texto.clone())
                    .font(la.k.ty.ui_medium)
                    .color(la.tk.tinta[0])
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                IconButton::new(&icons::QUITAR)
                    .variant(IconButtonVariant::GhostMuted)
                    .dice(t!("Cerrar el aviso"))
                    .on_press(en(&v.clave, |n, c| {
                        if let Some(v) = n.de_mut(c) {
                            v.aviso = None;
                        }
                    }))
                    .build(&la.k)
                    .key("cerrar-aviso"),
            ),
    )
    .key("aviso")
    .role("status")
    .live_region(LiveRegion::Polite);
    Some(pieza.pin(Some((l.ancho - ancho) / 2.0), None, None, Some(22.0)))
}

/// Cómo se ve lo que se lee sin distracciones: con las tintas del tema y la letra del Mac.
pub fn estilo_de_lectura(n: &Nav) -> String {
    let oscuro = n.tema.oscuro(false);
    let tk = Tokens::con(
        oscuro,
        theme::Vista::default(),
        n.aspecto.aspecto(oscuro, true),
    );
    let velo = |c: Color, a: f32| Color { a, ..c }.hex();
    let css = |c: Color| velo(c, 1.0);
    let (papel, tinta, suave, acento) = (
        css(tk.cara()),
        css(tk.tinta[0]),
        css(tk.tinta[1]),
        css(tk.accent),
    );
    let (raya, elegido) = (velo(tk.tinta[1], 0.33), velo(tk.accent, 0.27));
    format!(
        ":host{{color-scheme:{}}}*{{box-sizing:border-box}}\
         main{{height:100%;overflow:auto;background:{papel};color:{tinta};outline:none;\
         font:19px/1.65 ui-serif,'New York',Georgia,serif;padding:56px 24px 96px}}\
         article{{max-width:66ch;margin:0 auto;overflow-wrap:anywhere}}\
         h1{{font:600 34px/1.2 system-ui;margin:0 0 8px;text-wrap:balance}}\
         h2,h3,h4{{font:600 22px/1.3 system-ui;margin:1.8em 0 .5em}}\
         .sitio{{font:14px/1.4 system-ui;color:{suave};margin:0 0 32px}}\
         p,ul,ol,blockquote,pre,figure,table{{margin:0 0 1.1em}}a{{color:{acento};text-underline-offset:.15em}}\
         img{{max-width:100%;height:auto;border-radius:8px}}figcaption{{font:14px/1.4 system-ui;color:{suave}}}\
         blockquote{{padding:0 1.2em;font-style:italic;color:{suave}}}\
         pre{{overflow:auto;font:15px/1.5 ui-monospace,monospace;padding:14px 16px;border:1px solid {raya};\
         border-radius:8px}}code{{font:.88em ui-monospace,monospace}}\
         table{{border-collapse:collapse;display:block;overflow:auto;font:16px/1.4 system-ui}}\
         td,th{{border:1px solid {raya};padding:6px 10px;text-align:left}}hr{{border:0;border-top:1px solid {raya}}}\
         ::selection{{background:{elegido}}}",
        if oscuro { "dark" } else { "light" }
    )
}

/// Con qué se dice cómo está el filtro.
pub(super) fn del_filtro(n: &Nav, l: &Lienzo) -> El {
    match &n.filtro {
        Filtro::Preparando => row().gap(8.0).items_center().child(olita(l)).child(dato(
            l,
            t!("Preparando el filtro completo. Los rastreadores más corrientes ya se cortan"),
        )),
        Filtro::Puesto => estado(l, &icons::HECHO, t!("Anuncios y rastreo fuera"), l.tk.ok),
        Filtro::Falta(motivo) => estado(
            l,
            &icons::ALERTA,
            tf!(
                "El filtro completo no está: {motivo}. Los rastreadores más corrientes sí se cortan"
            ),
            l.tk.warn,
        ),
    }
}
