//! Cómo se ve el lector de cómics.

use crate::idioma::text;
use rune::{Align, Color, El, Pixels, SurfaceFit, TextEdit, Tx, col, el, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Kit, Menu, MenuItem, Placement, SegmentedControl, TextInput,
};
use undaload_engines::taller::Sentido;

use super::super::gustos::{Ajuste, Luz, Modo};
use super::super::mandos::{self, Barra, CON_BARRA, CON_MINIS, Fin};
use super::super::mesa::{self, Extras, Rotulos};
use super::super::{Partes, Pase, abierto_como, con};
use super::{AJUSTES, Comic, Panel};
use undaload_estampas::Obra;

use crate::icons;
use crate::state::State;
use crate::vista::piezas::con_tecla;
use crate::vista::{
    CABECERA, HACIA_ARRIBA, Lienzo, cristal, desplegar, entrar_en_la_lista, espera_de_visor,
    estado, fallo_de_visor,
};

const ICONOS: [&rune::Icon; 4] = [
    &icons::PAGINA,
    &icons::DOBLE_PAGINA,
    &icons::TIRA_VERTICAL,
    &icons::VINETA,
];

pub(super) fn pintar(c: &Comic, s: &State, l: &Lienzo, pase: &Pase) -> Partes {
    if let Some(motivo) = &c.fallo {
        return Partes {
            fijos: true,
            ..Partes::de(fallo_de_visor(s, l, &icons::grande::COMIC, motivo))
        };
    }
    if let Some((_, va)) = &c.con_clave {
        return Partes {
            fijos: true,
            ..Partes::de(mandos::pedir_clave::<Comic>(
                s,
                l,
                t!("Este cómic tiene contraseña"),
                *va,
                Comic::dar_clave,
            ))
        };
    }
    if !c.abierto || c.cuantas() == 0 {
        return Partes::de(espera_de_visor(
            s,
            l,
            &icons::grande::COMIC,
            t!("Abriendo el cómic"),
        ));
    }
    if c.acabado {
        return Partes {
            detalle: Some(tf!("{} páginas · Leído", c.cuantas())),
            fijos: true,
            ..Partes::de(fin(c, s, l, pase))
        };
    }
    let extras = Extras {
        en_fila: c.gustos.modo == Modo::Vineta,
        textos: c.leidos(),
        canto: Some(l.tk.accent),
        lomo: c.gustos.modo == Modo::Doble,
    };
    let hay = c.cuantas();
    let nombre = move |p: usize| tf!("Página {} de {hay}", p + 1);
    let mut escenario = el().w_full().h_full().child(mesa::pintar::<Comic>(
        &c.mesa,
        l,
        &extras,
        &Rotulos::nuevos(s, &nombre),
    ));
    escenario = escenario
        .children(pasos_de_vineta(c, s, l))
        .children(c.letrero.as_ref().map(|(que, _)| mandos::letrero(l, que)));
    let mut capas = Vec::new();
    let capsula = capsula(c, l, &mut capas);
    match c.panel {
        Some(Panel::Ajustes) => {
            let encima = CON_BARRA + if l.compacto { 2.0 } else { 12.0 };
            capas.push(
                c.regreso
                    .en(mandos::panel(l, AJUSTES, t!("Cómo se ve"), encima, |l| {
                        ajustes(c, s, l)
                    })),
            );
        }
        Some(Panel::Ficha) => capas.push(c.regreso.en(mandos::ficha_al_lado(
            l,
            t!("Este cómic"),
            |s, tx| con::<Comic>(s, tx, |c, _, _, _| c.panel = None),
            ficha(c, &l.en_vidrio(), pase),
        ))),
        _ => {}
    }
    // Se va con los demás controles, y vuelve con ellos: tapa la página.
    if c.cortado && s.visor.abierto.as_ref().is_none_or(|a| a.controles) {
        capas.push(incompleto(l, hay, pase.descarga.as_deref()));
    }
    Partes {
        escenario,
        detalle: Some(if l.compacto {
            c.pagina_corta()
        } else {
            c.detalle()
        }),
        acciones: acciones(c, s, l),
        capsula: Some(capsula),
        abraza: false,
        capas,
        // Con algo abierto o escribiendo, los controles no se van de debajo.
        // La tira de miniaturas se aparta con los demás: si se quedara, taparía siempre lo mismo.
        fijos: matches!(c.panel, Some(Panel::Ajustes | Panel::Ficha)) || c.ir_a.is_some() || c.menu,
    }
}

/// Lo que se dice arriba de uno al que le falta el final. Las páginas que han llegado se leen igual.
fn incompleto(l: &Lienzo, cuantas: usize, descarga: Option<&str>) -> El {
    let vidrio = &l.en_vidrio();
    let dicho = match cuantas {
        1 => t!("Está incompleto: se ve 1 página").to_owned(),
        n => tf!("Está incompleto: se ven {n} páginas"),
    };
    let otra_vez = descarga.map(|id| {
        let id = id.to_owned();
        Button::new(t!("Volver a descargarlo"))
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State| {
                // Va a cambiar de nombre: no se puede quedar abierto.
                crate::visor::cerrar(s);
                crate::torrents::bajar_la_entera(s, &id);
            })
            .build(&vidrio.k)
            .key("comic-otra-vez")
    });
    row()
        .key("comic-incompleto")
        .pin(Some(12.0), Some(CABECERA + 12.0), Some(12.0), None)
        .justify_center()
        .child(
            cristal(vidrio, row().px(14.0).py(8.0).gap(10.0).items_center())
                .flex_wrap()
                .shrink()
                .live_region(rune::LiveRegion::Polite)
                .child(estado(vidrio, &icons::ALERTA, dicho, vidrio.tk.tinta[0]))
                .children(otra_vez),
        )
}

/// Las rayas que dicen por qué viñeta se va.
fn pasos_de_vineta(c: &Comic, s: &State, l: &Lienzo) -> Option<El> {
    if c.gustos.modo != Modo::Vineta {
        return None;
    }
    // Con los controles a la vista, por encima de ellos.
    let controles = s.visor.abierto.as_ref().is_some_and(|a| a.controles);
    let abajo = if !controles {
        14.0
    } else if c.panel == Some(Panel::Miniaturas) {
        CON_MINIS + 14.0
    } else {
        CON_BARRA + 14.0
    };
    let hay = c.vinetas(c.pagina).len();
    if hay == 0 {
        // Se está mirando todavía, o no se reconocen.
        let mirada = c.miradas.contains_key(&c.pagina);
        return mirada.then(|| {
            row()
                .key("sin-vinetas")
                .pin(Some(0.0), None, Some(0.0), Some(abajo))
                .justify_center()
                .inert()
                .child(mandos::etiqueta(
                    l,
                    t!("Esta página se ve entera").to_owned(),
                ))
        });
    }
    let raya = |i: usize| {
        let mia = i == c.vineta;
        el().size(if mia { 22.0 } else { 12.0 }, 4.0)
            .radius(2.0)
            .fill(if mia {
                l.tk.accent
            } else {
                Color {
                    a: 0.34,
                    ..Color::WHITE
                }
            })
    };
    let orden: Vec<usize> = if c.al_reves() {
        (0..hay).rev().collect()
    } else {
        (0..hay).collect()
    };
    Some(
        row()
            .key("pasos-vineta")
            .pin(Some(0.0), None, Some(0.0), Some(abajo))
            .justify_center()
            .gap(6.0)
            .inert()
            .a11y_hidden()
            .children(orden.into_iter().map(raya)),
    )
}

fn acciones(c: &Comic, s: &State, l: &Lienzo) -> Vec<El> {
    let marcada = c.marcada();
    vec![
        mandos::boton(
            if marcada {
                &icons::lleno::MARCADOR
            } else {
                &icons::MARCADOR
            },
            if marcada {
                t!("Quitar la marca de esta página (B)")
            } else {
                t!("Marcar esta página (B)")
            },
        )
        .pressed(marcada)
        .on_press(|s: &mut State, tx: &mut Tx| con::<Comic>(s, tx, |c, s, _, tx| c.marcar(s, tx)))
        .build(&l.k)
        .key("marcar-pagina"),
        mandos::boton(&icons::INFO, t!("Ficha del cómic (I)"))
            .pressed(c.panel == Some(Panel::Ficha))
            .on_press(|s: &mut State, tx: &mut Tx| {
                con::<Comic>(s, tx, |c, _, _, tx| c.abrir_panel(tx, Panel::Ficha));
            })
            .build(&l.k)
            .key("abrir-ficha-comic"),
        mandos::pantalla_completa(s, l),
    ]
}

fn ir(s: &mut State, tx: &mut Tx, pagina: usize, _: bool) {
    con::<Comic>(s, tx, |c, s, _, _| {
        c.por_el_final = false;
        c.ir(s, pagina, None);
    });
    tx.instant();
}

fn nombre_de_mini(i: usize) -> String {
    tf!("Ir a la página {}", i + 1)
}

fn capsula(c: &Comic, l: &Lienzo, capas: &mut Vec<El>) -> El {
    let vidrio = &l.en_vidrio();
    let hay = c.cuantas();
    let arriba = if c.panel == Some(Panel::Miniaturas) {
        mandos::minis(
            &c.mesa,
            vidrio,
            c.pagina,
            c.marcadores.clone(),
            nombre_de_mini,
            ir,
            |s, a_la_vista| {
                if let Some(c) = abierto_como::<Comic>(s) {
                    c.mesa.minis_a_la_vista.set(a_la_vista);
                }
            },
        )
    } else {
        let previa = c
            .senalada
            .map(|(cual, x)| mandos::previa(vidrio, &c.mesa, cual, x, (cual + 1).to_string()));
        let barra = mandos::barra(
            vidrio,
            Barra {
                nombre: t!("Página"),
                va: c.a_la_vista().last().copied().unwrap_or(c.pagina),
                hay,
                dicho: c.detalle(),
                al_reves: c.al_reves() && !c.en_tira(),
                ir,
                senalar: |s, tx, donde| {
                    con::<Comic>(s, tx, |c, _, _, _| {
                        c.senalada = donde;
                        if let Some((cual, _)) = donde {
                            let desde = cual.saturating_sub(2);
                            c.mesa.minis_a_la_vista.set((desde, cual + 3));
                        }
                    });
                },
            },
            previa,
        );
        row()
            .w_full()
            .h(28.0)
            .px(4.0)
            .gap(10.0)
            .items_center()
            .child(numero(c, vidrio))
            .child(el().grow(1.0).min_w(0.0).child(barra))
            .child(
                text(hay.to_string())
                    .font(vidrio.k.ty.text_small)
                    .font_features([(*b"tnum", 1)])
                    .color(vidrio.tk.tinta[1])
                    .align(Align::End)
                    .min_w(24.0),
            )
    };
    col()
        .w_full()
        .gap(8.0)
        .role("toolbar")
        .label(t!("Controles de lectura"))
        .on_background_press(|_: &mut State| {})
        .child(arriba)
        .child(mandos_de_abajo(c, vidrio, capas))
}

/// El número de página, que se puede escribir.
fn numero(c: &Comic, l: &Lienzo) -> El {
    if let Some(escrito) = &c.ir_a {
        return TextInput::new(escrito)
            .label(t!("Ir a la página"))
            .placeholder(format!("1–{}", c.cuantas()))
            .width(Some(72.0))
            .on_edit(|s: &mut State| escrita(s))
            .on_submit(|s: &mut State, tx: &mut Tx| {
                con::<Comic>(s, tx, |c, s, _, tx| c.ir_a_la_escrita(s, tx));
            })
            .build(&l.k)
            .key("ir-a-pagina");
    }
    let ven = c.a_la_vista();
    let (a, b) = (ven[0] + 1, ven[ven.len() - 1] + 1);
    let dicho = if a == b {
        a.to_string()
    } else {
        format!("{a}–{b}")
    };
    Button::new(crate::idioma::dicho(dicho))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut State, tx: &mut Tx| {
            con::<Comic>(s, tx, |c, _, _, _| c.ir_a = Some(TextEdit::default()));
            tx.focus("ir-a-pagina", false);
        })
        .build(&l.k)
        .label(t!("Ir a una página… (P)"))
        .font_features([(*b"tnum", 1)])
        .key("numero-de-pagina")
}

/// Donde se escribe el número de página. Si el lector ya no está, lo escrito se pierde.
fn escrita(s: &mut State) -> &mut TextEdit {
    if abierto_como::<Comic>(s).is_none_or(|c| c.ir_a.is_none()) {
        return &mut s.consulta;
    }
    abierto_como::<Comic>(s)
        .and_then(|c| c.ir_a.as_mut())
        .expect("se acaba de comprobar")
}

fn mandos_de_abajo(c: &Comic, l: &Lienzo, capas: &mut Vec<El>) -> El {
    let modo = Modo::TODOS.iter().position(|m| *m == c.gustos.modo);
    let mut kit = Kit::clone(&l.k);
    kit.segments_fit_labels = true;
    let nombres = Modo::TODOS.map(Modo::nombre);
    let mut modos = SegmentedControl::new(&nombres, modo)
        .icons(&ICONOS.map(Some))
        .label(t!("Cómo se lee"))
        .key("modo-de-lectura")
        .on_pick(|s: &mut State, i, tx: &mut Tx| {
            con::<Comic>(s, tx, |c, s, _, tx| c.poner_modo(s, tx, Modo::TODOS[i]));
        });
    modos = if l.compacto {
        modos.icon_only(true)
    } else {
        modos.width(Some(l.k.text_size(376.0)))
    };
    let al_reves = c.al_reves();
    let sentido = mandos::boton(
        &icons::DERECHA_A_IZQUIERDA,
        t!("Leer de derecha a izquierda"),
    )
    .pressed(al_reves)
    .on_press(move |s: &mut State, tx: &mut Tx| {
        con::<Comic>(s, tx, |c, s, _, tx| {
            let otro = if al_reves {
                Sentido::Occidental
            } else {
                Sentido::Manga
            };
            c.poner_sentido(s, tx, otro);
        });
    })
    .build(&l.k)
    .key("sentido-de-lectura");
    let mut fila = row()
        .w_full()
        .gap(if l.compacto { 2.0 } else { 6.0 })
        .items_center()
        .child(modos.build(&kit));
    if !c.en_tira() {
        fila = fila.child(sentido);
    }
    if !c.en_tira() && c.gustos.modo != Modo::Vineta {
        fila = fila.child(ajuste(c, l, capas));
    }
    fila = fila.child(el().grow(1.0));
    if !l.compacto
        && let Some(tamano) = c.mesa.tamano()
    {
        fila = fila.child(
            Button::new(crate::idioma::dicho(tf!("{:.0} %", tamano * 100.0)))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    con::<Comic>(s, tx, |c, s, _, _| {
                        let quieto = s.oceano.quieto.get();
                        if c.mesa.de_cerca() {
                            c.mesa.encajar(true, quieto);
                        } else {
                            c.mesa.a_tamano(1.0, None, quieto);
                        }
                    });
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!(
                    "Tamaño: {:.0} %. Entera o al 100 % (0 y 1)",
                    tamano * 100.0
                )))
                .font_features([(*b"tnum", 1)])
                .key("tamano-de-pagina"),
        );
    }
    if !l.compacto && !c.en_tira() && c.gustos.modo != Modo::Vineta {
        let puesta = c.mesa.con_lupa();
        fila = fila.child(
            mandos::boton(&icons::ZOOM_MAS, t!("Lupa (Z)"))
                .pressed(puesta)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    con::<Comic>(s, tx, |c, _, _, tx| c.poner_lupa(tx));
                })
                .build(&l.k)
                .key("lupa-de-pagina"),
        );
    }
    let panel = |icono, nombre: &str, cual: Panel, clave: &'static str| {
        mandos::boton(icono, nombre)
            .pressed(c.panel == Some(cual))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                con::<Comic>(s, tx, |c, _, _, tx| c.abrir_panel(tx, cual));
            })
            .build(&l.k)
            .key(clave)
    };
    fila.child(panel(
        &icons::MINIATURAS,
        t!("Miniaturas (⇧T)"),
        Panel::Miniaturas,
        "abrir-minis",
    ))
    .child(panel(
        &icons::LUZ,
        t!("Brillo, color y márgenes (L)"),
        Panel::Ajustes,
        "abrir-ajustes-comic",
    ))
}

/// A qué se ajusta la página.
fn ajuste(c: &Comic, l: &Lienzo, capas: &mut Vec<El>) -> El {
    let abrir = Button::new(crate::idioma::dicho(c.gustos.ajuste.nombre()))
        .variant(ButtonVariant::Ghost)
        .build(&l.k)
        .label(crate::idioma::dicho(tf!(
            "Ajuste: {}",
            c.gustos.ajuste.nombre()
        )));
    let mut menu = Menu::new("ajuste-de-pagina")
        .label(t!("A qué se ajusta la página"))
        .trigger(abrir)
        .placement(Placement::TopStart)
        .gutter(14.0)
        .min_width(150.0)
        .open(c.menu)
        .modal(false)
        .on_toggle_tx(|s: &mut State, tx: &mut Tx| {
            if let Some(c) = abierto_como::<Comic>(s) {
                c.menu = !c.menu;
                if c.menu {
                    entrar_en_la_lista(tx, "ajuste-de-pagina");
                }
            }
        })
        .on_close(|s: &mut State| {
            if let Some(c) = abierto_como::<Comic>(s) {
                c.menu = false;
            }
        });
    for a in Ajuste::TODOS {
        menu = menu.item(
            MenuItem::new(a.nombre())
                .key(format!("ajuste-{}", a.nombre()))
                .radio(a == c.gustos.ajuste)
                .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                    con::<Comic>(s, tx, |c, s, _, tx| {
                        c.menu = false;
                        c.poner_ajuste(s, tx, a);
                    });
                }),
        );
    }
    desplegar(l, capas, HACIA_ARRIBA, |k, capas| menu.build(k, capas))
}

fn ajustes(c: &Comic, s: &State, l: &Lienzo) -> El {
    fn luz(s: &mut State, tx: &mut Tx, cambio: impl FnOnce(&mut Luz)) {
        con::<Comic>(s, tx, |c, s, _, _| c.cambiar(s, |g| cambio(&mut g.luz)));
    }
    let g = &c.gustos;
    let tocado = g.luz != Luz::default();
    let mut hay = col()
        .w_full()
        .gap(12.0)
        .child(mandos::regulador(
            l,
            "brillo",
            t!("Brillo"),
            g.luz.brillo,
            |s, tx, v| {
                luz(s, tx, |l| l.brillo = v);
            },
        ))
        .child(mandos::regulador(
            l,
            "contraste",
            t!("Contraste"),
            g.luz.contraste,
            |s, tx, v| luz(s, tx, |l| l.contraste = v),
        ))
        .child(mandos::regulador(
            l,
            "tono",
            t!("Calidez"),
            g.luz.tono,
            |s, tx, v| {
                luz(s, tx, |l| l.tono = v);
            },
        ))
        .child(mandos::regulador(
            l,
            "nitidez",
            t!("Nitidez"),
            g.luz.nitidez,
            |s, tx, v| luz(s, tx, |l| l.nitidez = v),
        ))
        .child(mandos::interruptor(
            l,
            "papel-de-noche",
            t!("Papel de noche"),
            g.luz.noche,
            |s, tx| luz(s, tx, |l| l.noche = !l.noche),
        ))
        .child(mandos::interruptor(
            l,
            "papel-limpio",
            t!("Limpiar el escaneo"),
            g.luz.limpio,
            |s, tx| luz(s, tx, |l| l.limpio = !l.limpio),
        ))
        .child(mandos::interruptor(
            l,
            "sin-margenes",
            t!("Quitar los márgenes"),
            g.sin_margenes,
            |s, tx| {
                con::<Comic>(s, tx, |c, s, _, _| {
                    c.cambiar(s, |g| g.sin_margenes = !g.sin_margenes);
                });
            },
        ));
    if g.modo == Modo::Doble {
        hay = hay.child(mandos::interruptor(
            l,
            "portada-en-pareja",
            t!("Portada junto a la página 2"),
            g.portada_en_pareja,
            |s, tx| {
                con::<Comic>(s, tx, |c, s, _, _| {
                    c.cambiar(s, |g| g.portada_en_pareja = !g.portada_en_pareja);
                });
            },
        ));
    }
    // En una tira no hay páginas, y de viñeta en viñeta va la cámara.
    let con_paso = g.modo != Modo::Tira && g.modo != Modo::Vineta;
    if con_paso {
        hay = hay.child(mandos::al_pasar::<Comic>(l, s));
    }
    let mut botones = row().w_full().gap(8.0).child(
        Button::new(t!("Girar"))
            .icon(&icons::GIRAR)
            .on_press(|s: &mut State, tx: &mut Tx| {
                con::<Comic>(s, tx, |c, s, _, _| c.girar(s));
            })
            .build(&l.k)
            .label(t!("Girar un cuarto de vuelta (R)"))
            .key("girar-comic"),
    );
    if tocado {
        botones = botones.child(
            Button::new(t!("Color original"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, tx: &mut Tx| luz(s, tx, |l| *l = Luz::default()))
                .build(&l.k)
                .key("color-original"),
        );
    }
    hay.child(botones).child(
        text(match (con_paso, c.con_serie()) {
            (true, true) => {
                t!("Se recuerda para toda la serie; pasar página, para todo lo que leas.")
            }
            (true, false) => {
                t!("Se recuerda para este cómic; pasar página, para todo lo que leas.")
            }
            (false, true) => t!("Se recuerda para toda la serie."),
            (false, false) => t!("Se recuerda para este cómic."),
        })
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[1])
        .wrap(),
    )
}

fn ficha(c: &Comic, l: &Lienzo, pase: &Pase) -> El {
    let mut hay = col().w_full().gap(9.0);
    if let Some(f) = &c.ficha {
        if let Some(titulo) = &f.titulo {
            hay = hay.child(
                rune::text(titulo.clone())
                    .font(l.k.ty.body_medium)
                    .color(l.tk.tinta[0])
                    .wrap(),
            );
        }
        if let Some(resumen) = &f.resumen {
            hay = hay.child(
                rune::text(resumen.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1])
                    .wrap()
                    .max_lines(12),
            );
        }
        let numero = f.numero.as_ref().map(|n| match f.total {
            Some(total) => tf!("{n} de {total}"),
            None => n.clone(),
        });
        for (que, cuanto) in [
            (t!("Serie"; "de un cómic"), f.serie.clone()),
            (t!("Número"), numero),
            (t!("Volumen"; "de un cómic"), f.volumen.clone()),
            (t!("Año"), f.ano.map(|a| a.to_string())),
            (t!("Editorial"), f.editorial.clone()),
            (t!("Géneros"), f.generos.clone()),
        ] {
            hay = hay.children(cuanto.map(|x| mandos::dato(l, que, x)));
        }
        for (papel, quien) in &f.autores {
            hay = hay.child(mandos::dato(l, papel, quien.clone()));
        }
    }
    hay = hay.child(mandos::dato(l, t!("Páginas"), c.cuantas().to_string()));
    let formato = pase
        .ruta()
        .extension()
        .map(|e| e.to_string_lossy().to_uppercase());
    hay = hay.children(formato.map(|f| mandos::dato(l, t!("Formato"), f)));
    if !c.marcadores.is_empty() {
        hay = hay.child(
            text(t!("Páginas marcadas"))
                .role("heading")
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[1])
                .mt(4.0),
        );
        let marcas = c.marcadores.iter().map(|p| {
            let p = *p as usize;
            Button::new(crate::idioma::dicho((p + 1).to_string()))
                .on_press(move |s: &mut State, tx: &mut Tx| ir(s, tx, p, true))
                .build(&l.k)
                .label(crate::idioma::dicho(nombre_de_mini(p)))
                .font_features([(*b"tnum", 1)])
                .key(format!("marca-{p}"))
        });
        hay = hay.child(row().w_full().gap(6.0).flex_wrap().children(marcas));
    }
    hay.child(
        Button::new(t!("Mostrar en el Finder"))
            .icon(&icons::CARPETA)
            .on_press(super::super::mostrar_en_finder)
            .build(&l.k)
            .key("finder-comic")
            .mt(4.0),
    )
}

/// Se ha acabado: qué viene después. Nunca salta solo.
fn fin(c: &Comic, s: &State, l: &Lienzo, pase: &Pase) -> El {
    let v = &l.en_vidrio();
    let [ancho, alto] = Fin::mide(l);
    let suya = |imagen: Option<&Pixels>, titulo: &str| match imagen {
        Some(imagen) => el().size(ancho, alto).pixels_fit(imagen, SurfaceFit::Fill),
        None => {
            let obra = Obra {
                clase: undaload_estampas::Clase::Comic,
                ..crate::estampas::obra(undaload_sources::Category::Libros, titulo)
            };
            Fin::inventada(s, l, obra, titulo)
        }
    };
    let inicio = Fin::boton(v, t!("Volver al principio"), false)
        .on_press(|s: &mut State, tx: &mut Tx| {
            con::<Comic>(s, tx, |c, s, _, _| c.al_principio(s));
        })
        .build(&v.k)
        .key("volver-al-principio");
    let (portada, titulo, nota, primero) = if let Some(sig) = &c.siguiente {
        let leer = con_tecla(v, Fin::boton(v, t!("Leer el siguiente"), true), "N")
            .on_press(|s: &mut State, tx: &mut Tx| {
                con::<Comic>(s, tx, |c, s, _, tx| c.abrir_siguiente(s, tx));
            })
            .build(&v.k)
            .key("leer-el-siguiente");
        (
            suya(sig.portada.as_ref(), &sig.titulo),
            sig.titulo.clone(),
            t!("Es el siguiente, y ya lo tienes."),
            Some(leer),
        )
    } else {
        let buscar = c.con_serie().then(|| {
            Fin::boton(v, t!("Buscar el siguiente"), true)
                .on_press(|s: &mut State, tx: &mut Tx| super::buscar_el_siguiente(s, tx))
                .build(&v.k)
                .key("buscar-el-siguiente")
        });
        (
            suya(c.mesa.mini(0), &pase.titulo),
            pase.titulo.clone(),
            t!("No tienes el siguiente número en este Mac."),
            buscar,
        )
    };
    Fin {
        nombre: t!("Fin del cómic"),
        portada,
        titulo,
        nota: Some(nota.to_owned()),
        botones: primero.into_iter().chain([inicio]).collect(),
    }
    .pintar(s, l)
    .key("fin-del-comic")
}
