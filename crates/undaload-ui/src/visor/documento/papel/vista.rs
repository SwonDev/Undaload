//! Lo que se ve del visor de PDF: las páginas, sus marcas y sus mandos.

use std::sync::Arc;

use crate::idioma::text;
use rune::{
    Align, Color, Cursor, El, GrowthSpec, ScrollSpec, Side, SurfaceFit, TextEdit, Tx, col, el,
    rich, row, text_input,
};
use rune_kit::{Button, ButtonVariant, ControlSize, Slider, TextInput};

use super::super::apuntes::Rotulador;
use super::super::libro::voz;
use super::super::piezas::{boton, cajon, de_menu, fila_con_boton, junto_a_lo_seleccionado, nada};
use super::super::{preguntar, todas, traducir};
use super::{Ajuste, Como, ENTRE, MINI, Panel, Papel, Puesta, renglones};
use crate::icons;
use crate::menus::{Hoja, Linea};
use crate::state::State;
use crate::visor::hojear::{self, Fase, Marco, Parte, Pasar, cuando};
use crate::visor::{
    Partes, Pase, abierto_como, con, de_abierto, llegar, llegar_a, otras, sin_despertar,
};
use crate::vista::{CABECERA, Lienzo, cristal, ficha_de_visor, haciendo, principal};

pub(super) const ARRIBA: f32 = CABECERA + 14.0;
/// Lo que ocupa la cápsula: ajustada, la página nunca queda debajo.
pub(super) const ABAJO: f32 = 84.0;
/// La clave de lo que se desplaza.
pub(super) const CLAVE: &str = "papel";

fn rotulado(r: Rotulador, a: f32) -> Color {
    let [x, y, z] = r.color();
    Color {
        a,
        ..Color::srgb_u8(x, y, z)
    }
}

/// Cómo se nombra una página del que se está viendo.
fn numero(s: &State, pagina: u32) -> String {
    de_abierto::<Papel>(s).map_or_else(|| (pagina + 1).to_string(), |v| v.numero(pagina))
}

/// Donde se escribe el número de página. Si el visor ya no está, lo escrito se pierde.
fn escrita(s: &mut State) -> &mut TextEdit {
    if abierto_como::<Papel>(s).is_none_or(|p| p.ir_a.is_none()) {
        return &mut s.consulta;
    }
    abierto_como::<Papel>(s)
        .and_then(|p| p.ir_a.as_mut())
        .expect("se acaba de comprobar")
}

impl Papel {
    pub(super) fn ver(&self, s: &State, l: &Lienzo, pase: &Pase) -> Partes {
        let filas = Arc::new(self.filas());
        let (altos, dibujo, lienzo) = (Arc::clone(&filas), Arc::clone(&filas), l.clone());
        let ventana = otras::ventana_de(s);
        // Con mucho zoom la página es más ancha que la ventana y también se va de lado.
        let mayor = filas
            .iter()
            .map(|f| {
                let p = self.puestas(&f.0, 0.0);
                p.last().map_or(0.0, |p| p.x + p.ancho)
            })
            .fold(l.ancho - 24.0, f32::max);
        let lista = col()
            .key("paginas")
            .w(mayor)
            .growth(GrowthSpec::default())
            .virtual_rows(
                filas.len(),
                800.0,
                |_: &State, i| format!("pliego-{i}").into(),
                move |s: &State, i| {
                    otras::pintando(s, &ventana, || {
                        let Some(v) = de_abierto::<Self>(s) else {
                            return el();
                        };
                        let mut fila = el().w(mayor).h(dibujo[i].2 + ENTRE);
                        for p in v.puestas(&dibujo[i].0, mayor) {
                            fila = fila.child(v.pagina(s, &lienzo, p, true));
                        }
                        fila
                    })
                },
            )
            .virtual_row_heights(move |_: &State, i| altos[i].2 + ENTRE)
            .on_wheel(|s: &mut State, ev, tx: &mut Tx| {
                let mut suyo = false;
                sin_despertar::<Self>(s, tx, |v, s, _, tx| suyo = v.rodar(s, &ev, cuando(&ev, tx)));
                if suyo {
                    tx.instant();
                    tx.request_poll();
                }
                suyo
            });
        let sala = el()
            .key("sala-papel")
            .w_full()
            .h_full()
            .on_layout_tx(
                |s: &mut State, [_, _, ancho, alto]: [f32; 4], tx: &mut Tx| {
                    sin_despertar::<Self>(s, tx, |v, s, _, _| v.medir(s, [ancho, alto]));
                    tx.request_poll();
                },
            )
            .on_magnify(|s: &mut State, ev, tx: &mut Tx| {
                let acaba = ev.phase == rune::GesturePhase::Ended;
                sin_despertar::<Self>(s, tx, |v, s, _, _| v.pellizcar(s, 1.0 + ev.delta, acaba));
                tx.request_poll();
                true
            })
            .child(
                col()
                    .key(CLAVE)
                    .w_full()
                    .h_full()
                    .px(12.0)
                    .pt(ARRIBA)
                    .pb(ABAJO)
                    .scroll_xy()
                    .on_scroll_offset_state(|s: &mut State, pos, tx: &mut Tx| {
                        let mut cambia = false;
                        sin_despertar::<Self>(s, tx, |v, s, _, _| {
                            cambia = v.deslizar(s, pos.offset[1]);
                        });
                        if !cambia {
                            tx.live_only();
                        }
                    })
                    .child(lista),
            )
            .children(self.pasando(s, l));
        let en = &l.en_vidrio();
        let mut capas = Vec::new();
        capas.extend(
            self.panel
                .map(|p| self.regreso.en(self.abierto(s, en, pase, p))),
        );
        if let Some(t) = &self.traduccion {
            capas.push(traducir::ver::<Self>(s, en, t));
        } else {
            capas.extend(self.barra_de_seleccion(s, en));
        }
        capas.extend(self.escribir(s, en));
        capas.extend(self.nota_ajena(en));
        if self.voz.leyendo() {
            let mandos = voz::mandos::<Self>(
                en,
                self.voz.en_pausa(),
                |v, _, _, _| v.voz.alternar_pausa(),
                |v, s, _, _| v.alternar_voz(s),
            );
            // En estrecho la cápsula llega de lado a lado.
            let abajo = if l.compacto { ABAJO } else { 12.0 };
            capas.push(mandos.pin(None, None, Some(18.0), Some(abajo)));
        }
        if self.imprimiendo {
            capas.push(
                row()
                    .key("preparando-impresion")
                    .pin(Some(0.0), None, Some(0.0), Some(110.0))
                    .justify_center()
                    .child(cristal(
                        en,
                        row()
                            .px(18.0)
                            .py(12.0)
                            .child(haciendo(en, t!("Preparando la impresión"))),
                    )),
            );
        }
        // Por qué página se va ya lo dice la cápsula.
        Partes {
            acciones: self.acciones(l),
            capsula: Some(self.mandos(en)),
            capas,
            fijos: self.panel.is_some() || self.escribiendo.is_some(),
            ..Partes::de(sala)
        }
    }

    /// Mientras pasa una hoja, las dos páginas van encima de lo que se desplaza.
    fn pasando(&self, s: &State, l: &Lienzo) -> Vec<El> {
        let (fase, pasar) = (self.hojeo.fase(), self.como_pasa(s));
        if fase == Fase::Quieta {
            return Vec::new();
        }
        let filas = self.filas();
        let pinta = |cual: i32, parte: Parte| {
            let va = match cual {
                0 => self.va,
                _ => self.vecina(cual > 0)?,
            };
            let pliego = self.pliego(va);
            // La que se lee está donde se la dejó; la de al lado, donde quedará.
            let suya = filas.iter().find(|f| f.0 == pliego)?.1;
            let y = ARRIBA + if cual == 0 { suya - self.bajado() } else { 0.0 };
            // La que se vuelve va en el aire: la sombra que hace la pone ella.
            let posada = pasar != Pasar::Curva || (cual == 0) == (fase == Fase::Anterior);
            let mut hoja = el()
                .key(format!("pasa-{va}-{parte:?}"))
                .absolute(0.0, 0.0)
                .size(l.ancho, l.alto);
            for (i, p) in self.puestas(&pliego, l.ancho).into_iter().enumerate() {
                let entra = match parte {
                    Parte::Entera => true,
                    Parte::Primera => i == 0,
                    Parte::Segunda => i == 1,
                };
                if entra {
                    hoja = hoja.child(self.pagina(s, l, Puesta { y, ..p }, posada));
                }
            }
            Some(hoja)
        };
        let [desde, ancho] = self.ocupa(self.va);
        let noche = self.notas.noche;
        let marco = Marco {
            ventana: [l.ancho, l.alto],
            desde,
            ancho,
            doble: self.en_doble(),
            papel: if noche {
                Color::srgb_u8(14, 20, 23)
            } else {
                Color::WHITE
            },
            oscuro: noche,
        };
        let fondo = el()
            .key("fondo-que-pasa")
            .absolute(0.0, 0.0)
            .size(l.ancho, l.alto)
            .fill(if noche {
                Color::srgb_u8(7, 10, 12)
            } else {
                l.tk.bg[1]
            });
        let hojas = hojear::capas(&self.hojeo, pasar, &marco, &pinta);
        std::iter::once(fondo).chain(hojas).collect()
    }

    /// Lo que pone en la página, por párrafos y donde está: no se ve, y VoiceOver lo recorre en su orden.
    fn leido(&self, p: Puesta) -> Vec<El> {
        let zona = self.zona(p.pagina);
        let suyos = self.trozos(p.pagina).filter(|_| self.se_oye);
        suyos
            .into_iter()
            .flat_map(|t| t.iter().enumerate())
            .map(|(i, t)| {
                let [x, y, w, h] = t.caja;
                let k = [p.ancho / zona[2], p.alto / zona[3]];
                let dicho = rune::text(t.dice.clone())
                    .key(format!("dice-{i}"))
                    .absolute((x - zona[0]) * k[0], (y - zona[1]) * k[1])
                    .size(w * k[0], h * k[1])
                    .clip_rounded(0.0)
                    .wrap()
                    .color(Color::TRANSPARENT);
                if t.titulo {
                    dicho.role("heading").level(2)
                } else {
                    dicho
                }
            })
            .collect()
    }

    fn pagina(&self, s: &State, l: &Lienzo, p: Puesta, con_sombra: bool) -> El {
        let noche = self.notas.noche;
        let papel = if noche {
            Color::srgb_u8(14, 20, 23)
        } else {
            Color::WHITE
        };
        let dicho = self.texto(p.pagina).map(|t| {
            let corto: String = t.texto.chars().take(3000).collect();
            corto.replace('\n', " ")
        });
        // Con los párrafos sueltos, la página no los repite de una vez.
        let sueltos = self.se_oye && self.trozos(p.pagina).is_some_and(|t| !t.is_empty());
        let dicho = dicho.filter(|_| !sueltos);
        let pagina = p.pagina;
        let mut hoja = el()
            .key(format!("pagina-{pagina}"))
            .absolute(p.x, p.y)
            .w(p.ancho)
            .h(p.alto)
            .fill(papel)
            .shadow(
                2.0,
                14.0,
                Color {
                    a: match (con_sombra, noche) {
                        (false, _) => 0.0,
                        (true, true) => 0.5,
                        (true, false) => 0.16,
                    },
                    ..Color::BLACK
                },
            )
            .cursor(Cursor::Text)
            .role("document")
            .label(crate::idioma::dicho(
                match dicho.filter(|d| !d.trim().is_empty()) {
                    Some(d) => tf!("Página {}: {d}", self.numero(pagina)),
                    None => tf!("Página {}", self.numero(pagina)),
                },
            ))
            .on_drag(move |s: &mut State, d: &mut rune::Drag, tx: &mut Tx| {
                sin_despertar::<Self>(s, tx, |v, s, _, tx| v.arrastrar(s, tx, pagina, d));
            });
        match self.lamina(pagina) {
            Ok(Some(c)) => hoja = hoja.native_surface(c.superficie(), SurfaceFit::Stretch),
            Ok(None) => {}
            Err(por_que) => {
                hoja = hoja.center().px(24.0).child(
                    text(tf!("Esta página {por_que}"))
                        .font(l.k.ty.ui)
                        .color(if noche { Color::WHITE } else { Color::BLACK })
                        .align(Align::Center)
                        .wrap(),
                );
            }
        }
        hoja = hoja.children(self.leido(p));
        let zona = self.zona(pagina);
        let sitio = |[x, y, w, h]: [f32; 4]| {
            let k = [p.ancho / zona[2], p.alto / zona[3]];
            [
                (x - zona[0]) * k[0],
                (y - zona[1]) * k[1],
                w * k[0],
                h * k[1],
            ]
        };
        let caja = |c: [f32; 4]| {
            let [x, y, w, h] = sitio(c);
            el().absolute(x, y).w(w).h(h).inert()
        };
        for m in self.notas.marcas.iter().filter(|m| m.pagina == pagina) {
            let a = if noche { 0.42 } else { 0.36 };
            for c in &m.cajas {
                let [x, y, w, h] = *c;
                hoja = hoja.child(match m.como {
                    Como::Resaltar => caja([x, y - h * 0.08, w, h * 1.16])
                        .radius(2.0)
                        .fill(rotulado(m.color, a)),
                    Como::Subrayar => caja([x, y + h, w, h]).h(2.0).fill(rotulado(m.color, 1.0)),
                    Como::Tachar => caja([x, y + h * 0.55, w, h])
                        .h(2.0)
                        .fill(rotulado(m.color, 1.0)),
                });
            }
            if let Some([x, y, w, _]) = m.cajas.first().filter(|_| !m.nota.is_empty()) {
                hoja = hoja.child(
                    caja([x + w, *y, 0.0, 0.0])
                        .size(8.0, 8.0)
                        .radius(4.0)
                        .fill(rotulado(m.color, 1.0)),
                );
            }
        }
        let Some(t) = self.texto(pagina) else {
            return hoja;
        };
        hoja = hoja.children(self.campos(s, l, pagina, sitio));
        for [x, y, w, h] in self.palabra_que_suena(pagina) {
            hoja = hoja.child(caja([x, y - h * 0.1, w, h * 1.2]).radius(3.0).fill(Color {
                a: 0.36,
                ..l.tk.accent
            }));
        }
        for [x, y, w, h] in self.frase_senalada(pagina) {
            hoja = hoja.child(caja([x, y - h * 0.1, w, h * 1.2]).radius(3.0).fill(Color {
                a: 0.28,
                ..l.tk.accent
            }));
        }
        if self.panel == Some(Panel::Buscar) {
            for (i, h) in self.hallazgos.iter().enumerate() {
                if h.pagina == pagina {
                    let a = if i == self.hallado { 0.62 } else { 0.30 };
                    for c in renglones(t, &h.tramo) {
                        hoja = hoja.child(caja(c).radius(2.0).fill(rotulado(Rotulador::Sol, a)));
                    }
                }
            }
        }
        if let Some(x) = self.seleccion.as_ref().filter(|x| x.pagina == pagina) {
            for [x, y, w, h] in renglones(t, &x.tramo) {
                hoja = hoja.child(caja([x, y - h * 0.1, w, h * 1.2]).fill(Color {
                    a: 0.30,
                    ..l.tk.accent
                }));
            }
        }
        hoja
    }

    fn acciones(&self, l: &Lienzo) -> Vec<El> {
        let abre = |icono, nombre: &str, clave: &'static str, panel: Panel| {
            let puesto = self.panel == Some(panel);
            boton::<Self>(l, icono, nombre, clave, puesto, move |v, s, _, tx| {
                v.abrir(s, tx, panel);
            })
        };
        let puesta = self.notas.senales.binary_search(&self.va).is_ok();
        let mas = de_menu(l, "mas-de-papel");
        let buscar = abre(
            &icons::LUPA,
            t!("Buscar (⌘F)"),
            "buscar-papel",
            Panel::Buscar,
        );
        let paginas = abre(
            &icons::REJILLA,
            t!("Páginas en pequeño (P)"),
            "minis-papel",
            Panel::Miniaturas,
        );
        if l.compacto {
            return vec![paginas, buscar, mas];
        }
        vec![
            paginas,
            abre(
                &icons::INDICE,
                t!("Índice (T)"),
                "indice-papel",
                Panel::Indice,
            ),
            buscar,
            boton::<Self>(
                l,
                if puesta {
                    &icons::lleno::MARCADOR
                } else {
                    &icons::MARCADOR
                },
                if puesta {
                    t!("Quitar la señal (B)")
                } else {
                    t!("Dejar una señal aquí (B)")
                },
                "senal-papel",
                puesta,
                |v, s, _, _| v.alternar_senal(s),
            ),
            abre(
                &icons::SUBRAYAR,
                t!("Señales, marcas y notas"),
                "marcas-papel",
                Panel::Marcas,
            ),
            boton::<Self>(
                l,
                &icons::IMPRIMIR,
                t!("Imprimir (⌘P)"),
                "imprimir-papel",
                false,
                |v, s, _, _| v.imprimir(s),
            ),
            mas,
            boton::<Self>(
                l,
                &icons::AMPLIAR,
                t!("Pantalla completa (F)"),
                "papel-entero",
                false,
                |_, s, _, tx| tx.set_full_screen(!s.visor.entero.get()),
            ),
        ]
    }

    /// Lo que se hace con un PDF, además de lo que se hace con cualquier archivo.
    pub(super) fn lineas(&self, s: &State) -> Vec<Linea> {
        let n = &self.notas;
        let voz = if self.voz.leyendo() {
            t!("Dejar de leer en voz alta")
        } else {
            t!("Leer en voz alta")
        };
        let pasar = Pasar::NOMBRES
            .map(undaload_idioma::texto)
            .into_iter()
            .enumerate()
            .map(|(i, nombre)| {
                Linea::nueva(format!("pasar-pagina:{i}"), nombre)
                    .marcada(i == s.preferencias.lectura.pasar.puesto())
            });
        let mut al_pasar = Linea::nueva("pasar-pagina", t!("Al pasar página"));
        al_pasar.dentro = Some(Hoja::de(pasar.collect()));
        let mut hay = vec![
            Linea::nueva("voz", voz),
            al_pasar,
            Linea::nueva("ver-dobles", t!("Dos páginas")).marcada(n.dobles),
            Linea::nueva("ver-margenes", t!("Sin márgenes")).marcada(n.sin_margenes),
            Linea::nueva("ver-noche", t!("Papel oscuro")).marcada(n.noche),
            Linea::nueva("indice", t!("Índice")),
            Linea::nueva("marcas", t!("Señales, marcas y notas")),
            Linea::nueva("ficha", t!("Sobre este PDF")),
            Linea::nueva("comic", t!("Leer como cómic")),
            Linea::nueva("imprimir", t!("Imprimir…")),
        ];
        if !n.rellenos.is_empty() || !n.marcas.is_empty() {
            hay.push(Linea::nueva("guardar", self.como_se_guarda()));
        }
        // Sin asistente en este Mac no hay a quién preguntar.
        if s.entorno.modelo_propio().is_some() {
            hay.push(Linea::nueva(
                "preguntar-al-pdf",
                t!("Preguntar por este PDF"),
            ));
        }
        hay
    }

    pub(super) fn del_menu(&mut self, s: &mut State, pase: &mut Pase, orden: &str, tx: &mut Tx) {
        let pasar = orden.strip_prefix("pasar-pagina:");
        if let Some(pasar) = pasar.and_then(|i| Pasar::TODOS.get(i.parse::<usize>().ok()?)) {
            crate::runtime::preferir(s, |p| p.lectura.pasar = *pasar);
            return;
        }
        match orden {
            "voz" => self.alternar_voz(s),
            "ver-dobles" => self.cambiar(s, |p| p.notas.dobles = !p.notas.dobles),
            "ver-margenes" => self.cambiar(s, |p| p.notas.sin_margenes = !p.notas.sin_margenes),
            "ver-noche" => self.cambiar(s, |p| p.notas.noche = !p.notas.noche),
            "indice" => self.abrir(s, tx, Panel::Indice),
            "marcas" => self.abrir(s, tx, Panel::Marcas),
            "ficha" => self.abrir(s, tx, Panel::Ficha),
            "preguntar-al-pdf" => self.abrir(s, tx, Panel::Preguntar),
            "imprimir" => self.imprimir(s),
            "guardar" => self.exportar(&pase.titulo, tx),
            _ => {}
        }
    }

    fn mandos(&self, l: &Lienzo) -> El {
        let suyo = self.pliego(self.va);
        let ir = |icono, nombre: &str, clave: &'static str, adelante: bool, puede: bool| {
            boton::<Self>(l, icono, nombre, clave, false, move |v, s, _, _| {
                v.pasar_a_la_vista(s, adelante);
            })
            .disabled(!puede)
        };
        let va = self.arrastre.unwrap_or(self.va as f32 + 1.0);
        let barra = Slider::new("barra-papel", va)
            .control_size(ControlSize::Small)
            .range(1.0..=(self.paginas.max(2) as f32))
            .step(1.0)
            .label(t!("Página"))
            .hide_label()
            .value_text(if self.con_numeros() {
                self.por_donde_va(false)
            } else {
                tf!("Página {va:.0} de {}", self.paginas)
            })
            .on_change(|s: &mut State, valor: f32, suelta| {
                llegar::<Self>(s, |v, s, _| {
                    v.arrastre = (!suelta).then_some(valor);
                    if suelta {
                        v.saltar(s, (valor.round() as u32).saturating_sub(1));
                    }
                });
            })
            .build(&l.k)
            .w_full();
        let mut fila = row()
            .w_full()
            .gap(6.0)
            .items_center()
            .child(ir(
                &icons::ANTERIOR,
                t!("Página anterior (←)"),
                "antes-papel",
                false,
                suyo.start > 0,
            ))
            .child(ir(
                &icons::DESPLEGAR,
                t!("Página siguiente (→)"),
                "despues-papel",
                true,
                suyo.end < self.paginas,
            ))
            .child(el().grow(1.0).min_w(0.0).child(barra))
            .child(self.por_donde(l));
        if !self.vuelta.is_empty() {
            fila = fila.child(
                Button::new(t!("Volver"))
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, s, _, _| v.volver(s));
                    })
                    .build(&l.k)
                    .label(t!("Volver a donde estabas (⌘[)"))
                    .key("volver-papel"),
            );
        }
        if l.compacto {
            return fila;
        }
        let zoom = |que: &'static str, nombre: &'static str, clave: &'static str, k: f32| {
            Button::new(crate::idioma::dicho(que))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, _| v.acercar(s, k));
                })
                .build(&l.k)
                .label(crate::idioma::dicho(nombre))
                .key(clave)
        };
        let ajusta = |icono, nombre: &str, clave: &'static str, cual: Ajuste| {
            let puesto = self.notas.ajuste == cual;
            boton::<Self>(l, icono, nombre, clave, puesto, move |v, s, _, _| {
                v.cambiar(s, |p| p.notas.ajuste = cual);
            })
        };
        fila.child(zoom("−", t!("Alejar (⌘−)"), "alejar", 1.0 / 1.2))
            .child(
                Button::new(crate::idioma::dicho(tf!("{} %", self.por_ciento())))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, s, _, _| {
                            v.cambiar(s, |p| {
                                p.zoom = 1.0;
                                p.notas.ajuste = Ajuste::Zoom;
                            });
                        });
                    })
                    .build(&l.k)
                    .label(t!("A su tamaño (1)"))
                    .key("al-cien"),
            )
            .child(zoom("+", t!("Acercar (⌘+)"), "acercar", 1.2))
            .child(ajusta(
                &icons::DOCUMENTO,
                t!("Página entera (0)"),
                "entera",
                Ajuste::Entera,
            ))
            .child(ajusta(
                &icons::AJUSTAR,
                t!("A lo ancho (2)"),
                "a-lo-ancho",
                Ajuste::Ancho,
            ))
            .child(boton::<Self>(
                l,
                &icons::DOBLE_PAGINA,
                t!("Dos páginas (D)"),
                "dobles-papel",
                self.notas.dobles,
                |v, s, _, _| v.cambiar(s, |p| p.notas.dobles = !p.notas.dobles),
            ))
    }

    /// Por dónde se va. Al pulsarlo, se escribe a qué página ir.
    fn por_donde(&self, l: &Lienzo) -> El {
        if let Some(escrito) = &self.ir_a {
            return TextInput::new(escrito)
                .label(t!("Ir a la página"))
                .placeholder(format!(
                    "{}–{}",
                    self.numero(0),
                    self.numero(self.paginas - 1)
                ))
                .width(Some(84.0))
                .on_edit(|s: &mut State| escrita(s))
                .on_submit(|s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, _| v.ir_a_la_escrita(s));
                })
                .build(&l.k)
                .key("ir-a-pagina-papel");
        }
        let va = self.por_donde_va(l.compacto);
        let nombre = format!("{va}. {}", t!("Ir a una página… (⇧P)"));
        let dicho = text(va)
            // Se acierta mejor, y la cápsula mide lo mismo.
            .py(6.0)
            .my(-6.0)
            .px(6.0)
            .ml(-6.0)
            .mr(if l.compacto { 0.0 } else { 8.0 })
            .radius(l.tk.r_ctl)
            .font(l.k.ty.text_small)
            .font_features([(*b"tnum", 1)])
            .color(l.tk.tinta[1])
            .hover_fill(l.tk.fill[1])
            .role("button")
            .label(crate::idioma::dicho(nombre))
            .focusable(true)
            .key("numero-de-papel")
            .on_press(|s: &mut State, tx: &mut Tx| {
                con::<Self>(s, tx, |v, _, _, tx| v.escribir_pagina(tx));
            });
        if !self.con_numeros() {
            return dicho;
        }
        // Un número romano mide más que el siguiente: sin sitio fijo, la barra bailaría al arrastrarla.
        dicho
            .min_w(if l.compacto { 90.0 } else { 156.0 })
            .align(Align::End)
    }

    // ——— Lo que se abre encima

    fn abierto(&self, s: &State, l: &Lienzo, pase: &Pase, panel: Panel) -> El {
        match panel {
            Panel::Indice => self.panel_indice(l),
            Panel::Miniaturas => self.panel_minis(s, l),
            Panel::Buscar => self.panel_buscar(s, l),
            Panel::Marcas => self.panel_marcas(s, l),
            Panel::Ficha => self.panel_ficha(l, pase),
            Panel::Preguntar => cajon(
                l,
                panel.clave(),
                t!("Preguntar por este PDF"),
                preguntar::ver(self, s, l),
            ),
        }
    }

    fn panel_indice(&self, l: &Lienzo) -> El {
        let puntos = self.datos.as_ref().map(|d| d.indice.as_slice());
        let Some(puntos) = puntos.filter(|p| !p.is_empty()) else {
            return cajon(
                l,
                Panel::Indice.clave(),
                t!("Índice"),
                nada(
                    l,
                    t!("Este PDF no trae índice. Las páginas en pequeño están en la tecla P"),
                ),
            );
        };
        let va = puntos
            .iter()
            .rposition(|p| p.ir.is_some_and(|i| i.pagina <= self.va));
        let puntos: Arc<[_]> = puntos.into();
        let lienzo = l.clone();
        let lista = col()
            .w_full()
            .role("list")
            .growth(GrowthSpec::default())
            .virtual_rows(
                puntos.len(),
                34.0,
                |_: &State, i| format!("punto-{i}").into(),
                move |s: &State, i| {
                    let (p, l) = (&puntos[i], &lienzo);
                    let ir = p.ir;
                    let suya = row()
                        .w_full()
                        .gap(10.0)
                        .py(7.0)
                        .pl(10.0 + f32::from(p.nivel.min(5)) * 14.0)
                        .pr(10.0)
                        .radius(l.tk.r_ctl)
                        .role("button")
                        .label(crate::idioma::dicho(match ir {
                            Some(ir) => format!("{} {}", p.titulo, numero(s, ir.pagina)),
                            None => p.titulo.clone(),
                        }))
                        .hover_fill(l.tk.fill[1])
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            con::<Self>(s, tx, |v, s, _, _| {
                                if let Some(ir) = ir {
                                    v.saltar(s, ir.pagina);
                                }
                            });
                        })
                        .child(
                            rune::text(p.titulo.clone())
                                .font(l.k.ty.ui)
                                .color(if va == Some(i) {
                                    l.tk.accent
                                } else {
                                    l.tk.tinta[0]
                                })
                                .wrap()
                                .grow(1.0)
                                .min_w(0.0),
                        )
                        .children(ir.map(|i| {
                            text(numero(s, i.pagina))
                                .font(l.k.ty.text_small)
                                .font_features([(*b"tnum", 1)])
                                .color(l.tk.tinta[1])
                        }));
                    super::super::piezas::aqui(suya, va == Some(i))
                },
            );
        cajon(l, Panel::Indice.clave(), t!("Índice"), lista)
    }

    fn panel_minis(&self, s: &State, l: &Lienzo) -> El {
        const DE_LADO: usize = 2;
        let (n, va) = (self.paginas as usize, self.pliego(self.va));
        let lienzo = l.clone();
        let ventana = otras::ventana_de(s);
        let suya = ventana.clone();
        let alto = {
            let [w, h] = self.mide(0);
            (h / w.max(1.0) * MINI).clamp(40.0, 260.0)
        };
        let lista = col()
            .w_full()
            .role("list")
            .growth(GrowthSpec::default())
            .virtual_rows(
                n.div_ceil(DE_LADO),
                alto + 34.0,
                |_: &State, i| format!("minis-{i}").into(),
                move |s: &State, i| {
                    otras::pintando(s, &suya, || {
                        let l = &lienzo;
                        let v = de_abierto::<Self>(s);
                        let mut fila = row().w_full().h(alto + 34.0).gap(16.0).justify_center();
                        for p in i * DE_LADO..((i + 1) * DE_LADO).min(n) {
                            let pagina = p as u32;
                            let aqui = va.contains(&pagina);
                            let mut hoja =
                                el().w(MINI).h(alto).radius(3.0).fill(Color::WHITE).border(
                                    if aqui { 2.0 } else { 1.0 },
                                    if aqui { l.tk.accent } else { l.tk.line[2] },
                                );
                            if let Some(c) = v.and_then(|v| v.mini(pagina)) {
                                hoja = hoja.native_surface(c.superficie(), SurfaceFit::Fit);
                            }
                            fila = fila.child(
                                col()
                                    .key(format!("mini-{p}"))
                                    .items_center()
                                    .gap(4.0)
                                    .role("button")
                                    .label(crate::idioma::dicho(tf!(
                                        "Página {}",
                                        numero(s, pagina)
                                    )))
                                    .press_scale(0.98)
                                    .on_press(move |s: &mut State, tx: &mut Tx| {
                                        con::<Self>(s, tx, |v, s, _, _| v.saltar(s, pagina));
                                    })
                                    .child(hoja)
                                    .child(
                                        text(numero(s, pagina))
                                            .font(l.k.ty.text_small)
                                            .font_features([(*b"tnum", 1)])
                                            .color(if aqui { l.tk.accent } else { l.tk.tinta[1] }),
                                    ),
                            );
                        }
                        fila
                    })
                },
            )
            .on_visible_rows(move |s: &mut State, filas| {
                llegar_a::<Self>(s, &ventana, |v, s, _| {
                    v.pedir_minis(s, filas.start * DE_LADO..filas.end * DE_LADO);
                });
                false
            });
        cajon(l, Panel::Miniaturas.clave(), t!("Páginas"), lista)
    }

    fn panel_buscar(&self, s: &State, l: &Lienzo) -> El {
        let campo = TextInput::new(&crate::visor::otras::este(s).busca)
            .label(t!("Buscar en el PDF"))
            .placeholder(t!("Una palabra o una frase"))
            .width(None)
            .on_edit(crate::visor::otras::campo(s, |v| &mut v.busca))
            .on_submit(|s: &mut State, tx: &mut Tx| {
                con::<Self>(s, tx, |v, s, _, _| v.otro_hallazgo(s, 1));
            })
            .build(&l.k)
            .key("busca-en-papel");
        let n = self.hallazgos.len();
        let (van, total) = self.leidas();
        let leyendo = if van < total {
            tf!(" · leyendo, {van} de {total} páginas")
        } else {
            String::new()
        };
        // Las fotos de páginas se leen con el reconocimiento de macOS: aquí no ha salido nada de ninguna.
        let mudo = van == total && total > 0 && !self.hay_texto();
        let cuantos = if mudo {
            t!(
                "macOS no reconoce letras en sus páginas: son imágenes, o está escrito a mano. Para buscar a ojo, abre «Páginas»"
            )
            .to_owned()
        } else if self.buscado.trim().is_empty() {
            tf!("No hacen falta tildes ni mayúsculas{leyendo}")
        } else {
            match n {
                0 => tf!("«{}» no está{leyendo}", self.buscado.trim()),
                1 => tf!("Está una vez{leyendo}"),
                n => tf!("Está {n} veces{leyendo}"),
            }
        };
        let (lineas, lienzo, va) = (
            Arc::<[_]>::from(self.hallazgos.as_slice()),
            l.clone(),
            self.hallado,
        );
        let lista = col()
            .w_full()
            .role("list")
            .growth(GrowthSpec::default())
            .virtual_rows(
                n,
                58.0,
                |_: &State, i| format!("hallado-{i}").into(),
                move |s: &State, i| {
                    let (h, l) = (&lineas[i], &lienzo);
                    let mut negrita = rune::Span::new(h.en.start, h.en.end);
                    negrita.weight = Some(650.0);
                    let mut fila = col()
                        .w_full()
                        .px(8.0)
                        .py(8.0)
                        .gap(2.0)
                        .radius(l.tk.r_ctl)
                        .role("button")
                        .label(crate::idioma::dicho(tf!(
                            "Página {} {}, {} de {n}",
                            numero(s, h.pagina),
                            h.frase,
                            i + 1
                        )))
                        .hover_fill(l.tk.fill[1])
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            con::<Self>(s, tx, |v, s, _, _| v.ir_al_hallazgo(s, i));
                        })
                        .child(
                            text(tf!("Página {}", numero(s, h.pagina)))
                                .font(l.k.ty.text_small)
                                .color(l.tk.tinta[1]),
                        )
                        .child(
                            rich(h.frase.clone(), vec![negrita])
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .max_lines(3),
                        );
                    if i == va {
                        fila = fila.fill(l.tk.fill[2]).current(rune::Current::True);
                    }
                    fila
                },
            );
        let cuerpo = col()
            .w_full()
            .gap(10.0)
            .child(campo)
            .child(
                text(cuantos)
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .live_region(rune::LiveRegion::Polite)
                    .wrap(),
            )
            .child(lista);
        cajon(l, Panel::Buscar.clave(), t!("Buscar"), cuerpo)
    }

    fn panel_marcas(&self, s: &State, l: &Lienzo) -> El {
        let n = &self.notas;
        let en_el_cajon = |dentro: El| {
            let mando = todas::mando::<Self>(l, &self.todas, t!("Este PDF"));
            let cuerpo = col().w_full().gap(10.0).child(mando).child(dentro);
            cajon(l, Panel::Marcas.clave(), t!("Señales y marcas"), cuerpo)
        };
        if self.todas.abierto {
            return en_el_cajon(todas::ver::<Self>(s, l, &self.todas));
        }
        if n.marcas.is_empty() && n.senales.is_empty() {
            return en_el_cajon(nada(
                l,
                t!(
                    "Selecciona un trozo para marcarlo, o pulsa B para dejar una señal en la página"
                ),
            ));
        }
        let ficha = |clave: String,
                     raya: Color,
                     arriba: String,
                     dice: &str,
                     nota: &str,
                     pagina: u32,
                     quitar: El| {
            let dicho = [arriba.as_str(), dice, nota].join(" ");
            let mut textos = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text(arriba).font(l.k.ty.text_small).color(l.tk.tinta[1]));
            if !dice.is_empty() {
                textos = textos.child(
                    text(dice.to_owned())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .max_lines(4),
                );
            }
            if !nota.is_empty() {
                textos = textos.child(
                    text(nota.to_owned())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap(),
                );
            }
            let suya = row()
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, _| v.saltar(s, pagina));
                })
                .label(crate::idioma::dicho(dicho.trim_end().to_owned()))
                .child(el().w(3.0).h(30.0).radius(1.5).fill(raya))
                .child(textos);
            let suya = super::super::piezas::aqui(suya, pagina == self.va);
            fila_con_boton(l, &clave, suya, quitar)
        };
        let mut lista = col().w_full().gap(2.0).role("list");
        for (i, m) in n.marcas.iter().enumerate() {
            let quitar = boton::<Self>(
                l,
                &icons::QUITAR,
                &tf!("Quitar la marca {}", i + 1),
                format!("quitar-marca-{i}"),
                false,
                move |v, s, _, _| v.quitar(s, i),
            );
            lista = lista.child(ficha(
                format!("marca-{i}"),
                rotulado(m.color, 1.0),
                tf!("Página {}", self.numero(m.pagina)),
                &m.dice.replace('\n', " "),
                &m.nota,
                m.pagina,
                quitar,
            ));
        }
        for p in n.senales.iter().copied() {
            let quitar = boton::<Self>(
                l,
                &icons::QUITAR,
                &tf!("Quitar la señal de la página {}", self.numero(p)),
                format!("quitar-senal-papel-{p}"),
                false,
                move |v, s, _, _| {
                    v.notas.senales.retain(|x| *x != p);
                    v.guardar(s);
                },
            );
            lista = lista.child(ficha(
                format!("senal-papel-{p}"),
                l.tk.accent,
                tf!("Señal · Página {}", self.numero(p)),
                "",
                "",
                p,
                quitar,
            ));
        }
        let mut cuerpo = col().w_full().gap(12.0).child(lista);
        if !n.marcas.is_empty() {
            cuerpo = cuerpo
                .child(
                    row().child(
                        Button::new(self.como_se_guarda())
                            .on_press(|s: &mut State, tx: &mut Tx| {
                                con::<Self>(s, tx, |v, _, pase, tx| v.exportar(&pase.titulo, tx));
                            })
                            .build(&l.k)
                            .key("copia-con-marcas"),
                    ),
                )
                .child(
                    text(t!("El PDF original no se toca."))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1]),
                );
        }
        en_el_cajon(cuerpo)
    }

    /// Cómo se llama lo de sacar una copia: con lo que va a llevar y, si está firmado, con lo que va a perder.
    fn como_se_guarda(&self) -> &'static str {
        let firmado = self.datos.as_ref().is_some_and(|d| d.firmado);
        match (self.notas.rellenos.is_empty(), firmado) {
            (true, false) => t!("Guardar una copia con las marcas…"),
            (true, true) => t!("Guardar una copia con las marcas, que ya no irá firmada…"),
            (false, false) => t!("Guardar una copia rellena…"),
            (false, true) => t!("Guardar una copia rellena, que ya no irá firmada…"),
        }
    }

    fn panel_ficha(&self, l: &Lienzo, pase: &Pase) -> El {
        let d = self.datos.clone().unwrap_or_default();
        let [w, h] = self
            .medidas
            .get(self.va as usize)
            .copied()
            .flatten()
            .map_or([0.0; 2], |m| [m.ancho, m.alto].map(|n| n / 72.0 * 25.4));
        let datos = [
            (
                t!("Título"),
                Some(d.titulo.unwrap_or_else(|| pase.titulo.clone())),
            ),
            (t!("De"), d.autor),
            (t!("Tema"; "de un documento"), d.tema),
            (t!("Hecho con"), d.hecho_con),
            (t!("Páginas"), Some(self.paginas.to_string())),
            (
                t!("Firma"),
                d.firmado
                    .then(|| t!("Lleva una. Aquí no se comprueba si vale").to_owned()),
            ),
            (
                t!("Papel"),
                (w > 0.0).then(|| format!("{w:.0} × {h:.0} mm")),
            ),
            (
                t!("Copiar su texto"),
                self.datos.as_ref().map(|d| {
                    if d.se_copia {
                        t!("Se puede")
                    } else {
                        t!("Quien lo hizo no deja")
                    }
                    .to_owned()
                }),
            ),
        ];
        let lista = datos
            .into_iter()
            .filter_map(|(n, v)| Some((n, v?)))
            .fold(col().w_full().px(8.0), |c, (n, v)| {
                c.child(ficha_de_visor(l, n, v))
            });
        cajon(l, Panel::Ficha.clave(), t!("Sobre este PDF"), lista)
    }

    fn barra_de_seleccion(&self, s: &State, l: &Lienzo) -> Option<El> {
        let x = self.seleccion.as_ref().filter(|x| x.acabada)?;
        // Con todos sus botones mide 413: en la ventana estrecha van sin hueco, que los botones ya llevan el suyo.
        let hueco = if l.ancho < 440.0 { 0.0 } else { 4.0 };
        let mut fila = row().px(8.0).py(6.0).gap(hueco).items_center();
        for r in Rotulador::TODOS {
            fila = fila.child(
                el().key(format!("marca-en-{}", r.nombre()))
                    .size(28.0, 28.0)
                    .center()
                    .radius(14.0)
                    .role("button")
                    .label(crate::idioma::dicho(tf!(
                        "Resaltar en {}",
                        r.nombre().to_lowercase()
                    )))
                    .hover_fill(l.tk.fill[2])
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, s, _, tx| {
                            v.marcar(s, tx, Como::Resaltar, r, false)
                        });
                    })
                    .child(el().size(16.0, 16.0).radius(8.0).fill(rotulado(r, 1.0))),
            );
        }
        let letra = |que: &'static str, nombre: &'static str, clave: &'static str, como: Como| {
            Button::new(crate::idioma::dicho(que))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, tx| {
                        v.marcar(s, tx, como, Rotulador::Coral, false);
                    });
                })
                .build(&l.k)
                .label(crate::idioma::dicho(nombre))
                .key(clave)
        };
        fila = fila
            .child(letra("S̲", t!("Subrayar"), "subrayar-papel", Como::Subrayar))
            .child(letra("T̶", t!("Tachar"), "tachar-papel", Como::Tachar))
            .child(boton::<Self>(
                l,
                &icons::NOTA,
                t!("Escribir una nota"),
                "nota-seleccion-papel",
                false,
                |v, s, _, tx| v.marcar(s, tx, Como::Resaltar, Rotulador::Sol, true),
            ))
            .child(boton::<Self>(
                l,
                &icons::COPIAR,
                t!("Copiar (⌘C)"),
                "copiar-papel",
                false,
                |v, s, _, tx| v.copiar(s, tx),
            ))
            .child(boton::<Self>(
                l,
                &icons::CITAR,
                t!("Copiar con su autor"),
                "citar-papel",
                false,
                |v, s, pase, tx| {
                    let titulo = pase.titulo.clone();
                    v.citar(s, tx, &titulo);
                },
            ))
            .child(boton::<Self>(
                l,
                &icons::VOLUMEN,
                t!("Leer desde aquí"),
                "voz-papel",
                false,
                |v, s, _, _| {
                    v.voz.parar();
                    v.alternar_voz(s);
                },
            ));
        if self
            .dice()
            .is_some_and(|d| d.split_whitespace().count() <= 4)
        {
            fila = fila.child(boton::<Self>(
                l,
                &icons::DICCIONARIO,
                t!("Buscar en el diccionario"),
                "diccionario-papel",
                false,
                |v, _, _, tx| {
                    if let (Some(d), Some(x)) = (v.dice(), &v.seleccion) {
                        tx.look_up(d.trim(), rune::LookUpAnchor::Point(x.donde[0], x.donde[1]));
                    }
                },
            ));
        }
        if crate::lengua::traduce(s) {
            fila = fila.child(boton::<Self>(
                l,
                &icons::TRADUCIR,
                t!("Traducir"),
                "traducir-papel",
                false,
                |v, s, _, _| v.traducir(s),
            ));
        }
        Some(
            junto_a_lo_seleccionado(cristal(l, fila), x.donde, x.desde)
                .key("barra-papel-seleccion")
                .role("toolbar")
                .label(t!("Con lo seleccionado")),
        )
    }

    /// Lo que dice una nota que el PDF ya traía.
    fn nota_ajena(&self, l: &Lienzo) -> Option<El> {
        let n = self.ajena.as_ref()?;
        let caja = col()
            .w(360.0_f32.min(l.ancho - 24.0))
            .px(18.0)
            .py(16.0)
            .gap(8.0)
            .children(n.quien.as_ref().map(|quien| {
                rune::text(quien.clone())
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[1])
                    .wrap()
            }))
            .child(
                col()
                    .w_full()
                    .max_h(260.0)
                    .scroll(ScrollSpec::default())
                    .child(
                        rune::text(n.dice.clone())
                            .font(l.k.ty.body)
                            .color(l.tk.tinta[0])
                            .wrap()
                            .selectable(true),
                    ),
            );
        Some(
            cristal(l, caja)
                .key("nota-ajena")
                .role("dialog")
                .label(t!("Nota del documento"))
                .anchored_rect(
                    [n.donde[0], n.donde[1] - 10.0, 1.0, 22.0],
                    Side::Bottom,
                    Align::Center,
                    8.0,
                )
                .modal_tx(true, |s: &mut State, tx: &mut Tx| {
                    sin_despertar::<Self>(s, tx, |v, _, _, _| v.ajena = None);
                }),
        )
    }

    /// La nota de una marca, para escribirla.
    fn escribir(&self, s: &State, l: &Lienzo) -> Option<El> {
        let i = self.escribiendo?;
        let m = self.notas.marcas.get(i)?;
        let campo = col()
            .w_full()
            .h(96.0)
            .px(10.0)
            .py(8.0)
            .radius(l.tk.r_ctl)
            .fill(l.tk.fill[1])
            .border(1.0, l.tk.line[1])
            .scroll(ScrollSpec::default())
            .child(
                text_input(&crate::visor::otras::este(s).escribe, l.k.ty.body)
                    .key("nota-de-papel")
                    .label(t!("Nota"))
                    .placeholder(t!("Escribe una nota"), l.tk.tinta[2])
                    .color(l.tk.tinta[0])
                    .wrap()
                    .w_full()
                    .min_h(78.0)
                    .on_edit(crate::visor::otras::campo(s, |v| &mut v.escribe)),
            );
        let caja = col()
            .w(400.0_f32.min(l.ancho - 24.0))
            .px(20.0)
            .py(18.0)
            .gap(12.0)
            .child(
                rune::text(m.dice.replace('\n', " "))
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1])
                    .wrap()
                    .max_lines(3),
            )
            .child(campo)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .justify_end()
                    .child(
                        Button::new(t!("Quitar"))
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut State, tx: &mut Tx| {
                                con::<Self>(s, tx, |v, s, _, _| v.quitar(s, i));
                            })
                            .build(&l.k)
                            .key("quitar-nota-papel"),
                    )
                    .child(
                        Button::new(t!("Guardar"))
                            .skin(principal(&l.k, &l.tk))
                            .on_press(|s: &mut State, tx: &mut Tx| {
                                con::<Self>(s, tx, |v, s, _, _| v.acabar_nota(s));
                            })
                            .build(&l.k)
                            .key("guardar-nota-papel"),
                    ),
            );
        Some(
            row()
                .key("escribir-nota-papel")
                .pin(Some(0.0), None, Some(0.0), Some(96.0))
                .justify_center()
                .child(cristal(l, caja)),
        )
    }
}
