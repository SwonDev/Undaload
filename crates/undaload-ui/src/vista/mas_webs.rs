//! Buscar más webs a fondo: las frases, los temas, por dónde va y la lista para elegir.

use crate::idioma::text;
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Checkbox, TextInput};

use super::Lienzo;
use super::bloques::bloque;
use super::dialogos::campo_con_titulo;
use super::marea::olita;
use super::piezas::{DIANA, ayuda, dato, principal};
use crate::formato;
use crate::mas_webs::{self as mas, Fase, TEMAS, Trabajo, Vale};
use crate::state::State;

/// En Fuentes, mientras haya algo que elegir o en marcha.
pub(super) fn en_fuentes(s: &State, l: &Lienzo) -> Option<El> {
    let m = &s.mas_webs;
    (m.eligiendo || m.trabajo.is_some()).then(|| {
        col()
            .key("mas-webs")
            .w_full()
            .py(14.0)
            .child(super::undine::gesto::al_lado_de(s, l, debajo(s, l)))
    })
}

/// Las frases y los botones de ahora.
pub(super) fn debajo(s: &State, l: &Lienzo) -> El {
    let m = &s.mas_webs;
    if m.eligiendo {
        return temas(s, l);
    }
    match &m.trabajo {
        None => ofrece(s, l),
        Some(t) if matches!(t.fase, Fase::Buscando | Fase::EnPausa) => buscando(l, t),
        Some(t) => encontradas(s, l, t),
    }
}

fn frase(l: &Lienzo, dice: String) -> El {
    text(dice)
        .role("status")
        .live_region(rune::LiveRegion::Polite)
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap()
        .max_lines(0)
}

fn botones() -> El {
    row().w_full().gap(8.0).flex_wrap().items_center()
}

/// La primera vez: con cuántas viene, y si se buscan más.
fn ofrece(s: &State, l: &Lienzo) -> El {
    let cuantas = mas::cuantas(s);
    // Sale en la portada, debajo del buscador: todo va centrado.
    col()
        .w_full()
        .gap(12.0)
        .items_center()
        // Donde no caben seguidas, cada una en su renglón: ninguna palabra se queda sola.
        .child(
            row()
                .w_full()
                .flex_wrap()
                .justify_center()
                .gap(4.0)
                .child(frase(l, tf!("Vengo con {cuantas} fuentes.")).align(rune::Align::Center))
                .child(
                    frase(l, t!("Hay muchas más: ¿te las busco?").to_owned())
                        .align(rune::Align::Center),
                ),
        )
        .child(
            botones()
                .justify_center()
                .child(
                    Button::new(t!("Búscalas"))
                        .skin(principal(&l.k, &l.tk))
                        .on_press(mas::elegir)
                        .build(&l.k)
                        .key("mas-webs-si"),
                )
                .child(
                    Button::new(t!("Ahora no"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(mas::ahora_no)
                        .build(&l.k)
                        .key("mas-webs-no"),
                ),
        )
}

fn temas(s: &State, l: &Lienzo) -> El {
    let m = &s.mas_webs;
    let fichas = TEMAS.iter().map(|t| {
        let (id, puesto) = (t.id, m.marcados.contains(t.id));
        let nombre = mas::nombre(id);
        row()
            .key(format!("tema-{id}"))
            .role("checkbox")
            .label(nombre)
            .checked(puesto)
            .min_h(l.k.text_size(30.0))
            .px(12.0)
            .items_center()
            .radius(l.k.text_size(15.0))
            .fill(if puesto {
                l.tk.accent_fill
            } else {
                l.tk.fill[1]
            })
            .press_scale(0.97)
            .on_press(move |s: &mut State| mas::alternar_tema(s, id))
            .child(text(nombre).font(l.k.ty.ui).color(if puesto {
                rune::Color::WHITE
            } else {
                l.tk.tinta[0]
            }))
    });
    let otra = TextInput::new(&m.otra)
        .plain()
        .label(t!("Otra cosa"; "un tema"))
        .placeholder(ayuda(t!("Setas, trenes de vapor…")))
        .width(None)
        .on_edit(|s: &mut State| &mut s.mas_webs.otra)
        .on_submit(|s: &mut State, _: &mut rune::Tx| mas::empezar(s))
        .build(&l.k)
        .key("mas-webs-otra");
    let hay = !m.marcados.is_empty() || !m.otra.text.trim().is_empty();
    col()
        .w_full()
        .gap(12.0)
        .child(frase(l, t!("¿Qué te gusta?").to_owned()))
        .child(
            row()
                .role("group")
                .label(t!("Temas"))
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .children(fichas),
        )
        .child(campo_con_titulo(l, t!("Otra cosa"; "un tema"), otra))
        .child(
            botones()
                .child(
                    Button::new(t!("Buscar"))
                        .skin(principal(&l.k, &l.tk))
                        .disabled(!hay)
                        .on_press(mas::empezar)
                        .build(&l.k)
                        // Arriba hay otro «Buscar», el de siempre.
                        .label(t!("Buscar webs de esos temas"))
                        .key("mas-webs-buscar"),
                )
                .child(
                    Button::new(t!("Ahora no"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(mas::ahora_no)
                        .build(&l.k)
                        .key("mas-webs-no"),
                ),
        )
        .child(aparte(l))
}

fn aparte(l: &Lienzo) -> El {
    dato(
        l,
        t!("Las pruebo aparte, sin tus cuentas. No se busca en ninguna hasta que la añadas."),
    )
    .wrap()
    .max_lines(0)
}

fn buscando(l: &Lienzo, t: &Trabajo) -> El {
    let temas: Vec<&str> = t.temas.iter().map(String::as_str).collect();
    let temas = formato::enumerar(&temas).to_lowercase();
    let (hay, van, valen) = (t.hay, t.van, t.valen.len());
    let va = if hay == 0 {
        tf!("Busco webs de {temas}")
    } else {
        tf!("Busco webs de {temas} · van {van} de {hay}, valen {valen}")
    };
    let parada = t.fase == Fase::EnPausa;
    col()
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .children((!parada).then(|| olita(l)))
                .child(frase(l, va).min_w(0.0).shrink()),
        )
        .children(parada.then(|| {
            dato(
                l,
                t!("En pausa: al Mac le queda poca batería. Sigo cuando lo enchufes."),
            )
            .wrap()
            .max_lines(0)
        }))
        .child(aparte(l))
        .child(
            botones().child(
                Button::new(t!("Parar"))
                    .on_press(mas::parar)
                    .build(&l.k)
                    .key("mas-webs-parar"),
            ),
        )
}

fn encontradas(s: &State, l: &Lienzo, t: &Trabajo) -> El {
    let (van, valen) = (t.van, t.valen.len());
    let cerrar = Button::new(t!("Cerrar"))
        .variant(ButtonVariant::Ghost)
        .on_press(mas::cerrar)
        .build(&l.k)
        .key("mas-webs-cerrar");
    if let Fase::Puestas(ids) = &t.fase {
        let n = ids.len();
        return col()
            .w_full()
            .gap(12.0)
            .child(frase(l, tf!("Añadidas {n}. Ya se busca en ellas.")))
            .child(
                botones()
                    .child(
                        Button::new(t!("Deshacer"))
                            .on_press(mas::deshacer)
                            .build(&l.k)
                            .label(t!("Deshacer: quitarlas todas"))
                            .key("mas-webs-deshacer"),
                    )
                    .child(cerrar),
            );
    }
    let dice = match (valen, &t.fase) {
        (0, _) => tf!(
            "He mirado {van} y ninguna se deja leer o tiene de eso. Dime otra cosa o dame tú una dirección."
        ),
        (_, Fase::Parado) => tf!("Lo dejo aquí. De las {van} que he mirado, valen {valen}."),
        _ => tf!("He mirado {van} webs y valen {valen}. Elige cuáles se añaden."),
    };
    if valen == 0 {
        return col().w_full().gap(12.0).child(frase(l, dice)).child(
            botones()
                .child(
                    Button::new(t!("Probar con otra cosa"))
                        .on_press(mas::elegir)
                        .build(&l.k)
                        .key("mas-webs-otra-vez"),
                )
                .child(cerrar),
        );
    }
    let marcadas = t.valen.iter().filter(|v| v.marcada).count();
    let por_tema = t.temas.iter().filter_map(|tema| {
        let suyas: Vec<El> = t
            .valen
            .iter()
            .enumerate()
            .filter(|(_, v)| v.tema == *tema)
            .map(|(i, v)| una(s, l, i, v))
            .collect();
        (!suyas.is_empty()).then(|| bloque(l, tema.as_str(), suyas).key(format!("de-{tema}")))
    });
    col()
        .w_full()
        .gap(14.0)
        .child(frase(l, dice))
        .children(por_tema)
        .child(
            botones()
                .child(
                    Button::new(crate::idioma::dicho(tf!("Añadir {marcadas}")))
                        .skin(principal(&l.k, &l.tk))
                        .disabled(marcadas == 0)
                        .on_press(mas::anadir)
                        .build(&l.k)
                        .key("mas-webs-anadir"),
                )
                .child(
                    Button::new(t!("Ninguna"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(mas::cerrar)
                        .build(&l.k)
                        .key("mas-webs-ninguna"),
                ),
        )
}

/// Una con su casilla: cómo se llama, dónde está y qué ha dado.
fn una(s: &State, l: &Lienzo, i: usize, v: &Vale) -> El {
    let nombre = formato::de_fuera(&v.web.nombre).into_owned();
    let tapada = v
        .web
        .probada()
        .is_some_and(|h| h.es_adulta() && crate::candado::tapado(s));
    let da = v.web.probada().map(|h| {
        let cuantos = match h.cuantos {
            1 => t!("1 resultado").to_owned(),
            n => tf!("{n} resultados"),
        };
        let como = if h.se_baja() {
            t!("se baja")
        } else {
            t!("en su página")
        };
        // Junto: en una ventana estrecha no se parte en dos renglones.
        let como = como.replace(' ', "\u{a0}");
        format!("{cuantos} · {como}")
    });
    let titulos = v
        .web
        .probada()
        .filter(|_| !tapada)
        .and_then(|h| h.muestra.first())
        .map(|(t, _)| formato::de_fuera(t).into_owned());
    row()
        .key(format!("vale-{i}"))
        .w_full()
        .py(8.0)
        .gap(10.0)
        .items_start()
        .child(
            Checkbox::new(v.marcada)
                .label(crate::idioma::dicho(tf!("Añadir {nombre}")))
                .label_with(|_, _| rune::el())
                .on_toggle(move |s: &mut State| mas::marcar(s, i))
                .build(&l.k)
                .min_h(DIANA)
                .key("va"),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(nombre)
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .max_lines(2),
                )
                .child(
                    dato(
                        l,
                        [Some(v.web.sitio.clone()), da]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(" · "),
                    )
                    .wrap()
                    .max_lines(2),
                )
                .children(titulos.map(|t| dato(l, t).truncate())),
        )
}
