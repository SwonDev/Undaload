//! Cómo se pinta un menú: el mismo cristal, la misma letra y los mismos dibujos en toda la app. Qué lleva y cómo
//! se porta está en [`crate::menus`].

use crate::idioma::text;
use rune::{Color, Cx, El, SystemMaterial, Transition, Tx, col, el, icon, row};

use super::Lienzo;
use super::vidrio::{con_sombra, de_vidrio};
use crate::icons;
use crate::menus::abierto::{AIRE, Abierto, Caja, Letra, Pide, RAYA};
use crate::menus::{self, Cabecera, Dibujo, Hoja, Linea};
use crate::state::State;
use crate::theme::relleno_mal;

/// Radio del menú. El de sus líneas es el de dentro: lo que queda al quitarle el aire.
const RADIO: f32 = 12.0;
/// La miniatura de la cabecera, con la forma de las de las filas.
const MINIATURA: [f32; 2] = [48.0, 34.0];

/// Con qué letra se escribe.
pub(crate) fn letra(l: &Lienzo) -> Letra {
    de_kit(&l.k)
}

/// La misma, sin tener delante lo que se ve: no cambia con el tema.
pub(crate) fn letra_de(s: &State) -> Letra {
    let aspecto = s.apariencia.aspecto(true, true);
    let [_, vidrio] = crate::theme::juegos(true, crate::theme::Vista::default(), aspecto);
    de_kit(&vidrio.k)
}

fn de_kit(k: &rune_kit::Kit) -> Letra {
    Letra {
        linea: k.ty.ui,
        fuerte: k.ty.ui_medium,
        porque: k.ty.text_small,
        escala: k.text_scale(),
    }
}

/// El menú abierto en esta ventana, si lo hay, encima de todo lo demás.
pub(crate) fn capa(s: &State, l: &Lienzo, ventana: Option<&str>) -> Option<El> {
    let a = s.menus.abierto.as_ref()?;
    if !a.sigue() || a.ventana.is_some() && a.ventana.as_deref() != ventana {
        return None;
    }
    if a.fuera.get() {
        // Está en su ventana: aquí solo se pulsa para cerrarlo.
        return Some(
            el().key("menu-fuera")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .role("group")
                .label(t!("Cerrar el menú"))
                .modal_tx(false, |s: &mut State, tx| menus::pide(s, Pide::Cerrar, tx))
                .child(fondo(|s, tx| menus::pide(s, Pide::Cerrar, tx)))
                .on_secondary_press(|s: &mut State, _, tx: &mut Tx| {
                    menus::pide(s, Pide::Cerrar, tx)
                })
                .focusable(true)
                .focus_ring(0.0, 0.0, Color::TRANSPARENT),
        );
    }
    Some(en_su_sitio(s, l, a, [0.0, 0.0, l.ancho, l.alto]))
}

/// Los menús sobre lo que se ve, que es donde se pulsa para cerrarlos.
pub(crate) fn en_su_sitio(s: &State, l: &Lienzo, a: &Abierto, marco: [f32; 4]) -> El {
    // En su propia ventana no hay nada debajo que doblar: el vidrio es el de macOS, como el de la app.
    let l = &if a.fuera.get() {
        l.clone()
    } else {
        l.en_vidrio()
    };
    let cajas = a.colocar(marco, &letra(l));
    let hojas = a.hojas();
    let pintados: Vec<El> = hojas
        .iter()
        .zip(&cajas)
        .enumerate()
        .map(|(n, (hoja, caja))| {
            let encima = n > 0 && se_pisan(cajas[n - 1].sitio, caja.sitio);
            uno(s, l, a, n, hoja, caja, encima)
        })
        .collect();
    a.cajas.replace(cajas);
    el().key("menu")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .role("menu")
        .label(t!("Menú"))
        .modal_tx(false, |s: &mut State, tx| menus::pide(s, Pide::Cerrar, tx))
        .on_key(|s: &mut State, ev, tx: &mut Tx| menus::tecla(s, ev, tx))
        .on_pointer_move_local(|s: &mut State, p, tx: &mut Tx| {
            menus::mover(s, [p.window_x, p.window_y], tx);
        })
        .on_secondary_press(|s: &mut State, p, tx: &mut Tx| menus::pulsar(s, [p.x, p.y], tx))
        // Detrás de los gestos: ponerlos le quita el teclado.
        .focusable(true)
        .focus_ring(0.0, 0.0, Color::TRANSPARENT)
        .active_descendant(clave_activa(a).unwrap_or_default())
        .child(fondo(|s, tx| menus::pide(s, Pide::Cerrar, tx)))
        .children(pintados)
}

/// Lo que recoge los clics que no son de ninguna línea. No es un botón: VoiceOver y el teclado no lo ven.
fn fondo(al_pulsar: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    el().absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .a11y_hidden()
        .on_background_press(al_pulsar)
}

fn clave_activa(a: &Abierto) -> Option<String> {
    let n = a.activo();
    let hoja = *a.hojas().get(n)?;
    Some(clave(menus::abierto::linea(hoja, a.senalada(n)?)?))
}

/// Con qué se reconoce una línea.
pub(crate) fn clave(linea: &Linea) -> String {
    format!("menu-{}", linea.id)
}

fn se_pisan([x, y, w, h]: [f32; 4], [x2, y2, w2, h2]: [f32; 4]) -> bool {
    // Los de al lado se tocan por el borde: eso no es ir encima.
    let cruce = |a: f32, w: f32, b: f32, w2: f32| (a + w).min(b + w2) - a.max(b);
    cruce(x, w, x2, w2) > 2.0 * AIRE && cruce(y, h, y2, h2) > 0.0
}

fn uno(s: &State, l: &Lienzo, a: &Abierto, n: usize, hoja: &Hoja, caja: &Caja, encima: bool) -> El {
    let [x, y, ancho, alto] = caja.sitio;
    let mut partes: Vec<El> = Vec::new();
    if let Some(c) = &hoja.cabecera {
        partes.push(cabecera(s, l, c));
        partes.push(raya(l));
    }
    let mut i = 0;
    for (g, grupo) in hoja.grupos.iter().enumerate() {
        if g > 0 {
            partes.push(raya(l));
        }
        for linea in grupo {
            let suya = a.senalada(n) == Some(i);
            partes.push(renglon(l, n, i, linea, caja.lineas[i][1], suya));
            i += 1;
        }
    }
    let corre = caja.corre;
    let hoja = de_cristal(
        l,
        a.fuera.get(),
        el().key(format!("hoja-{n}"))
            .role(if n == 0 { "group" } else { "menu" })
            .label(crate::idioma::dicho(
                hoja.cabecera
                    .as_ref()
                    .map_or(t!("Órdenes"), |c| c.titulo.as_str()),
            ))
            .absolute(x, y)
            .w(ancho)
            .h(alto)
            .on_wheel(move |s: &mut State, ev, _: &mut Tx| {
                menus::rodar(s, n, ev.dy);
                true
            }),
    );
    let hoja = if caja.todo > alto {
        hoja.clip_rounded(RADIO)
    } else {
        hoja
    };
    hoja
        // Se abre muchas veces al día: sale formado y se va en un momento, como los de macOS.
        .transition(Transition {
            insertion: rune::Effect::IDENTITY,
            ..Transition::opacity()
        })
        // Pulsar la cabecera o una raya no lo cierra.
        .child(fondo(|_, _| {}))
        // Encima de otro menú no se transparenta: se leerían las dos letras a la vez.
        .children(encima.then(|| {
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .inert()
                .radius(RADIO)
                .fill(encima_de_otro(l))
        }))
        .child(
            col()
                .absolute(0.0, -corre)
                .w_full()
                .h(caja.todo)
                .padding(AIRE)
                .children(partes),
        )
}

/// El fondo de un menú sobre otro. En oscuro, el vidrio de debajo deja pasar luz: el del panel a secas parecería un
/// agujero.
fn encima_de_otro(l: &Lienzo) -> Color {
    let panel = Color {
        a: 1.0,
        ..l.tk.panel()
    };
    if l.tk.dark && l.tk.translucido() {
        panel.mix(Color::WHITE, 0.05)
    } else {
        panel
    }
}

fn de_cristal(l: &Lienzo, fuera: bool, hoja: El) -> El {
    if !fuera {
        return de_vidrio(l, RADIO, hoja);
    }
    con_sombra(l.tk.dark, hoja)
        .radius(RADIO)
        .continuous_corners()
        .system_material_with(SystemMaterial::Backdrop, l.tk.trasluz())
        .children(super::escritorio::detras(l, RADIO))
        .border(1.0, l.tk.line[2])
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .inert()
                .radius(RADIO)
                .fill(l.tk.pagina()),
        )
}

fn raya(l: &Lienzo) -> El {
    el().w_full().h(RAYA).role("separator").child(
        el().pin(Some(8.0), Some((RAYA / 2.0).floor()), Some(8.0), None)
            .h(1.0)
            .fill(l.tk.line[1]),
    )
}

fn cabecera(s: &State, l: &Lienzo, c: &Cabecera) -> El {
    row()
        .key("menu-cabecera")
        .w_full()
        .h(54.0 * l.k.text_scale())
        .px(8.0)
        .gap(10.0)
        .items_center()
        .child(dibujar(s, l, &c.dibujo))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(c.titulo.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .children((!c.que_es.is_empty()).then(|| {
                    text(c.que_es.clone())
                        .font(l.k.ty.text_small)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[1])
                        .truncate()
                })),
        )
}

/// El dibujo de una cabecera sin miniatura.
pub(crate) fn con_icono(l: &Lienzo, dibujo: &'static rune::Icon) -> El {
    el().w(MINIATURA[1])
        .h(MINIATURA[1])
        .center()
        .radius(l.tk.r_chip)
        .fill(l.tk.fill[1])
        .child(icon(dibujo, 18.0).color(l.tk.accent))
}

fn renglon(l: &Lienzo, n: usize, i: usize, linea: &Linea, alto: f32, senalada: bool) -> El {
    let blanco = Color::srgb_u8(255, 255, 255);
    let [tinta, dibujo, tecla] = match (linea.se_puede(), senalada, linea.quita) {
        (false, ..) => [l.tk.tinta[2]; 3],
        (_, true, _) => [blanco; 3],
        (_, _, true) => [l.tk.bad, l.tk.bad, l.tk.tinta[1]],
        _ => [l.tk.tinta[0], l.tk.tinta[1], l.tk.tinta[1]],
    };
    let porque = linea.no.clone().filter(|no| !no.is_empty());
    let rol = match linea.marcada {
        Some(_) => "menuitemcheckbox",
        None => "menuitem",
    };
    // VoiceOver dice también la tecla, como en los menús de macOS.
    let dicho = match &porque {
        Some(no) => format!("{}: {no}", linea.nombre),
        None if linea.dentro.is_none()
            && linea.marcada != Some(true)
            && !linea.tecla.is_empty() =>
        {
            format!("{}, {}", linea.nombre, linea.tecla)
        }
        None => linea.nombre.clone(),
    };
    let mut fila = row()
        .key(clave(linea))
        .role(rol)
        .label(crate::idioma::dicho(dicho))
        .w_full()
        .h(alto)
        .px(8.0)
        .gap(9.0)
        .items_center()
        .radius(RADIO - AIRE)
        .aria_disabled(!linea.se_puede())
        .focusable(false)
        .on_press(move |s: &mut State, tx: &mut Tx| menus::elegir_la(s, n, i, tx))
        .child(match linea.icono {
            Some(suyo) => icon(suyo, 16.0).color(dibujo),
            None => el().w(16.0),
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(linea.nombre.clone())
                        .font(l.k.ty.ui)
                        .color(tinta)
                        .truncate(),
                )
                .children(porque.map(|no| {
                    text(crate::formato::mayuscula(&no))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .truncate()
                })),
        );
    if let Some(puesta) = linea.marcada {
        fila = fila.checked(puesta);
    }
    if linea.dentro.is_some() {
        fila = fila
            .has_popup(rune::HasPopup::Menu)
            .expanded(senalada)
            .child(icon(&icons::DESPLEGAR, 12.0).color(tecla));
    } else if linea.marcada == Some(true) {
        fila = fila.child(icon(&icons::HECHO, 14.0).color(dibujo));
    } else if !linea.tecla.is_empty() {
        fila = fila.child(text(linea.tecla.clone()).font(l.k.ty.ui).color(tecla));
    }
    if senalada && linea.se_puede() {
        fila.fill(if linea.quita {
            relleno_mal()
        } else {
            l.tk.accent_fill
        })
    } else {
        fila
    }
}

/// La miniatura de la cabecera en la app: la misma que lleva en su lista.
pub(crate) fn dibujar(s: &State, l: &Lienzo, dibujo: &Dibujo) -> El {
    let suyo = match dibujo {
        Dibujo::Icono(suyo) => return con_icono(l, suyo),
        Dibujo::Descarga(id) => s
            .fila_por_id(id)
            .map(|f| super::vistazo::de_fila_de_descarga(s, l, &f, MINIATURA)),
        Dibujo::Suyo(id) => super::biblioteca::miniatura_de(s, l, *id, MINIATURA),
        Dibujo::Resultado(r) => Some(super::vistazo::portada(s, l, r, MINIATURA, l.tk.r_chip)),
        Dibujo::Obra(clase, titulo) => {
            let obra = crate::estampas::obra(*clase, titulo);
            let tema = super::portadas::Tema::de(obra, titulo);
            Some(super::portadas::portada(s, l, tema, MINIATURA, l.tk.r_chip))
        }
    };
    suyo.map_or_else(|| con_icono(l, &icons::OTROS), |e| e.a11y_hidden())
}

/// El que no cabe en la ventana de la app, en la suya.
pub(crate) fn suelto(s: &State, cx: &mut Cx<State>) -> El {
    // Lo mismo que la ventana en la que se ha pedido: el menú es de ella, y su sitio va en sus puntos.
    let de_quien = s.menus.abierto.as_ref().and_then(|a| a.ventana.as_deref());
    let veces = s.apariencia.puesta(de_quien);
    let l = Lienzo::aparte_como(s, cx, veces);
    cx.no_focus_rescue();
    match &s.menus.abierto {
        Some(a) if a.sigue() && a.fuera.get() => en_su_sitio(s, &l, a, [0.0, 0.0, l.ancho, l.alto]),
        _ => el().w_full().h_full(),
    }
}
