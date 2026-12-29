//! La música: a toda ventana, en una barra abajo y en su ventana pequeña. Son la misma pieza a tres tamaños:
//! la carátula, qué suena, su onda para moverse por ella y los mandos.

mod cola;
mod editar;
mod letra;
mod podcast;
mod seccion;
mod sonido;

use std::path::Path;
use std::sync::LazyLock;

use crate::idioma::text;
use rune::{
    Align, Color, Curve, Cx, Drag, Easing, El, ElementShader, FocusGroupAxis, FocusGroupMove,
    Phase, Pixels, ShaderSpec, SurfaceFit, TextStyle, Transition, Tx, col, el, row,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Menu, MenuItem, Placement,
    SegmentedControl, Slider,
};
use undaload_engines::onda::TRAMOS;
use undaload_estampas::Obra;
use undaload_sources::Category;

use super::dialogos::campo_con_titulo;
use super::marea::tintas;
use super::piezas::{cristal, cuenta, pestana, principal};
use super::tinta::{Ajustes, con_tinta};
use super::vidrio::{HACIA_ARRIBA, de_vidrio, desplegar, entrar_en_la_lista};
use super::{CABECERA, Lienzo};
use crate::estampas::Foto;
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::musica::cola::{Repetir, Tema};
use crate::musica::indice::Album;
use crate::musica::{self, Desplegado, Dormir, Panel, Sitio};
use crate::reproduccion::{self, Viendo};
use crate::state::State;
use crate::vista::piezas::Dice as _;

pub(crate) use seccion::DeMusica;
pub use seccion::seccion;
pub(super) use seccion::teclear;

pub(crate) static MAREJADA: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("marejada.wgsl")));
pub(crate) static SONIDO: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("sonido.wgsl")));
/// Mientras no se sabe cómo suena, una tira vacía.
static NADA: LazyLock<Pixels> =
    LazyLock::new(|| Pixels::from_rgba(TRAMOS as u32, 1, vec![0; TRAMOS * 4]));

/// Lo más ancha que llega a ser la cápsula de abajo.
const CAPSULA: f32 = 940.0;
/// Alto que ocupa la cápsula con su margen.
const ALTO_CAPSULA: f32 = 164.0;
/// Lo que mide la barra.
pub(super) const BARRA: [f32; 2] = [560.0, 62.0];
/// Lo que ocupa la hora que se señala.
const ANCHO_HORA: f32 = 64.0;

/// Lo que se separan los desplegables de su botón: lo justo para no tapar la onda.
fn encima(l: &Lienzo) -> f32 {
    if l.compacto { 14.0 } else { 70.0 }
}

pub(super) fn boton(icono: &'static rune::Icon, nombre: impl Into<String>) -> IconButton {
    IconButton::new(icono)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .dice(nombre.into())
}

/// Un botón que se queda puesto: además del tono, lleva una marca debajo.
fn puesto(l: &Lienzo, boton: El, si: bool) -> El {
    boton.children(si.then(|| {
        row()
            .pin(Some(0.0), None, Some(0.0), Some(3.0))
            .justify_center()
            .inert()
            .a11y_hidden()
            .child(el().size(4.0, 4.0).radius(2.0).fill(l.tk.accent))
    }))
}

/// La carátula de una canción, cuadrada. Sin ella, una portada hecha de puntos.
pub(super) fn caratula(
    s: &State,
    l: &Lienzo,
    ruta: Option<&Path>,
    de: &str,
    lado: f32,
    radio: f32,
) -> El {
    let m = &s.musica;
    let foto = ruta.map_or(Foto::No, |r| musica::foto_de_caratula(s, r));
    let album = ruta
        .and_then(|r| m.indice.en(r))
        .and_then(|i| m.indice.album_de(i));
    // La de un disco es la misma en todas partes.
    let obra = album.map_or_else(|| crate::estampas::obra(Category::Music, de), de_un_disco);
    cuadro(s, l, foto, obra, lado, radio)
}

/// Lo que se sabe de un disco para dibujarlo.
fn de_un_disco(a: &Album) -> Obra<'_> {
    let categoria = if a.libro {
        Category::Libros
    } else {
        Category::Music
    };
    Obra {
        genero: Some(&a.genero),
        autor: Some(&a.artista),
        ..crate::estampas::obra(categoria, &a.titulo)
    }
}

/// Desde este lado, la carátula se enseña tal como es: es la que suena, a lo grande.
const A_LO_GRANDE: f32 = 260.0;

/// Un cuadro con la carátula pasada a puntos o, si no la hay, con lo que dice el disco.
fn cuadro(s: &State, l: &Lienzo, foto: Foto<'_>, obra: Obra<'_>, lado: f32, radio: f32) -> El {
    let marco = el()
        .key("caratula")
        .size(lado, lado)
        .radius(radio)
        .clip_rounded(radio)
        .a11y_hidden();
    if let (Foto::Lista(_, numero), true) = (foto, lado >= A_LO_GRANDE) {
        s.caratulas.se_ve_en_color(numero);
    }
    match foto {
        Foto::Lista(imagen, _) if lado >= A_LO_GRANDE => marco.fill(l.tk.bg[1]).child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .pixels_fit(imagen.pixels(), SurfaceFit::Fill)
                .inert(),
        ),
        foto => {
            let tema = super::portadas::Tema {
                foto,
                ..super::portadas::Tema::de(obra, obra.titulo)
            };
            marco.child(super::portadas::portada(s, l, tema, [lado, lado], radio))
        }
    }
}

/// La onda, que es también la barra de tiempo: se pulsa, se arrastra y se mueve con las flechas. `alto` es lo
/// que mide y `lado`, el de cada punto.
fn onda(s: &State, l: &Lienzo, alto: f32, lado: f32) -> El {
    let v = s.viendo.as_ref().filter(|_| musica::abierta(s));
    let t = s.musica.cola.actual();
    let dura = v
        .and_then(|v| v.duracion)
        .or(t.and_then(|t| t.dura))
        .unwrap_or(0.0);
    let parte = if dura > 0.0 {
        (s.musica.segundo / dura).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let tira = s.musica.onda.tira();
    let ajustes = Ajustes::new().f32(lado);
    let ajustes = match v {
        Some(v) => ajustes.live_f32(&v.visto),
        None => ajustes.f32(parte),
    };
    let ajustes = ajustes
        .live_f32(&s.musica.senal.parte)
        .f32(if tira.is_some() { 1.0 } else { 0.0 });
    let ajustes = tintas(&l.tk.marea, ajustes)
        .color(l.tk.tinta[0])
        .color(l.tk.accent);
    let mut pieza = el()
        .key("onda")
        .role("slider")
        .label(t!("Por dónde va"))
        .focusable(dura > 0.0)
        .focus_ring(2.0, 3.0, l.tk.accent)
        .h(alto)
        .w_full()
        .shader(
            ElementShader::new(&*SONIDO)
                .texture(tira.unwrap_or(&NADA))
                .uniforms(ajustes.de_rune())
                .hide_while_compiling(),
        )
        .range_value(
            v.map_or(s.musica.segundo, Viendo::ahora),
            0.0,
            dura.max(1e-6),
        )
        .range_step(reproduccion::salto(s));
    if let Some(v) = v {
        pieza = pieza.live_range_value(&v.segundo).a11y_value(tf!(
            "{} de {}",
            formato::reloj(v.ahora() as u64),
            formato::reloj(dura as u64)
        ));
    }
    if dura <= 0.0 {
        return pieza;
    }
    let en = move |x: f32, w: f32| f64::from((x / w.max(1.0)).clamp(0.0, 1.0)) * dura;
    pieza
        .on_step(|s: &mut State, pasos, _| {
            let paso = reproduccion::salto(s);
            ir(s, |t| t + f64::from(pasos) * paso, true);
        })
        .on_set_value(|s: &mut State, valor, _| ir(s, |_| valor, true))
        .on_pointer_move_local(move |s: &mut State, p: rune::PointerEvent, tx: &mut Tx| {
            if let Some(v) = &s.viendo {
                v.movido.set(true);
            }
            let parte = (p.x / p.w.max(1.0)).clamp(0.0, 1.0);
            s.musica.senal.parte.set(parte);
            s.musica
                .senal
                .en
                .set([p.x.clamp(0.0, p.w) - ANCHO_HORA / 2.0, 0.0]);
            s.musica
                .senal
                .dicho
                .set(formato::reloj(en(p.x, p.w) as u64));
            tx.live_only();
        })
        .on_hover_change(|s: &mut State, dentro, _: &mut Tx| {
            s.musica.senal.encima = dentro;
            if !dentro {
                s.musica.senal.parte.set(-1.0);
            }
        })
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let destino = en(d.x, d.w);
            match d.phase {
                Phase::Down | Phase::Move => {
                    if d.phase == Phase::Down {
                        d.data = s.viendo.as_ref().map_or(0.0, |v| v.ahora() as f32);
                    }
                    // Mientras se arrastra suena lo de antes: a saltos se oirían trozos.
                    if let Some(v) = &mut s.viendo {
                        v.arrastre = Some(destino);
                        v.poner_reloj();
                    }
                    tx.instant();
                }
                Phase::Up => {
                    let destino = if d.cancelled() {
                        f64::from(d.data)
                    } else {
                        destino
                    };
                    if let Some(v) = &mut s.viendo {
                        v.arrastre = None;
                    }
                    ir(s, |_| destino, true);
                }
            }
        })
}

/// Va a un segundo, aunque el reproductor esté cerrado: entonces empezará por ahí.
fn ir(s: &mut State, a: impl FnOnce(f64) -> f64, exacto: bool) {
    if musica::abierta(s) {
        let t = s.viendo.as_ref().map_or(0.0, Viendo::ahora);
        reproduccion::ir_a(s, a(t), exacto);
    } else {
        let dura = s.musica.cola.actual().and_then(|t| t.dura).unwrap_or(0.0);
        s.musica.segundo = a(s.musica.segundo).clamp(0.0, dura);
    }
}

/// La onda con lo que se señala escrito encima.
fn onda_con_hora(s: &State, l: &Lienzo, alto: f32, lado: f32) -> El {
    let hora = s.musica.senal.encima.then(|| {
        row()
            .key("hora-senalada")
            .pin(Some(0.0), Some(-26.0), Some(0.0), None)
            .h(22.0)
            .inert()
            .a11y_hidden()
            .child(
                text(s.musica.senal.dicho.get().to_string())
                    .live_text(&s.musica.senal.dicho)
                    .live_offset(&s.musica.senal.en)
                    .font(l.k.ty.text_small_medium)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[0])
                    .align(Align::Center)
                    .w(ANCHO_HORA),
            )
    });
    el().grow(1.0)
        .min_w(0.0)
        .child(onda(s, l, alto, lado))
        .children(hora)
}

/// Por dónde va lo que suena, en la barra. Se mueve sin volver a montarla.
fn por_donde_va(s: &State, l: &Lienzo) -> El {
    let v = s.viendo.as_ref().filter(|_| musica::abierta(s));
    match v {
        Some(v) => text(v.reloj[0].get().to_string()).live_text(&v.reloj[0]),
        None => text(formato::reloj(s.musica.segundo as u64)),
    }
    .key("tiempo-barra")
    // Va dentro de un botón: su nombre cambiaría a cada segundo.
    .a11y_hidden()
    .font(l.k.ty.text_small)
    .font_features([(*b"tnum", 1)])
    .color(l.tk.tinta[1])
}

fn hora(s: &State, l: &Lienzo, cual: usize) -> El {
    let v = s.viendo.as_ref().filter(|_| musica::abierta(s));
    let larga = v
        .and_then(|v| v.duracion)
        .or_else(|| s.musica.cola.actual().and_then(|t| t.dura))
        .is_some_and(|d| d >= 3_600.0);
    if let Some(v) = v {
        v.decir_lo_que_dura(s.preferencias.dice_lo_que_dura);
    }
    let base = match v {
        Some(v) => text(v.reloj[cual].get().to_string()).live_text(&v.reloj[cual]),
        None => {
            let dura = s.musica.cola.actual().and_then(|t| t.dura).unwrap_or(0.0);
            let que = if cual == 0 {
                formato::reloj(s.musica.segundo as u64)
            } else {
                crate::reproduccion::lo_que_queda(
                    s.preferencias.dice_lo_que_dura,
                    s.musica.segundo,
                    dura,
                )
            };
            text(que)
        }
    };
    let base = base
        .font(l.k.ty.text_small)
        .font_features([(*b"tnum", 1)])
        .color(l.tk.tinta[1])
        .align(if cual == 0 { Align::Start } else { Align::End })
        .w(l.k.text_size(if larga { 72.0 } else { 56.0 }));
    if cual == 0 {
        base
    } else {
        super::reproductor::lo_que_queda(l, s.preferencias.dice_lo_que_dura, base)
    }
}

pub(super) fn pausa(s: &State, l: &Lienzo, lado: f32) -> El {
    let titulo = s
        .musica
        .cola
        .actual()
        .map(|t| t.titulo.clone())
        .unwrap_or_default();
    let (icono, nombre) = if musica::sonando(s) {
        (&icons::PAUSAR, tf!("Pausar {titulo}"))
    } else {
        (&icons::SEGUIR, tf!("Seguir con {titulo}"))
    };
    IconButton::new(icono)
        .skin(principal(&l.k, &l.tk))
        .size_px(lado, lado)
        .dice(nombre)
        .on_press(musica::alternar)
        .build(&l.k)
        .radius(lado / 2.0)
        .key("pausa-musica")
}

fn aleatorio(s: &State, l: &Lienzo) -> El {
    let si = s.musica.cola.aleatorio;
    let b = boton(&icons::ALEATORIO, t!("Aleatorio (U)"))
        .pressed(si)
        .on_press(musica::alternar_aleatorio)
        .build(&l.k)
        .key("aleatorio");
    puesto(l, b, si)
}

fn repetir(s: &State, l: &Lienzo) -> El {
    let como = s.musica.cola.repetir;
    let icono = match como {
        Repetir::No | Repetir::Todo => &icons::REPETIR,
        Repetir::Una => &icons::REPETIR_UNA,
        Repetir::Parecido => &icons::SIN_FIN,
    };
    let b = boton(icono, format!("{} (R)", como.dicho()))
        .pressed(como != Repetir::No)
        .on_press(musica::alternar_repetir)
        .build(&l.k)
        .key("repetir");
    puesto(l, b, como != Repetir::No)
}

/// `con_tecla` dice también la suya: solo donde vale.
pub(super) fn paso(l: &Lienzo, adelante: bool, con_tecla: bool) -> El {
    let nombre = |que: &str, tecla: &str| {
        if con_tecla {
            format!("{que} ({tecla})")
        } else {
            que.to_owned()
        }
    };
    if adelante {
        boton(&icons::SIGUIENTE, nombre(t!("Canción siguiente"), "N"))
            .on_press(musica::siguiente)
            .build(&l.k)
            .key("pista-siguiente")
    } else {
        boton(&icons::PISTA_ANTERIOR, nombre(t!("Canción anterior"), "⇧N"))
            .on_press(musica::anterior)
            .build(&l.k)
            .key("pista-anterior")
    }
}

/// En un libro, saltos en lugar de canciones.
fn salto(s: &State, l: &Lienzo, adelante: bool) -> El {
    let paso = reproduccion::salto(s);
    let (icono, nombre, clave, cuanto) = if adelante {
        (
            &icons::ADELANTAR,
            tf!("Adelantar {paso} segundos"),
            "adelantar",
            paso,
        )
    } else {
        (
            &icons::RETROCEDER,
            tf!("Retroceder {paso} segundos"),
            "retroceder",
            -paso,
        )
    };
    boton(icono, nombre)
        .on_press(move |s: &mut State| ir(s, |t| t + cuanto, true))
        .build(&l.k)
        .key(clave)
}

fn favorita(s: &State, l: &Lienzo) -> Option<El> {
    let c = musica::ficha_de_lo_que_suena(s)?;
    let si = c.oida.favorita;
    Some(
        boton(
            if si {
                &icons::lleno::FAVORITO
            } else {
                &icons::FAVORITO
            },
            if si {
                t!("Quitar de favoritas (B)")
            } else {
                t!("Marcar como favorita (B)")
            },
        )
        .pressed(si)
        .on_press(musica::alternar_favorita_actual)
        .build(&l.k)
        .key("favorita"),
    )
}

/// Botón con las velocidades. Al desplegarse va en `capas`.
fn velocidad(s: &State, l: &Lienzo, capas: &mut Vec<El>) -> El {
    let actual = reproduccion::velocidad(s);
    let escrita = reproduccion::velocidad_escrita(actual);
    let abrir = Button::new(crate::idioma::dicho(escrita.clone()))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Velocidad: {escrita}")))
        .help(t!("Velocidad"))
        .font_features([(*b"tnum", 1)]);
    let mut menu = desplegable(
        s,
        l,
        ("velocidad-musica", t!("Velocidad")),
        abrir,
        Desplegado::Velocidad,
    )
    .min_width(132.0);
    for v in reproduccion::VELOCIDADES {
        let nombre = reproduccion::velocidad_escrita(v);
        menu = menu.item(
            MenuItem::new(if v == 1.0 {
                tf!("{nombre} · normal")
            } else {
                nombre.clone()
            })
            .key(format!("velocidad-{nombre}"))
            .radio((v - actual).abs() < 0.01)
            .on_select(move |s: &mut State| {
                reproduccion::poner_velocidad(s, v);
                s.musica.desplegado = None;
            }),
        );
    }
    desplegar(l, capas, HACIA_ARRIBA, |k, capas| menu.build(k, capas))
}

/// Un menú de los de la música: abierto, si es el que toca.
fn desplegable(
    s: &State,
    l: &Lienzo,
    (clave, nombre): (&'static str, &str),
    abrir: El,
    cual: Desplegado,
) -> Menu {
    Menu::new(clave)
        .label(crate::idioma::dicho(nombre))
        .trigger(abrir)
        .placement(Placement::TopEnd)
        .gutter(encima(l))
        .open(s.musica.desplegado == Some(cual))
        .modal(false)
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| {
            musica::desplegar(s, cual);
            if s.musica.desplegado == Some(cual) {
                entrar_en_la_lista(tx, clave);
            }
        })
        .on_close(move |s: &mut State| {
            s.musica.desplegado.take_if(|d| *d == cual);
        })
}

/// El temporizador de sueño.
fn dormir(s: &State, l: &Lienzo, capas: &mut Vec<El>) -> El {
    let puesto_ya = s.musica.dormir;
    let dicho = match puesto_ya {
        None => t!("Temporizador de sueño").to_owned(),
        Some(Dormir::A(hora, _)) => {
            let falta = hora.saturating_duration_since(std::time::Instant::now());
            tf!("Se apaga en {} min", (falta.as_secs_f64() / 60.0).ceil())
        }
        Some(Dormir::AlAcabar) => t!("Se para al acabar esta").to_owned(),
        Some(Dormir::AlCapitulo(_)) => t!("Se para al acabar el capítulo").to_owned(),
    };
    let abrir = boton(&icons::TEMPORIZADOR, dicho.clone())
        .pressed(puesto_ya.is_some())
        .build(&l.k);
    let abrir = puesto(l, abrir, puesto_ya.is_some());
    let mut menu = desplegable(
        s,
        l,
        ("dormir", t!("Temporizador de sueño")),
        abrir,
        Desplegado::Dormir,
    )
    .min_width(220.0);
    if puesto_ya.is_some() {
        menu = menu
            .group_label(dicho)
            .item(
                MenuItem::new(t!("Quitar el temporizador"))
                    .key("dormir-nunca")
                    .on_select(|s: &mut State| musica::dormir(s, None)),
            )
            .separator();
    }
    for minutos in [10_u64, 20, 30, 45, 60, 90] {
        menu = menu.item(
            MenuItem::new(tf!("Dentro de {minutos} minutos"))
                .key(format!("dormir-{minutos}"))
                .on_select(move |s: &mut State| musica::dormir_en(s, minutos)),
        );
    }
    menu = menu.separator();
    if musica::capitulo(s).is_some() {
        menu = menu.item(
            MenuItem::new(t!("Al acabar el capítulo"))
                .key("dormir-capitulo")
                .on_select(musica::dormir_al_capitulo),
        );
    }
    menu = menu.item(
        MenuItem::new(if musica::es_libro(s) {
            t!("Al acabar este archivo")
        } else {
            t!("Al acabar esta canción")
        })
        .key("dormir-esta")
        .on_select(|s: &mut State| musica::dormir(s, Some(Dormir::AlAcabar))),
    );
    menu = menu.separator().item(
        MenuItem::new(tf!(
            "Cada noche, a los {} min",
            s.preferencias.cine.noche.minutos
        ))
        .key("dormir-noche")
        .checked(s.preferencias.cine.noche.siempre)
        .on_select(reproduccion::detras::alternar_noche),
    );
    desplegar(l, capas, HACIA_ARRIBA, |k, capas| menu.build(k, capas))
}

/// Lo que se ve en lugar de la imagen cuando solo suena algo: el mar, la carátula y la letra o la cola.
pub(super) fn escenario(s: &State, l: &Lienzo, v: &Viendo) -> El {
    let fondo = Color::srgb_u8(7, 11, 13);
    let sala = el()
        .key("escenario-musica")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(fondo)
        .child(recoge_clics())
        .child(mar(s, l));
    if l.compacto {
        return sala.child(estrecho(s, l, v));
    }
    let libre = l.alto - CABECERA - ALTO_CAPSULA - 24.0;
    let lado = (libre - 86.0).clamp(150.0, 360.0).min(l.ancho * 0.36);
    sala.child(
        row()
            .key("musica-centro")
            .absolute(0.0, CABECERA + 8.0)
            .w_full()
            .h(libre)
            .px((l.ancho * 0.085).clamp(28.0, 150.0))
            .gap((l.ancho * 0.07).clamp(32.0, 110.0))
            .items_center()
            // La letra tiene un ancho máximo: en una ventana grande, lo que sobra se reparte a los dos lados.
            .justify_center()
            .child(
                col()
                    .key("musica-quien")
                    .w(lado)
                    .gap(18.0)
                    .child(grande(s, l, lado))
                    .child(rotulo(s, l)),
            )
            .child(
                col()
                    .key("musica-al-lado")
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .max_w(620.0)
                    .gap(10.0)
                    .child(pestanas(s, l))
                    .child(al_lado(s, l, v, sobre_el_mar(l, ALTO_CAPSULA + 16.0))),
            ),
    )
}

/// Lo que mide el mar de la música.
fn alto_del_mar(l: &Lienzo) -> f32 {
    (l.alto * 0.46).min(460.0)
}

/// Lo que tiene que acabar antes la letra para no pisar el mar, que deshecho por arriba se ve en cinco sextos de su
/// alto. `abajo` es lo que hay entre donde acabaría y el pie de la ventana.
fn sobre_el_mar(l: &Lienzo, abajo: f32) -> f32 {
    (alto_del_mar(l) * 0.84 - abajo).max(0.0)
}

/// El mar de detrás, al pie. Lo mueve la música.
fn mar(s: &State, l: &Lienzo) -> El {
    let m = &s.musica.mar;
    // No llega a la letra ni al título: lo que se lee va siempre sobre fondo liso.
    let alto = alto_del_mar(l);
    let ajustes = Ajustes::new()
        .live_f32(&m.tiempo)
        .f32(3.5)
        .f32(if l.tk.dark { 0.52 } else { 0.44 })
        .f32(1.0);
    let pieza = el()
        .key("mar-de-la-musica")
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(alto)
        .inert()
        .a11y_hidden()
        // Por arriba se deshace: detrás de la letra y del título queda casi nada.
        .mask_fade_y(0.55, 0.0);
    let ajustes = tintas(&l.tk.marea, ajustes).live_vec4(&m.golpe);
    con_tinta(pieza, &MAREJADA, ajustes, None)
}

fn grande(s: &State, l: &Lienzo, lado: f32) -> El {
    let t = s.musica.cola.actual();
    let ruta = t.map(|t| t.pieza.ruta.clone());
    let en_disco = s.viendo.as_ref().and_then(Viendo::en_disco).or(ruta);
    let de = t.map(|t| {
        if t.album.is_empty() {
            &t.titulo
        } else {
            &t.album
        }
    });
    caratula(
        s,
        l,
        en_disco.as_deref(),
        de.map_or("", String::as_str),
        lado,
        16.0,
    )
    .border(1.0, l.tk.line[1])
    .shadow(18.0, 50.0, Color::BLACK.alpha(0.55))
    .key("caratula-grande")
}

/// Título, artista y disco, y si le gusta.
fn rotulo(s: &State, l: &Lienzo) -> El {
    row()
        .w_full()
        .gap(10.0)
        .items_start()
        .child(textos_del_rotulo(s, l, Align::Start).grow(1.0))
        .children(favorita(s, l))
}

fn textos_del_rotulo(s: &State, l: &Lienzo, lado: Align) -> El {
    let t = s.musica.cola.actual();
    let titulo = t.map(|t| t.titulo.clone()).unwrap_or_default();
    col()
        .min_w(0.0)
        .gap(3.0)
        .child(
            text(titulo.clone())
                .role("heading")
                .font(l.k.text(TextStyle::new(21.0, 650.0)))
                .color(l.tk.tinta[0])
                .align(lado)
                .wrap_anywhere()
                .max_lines(2)
                .help_when_truncated(titulo),
        )
        .child(
            text(t.map(de_quien).unwrap_or_default())
                .font(l.k.ty.body)
                .color(l.tk.tinta[1])
                .align(lado)
                .truncate(),
        )
}

/// «Artista · Disco».
fn de_quien(t: &Tema) -> String {
    [t.artista.as_str(), t.album.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Letra o capítulos, y cola.
fn pestanas(s: &State, l: &Lienzo) -> El {
    let cuantas = s.musica.cola.temas().len();
    let primera = if letra::hay_capitulos(s) {
        t!("Capítulos")
    } else {
        t!("Letra"; "de una canción")
    };
    let elegida = usize::from(s.musica.panel == Panel::Cola);
    row()
        .w_full()
        .items_center()
        .gap(12.0)
        .child(
            SegmentedControl::new(&[primera, t!("Cola")], Some(elegida))
                .key("panel-musica")
                .label(t!("Qué se ve al lado"))
                .icons(&[Some(&icons::LETRAS), Some(&icons::COLA)])
                // Cuántas son se lee en su cabecera al abrirla.
                .trailing(1, cuantas_en_la_cola(l, cuantas))
                .fit()
                .on_pick(|s: &mut State, i: usize, _: &mut Tx| {
                    let panel = if i == 1 { Panel::Cola } else { Panel::Letra };
                    musica::poner_panel(s, panel);
                })
                .build(&l.k),
        )
        .child(el().grow(1.0))
        .children(match s.musica.panel {
            Panel::Letra => letra::de_donde(s, l),
            // Con la columna estrecha, antes la cuenta que quedarse sin el botón.
            Panel::Cola => cola::cabecera(s, l, l.ancho >= 860.0),
        })
}

/// `mojado` es lo que de su sitio cae ya sobre el mar: la letra, que va sin fondo, acaba antes.
fn al_lado(s: &State, l: &Lienzo, v: &Viendo, mojado: f32) -> El {
    let dentro = match s.musica.panel {
        Panel::Cola => cola::lista(s, l, "cola-grande", 0),
        Panel::Letra if letra::hay_capitulos(s) => letra::capitulos(s, l, v),
        Panel::Letra => letra::letra(s, l),
    };
    let con_letra = s.musica.panel == Panel::Letra && !letra::hay_capitulos(s);
    let mojado = if con_letra && !s.musica.letra.vacio() {
        mojado
    } else {
        0.0
    };
    // Lo que sale y lo que entra no se leen a la vez.
    super::por_turnos(
        el().key(match s.musica.panel {
            Panel::Cola => "al-lado-cola",
            Panel::Letra => "al-lado-letra",
        })
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(mojado)
        .child(dentro.w_full().h_full()),
        super::Turno::Releva,
        s.oceano.quieto.get(),
    )
}

/// Cómo se reparten los mandos en una ventana estrecha. Lo que no cabe pasa a otra línea: nunca se sale de la tarjeta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reparto {
    /// Con poco alto, los tiempos van a los lados de la onda y la carátula, al lado de su título.
    baja: bool,
    /// Los de abajo, detrás de los de siempre y en su misma línea.
    juntos: bool,
    /// Los de abajo, en dos líneas: qué se ve, y los demás.
    partidos: bool,
}

impl Reparto {
    /// Por debajo de esto, los mandos de siempre tapaban la carátula y el título. Es también una ventana normal ampliada
    /// al doble.
    const BAJA: f32 = 560.0;
    /// Lo que miden los de abajo con la letra de siempre, en el idioma en que más ocupan, y cuánto crecen con ella.
    const ABAJO: (f32, f32) = (354.0, 0.7);
    /// Lo que necesitan todos en una línea.
    const TODOS: f32 = 584.0;

    fn de([ancho, alto]: [f32; 2], letra: f32) -> Self {
        let baja = alto < Self::BAJA;
        let crece = 1.0 + (letra - 1.0) * Self::ABAJO.1;
        Self {
            baja,
            juntos: baja && ancho >= Self::TODOS * crece,
            partidos: ancho - 36.0 < Self::ABAJO.0 * crece,
        }
    }

    /// Lo que ocupan al pie, con lo que los separa del borde y de lo de encima.
    fn pie(self, letra: f32) -> f32 {
        let linea = 28.0 + (letra - 1.0) * 16.0;
        if !self.baja {
            return 292.0 + if self.partidos { linea + 12.0 } else { 0.0 };
        }
        let lineas = match (self.juntos, self.partidos) {
            (true, _) => 0.0,
            (false, false) => 1.0,
            (false, true) => 2.0,
        };
        122.0 + lineas * (linea + 8.0)
    }
}

/// ¿Va en la cabecera el título de lo que suena, con la lista abierta? Solo si no hay alto para ponerlo encima de ella:
/// en una ventana estrecha, entre los botones apenas caben cuatro letras.
pub(super) fn titulo_en_la_cabecera(l: &Lienzo) -> bool {
    Reparto::de([l.ancho, l.alto], l.k.text_scale()).baja
}

/// De quién es la lista que hay debajo: el título entero y su autor.
fn de_quien_es(s: &State, l: &Lienzo) -> Option<El> {
    let t = s.musica.cola.actual()?;
    Some(
        col()
            .key("de-quien-es")
            .w_full()
            .px(12.0)
            .pb(8.0)
            .gap(1.0)
            .child(
                text(t.titulo.clone())
                    .role("heading")
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .wrap_anywhere()
                    .max_lines(2)
                    .help_when_truncated(t.titulo.clone()),
            )
            .children((!t.artista.is_empty()).then(|| {
                text(t.artista.clone())
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .truncate()
            })),
    )
}

/// Los renglones que ocupa un texto, como mucho dos: lo que ocupa es lo que se le quita a la carátula.
fn renglones(dicho: &str, por_letra: f32, ancho: f32) -> f32 {
    // Una letra china ocupa como dos de las nuestras.
    let letras = dicho.chars().map(|c| {
        if c.is_ascii() || c < '\u{2e80}' {
            1.0
        } else {
            1.9
        }
    });
    if letras.sum::<f32>() * por_letra > ancho {
        2.0
    } else {
        1.0
    }
}

/// En una ventana estrecha, una columna: la carátula manda y al tocar «Letra» o «Cola» le ceden su sitio.
fn estrecho(s: &State, l: &Lienzo, v: &Viendo) -> El {
    let reparto = Reparto::de([l.ancho, l.alto], l.k.text_scale());
    let libre = (l.alto - CABECERA - 8.0 - reparto.pie(l.k.text_scale())).max(120.0);
    let lado = if reparto.baja {
        (libre - 16.0).min(l.ancho * 0.36).clamp(96.0, 240.0)
    } else {
        let ancho = l.ancho - 52.0;
        let titulo = s.musica.cola.actual().map_or("", |t| t.titulo.as_str());
        let verso = s.musica.letra.ahora().unwrap_or_default();
        let letra = |puntos: f32| l.k.text_size(puntos);
        let textos = letra(26.0) * renglones(titulo, letra(11.0), ancho)
            + letra(20.0)
            + letra(20.0) * renglones(verso, letra(7.5), ancho);
        ancho.min(libre - textos - 38.0).clamp(120.0, 420.0)
    };
    let centro = if s.musica.panel_abierto {
        let sobra = sobre_el_mar(l, l.alto - CABECERA - 8.0 - libre);
        col()
            .w_full()
            .h_full()
            .px(18.0)
            .children(
                (!titulo_en_la_cabecera(l))
                    .then(|| de_quien_es(s, l))
                    .flatten(),
            )
            .child(al_lado(s, l, v, sobra))
    } else {
        let verso = s.musica.letra.ahora().map(|t| {
            text(t.to_owned())
                .key("verso-suelto")
                .font(l.k.ty.body)
                .color(l.tk.accent)
                .align(if reparto.baja {
                    Align::Start
                } else {
                    Align::Center
                })
                .wrap()
                .max_lines(2)
        });
        let caja = if reparto.baja {
            row().child(grande(s, l, lado)).child(
                col()
                    .min_w(0.0)
                    .shrink()
                    .gap(10.0)
                    .child(textos_del_rotulo(s, l, Align::Start))
                    .children(verso),
            )
        } else {
            col()
                .child(grande(s, l, lado))
                .child(textos_del_rotulo(s, l, Align::Center).w_full())
                .children(verso)
        };
        caja.w_full()
            .h_full()
            .px(26.0)
            .gap(if reparto.baja { 22.0 } else { 14.0 })
            .items_center()
            .justify_center()
    };
    el().key("musica-estrecha")
        .absolute(0.0, CABECERA + 8.0)
        .w_full()
        .h(libre)
        .child(centro)
}

/// La cápsula de abajo: la onda y los mandos.
pub(super) fn capsula(s: &State, l: &Lienzo, v: &Viendo, capas: &mut Vec<El>) -> El {
    if l.compacto {
        return capsula_estrecha(s, l, v, capas);
    }
    let ancho = (l.ancho - 40.0).min(CAPSULA);
    let libro = musica::es_libro(s);
    let mut izquierda = row().gap(2.0).items_center().w(230.0);
    if !libro {
        izquierda = izquierda.child(aleatorio(s, l)).child(repetir(s, l));
    }
    if v.tele.is_none() {
        izquierda = izquierda.child(velocidad(s, l, capas));
    }
    izquierda = izquierda.child(dormir(s, l, capas));
    let mut centro = row().gap(8.0).items_center().child(paso(l, false, true));
    if libro {
        centro = centro.child(salto(s, l, false));
    }
    centro = centro.child(pausa(s, l, 44.0));
    if libro {
        centro = centro.child(salto(s, l, true));
    }
    centro = centro.child(paso(l, true, true));
    let mut derecha = row().gap(2.0).items_center().justify_end().w(230.0);
    derecha = derecha.children(volumen(s, l, v, 92.0));
    if v.tele.is_none() {
        derecha = derecha.child(sonido::boton_de_sonido(s, l, capas));
    }
    derecha = derecha.children(super::reproductor::boton_de_la_tele(s, l, v, capas));
    cristal(l, col().w(ancho).px(22.0).pt(14.0).pb(12.0).gap(8.0))
        .key("controles")
        .role("toolbar")
        .label(t!("Mandos de la música"))
        .child(recoge_clics())
        .child(
            row()
                .w_full()
                .gap(14.0)
                .items_center()
                .child(hora(s, l, 0))
                .child(onda_con_hora(s, l, 44.0, 3.5))
                .child(hora(s, l, 1)),
        )
        .child(
            row()
                .w_full()
                .items_center()
                .child(izquierda)
                .child(row().grow(1.0).justify_center().child(centro))
                .child(derecha),
        )
}

fn volumen(s: &State, l: &Lienzo, v: &Viendo, ancho: f32) -> Vec<El> {
    let sonido = reproduccion::sonido(s);
    let callado = sonido.is_some_and(|(_, callado)| callado);
    let mut piezas = vec![
        boton(
            if callado {
                &icons::SILENCIO
            } else {
                &icons::VOLUMEN
            },
            if callado {
                t!("Devolver el sonido (M)")
            } else {
                t!("Quitar el sonido (M)")
            },
        )
        .on_press(reproduccion::alternar_silencio)
        .build(&l.k)
        .key("silencio"),
    ];
    if let Some((nivel, _)) = sonido {
        let nivel = if callado { 0.0 } else { nivel };
        piezas.push(
            Slider::new("volumen", nivel)
                .control_size(ControlSize::Small)
                .range(0.0..=100.0)
                .keyboard_step(5.0)
                .label(crate::idioma::dicho(if v.en_la_tele() {
                    t!("Volumen de la tele")
                } else {
                    t!("Volumen")
                }))
                .hide_label()
                .value_text(tf!("{nivel:.0} %"))
                .width(ancho)
                .on_change(|s: &mut State, valor: f32, suelta| {
                    reproduccion::poner_volumen(s, f64::from(valor), suelta);
                })
                .build(&l.k)
                .mx(4.0),
        );
    }
    piezas
}

/// Cuántas hay en la cola, dentro de su botón. Elegido es más claro que una fila: sin transparencias, el tono del detalle
/// no llegaba a leerse.
fn cuantas_en_la_cola(l: &Lienzo, cuantas: usize) -> El {
    let cuantas = cuenta(l, cuantas).a11y_hidden();
    if l.tk.vista.opaca || l.tk.vista.contraste {
        cuantas.color(l.tk.tinta[0])
    } else {
        cuantas
    }
}

fn capsula_estrecha(s: &State, l: &Lienzo, v: &Viendo, capas: &mut Vec<El>) -> El {
    let libro = musica::es_libro(s);
    let reparto = Reparto::de([l.ancho, l.alto], l.k.text_scale());
    let transporte = if reparto.juntos {
        row().gap(2.0)
    } else {
        row().w_full().justify_between().px(8.0)
    };
    let transporte = transporte
        .items_center()
        .child(if libro {
            salto(s, l, false)
        } else {
            aleatorio(s, l)
        })
        .child(paso(l, false, true))
        .child(pausa(s, l, if reparto.baja { 44.0 } else { 58.0 }))
        .child(paso(l, true, true))
        .child(if libro {
            salto(s, l, true)
        } else {
            repetir(s, l)
        });
    let hay_letra = if letra::hay_capitulos(s) {
        t!("Capítulos")
    } else {
        t!("Letra"; "de una canción")
    };
    let elegida = s
        .musica
        .panel_abierto
        .then_some(usize::from(s.musica.panel == Panel::Cola));
    let cuantas = s.musica.cola.temas().len();

    let que_se_ve = SegmentedControl::new(&[hay_letra, t!("Cola")], elegida)
        .key("panel-musica")
        .label(t!("Qué se ve"))
        .icons(&[Some(&icons::LETRAS), Some(&icons::COLA)])
        // Cuántas son se lee en su cabecera al abrirla.
        .trailing(1, cuantas_en_la_cola(l, cuantas))
        .fit()
        .on_pick(|s: &mut State, i: usize, _: &mut Tx| {
            let panel = if i == 1 { Panel::Cola } else { Panel::Letra };
            let otra_vez = s.musica.panel_abierto && s.musica.panel == panel;
            musica::poner_panel(s, panel);
            s.musica.panel_abierto = !otra_vez;
        })
        .build(&l.k);
    let los_demas = row()
        .items_center()
        .gap(2.0)
        .children((v.tele.is_none()).then(|| velocidad(s, l, capas)))
        .child(dormir(s, l, capas))
        .children(
            v.tele
                .is_none()
                .then(|| sonido::boton_de_sonido(s, l, capas)),
        )
        .children(super::reproductor::boton_de_la_tele(s, l, v, capas));
    let caja = col().w(l.ancho - 20.0).px(16.0);
    let caja = if reparto.baja {
        caja.py(10.0).gap(8.0)
    } else {
        caja.pt(14.0).pb(12.0).gap(12.0)
    };
    let caja = cristal(l, caja)
        .key("controles")
        .role("toolbar")
        .label(t!("Mandos de la música"))
        .child(recoge_clics());
    let caja = if reparto.baja {
        caja.child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(hora(s, l, 0))
                .child(onda_con_hora(s, l, 28.0, 3.0))
                .child(hora(s, l, 1)),
        )
    } else {
        caja.child(row().w_full().child(onda_con_hora(s, l, 40.0, 3.5)))
            .child(
                row()
                    .w_full()
                    .child(hora(s, l, 0))
                    .child(el().grow(1.0))
                    .child(hora(s, l, 1)),
            )
    };
    let en_su_linea = || row().w_full().items_center().justify_center().gap(2.0);
    // Lo que no cabe pasa a otra línea.
    if reparto.juntos {
        return caja.child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .child(transporte)
                .child(
                    row()
                        .items_center()
                        .gap(2.0)
                        .child(que_se_ve)
                        .child(los_demas),
                ),
        );
    }
    let caja = caja.child(transporte);
    if reparto.partidos {
        caja.child(en_su_linea().child(que_se_ve))
            .child(en_su_linea().child(los_demas))
    } else {
        caja.child(en_su_linea().child(que_se_ve).child(los_demas))
    }
}

/// Lo que lleva la cabecera a la derecha: en qué está grabado, y salir a otro tamaño.
pub(super) fn de_la_cabecera(s: &State, l: &Lienzo) -> El {
    let formato = musica::ficha_de_lo_que_suena(s)
        .and_then(|c| c.e.as_ref())
        .map(escrito_el_formato);
    let mut fila = row().gap(4.0).items_center();
    if !l.compacto {
        fila = fila.children(formato.map(|f| {
            row()
                .px(9.0)
                .py(4.0)
                .mr(6.0)
                .radius(l.tk.r_ctl)
                .border(1.0, l.tk.line[1])
                .child(
                    text(f)
                        .font(l.k.ty.text_small)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[1]),
                )
        }));
    } else {
        // Junto al título está centrado y no cabe: aquí es donde se mira en una ventana estrecha.
        fila = fila.children(favorita(s, l));
    }
    fila.child(
        boton(&icons::ETIQUETA, t!("Cambiar sus etiquetas (I)"))
            .on_press(musica::etiquetar::de_lo_que_suena)
            .build(&l.k)
            .key("editar-etiquetas"),
    )
    .child(
        boton(&icons::FLOTANTE, t!("En una ventana pequeña (P)"))
            .on_press(|s: &mut State, tx: &mut Tx| musica::alternar_ventanita(s, tx))
            .build(&l.k)
            .key("sacar-musica"),
    )
}

/// «FLAC · 24 bits / 96 kHz» o «MP3 · 320 kb/s».
fn escrito_el_formato(e: &undaload_engines::musica::Etiquetas) -> String {
    let khz = e.muestreo.map(|m| {
        let k = f64::from(m) / 1000.0;
        format!("{} kHz", formato::decimal(k))
    });
    let detalle = match (e.bits, khz, e.caudal) {
        (Some(bits), Some(khz), _) => tf!("{bits} bits / {khz}"),
        (None, _, Some(kbps)) => format!("{kbps} kb/s"),
        (None, Some(khz), None) => khz,
        _ => return e.formato.clone(),
    };
    format!("{} · {detalle}", e.formato)
}

/// La barra de abajo, mientras se hace otra cosa. Va en `capas` lo que despliega.
pub(super) fn barra(s: &State, l: &Lienzo, abajo: f32, capas: &mut Vec<El>) -> Option<El> {
    let m = &s.musica;
    if !m.hay() || m.sitio != Sitio::Barra || super::tapada(s) {
        return None;
    }
    let t = m.cola.actual()?;
    let lv = &l.en_vidrio();
    let ancho = (l.panel - if l.compacto { 16.0 } else { 36.0 }).min(BARRA[0]);
    let muy_estrecha = ancho < 430.0;
    let borde = if l.compacto { 8.0 } else { 18.0 };
    let titulo = t.titulo.clone();
    let quien = col()
        .key("que-suena")
        .min_w(0.0)
        .gap(1.0)
        .child(
            text(titulo.clone())
                .font(lv.k.ty.ui_medium)
                .color(lv.tk.tinta[0])
                .truncate(),
        )
        .child(row().w_full().gap(6.0).child(por_donde_va(s, lv)).children(
            (!t.artista.is_empty()).then(|| {
                text(t.artista.clone())
                    .key("quien-suena")
                    .font(lv.k.ty.text_small)
                    .color(lv.tk.tinta[1])
                    .min_w(0.0)
                    .truncate()
            }),
        ));
    let quien = if muy_estrecha {
        quien.grow(1.0)
    } else {
        quien.w(148.0)
    };
    let ampliar = |pieza: El| {
        // Con sitio para la onda, el título mide siempre lo mismo y ella se queda el resto.
        if muy_estrecha {
            pieza.grow(1.0).min_w(0.0)
        } else {
            pieza.w(201.0)
        }
    };
    let mut fila = row()
        .w(ancho)
        .h(lv.k.text_size(BARRA[1]))
        .pl(9.0)
        .pr(8.0)
        .gap(11.0)
        .items_center()
        .child(recoge_clics())
        .child(ampliar(
            row()
                .key("abrir-musica")
                .role("button")
                .label(crate::idioma::dicho(tf!("{titulo} {}. Ampliar", t.artista)))
                .gap(11.0)
                .items_center()
                .radius(lv.tk.r_ctl)
                .on_press(|s: &mut State| musica::ampliar(s))
                .child(
                    caratula(s, l, Some(&t.pieza.ruta), &t.titulo, 42.0, 8.0)
                        .border(1.0, lv.tk.line[1]),
                )
                .child(quien),
        ));
    if !muy_estrecha {
        fila = fila.child(onda_con_hora(s, lv, 28.0, 3.0));
    }
    fila = fila.child(
        row()
            .gap(0.0)
            .items_center()
            .child(
                boton(
                    if musica::sonando(s) {
                        &icons::PAUSAR
                    } else {
                        &icons::SEGUIR
                    },
                    if musica::sonando(s) {
                        tf!("Pausar {titulo}")
                    } else {
                        tf!("Seguir con {titulo}")
                    },
                )
                .on_press(musica::alternar)
                .build(&lv.k)
                .key("pausa-barra"),
            )
            .child(paso(lv, true, false).key("siguiente-barra"))
            .child(
                boton(&icons::COLA, tf!("Cola, quedan {}", m.cola.quedan()))
                    .pressed(m.desplegado == Some(Desplegado::Cola))
                    .on_press(|s: &mut State| musica::desplegar(s, Desplegado::Cola))
                    .build(&lv.k)
                    .key("boton-cola"),
            )
            .child(
                boton(&icons::FLOTANTE, t!("En una ventana pequeña"))
                    .on_press(|s: &mut State, tx: &mut Tx| musica::alternar_ventanita(s, tx))
                    .build(&lv.k)
                    .key("sacar-barra"),
            )
            .child(
                boton(
                    &icons::QUITAR,
                    t!("Parar y cerrar. La cola se guarda en Música"),
                )
                .on_press(musica::cerrar)
                .build(&lv.k)
                .key("cerrar-barra"),
            ),
    );
    if m.desplegado == Some(Desplegado::Cola) {
        capas.push(cola::desplegada(
            s,
            l,
            borde,
            abajo + lv.k.text_size(BARRA[1]) + 10.0,
        ));
    }
    Some(
        de_vidrio(lv, 16.0, fila)
            .key("barra-musica")
            .on_secondary_press(menus::al_pulsar(Sobre::LoQueSuena))
            .role("region")
            .label(crate::idioma::dicho(tf!("Música: {titulo}")))
            .pin(None, None, Some(borde), Some(abajo)),
    )
}

/// Lo que separa la barra del borde de la ventana.
pub(super) fn borde(l: &Lienzo) -> f32 {
    if l.compacto { 8.0 } else { 18.0 }
}

/// Cuánto sube lo que flota abajo si está la barra.
pub(super) fn sube(s: &State, l: &Lienzo) -> f32 {
    let hay = s.musica.hay() && s.musica.sitio == Sitio::Barra && !super::tapada(s);
    if hay || super::tele::con_barra(s) {
        l.k.text_size(BARRA[1]) + 10.0
    } else {
        0.0
    }
}

/// La ventana pequeña.
pub fn ventanita(s: &State, cx: &mut Cx<State>) -> El {
    let fondo = row().key("musica-pequena").w_full().h_full();
    let (Some(v), Some(t)) = (&s.musica.ventanita, s.musica.cola.actual()) else {
        return fondo;
    };
    // La que se está cerrando no enseña lo de la nueva.
    if cx.window_key() != Some(v.clave()) {
        return fondo;
    }
    cx.web_focus();
    let l = Lienzo::suelto(s, cx, musica::VENTANITA.into());
    super::piezas::foco_y_ayudas(cx, &l.k, &l.tk);
    let titulo = t.titulo.clone();
    let mandos = row()
        .items_center()
        .child(paso(&l, false, false))
        .child(pausa(s, &l, 34.0))
        .child(paso(&l, true, false))
        .child(el().grow(1.0))
        .child(
            boton(&icons::DEVOLVER, t!("Volver a la ventana de Undaload"))
                .on_press(|s: &mut State, tx: &mut Tx| musica::alternar_ventanita(s, tx))
                .build(&l.k)
                .key("devolver-musica"),
        );
    fondo
        .role("group")
        .label(crate::idioma::dicho(tf!("Música: {titulo}")))
        .window_drag_only()
        .fill(Color::srgb_u8(12, 18, 20))
        .padding(10.0)
        .gap(12.0)
        .items_center()
        .child(
            caratula(s, &l, Some(&t.pieza.ruta), &t.titulo, 64.0, 10.0).border(1.0, l.tk.line[1]),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row().w_full().gap(6.0).items_center().child(
                        text(match t.artista.as_str() {
                            "" => titulo.clone(),
                            a => format!("{titulo} · {a}"),
                        })
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .grow(1.0),
                    ),
                )
                .child(onda(s, &l, 18.0, 2.5))
                .child(mandos),
        )
}

/// Cómo aparece y se va la barra: sube desde el borde, y se puede interrumpir.
pub(super) fn con_entrada(pieza: El) -> El {
    pieza
        .transition(Transition::offset(0.0, 24.0).combined(Transition::opacity()))
        .transition_motion(
            rune::Spring::new(0.36, 0.0),
            Curve::tween(0.12, Easing::EASE_IN),
        )
}

/// Detrás de lo que flota: un clic entre dos botones no llega a lo de debajo. No es nada que se pueda pulsar, así que
/// quien no ve la ventana no lo encuentra.
pub(super) fn recoge_clics() -> El {
    el().key("recoge-clics")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .role("presentation")
        .focusable(false)
        .a11y_hidden()
        .on_press(|_: &mut State| {})
}

/// Una lista entera es una sola parada del tabulador y dentro se va con las flechas.
fn una_parada(lista: El, cual: &'static str) -> El {
    una_parada_que_avisa(lista, cual, |_, _, _| {})
}

/// La misma, y dice a cuál se llega con las flechas.
fn una_parada_que_avisa(
    lista: El,
    cual: &'static str,
    al_llegar: impl Fn(&mut State, usize, &mut Tx) + 'static,
) -> El {
    lista
        .key("lineas")
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .focus_group_memory(true)
        .on_focus_group_move(move |s: &mut State, a: FocusGroupMove, tx: &mut Tx| {
            s.musica.vista.fila = (cual, a.index);
            al_llegar(s, a.index, tx);
        })
}

/// La fila en la que se está. Hasta que se muevan las flechas, la primera.
fn es_la_fila(s: &State, cual: &'static str, i: usize, cuantas: usize) -> bool {
    let (lista, fila) = s.musica.vista.fila;
    let en = if lista == cual { fila } else { 0 };
    i == en.min(cuantas.saturating_sub(1))
}

/// Un botón de una fila: se llega a él con el tabulador desde la suya.
fn de_la_fila(boton: El, activa: bool) -> El {
    boton
        .focus_group_item(false)
        .tab_index(if activa { 0 } else { -1 })
}

/// Una ficha que se elige: una pestaña, una curva, una condición.
fn ficha(l: &Lienzo, nombre: &str, elegida: bool, al_pulsar: impl Fn(&mut State) + 'static) -> El {
    pestana(l, nombre, elegida)
        .key(format!("ficha-{nombre}"))
        .on_press(al_pulsar)
}

/// Un campo de la lista que se está escribiendo.
fn campo(
    l: &Lienzo,
    nombre: &'static str,
    clave: &'static str,
    texto: &rune::TextEdit,
    cual: fn(&mut musica::Escribiendo) -> &mut rune::TextEdit,
) -> El {
    campo_con_titulo(
        l,
        nombre,
        rune_kit::TextInput::new(texto)
            .plain()
            .label(crate::idioma::dicho(nombre))
            .width(None)
            .on_edit(move |s: &mut State| match &mut s.musica.vista.escribiendo {
                Some(e) => cual(e),
                None => &mut s.musica.sobra,
            })
            .on_submit(|s: &mut State, _: &mut Tx| musica::listas::guardar_escrita(s))
            .build(&l.k)
            .key(clave),
    )
    .grow(1.0)
    .min_w(0.0)
}

/// Un cuadro en el centro, con lo de detrás apagado.
fn en_medio(cuadro: El) -> El {
    el().key("sobre-la-musica")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .inert()
                .fill(Color::BLACK.alpha(0.28)),
        )
        .child(
            col()
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .center()
                .child(cuadro),
        )
}

/// La tecla que abre el menú de lo que tiene el foco: ⇧F10, como en todas partes, o ⌃↩.
fn es_tecla_de_menu(ev: &rune::KeyEvent) -> bool {
    ev.key == rune::Key::Function(10) && ev.mods.shift || ev.key == rune::Key::Enter && ev.mods.ctrl
}

/// Los cuadros de la música que se abren desde cualquier sitio.
pub(super) fn cuadros(s: &State, l: &Lienzo, capas: &mut Vec<El>) {
    capas.extend(editar::cuadro(s, l));
}
