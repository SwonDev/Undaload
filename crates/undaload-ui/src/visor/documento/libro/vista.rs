//! Lo que se ve del lector: la página, su pie y lo que se abre encima.

use std::sync::Arc;

use crate::idioma::text;
use rune::text::{Link, LinkPaint, TextHighlight};
use rune::{
    Align, Color, Drag, El, GrowthSpec, LookUpAnchor, ScrollSpec, Side, SurfaceFit, TextSelection,
    Tx, col, el, icon, rich, row, text_input,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Select, SelectAppearance, Slider, Switch, TextInput,
};
use undaload_engines::taller::lectura::zim::Enciclopedia;
use undaload_engines::taller::lectura::{
    Alinea, Bloque, Celda, Clase, Destino, Parrafo, Sitio, estilo,
};

use super::super::apuntes::{Rotulador, capitulo_de, entre};
use super::super::gusto::{CUERPOS, FONDOS, Gusto, Hoja, Papel, Reparto, TINTAS, tiempo};
use super::super::pagina::{AIRE, Compuesto, Dibujo, Escrito, Letra, Pieza, Rejilla, de_celda};
use super::super::piezas::{
    boton, cajon, de_menu, desde_arriba, fila_con_boton, junto_a_lo_seleccionado, nada,
};
use super::super::{preguntar, todas, traducir};
use super::{ABAJO, ARRIBA, CANAL, CLAVE_SEGUIDO, Escribiendo, Lector, Panel, clave_de, de_clave};
use crate::icons;
use crate::menus::Linea;
use crate::state::State;
use crate::visor::hojear::{self, Marco, Parte, Pasar, cuando};
use crate::visor::mandos::Fin;
use crate::visor::{Partes, Pase, con, de_abierto, documento, llegar, otras, sin_despertar};
use crate::vista::piezas::{DIANA, con_tecla};
use crate::vista::tira::{self, Cabida};
use crate::vista::{
    Lienzo, cristal, espera_de_visor, ficha_de_visor, haciendo, letra_grande, principal,
};

/// Detrás de un dibujo sin fondo, en una hoja oscura.
const PLACA: Color = Color {
    r: 0.86,
    g: 0.87,
    b: 0.86,
    a: 1.0,
};
/// Lo que sobresale la placa por cada lado: cabe en el aire que hay entre párrafos.
const ASOMA: f32 = 8.0;

/// Los colores de la página.
#[derive(Clone, Copy)]
pub(super) struct Tinta {
    pub hoja: Hoja,
    pub acento: Color,
    oscuro: bool,
}

/// Qué párrafo es y qué parte suya se ve en esta columna.
pub(super) struct Donde {
    pub capitulo: u32,
    pub bloque: usize,
    pub columna: usize,
    /// De alto, desde lo alto del párrafo.
    pub se_ve: std::ops::Range<f32>,
    /// Por aquí sigue VoiceOver al pasar página.
    por_aqui: bool,
}

fn rotulado(r: Rotulador, a: f32) -> Color {
    let [x, y, z] = r.color();
    Color {
        a,
        ..Color::srgb_u8(x, y, z)
    }
}

impl Lector {
    fn tinta(&self, l: &Lienzo) -> Tinta {
        let hoja = self.gusto.hoja().unwrap_or(Hoja {
            fondo: l.tk.bg[1],
            tinta: l.tk.tinta[0],
            suave: l.tk.tinta[1],
        });
        Tinta {
            hoja,
            acento: l.tk.accent,
            oscuro: documento::es_oscuro(hoja.fondo),
        }
    }

    /// Se ha acabado: el que va detrás o, si no hay, dejarlo.
    fn fin(&self, s: &State, l: &Lienzo, pase: &Pase) -> El {
        let propio = || {
            let suyo = self.libro.titulo.clone();
            suyo.unwrap_or_else(|| pase.titulo.clone())
        };
        let siguiente = pase.hermanos.get(pase.puesto + 1);
        let titulo = siguiente.map_or_else(propio, |ruta| crate::visor::titulo(ruta));
        let nota = match siguiente {
            Some(_) => Some(t!("Es el siguiente, y ya lo tienes.").to_owned()),
            None => Some(self.libro.autores.join(", ")).filter(|a| !a.is_empty()),
        };
        let v = &l.en_vidrio();
        let primero = if siguiente.is_some() {
            con_tecla(v, Fin::boton(v, t!("Leer el siguiente"), true), "N")
                .on_press(|s: &mut State, _: &mut Tx| _ = crate::visor::pasar(s, 1))
                .build(&v.k)
                .key("leer-el-siguiente")
        } else {
            Fin::boton(v, t!("Cerrar el libro"), true)
                .on_press(|s: &mut State, tx: &mut Tx| crate::visor::salir(s, tx))
                .build(&v.k)
                .key("cerrar-el-libro")
        };
        let inicio = Fin::boton(v, t!("Volver al principio"), false)
            .on_press(|s: &mut State, tx: &mut Tx| {
                con::<Self>(s, tx, |v, s, _, _| v.al_principio(s));
            })
            .build(&v.k)
            .key("volver-al-principio");
        let obra = crate::estampas::obra(undaload_sources::Category::Libros, &titulo);
        Fin {
            nombre: t!("Fin del libro"),
            portada: Fin::inventada(s, l, obra, &titulo),
            nota,
            botones: vec![primero, inicio],
            titulo: titulo.clone(),
        }
        .pintar(s, l)
        .key("fin-del-libro")
    }

    pub(super) fn ver(&self, s: &State, l: &Lienzo, pase: &Pase) -> Partes {
        if self.acabado {
            return Partes {
                fijos: true,
                ..Partes::de(self.fin(s, l, pase))
            };
        }
        let t = self.tinta(l);
        let mut sala = el()
            .key("libro")
            .w_full()
            .h_full()
            .on_layout_tx(
                |s: &mut State, [_, _, ancho, alto]: [f32; 4], tx: &mut Tx| {
                    sin_despertar::<Self>(s, tx, |v, s, _, _| v.medir(s, [ancho, alto]));
                },
            )
            .on_pointer_move_local(|s: &mut State, p, tx: &mut Tx| {
                sin_despertar::<Self>(s, tx, |v, _, _, _| v.mover_puntero([p.x, p.y]));
                tx.live_only();
            })
            .on_wheel(|s: &mut State, ev, tx: &mut Tx| {
                let mut suya = false;
                sin_despertar::<Self>(s, tx, |v, s, _, tx| suya = v.rodar(s, &ev, cuando(&ev, tx)));
                if suya {
                    // Lo que se mueve va por su cuenta; lo que haya que montar lo dice la siguiente vuelta.
                    tx.instant();
                    tx.request_poll();
                }
                suya
            });
        let compuesto = self.capitulo().cloned();
        sala = match (&compuesto, self.forma()) {
            (Some(c), Some(f)) if self.seguido() => {
                sala.child(self.seguida(l, c, f.ancho, otras::ventana_de(s)))
            }
            (Some(c), Some(f)) => {
                let (ancho, alto) = f.en_la_hoja();
                sala.children(self.hojas(l, t, c, ancho, alto, s.oceano.quieto.get()))
                    .children(self.orillas(l, c, ancho))
            }
            _ => sala.child(espera_de_visor(
                s,
                l,
                &icons::grande::LIBRO,
                t!("Preparando las páginas"),
            )),
        };
        sala = sala.child(self.pie(l, t, pase));
        let en = &l.en_vidrio();
        let mut capas = Vec::new();
        if let Some(p) = self.panel {
            // Lo que se despliega de un panel va por encima de él.
            let mut encima = Vec::new();
            let panel = self.abierto(s, en, pase, p, &mut encima);
            capas.push(self.regreso.en(panel));
            capas.extend(encima);
        }
        if let Some(t) = &self.traduccion {
            capas.push(traducir::ver::<Self>(s, en, t));
        } else {
            capas.extend(self.barra_de_seleccion(s, en));
        }
        capas.extend(self.nota_al_pie(en));
        capas.extend(self.escribir(s, en));
        if self.voz.leyendo() {
            capas.push(self.mandos_de_voz(en));
        }
        let detalle = capitulo_de(&self.libro.indice, self.sitio)
            .map(|i| self.libro.indice[i].titulo.replace('\n', " "))
            // El título del artículo ya va encima.
            .filter(|t| self.tomo.is_none() || *t != pase.titulo)
            .or_else(|| self.tomo.as_ref().map(|t| t.ficha.titulo.clone()))
            .or_else(|| self.libro.autores.first().cloned());
        Partes {
            detalle,
            acciones: self.acciones(l),
            capas,
            fijos: self.panel.is_some() || self.escribiendo.is_some() || compuesto.is_none(),
            ..Partes::de(sala)
        }
    }

    fn acciones(&self, l: &Lienzo) -> Vec<El> {
        let abre = |icono, nombre: &str, clave: &'static str, panel: Panel| {
            let puesto = self.panel == Some(panel);
            boton::<Self>(l, icono, nombre, clave, puesto, move |v, s, _, tx| {
                v.abrir(s, tx, panel);
            })
        };
        let puesta = self.senal().is_some();
        let mut hay = vec![
            abre(
                &icons::INDICE,
                t!("Índice (T)"),
                "abre-indice",
                Panel::Indice,
            ),
            Button::new(t!("Aa"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, tx| v.abrir(s, tx, Panel::Letra));
                })
                .build(&l.k)
                .label(t!("Letra y página (A)"))
                .help(t!("Letra y página (A)"))
                .key("abre-letra"),
            abre(
                &icons::LUPA,
                if self.tomo.is_some() {
                    t!("Buscar un artículo (⌘F)")
                } else {
                    t!("Buscar en el libro (⌘F)")
                },
                "abre-buscar",
                Panel::Buscar,
            ),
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
                "senal",
                puesta,
                |v, s, _, _| v.alternar_senal(s),
            ),
        ];
        if l.compacto {
            hay.truncate(2);
            hay.push(de_menu(l, "mas-de-libro"));
            return hay;
        }
        let voz = abre(
            &icons::VOLUMEN,
            t!("Leer en voz alta (V)"),
            "abre-voz",
            Panel::Voz,
        );
        hay.push(abre(
            &icons::SUBRAYAR,
            t!("Señales, subrayados y notas"),
            "abre-apuntes",
            Panel::Apuntes,
        ));
        hay.push(voz);
        hay.push(boton::<Self>(
            l,
            &icons::AMPLIAR,
            t!("Pantalla completa (F)"),
            "libro-entero",
            false,
            |_, s, _, tx| tx.set_full_screen(!s.visor.entero.get()),
        ));
        hay
    }

    /// Lo que se hace con un libro, además de lo que se hace con cualquier archivo.
    pub(super) fn lineas(&self, s: &State) -> Vec<Linea> {
        let puesta = self.senal().is_some();
        let senal = if puesta {
            t!("Quitar la señal")
        } else {
            t!("Dejar una señal aquí")
        };
        let mut lineas = Vec::new();
        let (buscar, ficha) = if self.tomo.is_some() {
            lineas.push(Linea::nueva("portada", t!("Ir a la portada")));
            (t!("Buscar un artículo"), t!("Sobre esta enciclopedia"))
        } else {
            (t!("Buscar en el libro"), t!("Sobre este libro"))
        };
        lineas.extend([
            Linea::nueva("buscar", buscar),
            Linea::nueva("senal", senal),
            Linea::nueva("marcas", t!("Señales, subrayados y notas")),
            Linea::nueva("voz", t!("Leer en voz alta")),
            Linea::nueva("ficha", ficha),
        ]);
        // Sin asistente en este Mac no hay a quién preguntar. De una enciclopedia se pregunta buscando.
        if self.tomo.is_none() && s.entorno.modelo_propio().is_some() {
            lineas.push(Linea::nueva(
                "preguntar-al-libro",
                t!("Preguntar por este libro"),
            ));
        }
        lineas
    }

    pub(super) fn del_menu(&mut self, s: &mut State, orden: &str, tx: &mut Tx) {
        let panel = match orden {
            "buscar" => Panel::Buscar,
            "marcas" => Panel::Apuntes,
            "voz" => Panel::Voz,
            "ficha" => Panel::Ficha,
            "preguntar-al-libro" => Panel::Preguntar,
            "senal" => return self.alternar_senal(s),
            "portada" => return self.ir_a_la_portada(s),
            _ => return,
        };
        self.abrir(s, tx, panel);
    }

    /// Los márgenes pasan página: con un clic, o arrastrando la hoja desde ellos.
    fn orillas(&self, l: &Lienzo, c: &Compuesto, ancho: f32) -> [El; 2] {
        let n = self.a_la_vez() as f32;
        let ocupa = ancho * n + CANAL * (n - 1.0);
        let margen = ((l.ancho - ocupa) / 2.0 - 8.0).max(16.0);
        let hay = |adelante: bool| {
            let va = self.primera(c);
            if adelante {
                !self.al_final()
            } else {
                va > 0 || self.sitio.capitulo > 0
            }
        };
        [false, true].map(|derecha| {
            let adelante = derecha != self.al_reves();
            let nombre = if adelante {
                t!("Página siguiente")
            } else {
                t!("Página anterior")
            };
            el().key(if derecha {
                "orilla-derecha"
            } else {
                "orilla-izquierda"
            })
            .pin(
                (!derecha).then_some(0.0),
                Some(ARRIBA),
                derecha.then_some(0.0),
                Some(ABAJO),
            )
            .w(margen)
            .role("button")
            .label(crate::idioma::dicho(nombre))
            .disabled(!hay(adelante))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                sin_despertar::<Self>(s, tx, |v, s, _, _| _ = v.pasar_a_la_vista(s, adelante));
                tx.instant();
                tx.request_poll();
            })
            .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
                let x = d.dx - d.data;
                d.data = d.dx;
                sin_despertar::<Self>(s, tx, |v, s, _, tx| {
                    v.coger_del_margen(s, d, x, tx.clock());
                });
                tx.instant();
                tx.request_poll();
            })
        })
    }

    /// La página que se lee y, mientras pasa, la de al lado.
    fn hojas(
        &self,
        l: &Lienzo,
        t: Tinta,
        c: &Arc<Compuesto>,
        ancho: f32,
        alto: f32,
        quieto: bool,
    ) -> Vec<El> {
        let pinta = |cual: i32, parte: Parte| {
            let (capitulo, va) = match cual {
                0 => (self.sitio.capitulo, self.primera(c)),
                _ => self.vecina(cual > 0)?,
            };
            let c = self.compuesto(capitulo)?;
            Some(self.hoja(l, t, (capitulo, c, va), ancho, alto, parte))
        };
        let marco = Marco {
            ventana: [l.ancho, l.alto],
            desde: 0.0,
            ancho: l.ancho,
            doble: self.a_la_vez() == 2,
            papel: t.hoja.fondo,
            oscuro: t.oscuro,
        };
        hojear::capas(&self.hojeo, self.como_pasa(quieto), &marco, &pinta)
    }

    /// Una página, o una de las dos, a tamaño de ventana y con su papel.
    fn hoja(
        &self,
        l: &Lienzo,
        t: Tinta,
        (capitulo, c, va): (u32, &Arc<Compuesto>, usize),
        ancho: f32,
        alto: f32,
        parte: Parte,
    ) -> El {
        let n = self.a_la_vez();
        let vertical = self.vertical();
        let ocupa = ancho * n as f32 + CANAL * (n as f32 - 1.0);
        let izquierda = ((l.ancho - ocupa) / 2.0).round();
        let mut hoja = el()
            .key("columnas")
            .absolute(izquierda, ARRIBA)
            .w(ocupa)
            .h(alto)
            .selection_group(true)
            .selection_copy(self.copiar(c))
            .on_selection_change(|s: &mut State, cambio, tx: &mut Tx| {
                sin_despertar::<Self>(s, tx, |v, _, _, _| v.seleccionar(cambio));
            });
        let mut por_oir = self.por_oir && (capitulo, va) == (self.sitio.capitulo, self.primera(c));
        let caben = self.de_la_hoja(capitulo, c, va);
        for i in 0..n {
            let suya = match parte {
                Parte::Entera => true,
                Parte::Primera => i == 0,
                Parte::Segunda => i == 1,
            };
            if !caben.contains(&(va + i)) {
                break;
            }
            if !suya {
                continue;
            }
            let trozo = c.trozo(va + i);
            let puesto = if self.al_reves() { n - 1 - i } else { i };
            let mut columna = el()
                .key(format!("columna-{i}"))
                .absolute((ancho + CANAL) * puesto as f32, 0.0)
                .w(ancho)
                .h(if vertical {
                    alto
                } else {
                    (trozo.end - trozo.start).ceil()
                })
                .clip_rounded(0.0);
            // Lo que ocupa una página entera va en el centro.
            let sola = c.piezas.len() == 1;
            if sola && matches!(c.piezas[0].dibujo, Dibujo::Imagen { .. }) {
                columna = columna.absolute((ocupa - ancho) / 2.0, 0.0).h(alto);
            }
            for b in c.entre(&trozo) {
                let p = &c.piezas[b];
                let y = if sola && matches!(p.dibujo, Dibujo::Imagen { .. }) {
                    (alto - p.alto) / 2.0
                } else {
                    p.y - trozo.start
                };
                let bloque = Donde {
                    capitulo,
                    bloque: b,
                    columna: va + i,
                    se_ve: trozo.start - p.y..trozo.end - p.y,
                    por_aqui: por_oir && matches!(p.dibujo, Dibujo::Escrito(_)),
                };
                por_oir &= !bloque.por_aqui;
                if vertical {
                    // Lo que baja al componerlo es lo que se va hacia la izquierda.
                    let x = if sola && matches!(p.dibujo, Dibujo::Imagen { .. }) {
                        (ancho - p.alto) / 2.0
                    } else {
                        ancho - (p.y - trozo.start) - p.alto
                    };
                    columna = columna.child(
                        self.de_pie(l, t, p, &bloque, alto)
                            .key(format!("bloque-{b}"))
                            .absolute(x, 0.0),
                    );
                    continue;
                }
                columna = columna.child(
                    self.pieza(l, t, p, &bloque)
                        .key(format!("bloque-{b}"))
                        .absolute(0.0, y)
                        .w(ancho),
                );
            }
            hoja = hoja.child(columna);
        }
        let mitad = l.ancho / 2.0;
        let (clave, desde, mide) = match (parte, self.al_reves()) {
            (Parte::Entera, _) => ("", 0.0, l.ancho),
            (Parte::Primera, false) => ("-a", 0.0, mitad),
            (Parte::Primera, true) => ("-a", mitad, mitad),
            (Parte::Segunda, false) => ("-b", mitad, mitad),
            (Parte::Segunda, true) => ("-b", 0.0, mitad),
        };
        el().key(format!("pagina-{capitulo}-{va}{clave}"))
            .absolute(0.0, 0.0)
            .size(l.ancho, l.alto)
            .child(
                el().absolute(desde, 0.0)
                    .size(mide, l.alto)
                    .fill(t.hoja.fondo)
                    .inert(),
            )
            .child(hoja)
    }

    /// Lo que se lleva al portapapeles: el texto del libro, sin los guiones de fin de renglón.
    fn copiar(&self, c: &Arc<Compuesto>) -> impl Fn(&TextSelection) -> Option<String> + 'static {
        let (libro, c) = (Arc::clone(&self.libro), Arc::clone(c));
        move |x| {
            let mut fin: Option<(Sitio, Sitio)> = None;
            for t in x.texts() {
                let (capitulo, bloque) = de_clave(t.key.as_deref()?)?;
                let Dibujo::Escrito(e) = &c.piezas.get(bloque as usize)?.dibujo else {
                    continue;
                };
                let en = |i: usize| Sitio {
                    capitulo,
                    bloque,
                    byte: e.del_libro(i) as u32,
                };
                let (de, a) = (en(t.range().start), en(t.range().end));
                fin = Some(fin.map_or((de, a), |(x, y)| (x.min(de), y.max(a))));
            }
            let (de, a) = fin?;
            Some(entre(&libro, de, a))
        }
    }

    /// Sin páginas: el capítulo entero, y solo se monta lo que se ve.
    fn seguida(&self, l: &Lienzo, c: &Arc<Compuesto>, ancho: f32, ventana: otras::Ventana) -> El {
        let n = c.piezas.len();
        let (altos, fila, lienzo) = (Arc::clone(c), Arc::clone(c), l.clone());
        let capitulo = self.sitio.capitulo;
        let lista = col()
            .key(format!("capitulo-{capitulo}"))
            .w(ancho)
            .growth(GrowthSpec::default())
            .selection_group(true)
            .selection_copy(self.copiar(c))
            .on_selection_change(|s: &mut State, cambio, tx: &mut Tx| {
                sin_despertar::<Self>(s, tx, |v, _, _, _| v.seleccionar(cambio));
            })
            .virtual_rows(
                n + 1,
                60.0,
                move |_: &State, i| format!("bloque-{i}").into(),
                move |s: &State, i| {
                    otras::pintando(s, &ventana, || {
                        let Some(v) = de_abierto::<Self>(s) else {
                            return el();
                        };
                        match fila.piezas.get(i) {
                            Some(p) => {
                                let entero = Donde {
                                    capitulo,
                                    bloque: i,
                                    columna: 0,
                                    se_ve: v.lo_que_asoma(p),
                                    por_aqui: false,
                                };
                                let sigue = fila.piezas.get(i + 1).map_or(fila.alto, |p| p.y);
                                el().w(ancho)
                                    .h((sigue - p.y).max(0.0))
                                    .child(v.pieza(&lienzo, v.tinta(&lienzo), p, &entero).w(ancho))
                            }
                            // Lo que falta viene de camino.
                            None if !fila.acaba() => row()
                                .w_full()
                                .h(150.0)
                                .center()
                                .child(haciendo(&lienzo, t!("Preparando las páginas"))),
                            None => v.fin_de_capitulo(&lienzo),
                        }
                    })
                },
            )
            .virtual_row_heights(move |_: &State, i| {
                let y = |i: usize| altos.piezas.get(i).map_or(altos.alto, |p| p.y);
                if i < n {
                    (y(i + 1) - y(i)).max(0.0)
                } else {
                    150.0
                }
            });
        col()
            .key(CLAVE_SEGUIDO)
            .w_full()
            .h_full()
            .items_center()
            .pt(ARRIBA)
            .pb(ABAJO)
            .scroll(ScrollSpec::default())
            .on_scroll_offset_state(|s: &mut State, pos, tx: &mut Tx| {
                let mut cambia = false;
                sin_despertar::<Self>(s, tx, |v, s, _, _| {
                    let antes = v.sitio;
                    v.deslizar(s, pos.offset[1]);
                    cambia = v.sitio != antes || v.asoma_otra_parte();
                });
                if !cambia {
                    tx.live_only();
                }
            })
            .child(lista)
    }

    fn fin_de_capitulo(&self, l: &Lienzo) -> El {
        let queda = self.sitio.capitulo as usize + 1 < self.libro.capitulos.len();
        let pieza = if queda {
            Button::new(t!("Seguir leyendo"))
                .control_size(ControlSize::Large)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    sin_despertar::<Self>(s, tx, |v, s, _, _| _ = v.otro_capitulo(s, true));
                    tx.request_poll();
                })
                .build(&l.k)
                .key("otro-capitulo")
        } else {
            text(t!("Fin")).font(l.k.ty.ui).color(l.tk.tinta[1])
        };
        row().w_full().h(150.0).center().child(pieza)
    }

    pub(super) fn pieza(&self, l: &Lienzo, t: Tinta, p: &Pieza, donde: &Donde) -> El {
        let caja = el().h(p.alto);
        match &p.dibujo {
            Dibujo::Escrito(e) => {
                let clave = clave_de(donde.capitulo, donde.bloque, donde.columna);
                let mut caja = caja;
                if e.clase == Clase::Tal {
                    let aire = p.x;
                    caja = caja.child(
                        el().absolute(p.x - aire, 0.0)
                            .w(p.ancho + aire * 2.0)
                            .h(p.alto)
                            .radius(l.tk.r_ctl)
                            .fill(Color {
                                a: 0.06,
                                ..t.hoja.tinta
                            }),
                    );
                }
                if e.clase == Clase::Cita {
                    caja = caja.child(
                        el().absolute(p.x - 16.0, 2.0)
                            .w(2.0)
                            .h((p.alto - 4.0).max(2.0))
                            .radius(1.0)
                            .fill(Color {
                                a: 0.28,
                                ..t.hoja.tinta
                            }),
                    );
                }
                if let Some((marca, sale)) = &e.marca {
                    caja = caja.child(
                        rune::text(marca.clone())
                            .font(e.estilo)
                            .color(t.hoja.suave)
                            .absolute(
                                p.x - sale - 6.0,
                                e.renglones.first().map_or(0.0, |r| r.arriba),
                            )
                            .w(*sale)
                            .align(Align::End),
                    );
                }
                let arriba = e.renglones.first().map_or(0.0, |r| r.arriba);
                caja.child(
                    self.parrafo(t, e, donde)
                        .key(clave)
                        .absolute(p.x, arriba)
                        .w(p.ancho),
                )
            }
            Dibujo::Imagen {
                recurso,
                descripcion,
            } => {
                let hueco = el()
                    .absolute(p.x, 0.0)
                    .w(p.ancho)
                    .h(p.alto)
                    .radius(4.0)
                    .role("img")
                    .label(crate::idioma::dicho(if descripcion.is_empty() {
                        t!("Ilustración").to_owned()
                    } else {
                        descripcion.clone()
                    }));
                let lamina = self.lamina(*recurso, p.ancho);
                // Lo dibujado en negro sin fondo, como las fórmulas, no se vería en una hoja oscura.
                let caja = if t.oscuro && matches!(lamina, Ok(Some(c)) if c.transparente) {
                    caja.child(
                        el().absolute(p.x - ASOMA, -ASOMA)
                            .w(p.ancho + 2.0 * ASOMA)
                            .h(p.alto + 2.0 * ASOMA)
                            .radius(8.0)
                            .fill(PLACA),
                    )
                } else {
                    caja
                };
                caja.child(match lamina {
                    Ok(Some(c)) => hueco.native_surface(c.superficie(), SurfaceFit::Fit),
                    Ok(None) => hueco.fill(Color {
                        a: 0.05,
                        ..t.hoja.tinta
                    }),
                    Err(()) => hueco
                        .fill(Color {
                            a: 0.05,
                            ..t.hoja.tinta
                        })
                        .center()
                        .px(16.0)
                        .child(
                            text(if descripcion.is_empty() {
                                t!("Esta ilustración no se puede ver").to_owned()
                            } else {
                                descripcion.clone()
                            })
                            .font(l.k.ty.text_small)
                            .color(t.hoja.suave)
                            .align(Align::Center)
                            .wrap(),
                        ),
                })
            }
            Dibujo::Medio(m) => caja.child(self.pinta_medio(
                l,
                (t.hoja.tinta, t.hoja.suave),
                p,
                (donde.capitulo, donde.bloque),
                m,
            )),
            Dibujo::Rejilla(r) => caja.child(rejilla(t, r, donde)),
            Dibujo::Raya => {
                let mut puntos = row()
                    .absolute(p.x, 0.0)
                    .w(p.ancho)
                    .h(p.alto)
                    .gap(12.0)
                    .center()
                    .role("separator");
                for a in [0.35, 0.6, 0.35] {
                    puntos = puntos.child(
                        el().size(4.0, 4.0)
                            .radius(2.0)
                            .fill(Color { a, ..t.hoja.tinta }),
                    );
                }
                caja.child(puntos)
            }
        }
    }

    fn parrafo(&self, t: Tinta, e: &Escrito, donde: &Donde) -> El {
        let tinta = match e.clase {
            Clase::Cita | Clase::Nota => t.hoja.suave,
            _ => t.hoja.tinta,
        };
        let mut x = rich(e.texto.clone(), e.tramos.clone())
            .font(e.estilo)
            .color(tinta)
            .selectable(true)
            .selection_color(Color {
                a: 0.30,
                ..t.acento
            })
            .replace_ranges(e.guiones.iter().map(|g| (*g..g + 2, "-")));
        if let Clase::Titulo(nivel) = e.clase {
            x = x.role("heading").level(u32::from(nivel.clamp(1, 6)));
        }
        if donde.por_aqui {
            x = x.a11y_focused();
        }
        // VoiceOver lee lo que se ve: un párrafo que sigue en la otra columna no se dice dos veces, y ni la sangría
        // ni los guiones de fin de renglón son del libro.
        x = x.a11y_exclude(0..e.sangria);
        for g in &e.guiones {
            x = x.a11y_exclude(*g..g + 2);
        }
        for r in &e.renglones {
            let medio = (r.arriba + r.abajo) / 2.0;
            if !donde.se_ve.contains(&medio) {
                x = x.a11y_exclude(r.letras.clone());
            }
        }
        if e.clase == Clase::Tal {
            x = x.wrap_anywhere();
        } else if e.justificado {
            x = x.justify();
        }
        x = match e.alinea {
            Alinea::Centro => x.align(Align::Center),
            Alinea::Final => x.align(Align::End),
            Alinea::Suya => x,
        };
        self.con_lo_suyo(x, t, e, donde, tinta)
    }

    /// Lo que se ha subrayado, lo que se busca, lo que se está leyendo en voz alta y los enlaces, encima de su texto.
    pub(super) fn con_lo_suyo(
        &self,
        mut x: El,
        t: Tinta,
        e: &Escrito,
        donde: &Donde,
        tinta: Color,
    ) -> El {
        let (capitulo, bloque) = (donde.capitulo, donde.bloque);
        let de_pie = !e.casillas.is_empty();
        let Some(Bloque::Parrafo(p)) = self
            .libro
            .capitulos
            .get(capitulo as usize)
            .and_then(|c| c.bloques.get(bloque))
        else {
            return x;
        };
        if !de_pie {
            x = adornos(x, e, p, tinta);
        }
        let en = |de: u32, a: u32| e.pintado(de as usize)..e.pintado(a as usize);
        // El párrafo que sigue en otra página está entero en las dos, y en cada una se lee lo suyo. Lo que no se lee
        // aquí tampoco se pulsa aquí: sería una parada a ciegas y sin nombre.
        let se_lee = |r: &std::ops::Range<usize>| {
            e.renglones.iter().any(|x| {
                donde.se_ve.contains(&((x.arriba + x.abajo) / 2.0))
                    && x.letras.start < r.end
                    && x.letras.end > r.start
            })
        };
        let mut luces = Vec::new();
        let aqui = |s: Sitio| (s.capitulo, s.bloque) == (capitulo, bloque as u32);
        // Lo que se ha subrayado puede venir del párrafo de antes o seguir en el de después.
        let dentro = |s: Sitio, si_no: u32| if aqui(s) { s.byte } else { si_no };
        let largo = p.texto.len() as u32;
        for (i, s) in self.apuntes.subrayados.iter().enumerate() {
            let este = Sitio {
                capitulo,
                bloque: bloque as u32,
                byte: 0,
            };
            let fin = Sitio {
                byte: largo,
                ..este
            };
            if s.a <= este || s.de >= fin {
                continue;
            }
            let r = en(dentro(s.de, 0), dentro(s.a, largo));
            if !se_lee(&r) {
                continue;
            }
            let a = if t.oscuro { 0.34 } else { 0.30 };
            luces.push(
                TextHighlight::new(r.clone(), rotulado(s.color, a))
                    .pad(0.0)
                    .radius(2.0),
            );
            let pisa = p
                .enlaces
                .iter()
                .any(|x| x.de < dentro(s.a, largo) && x.a > dentro(s.de, 0));
            if !pisa {
                let mut enlace = Link::new(r, format!("sub-{i}"))
                    .role("button")
                    .label(crate::idioma::dicho(como_se_dice(&s.dice, &s.nota)));
                if !s.nota.is_empty() {
                    enlace = enlace.help(crate::idioma::dicho(s.nota.clone()));
                }
                x = x.link(enlace);
            }
        }
        // Lo que lleva una luz por detrás, por su orden.
        let mut senalado: Vec<std::ops::Range<usize>> = Vec::new();
        for (i, h) in self.hallazgos.iter().enumerate() {
            if aqui(h.sitio) && h.mide > 0 && self.panel == Some(Panel::Buscar) {
                let a = if i == self.hallado { 0.72 } else { 0.32 };
                let r = en(h.sitio.byte, h.sitio.byte + h.mide);
                senalado.push(r.clone());
                luces.push(TextHighlight::new(r, rotulado(Rotulador::Sol, a)).radius(3.0));
            }
        }
        if let Some((s, mide)) = self.preguntas.senalada().filter(|(s, _)| aqui(*s)) {
            let tono = Color {
                a: 0.28,
                ..t.acento
            };
            luces.push(TextHighlight::new(en(s.byte, s.byte + mide), tono).radius(4.0));
        }
        if let Some((s, r)) = self.voz.palabra()
            && aqui(s)
        {
            let r = en(r.start as u32, r.end as u32);
            senalado.push(r.clone());
            luces.push(
                TextHighlight::new(
                    r,
                    Color {
                        a: 0.36,
                        ..t.acento
                    },
                )
                .radius(4.0),
            );
        }
        senalado.sort_by_key(|r| r.start);
        for (i, enlace) in p.enlaces.iter().enumerate() {
            let r = en(enlace.de, enlace.a);
            if !se_lee(&r) {
                continue;
            }
            let mut suyo = Link::new(r.clone(), format!("enlace-{capitulo}-{bloque}-{i}"))
                .role("link")
                .hover(LinkPaint::new().underline(t.acento));
            if let Destino::Fuera(web) = &enlace.destino {
                // Es lo único que sale de la página: se dice a dónde.
                suyo = suyo.help(crate::idioma::dicho(web.clone()));
            } else if enlace.nota {
                suyo = suyo.label(t!("Nota al pie"));
            }
            x = x.link(suyo);
            // Encima de lo señalado, el color de los enlaces no se lee: ahí va en tinta y lo dice su raya.
            for (trozo, encima) in por_trozos(r, &senalado) {
                if encima {
                    x = x.text_decoration(rune::text::TextDecoration::underline(trozo.clone()));
                }
                luces.push(if de_pie {
                    // La capa de debajo no pinta letras: el enlace se sabe por su fondo.
                    TextHighlight::new(
                        trozo,
                        Color {
                            a: 0.14,
                            ..t.acento
                        },
                    )
                    .pad(0.0)
                } else {
                    TextHighlight::new(trozo, Color::TRANSPARENT)
                        .color(if encima { tinta } else { t.acento })
                        .pad(0.0)
                });
            }
        }
        if let Some(aire) = self.gusto.letra.aire_de_la_luz(&e.estilo) {
            for l in &mut luces {
                l.vpad = aire;
            }
        }
        x.text_highlights(luces)
            .on_link(|s: &mut State, cual: &str, tx: &mut Tx| {
                let cual = cual.to_owned();
                sin_despertar::<Self>(s, tx, |v, s, _, tx| {
                    match cual.strip_prefix("sub-").map(str::parse) {
                        Some(Ok(i)) => v.escribir_nota(s, tx, i),
                        _ => v.enlace(s, tx, &cual),
                    }
                });
            })
    }

    fn pie(&self, l: &Lienzo, t: Tinta, pase: &Pase) -> El {
        let letra = |dicho: String, clave: &'static str| {
            text(dicho)
                .key(clave)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(t.hoja.suave)
        };
        let avance = self.arrastre.unwrap_or_else(|| self.avance());
        let (van, total) = self.leidas();
        let por_ciento = tf!("{:.0} %", (avance * 100.0).floor());
        let yendo = self.tomo.as_ref().is_some_and(|t| t.yendo);
        let (parte, todo) = if self.tomo.is_some() {
            (t!("apartado"), t!("artículo"))
        } else {
            (t!("capítulo"), t!("libro"))
        };
        let pagina = match self.paginas() {
            _ if yendo => t!("Abriendo").to_owned(),
            Some((va, de)) => tf!("Pág. {va} de {de}"),
            None if self.seguido() => por_ciento.clone(),
            None => t!("Contando páginas").to_owned(),
        };
        let quedan = if self.al_final() {
            t!("Fin").to_owned()
        } else if l.compacto && letra_grande(l) {
            // Con la letra grande no cabe más: cuánto falta está en su ficha.
            por_ciento.clone()
        } else {
            let faltan = total.saturating_sub(van);
            let quedan = tiempo(faltan, self.gusto.ritmo);
            // Primero lo que falta para poder dejarlo: el final del capítulo.
            let capitulo = self
                .faltan_del_capitulo()
                .filter(|c| *c < faltan)
                .map(|c| tiempo(c, self.gusto.ritmo));
            match capitulo {
                Some(suyo) if l.compacto => format!("{por_ciento} · {suyo}"),
                Some(suyo) if l.ancho < 900.0 => tf!("{por_ciento} · {suyo} de {parte}"),
                Some(suyo) => tf!("{por_ciento} · {suyo} de {parte}, {quedan} de {todo}"),
                None if l.compacto => format!("{por_ciento} · {quedan}"),
                None => tf!("{por_ciento} · Quedan {quedan}"),
            }
        };
        let barra = Slider::new("avance-libro", avance)
            .control_size(ControlSize::Small)
            .range(0.0..=1.0)
            .keyboard_step(0.01)
            .label(t!("Por dónde vas"))
            .hide_label()
            .value_text(por_ciento)
            .width(if l.compacto {
                110.0
            } else {
                (l.ancho * 0.32).clamp(180.0, 420.0)
            })
            .on_change(|s: &mut State, valor: f32, suelta| {
                llegar::<Self>(s, |v, s, _| v.arrastrar(s, valor, suelta));
            })
            .build(&l.k);
        let mut fila = row()
            .key("pie-libro")
            .pin(Some(0.0), None, Some(0.0), Some(0.0))
            .h(48.0)
            .px(16.0)
            .gap(18.0)
            .items_center()
            .justify_center();
        if self.seguido() {
            // Sin páginas, el texto pasa por debajo: aquí ya no se ve.
            fila = fila.fill(t.hoja.fondo);
        }
        if !self.vuelta.is_empty() {
            fila = fila.child(
                Button::new(t!("Volver"))
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, s, _, _| v.volver(s));
                    })
                    .build(&l.k)
                    .label(t!("Volver a donde estabas (⌘[)"))
                    .key("volver-libro"),
            );
        }
        // Sin páginas todavía, o sin ellas, el tanto por ciento ya va al principio.
        let repetido = pagina == quedan;
        let mut pagina = letra(pagina, "pagina-libro");
        if self.es_largo(self.sitio.capitulo) {
            // Al acabar de contar cambia lo que dice, y la barra no se puede mover de su sitio.
            pagina = pagina.min_w(l.k.text_size(112.0));
        }
        fila = fila.child(pagina).child(barra);
        let siguiente = pase.hermanos.get(pase.puesto + 1);
        if self.al_final() && siguiente.is_some() {
            return fila.child(
                Button::new(t!("Fin · El siguiente"))
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut State, _: &mut Tx| _ = crate::visor::pasar(s, 1))
                    .build(&l.k)
                    .label(t!("Abrir el siguiente (N)"))
                    .key("siguiente-libro"),
            );
        }
        fila.children((!repetido).then(|| letra(quedan, "quedan-libro")))
    }

    // ——— Lo que se abre encima

    fn abierto(&self, s: &State, l: &Lienzo, pase: &Pase, panel: Panel, capas: &mut Vec<El>) -> El {
        match panel {
            Panel::Letra => self.panel_letra(s, l, capas),
            Panel::Indice => self.panel_indice(l),
            Panel::Apuntes => self.panel_apuntes(s, l),
            Panel::Buscar => self.panel_buscar(s, l),
            Panel::Ficha => self.panel_ficha(l, pase),
            Panel::Voz => self.panel_voz(s, l, capas),
            Panel::Preguntar => cajon(
                l,
                Panel::Preguntar.clave(),
                t!("Preguntar por este libro"),
                preguntar::ver(self, s, l),
            ),
        }
    }

    fn panel_letra(&self, s: &State, l: &Lienzo, capas: &mut Vec<El>) -> El {
        let g = &self.gusto;
        let papeles = Papel::TODOS.into_iter().fold(
            opciones(t!("Papel")).w_full().gap(6.0),
            |fila, papel| {
                let hoja = super::super::gusto::Gusto { papel, ..g.clone() }
                    .hoja()
                    .unwrap_or(Hoja {
                        fondo: l.tk.bg[1],
                        tinta: l.tk.tinta[0],
                        suave: l.tk.tinta[1],
                    });
                let elegido = g.papel == papel;
                let muestra = el()
                    .w_full()
                    .h(38.0)
                    .radius(l.tk.r_ctl)
                    .fill(hoja.fondo)
                    .border(
                        if elegido { 2.0 } else { 1.0 },
                        if elegido { l.tk.accent } else { l.tk.line[2] },
                    )
                    .center()
                    .child(
                        text(t!("Aa"))
                            .a11y_hidden()
                            .font(l.k.ty.ui_medium)
                            .color(hoja.tinta),
                    );
                fila.child(
                    col()
                        .key(format!("papel-{}", papel.nombre()))
                        .grow(1.0)
                        .flex_basis(0.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .items_center()
                        .radius(l.tk.r_ctl)
                        .role("radio")
                        .checked(elegido)
                        .label(crate::idioma::dicho(papel.dicho(g)))
                        .help(crate::idioma::dicho(papel.largo()))
                        .press_scale(0.97)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            con::<Self>(s, tx, |v, s, _, _| v.cambiar(s, |g| g.papel = papel));
                        })
                        .child(muestra)
                        .child(
                            text(papel.nombre())
                                .a11y_hidden()
                                .font(l.k.ty.text_small)
                                .color(l.tk.tinta[usize::from(!elegido)])
                                .truncate(),
                        ),
                )
            },
        );
        let mut cuerpo = col().w_full().gap(14.0).child(papeles);
        if g.papel == Papel::Propio {
            let muestra = |que: [u8; 3], elegido: bool| {
                el().size(26.0, 26.0)
                    .radius(13.0)
                    .fill(Color::srgb_u8(que[0], que[1], que[2]))
                    .border(
                        if elegido { 2.0 } else { 1.0 },
                        if elegido { l.tk.accent } else { l.tk.line[2] },
                    )
                    .role("radio")
                    .checked(elegido)
            };
            let mut fondos = opciones(t!("Fondo")).w_full().justify_between();
            for (nombre, que) in *FONDOS {
                fondos = fondos.child(
                    muestra(que, g.fondo == que)
                        .key(format!("fondo-{nombre}"))
                        .label(crate::idioma::dicho(tf!("Fondo {nombre}")))
                        .help(crate::idioma::dicho(nombre))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            con::<Self>(s, tx, |v, s, _, _| v.cambiar(s, |g| g.poner_fondo(que)));
                        }),
                );
            }
            let mut tintas = opciones(t!("Letra del papel")).w_full().gap(8.0);
            // Las que no se leerían en ese fondo no se ofrecen.
            for (nombre, que) in TINTAS.into_iter().filter(|t| g.se_lee(t.1)) {
                tintas = tintas.child(
                    muestra(que, g.tinta == que)
                        .key(format!("tinta-{nombre}"))
                        .label(crate::idioma::dicho(tf!("Letra {nombre}")))
                        .help(crate::idioma::dicho(nombre))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            con::<Self>(s, tx, |v, s, _, _| v.cambiar(s, |g| g.tinta = que));
                        }),
                );
            }
            cuerpo = cuerpo.child(fondos).child(tintas);
        }
        let letras = elegir_letra(s, l, capas, g);
        let paso = |que: &'static str, nombre: &'static str, clave, d: f32, puede: bool| {
            Button::new(crate::idioma::dicho(que))
                .disabled(!puede)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, _| v.cuerpo(s, d));
                })
                .build(&l.k)
                .label(crate::idioma::dicho(nombre))
                .key(clave)
                .grow(1.0)
        };
        let tamano = row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(paso(
                "A−",
                t!("Letra más pequeña (−)"),
                "letra-menos",
                -1.0,
                g.cuerpo > *CUERPOS.start(),
            ))
            .child(
                text(format!("{:.0} pt", g.cuerpo))
                    .font(l.k.ty.ui_medium)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[0])
                    .w(56.0)
                    .align(Align::Center),
            )
            .child(paso(
                "A+",
                t!("Letra más grande (+)"),
                "letra-mas",
                1.0,
                g.cuerpo < *CUERPOS.end(),
            ));
        let tres = |nombre: &'static str,
                    opciones: &[&'static str],
                    va: usize,
                    poner: fn(&mut super::super::gusto::Gusto, usize)| {
            let mando = tira::elegir(
                l,
                nombre,
                opciones,
                None,
                Some(va),
                Cabida::Todo(ancho_de_mando(l)),
                move |s, i, tx| {
                    con::<Self>(s, tx, |v, s, _, _| v.cambiar(s, |g| poner(g, i)));
                },
            )
            .key(nombre);
            con_nombre(l, nombre, mando)
        };
        const RENGLONES: [f32; 3] = [1.4, 1.6, 1.9];
        let va = |v: f32| {
            (0..3)
                .min_by(|a, b| {
                    (RENGLONES[*a] - v)
                        .abs()
                        .total_cmp(&(RENGLONES[*b] - v).abs())
                })
                .unwrap_or(1)
        };
        let si_no = |nombre: &'static str,
                     clave: &'static str,
                     puesto: bool,
                     poner: fn(&mut super::super::gusto::Gusto, bool)| {
            row()
                .key(format!("fila-{clave}"))
                .w_full()
                .items_center()
                .child(text(nombre).font(l.k.ty.ui).color(l.tk.tinta[0]).grow(1.0))
                .child(
                    Switch::new(puesto)
                        .flat()
                        .track_on_color(l.tk.accent_fill)
                        .on_toggle(move |s: &mut State| {
                            llegar::<Self>(s, |v, s, _| v.cambiar(s, |g| poner(g, !puesto)));
                        })
                        .build(&l.k)
                        .min_h(DIANA)
                        .label(crate::idioma::dicho(nombre))
                        .key(clave),
                )
        };
        let paginas = if self.caben_dos() {
            let va = Reparto::TODOS.iter().position(|r| *r == g.reparto);
            tres(
                t!("Páginas"),
                &[t!("Dos"), t!("Una"), t!("Seguido")],
                va.unwrap_or(0),
                |g, i| {
                    g.reparto = Reparto::TODOS[i];
                },
            )
        } else {
            // Dos no caben: ofrecerlas, o darlas por elegidas, sería mentir. Quien las tenga las recupera al ensanchar.
            tres(
                t!("Páginas"),
                &[t!("Una"), t!("Seguido")],
                usize::from(g.reparto == Reparto::Seguido),
                |g, i| {
                    if i == 1 {
                        g.reparto = Reparto::Seguido;
                    } else if g.reparto == Reparto::Seguido {
                        g.reparto = Reparto::Una;
                    }
                },
            )
        };
        cuerpo = cuerpo
            .child(letras)
            .child(tamano)
            .child(tres(
                t!("Renglones"),
                &[t!("Juntos"), t!("Normal"), t!("Sueltos")],
                va(g.interlinea),
                |g, i| {
                    g.interlinea = RENGLONES[i];
                },
            ))
            .child(tres(
                t!("Espacio entre letras y palabras"),
                // «Normal» es el de los renglones, y «Más», el menú de arriba: de oído no se distinguirían.
                &[t!("De serie"), t!("Algo más"), t!("Mucho")],
                usize::from(g.espacio),
                |g, i| {
                    g.espacio = i as u8;
                },
            ))
            .child(tres(
                t!("Márgenes"),
                &[t!("Estrechos"), t!("Normales"), t!("Anchos")],
                usize::from(g.margen),
                |g, i| {
                    g.margen = i as u8;
                },
            ))
            .children(self.se_pone_de_pie().then(|| {
                let puesto = self.vertical();
                si_no(t!("De arriba abajo"), "de-arriba-abajo", puesto, |g, si| {
                    g.vertical = Some(si);
                })
            }))
            .child(paginas)
            .children((g.reparto != Reparto::Seguido).then(|| {
                tres(
                    t!("Al pasar página"),
                    &Pasar::NOMBRES.map(undaload_idioma::texto),
                    g.pasar.puesto(),
                    |g, i| {
                        g.pasar = Pasar::TODOS[i];
                    },
                )
            }))
            .child(si_no(
                t!("Justificar"),
                "justificar",
                g.justificado,
                |g, si| g.justificado = si,
            ));
        if g.justificado
            && undaload_engines::taller::lectura::silabas::se_parte(self.libro.idioma.as_deref())
        {
            cuerpo = cuerpo.child(si_no(
                t!("Partir palabras"),
                "partir",
                g.guiones,
                |g, si| g.guiones = si,
            ));
        }
        desde_arriba(l, Panel::Letra.clave(), t!("Letra y página"), 300.0, cuerpo)
    }

    fn panel_indice(&self, l: &Lienzo) -> El {
        let va = capitulo_de(&self.libro.indice, self.sitio);
        let n = self.libro.indice.len();
        let portada = self.tomo.as_ref().map(|_| {
            row()
                .key("ir-a-la-portada")
                .w_full()
                .gap(8.0)
                .px(10.0)
                .py(7.0)
                .items_center()
                .radius(l.tk.r_ctl)
                .role("button")
                .label(t!("Ir a la portada"))
                .hover_fill(l.tk.fill[1])
                .on_press(|s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, _| v.ir_a_la_portada(s));
                })
                .child(icon(&icons::LIBRO, 16.0).color(l.tk.tinta[1]))
                .child(
                    text(t!("Portada"))
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0]),
                )
        });
        if n == 0 {
            let sin = if portada.is_some() {
                t!("Este artículo no tiene apartados")
            } else {
                t!("Este libro no trae índice")
            };
            let cuerpo = col()
                .w_full()
                .gap(6.0)
                .children(portada)
                .children(self.aun_sin_contar(l))
                .child(nada(l, sin));
            return cajon(l, Panel::Indice.clave(), t!("Índice"), cuerpo);
        }
        let (lineas, lienzo) = (Arc::clone(&self.libro), l.clone());
        let claves = Arc::clone(&self.libro);
        let lista = col()
            .w_full()
            .role("list")
            .label(t!("Índice"))
            .growth(GrowthSpec::default())
            .virtual_rows(
                n,
                34.0,
                move |_: &State, i| format!("indice-{i}-{}", claves.indice[i].sitio.bloque).into(),
                move |_: &State, i| {
                    let p = &lineas.indice[i];
                    let (este, sitio) = (va == Some(i), p.sitio);
                    row()
                        .w_full()
                        .py(7.0)
                        .pl(10.0 + f32::from(p.nivel.min(5)) * 14.0)
                        .pr(10.0)
                        .radius(lienzo.tk.r_ctl)
                        .role("button")
                        .label(crate::idioma::dicho(p.titulo.clone()))
                        .hover_fill(lienzo.tk.fill[1])
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            con::<Self>(s, tx, |v, s, _, _| {
                                v.saltar(s, sitio);
                                v.panel = None;
                            });
                        })
                        .child(
                            rune::text(p.titulo.clone())
                                .font(if este {
                                    lienzo.k.ty.ui_medium
                                } else {
                                    lienzo.k.ty.ui
                                })
                                .color(if este {
                                    lienzo.tk.accent
                                } else {
                                    lienzo.tk.tinta[0]
                                })
                                .wrap()
                                .grow(1.0)
                                .min_w(0.0),
                        )
                },
            );
        let encima: Vec<El> = portada.into_iter().chain(self.aun_sin_contar(l)).collect();
        let cuerpo = if encima.is_empty() {
            lista
        } else {
            col().w_full().gap(6.0).children(encima).child(lista)
        };
        cajon(l, Panel::Indice.clave(), t!("Índice"), cuerpo)
    }

    fn panel_apuntes(&self, s: &State, l: &Lienzo) -> El {
        let a = &self.apuntes;
        let en_el_cajon = |dentro: El| {
            let mando = todas::mando::<Self>(l, &self.todas, t!("Este libro"));
            let cuerpo = col().w_full().gap(10.0).child(mando).child(dentro);
            cajon(l, Panel::Apuntes.clave(), t!("Señales y notas"), cuerpo)
        };
        if self.todas.abierto {
            return en_el_cajon(todas::ver::<Self>(s, l, &self.todas));
        }
        if a.sin_nada() {
            return en_el_cajon(nada(
                l,
                t!(
                    "Selecciona un trozo para subrayarlo, o pulsa B para dejar una señal en la página"
                ),
            ));
        }
        let donde = |s: Sitio| {
            capitulo_de(&self.libro.indice, s)
                .map(|i| self.libro.indice[i].titulo.clone())
                .unwrap_or_default()
        };
        let ficha = |clave: String,
                     raya: Color,
                     arriba: String,
                     dice: String,
                     nota: &str,
                     sitio: Sitio,
                     quitar: El| {
            let mut textos = col().grow(1.0).min_w(0.0).gap(3.0);
            if !arriba.is_empty() {
                textos = textos.child(
                    text(arriba)
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .truncate(),
                );
            }
            textos = textos.child(
                text(dice)
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .wrap()
                    .max_lines(4),
            );
            if !nota.is_empty() {
                textos = textos.child(
                    text(nota.to_owned())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap(),
                );
            }
            let fila = row()
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, _| v.saltar(s, sitio));
                })
                .child(el().w(3.0).h(34.0).radius(1.5).fill(raya))
                .child(textos);
            fila_con_boton(l, &clave, fila, quitar)
        };
        let mut lista = col()
            .w_full()
            .gap(2.0)
            .role("list")
            .label(t!("Señales y notas"));
        for (i, s) in a.subrayados.iter().enumerate() {
            let quitar = boton::<Self>(
                l,
                &icons::QUITAR,
                &tf!("Quitar el subrayado {}", i + 1),
                format!("quitar-sub-{i}"),
                false,
                move |v, s, _, _| v.quitar_subrayado(s, i),
            );
            lista = lista.child(ficha(
                format!("sub-{i}"),
                rotulado(s.color, 1.0),
                donde(s.de),
                s.dice.replace('\n', " "),
                &s.nota,
                s.de,
                quitar,
            ));
        }
        for (i, x) in a.senales.iter().enumerate() {
            let quitar = boton::<Self>(
                l,
                &icons::QUITAR,
                t!("Quitar la señal"),
                format!("quitar-senal-{i}"),
                false,
                move |v, s, _, _| v.quitar_senal(s, i),
            );
            lista = lista.child(ficha(
                format!("senal-{i}"),
                l.tk.accent,
                tf!("Señal · {}", donde(x.sitio)),
                x.dice.clone(),
                "",
                x.sitio,
                quitar,
            ));
        }
        if !a.sueltos.is_empty() {
            lista = lista.child(
                text(t!("No están en esta edición"))
                    .role("heading")
                    .font(l.k.ty.text_small_medium)
                    .color(l.tk.tinta[1])
                    .px(8.0)
                    .pt(12.0)
                    .pb(2.0),
            );
        }
        for (i, x) in a.sueltos.iter().enumerate() {
            let quitar = boton::<Self>(
                l,
                &icons::QUITAR,
                &tf!("Quitar el subrayado {} de los que no están", i + 1),
                format!("quitar-suelto-{i}"),
                false,
                move |v, s, _, _| v.quitar_suelto(s, i),
            );
            let mut dicho = col().grow(1.0).min_w(0.0).gap(3.0).child(
                rune::text(x.dice.replace('\n', " "))
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1])
                    .selectable(true)
                    .wrap()
                    .max_lines(4),
            );
            if !x.nota.is_empty() {
                dicho = dicho.child(
                    rune::text(x.nota.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap(),
                );
            }
            lista = lista.child(
                row()
                    .key(format!("suelto-{i}"))
                    .role("listitem")
                    .w_full()
                    .gap(10.0)
                    .px(8.0)
                    .py(9.0)
                    .items_start()
                    .child(
                        // Hueca: con menos ancho los dos bordes se juntan y parece un subrayado puesto.
                        el().w(6.0)
                            .h(34.0)
                            .radius(3.0)
                            .border(1.0, rotulado(x.color, 1.0)),
                    )
                    .child(dicho)
                    .child(quitar),
            );
        }
        let guardar = Button::new(t!("Guardar en un archivo…"))
            .on_press(|s: &mut State, tx: &mut Tx| {
                con::<Self>(s, tx, |v, _, pase, tx| v.exportar(&pase.titulo, tx));
            })
            .build(&l.k)
            .key("exportar-notas");
        let cuerpo = col()
            .w_full()
            .gap(12.0)
            .child(lista)
            .child(row().child(guardar));
        en_el_cajon(cuerpo)
    }

    fn panel_buscar(&self, s: &State, l: &Lienzo) -> El {
        let campo = TextInput::new(&crate::visor::otras::este(s).busca)
            .label(crate::idioma::dicho(if self.tomo.is_some() {
                t!("Buscar un artículo")
            } else {
                t!("Buscar en el libro")
            }))
            .placeholder(if self.tomo.is_some() {
                t!("Un artículo o una palabra")
            } else {
                t!("Una palabra o una frase")
            })
            .width(None)
            .on_edit(crate::visor::otras::campo(s, |v| &mut v.busca))
            .on_submit(|s: &mut State, tx: &mut Tx| {
                con::<Self>(s, tx, |v, s, _, tx| v.buscar_ya(s, tx));
            })
            .build(&l.k)
            .key("busca-en-libro");
        let donde = if self.tomo.is_some() {
            t!("este artículo")
        } else {
            t!("el libro")
        };
        let n = self.hallazgos.len();
        let cuantos = if self.buscando() {
            t!("Buscando").to_owned()
        } else if self.buscado.trim().is_empty() {
            t!("No hacen falta tildes ni mayúsculas").to_owned()
        } else {
            match n {
                0 => tf!("«{}» no está en {donde}", self.buscado.trim()),
                1 if self.tomo.is_some() => t!("En este artículo, una vez").to_owned(),
                n if self.tomo.is_some() && n < super::buscar::MAX => {
                    tf!("En este artículo, {n} veces")
                }
                1 => t!("Está una vez").to_owned(),
                n if n >= super::buscar::MAX => tf!("Más de {n} veces: escribe algo más"),
                n => tf!("Está {n} veces"),
            }
        };
        let lineas = Arc::clone(&self.hallazgos);
        let claves = Arc::clone(&self.hallazgos);
        let (va, lienzo) = (self.hallado, l.clone());
        let lista = col()
            .w_full()
            .role("list")
            .label(t!("Resultados"))
            .growth(GrowthSpec::default())
            .virtual_rows(
                n,
                54.0,
                move |_: &State, i| {
                    let h = &claves[i].sitio;
                    format!("hallazgo-{}-{}-{}", h.capitulo, h.bloque, h.byte).into()
                },
                move |_: &State, i| {
                    let (h, l) = (&lineas[i], &lienzo);
                    let mut negrita = rune::Span::new(h.en.start, h.en.end);
                    negrita.weight = Some(650.0);
                    let mut fila = row()
                        .w_full()
                        .px(8.0)
                        .py(8.0)
                        .radius(l.tk.r_ctl)
                        .role("button")
                        // Un libro repite frases: el número las distingue.
                        .label(crate::idioma::dicho(tf!("{}, {} de {n}", h.frase, i + 1)))
                        .hover_fill(l.tk.fill[1])
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            con::<Self>(s, tx, |v, s, _, _| v.ir_al_hallazgo(s, i));
                        })
                        .child(
                            rich(h.frase.clone(), vec![negrita])
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .max_lines(3)
                                .grow(1.0)
                                .min_w(0.0),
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
            .children(self.titulos_hallados(l))
            .child(
                text(cuantos)
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .live_region(rune::LiveRegion::Polite)
                    .wrap(),
            )
            .children(self.aun_sin_contar(l))
            .child(lista);
        cajon(l, Panel::Buscar.clave(), t!("Buscar"), cuerpo)
    }

    /// Mientras se reparte un texto largo: que no diga las páginas no es que no se pueda ir.
    fn aun_sin_contar(&self, l: &Lienzo) -> Option<El> {
        self.repartiendo().then(|| {
            text(t!(
                "Aún faltan páginas por contar. Ya puedes ir a cualquier parte"
            ))
            .key("faltan-paginas")
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap()
        })
    }

    /// Los artículos que se llaman como lo que se busca.
    fn titulos_hallados(&self, l: &Lienzo) -> Option<El> {
        let hay = &self.tomo.as_ref()?.titulos;
        if hay.is_empty() {
            return None;
        }
        let filas = hay.iter().enumerate().map(|(i, t)| {
            text(t.titulo.clone())
                .key(format!("articulo-{i}"))
                .role("button")
                .w_full()
                .px(8.0)
                .py(6.0)
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[1])
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap()
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, _| v.abrir_titulo(s, i));
                })
        });
        let lista = col()
            .key("articulos-hallados")
            .role("list")
            .label(t!("Artículos"))
            .w_full()
            .children(filas);
        Some(lista)
    }

    fn panel_ficha(&self, l: &Lienzo, pase: &Pase) -> El {
        if let Some(t) = &self.tomo {
            return self.ficha_de_enciclopedia(l, &t.ficha);
        }
        let b = &self.libro;
        let mut lista = col().w_full();
        let mut dato = |nombre: &str, valor: Option<String>| {
            if let Some(v) = valor.filter(|v| !v.is_empty()) {
                lista = std::mem::replace(&mut lista, el()).child(ficha_de_visor(l, nombre, v));
            }
        };
        dato(
            t!("Título"),
            Some(b.titulo.clone().unwrap_or_else(|| pase.titulo.clone())),
        );
        dato(t!("De"), Some(b.autores.join(", ")));
        dato(t!("Editorial"), b.editorial.clone());
        dato(t!("Fecha"), b.fecha.clone());
        dato(t!("Idioma"), b.idioma.as_deref().map(en_que_idioma));
        dato(t!("Formato"), Some(b.formato.clone()));
        let (_, total) = self.leidas();
        dato(t!("Se lee en"), Some(tiempo(total, self.gusto.ritmo)));
        dato(
            t!("Este capítulo"),
            self.faltan_del_capitulo()
                .map(|f| tf!("quedan {}", tiempo(f, self.gusto.ritmo))),
        );
        dato(t!("A tener en cuenta"), Some(b.reparos.join("; ")));
        // Alineado con el título del cajón.
        let mut cuerpo = col().w_full().px(8.0).gap(12.0).child(lista);
        if let Some(r) = &b.resumen {
            cuerpo = cuerpo.child(
                rune::text(r.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1])
                    .wrap(),
            );
        }
        cajon(l, Panel::Ficha.clave(), t!("Sobre este libro"), cuerpo)
    }

    fn ficha_de_enciclopedia(&self, l: &Lienzo, f: &Enciclopedia) -> El {
        let (_, total) = self.leidas();
        let articulos = crate::formato::cantidad(u64::from(f.articulos));
        let datos = [
            (t!("Título"), Some(f.titulo.clone())),
            (t!("De"), f.autor.clone()),
            (t!("Hecha por"), f.editor.clone()),
            (t!("Fecha"), f.fecha.clone()),
            (t!("Idioma"), f.idioma.as_deref().map(en_que_idioma)),
            (t!("Artículos"), (f.articulos > 0).then_some(articulos)),
            (t!("Licencia"), f.licencia.clone()),
            (t!("Formato"), Some("ZIM".to_owned())),
            (t!("Se lee en"), Some(tiempo(total, self.gusto.ritmo))),
            (t!("A tener en cuenta"), Some(self.libro.reparos.join("; "))),
        ];
        let filas = datos.into_iter().filter_map(|(nombre, valor)| {
            let valor = valor.filter(|v| !v.is_empty())?;
            Some(ficha_de_visor(l, nombre, valor))
        });
        let cuerpo = col()
            .w_full()
            .gap(12.0)
            .child(col().w_full().children(filas))
            .children(f.resumen.as_ref().map(|r| {
                rune::text(r.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1])
                    .wrap()
            }));
        cajon(l, "panel-ficha", t!("Sobre esta enciclopedia"), cuerpo)
    }

    fn panel_voz(&self, s: &State, l: &Lienzo, capas: &mut Vec<El>) -> El {
        let g = &self.gusto;
        let idioma = self.libro.idioma.as_deref().unwrap_or("es");
        let voces = self.voces.clone();
        let mut cuerpo = col().w_full().gap(14.0);
        if voces.is_empty() {
            return desde_arriba(
                l,
                Panel::Voz.clave(),
                t!("Leer en voz alta"),
                300.0,
                col()
                    .w_full()
                    .items_center()
                    .child(nada(
                        l,
                        t!(
                            "Este Mac no tiene voces en el idioma del libro. Se descargan en Ajustes del Sistema › \
                     Accesibilidad › Contenido leído"
                        ),
                    ))
                    .child(
                        Button::new(t!("Abrir Ajustes del Sistema"))
                            .on_press(|s: &mut State| crate::sistema::Rincon::Voces.abrir(s))
                            .build(&l.k)
                            .key("ajustes-de-voces"),
                    ),
            );
        }
        let nombres: Vec<String> = voces
            .iter()
            .map(|v| format!("{} ({})", v.name, v.language))
            .collect();
        let va = voces.iter().position(|v| v.id == g.voz).or_else(|| {
            let mejor = super::voz::la_mejor(&voces, idioma)?;
            voces.iter().position(|v| v.id == mejor.id)
        });
        let etiquetas: Vec<&str> = nombres.iter().map(String::as_str).collect();
        cuerpo = cuerpo.child(elegir(
            s,
            l,
            capas,
            ("voz-libro", t!("Voz")),
            &etiquetas,
            va,
            |v, s, i| {
                if let Some(id) = v.voces.get(i).map(|x| x.id.clone()) {
                    v.cambiar(s, |g| g.voz = id);
                    v.repetir_voz(s);
                }
            },
        ));
        const PASOS: [f32; 4] = [0.8, 1.0, 1.25, 1.5];
        let deprisa = PASOS.iter().position(|p| (p - g.deprisa).abs() < 0.06);
        cuerpo = cuerpo.child(
            tira::elegir(
                l,
                t!("Velocidad"),
                &["0,8×", "1×", "1,25×", "1,5×"],
                None,
                deprisa,
                Cabida::Todo(ancho_de_mando(l)),
                |s, i, tx| {
                    con::<Self>(s, tx, |v, s, _, _| {
                        v.cambiar(s, |g| g.deprisa = PASOS[i]);
                        v.repetir_voz(s);
                    });
                },
            )
            .key("deprisa"),
        );
        cuerpo = cuerpo.child(
            Button::new(crate::idioma::dicho(if self.voz.leyendo() {
                t!("Parar")
            } else {
                t!("Leer desde aquí")
            }))
            .control_size(ControlSize::Large)
            .on_press(|s: &mut State, tx: &mut Tx| {
                con::<Self>(s, tx, |v, s, _, _| {
                    v.alternar_voz(s);
                    v.panel = None;
                });
            })
            .build(&l.k)
            .key("empezar-voz"),
        );
        desde_arriba(l, Panel::Voz.clave(), t!("Leer en voz alta"), 300.0, cuerpo)
    }

    fn mandos_de_voz(&self, l: &Lienzo) -> El {
        super::voz::mandos::<Self>(
            l,
            self.voz.en_pausa(),
            |v, _, _, _| v.voz.alternar_pausa(),
            |v, s, _, _| v.alternar_voz(s),
        )
    }

    fn barra_de_seleccion(&self, s: &State, l: &Lienzo) -> Option<El> {
        let x = self.seleccion.as_ref()?;
        let mut fila = row().px(8.0).py(6.0).gap(4.0).items_center();
        for r in Rotulador::TODOS {
            fila = fila.child(
                el().key(format!("rotulador-{}", r.nombre()))
                    .size(28.0, 28.0)
                    .center()
                    .radius(14.0)
                    .role("button")
                    .label(crate::idioma::dicho(tf!(
                        "Subrayar en {}",
                        r.nombre().to_lowercase()
                    )))
                    .hover_fill(l.tk.fill[2])
                    .keeps_text_selection()
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, s, _, tx| v.subrayar(s, tx, r, false));
                    })
                    .child(el().size(16.0, 16.0).radius(8.0).fill(rotulado(r, 1.0))),
            );
        }
        // Hacer algo con lo seleccionado no lo deselecciona antes de tiempo.
        let accion = |icono,
                      nombre: &str,
                      clave: &'static str,
                      hacer: fn(&mut Self, &mut State, &mut Tx)| {
            boton::<Self>(l, icono, nombre, clave, false, move |v, s, _, tx| {
                hacer(v, s, tx)
            })
            .keeps_text_selection()
        };
        fila = fila
            .child(accion(
                &icons::NOTA,
                t!("Escribir una nota"),
                "nota-seleccion",
                |v, s, tx| v.subrayar(s, tx, Rotulador::default(), true),
            ))
            .child(accion(
                &icons::COPIAR,
                t!("Copiar"),
                "copiar-seleccion",
                |v, _, tx| {
                    if let Some(x) = v.seleccion.take() {
                        tx.copy(x.dice);
                        tx.clear_text_selection();
                    }
                },
            ));
        fila = fila.child(
            boton::<Self>(
                l,
                &icons::CITAR,
                t!("Copiar con su autor"),
                "citar-seleccion",
                false,
                |v, s, pase, tx| {
                    if let Some(cita) = v.citar(&pase.titulo) {
                        tx.copy(cita);
                        tx.clear_text_selection();
                        v.seleccion = None;
                        s.avisar(crate::state::Tono::Bien, t!("Copiado con su autor"));
                    }
                },
            )
            .keeps_text_selection(),
        );
        if x.dice.split_whitespace().count() <= 4 {
            fila = fila.child(accion(
                &icons::DICCIONARIO,
                t!("Buscar en el diccionario"),
                "diccionario",
                |v, _, tx| {
                    if let Some(x) = &v.seleccion {
                        tx.look_up(x.dice.trim(), LookUpAnchor::Point(x.donde[0], x.donde[1]));
                    }
                },
            ));
        }
        if crate::lengua::traduce(s) {
            fila = fila.child(accion(
                &icons::TRADUCIR,
                t!("Traducir"),
                "traducir-seleccion",
                |v, s, _| v.traducir(s),
            ));
        }
        fila = fila.child(accion(
            &icons::VOLUMEN,
            t!("Leer desde aquí"),
            "voz-seleccion",
            |v, s, _| {
                v.voz.parar();
                v.alternar_voz(s);
            },
        ));
        Some(
            junto_a_lo_seleccionado(cristal(l, fila), x.donde, x.desde)
                .key("barra-seleccion")
                .role("toolbar")
                .label(t!("Con lo seleccionado")),
        )
    }

    fn nota_al_pie(&self, l: &Lienzo) -> Option<El> {
        let n = self.nota.as_ref()?;
        let mut dentro = col().w_full().gap(8.0);
        for b in self.libro.nota(n.sitio) {
            if let Some(t) = b.texto() {
                dentro = dentro.child(
                    rune::text(t.to_owned())
                        .font(
                            rune::tok::TextStyle::new(14.0, 400.0)
                                .family(self.gusto.familia())
                                .lh(21.0),
                        )
                        .color(l.tk.tinta[0])
                        .wrap()
                        .selectable(true),
                );
            }
        }
        let sitio = n.sitio;
        let caja = col()
            .w(360.0_f32.min(l.ancho - 24.0))
            .px(18.0)
            .py(16.0)
            .gap(12.0)
            .child(
                col()
                    .w_full()
                    .max_h(260.0)
                    .scroll(ScrollSpec::default())
                    .child(dentro),
            )
            .child(
                row().child(
                    Button::new(t!("Ir a la nota"))
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            con::<Self>(s, tx, |v, s, _, _| v.saltar(s, sitio));
                        })
                        .build(&l.k)
                        .key("ir-a-nota"),
                ),
            );
        Some(
            cristal(l, caja)
                .key("nota-al-pie")
                .role("dialog")
                .label(t!("Nota al pie"))
                .anchored_rect(
                    [n.donde[0], n.donde[1] - 10.0, 1.0, 22.0],
                    Side::Bottom,
                    Align::Center,
                    8.0,
                )
                .modal_tx(true, |s: &mut State, tx: &mut Tx| {
                    sin_despertar::<Self>(s, tx, |v, _, _, _| v.nota = None);
                }),
        )
    }

    /// La nota de un subrayado, para escribirla.
    fn escribir(&self, s: &State, l: &Lienzo) -> Option<El> {
        let Escribiendo::Nota(i) = self.escribiendo?;
        let x = self.apuntes.subrayados.get(i)?;
        let mut colores = row().gap(4.0).items_center().grow(1.0);
        for r in Rotulador::TODOS {
            let elegido = x.color == r;
            colores = colores.child(
                el().key(format!("color-nota-{}", r.nombre()))
                    .size(26.0, 26.0)
                    .center()
                    .radius(13.0)
                    .border(
                        2.0,
                        if elegido {
                            l.tk.tinta[1]
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .role("radio")
                    .checked(elegido)
                    .label(crate::idioma::dicho(r.nombre()))
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, s, _, _| v.pintar_de(s, i, r));
                    })
                    .child(el().size(14.0, 14.0).radius(7.0).fill(rotulado(r, 1.0))),
            );
        }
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
                    .key("nota-de-libro")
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
                rune::text(x.dice.replace('\n', " "))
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
                    .items_center()
                    .child(colores)
                    .child(
                        Button::new(t!("Quitar"))
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut State, tx: &mut Tx| {
                                con::<Self>(s, tx, |v, s, _, _| v.quitar_subrayado(s, i));
                            })
                            .build(&l.k)
                            .key("quitar-nota"),
                    )
                    .child(
                        Button::new(t!("Guardar"))
                            .skin(principal(&l.k, &l.tk))
                            .on_press(|s: &mut State, tx: &mut Tx| {
                                con::<Self>(s, tx, |v, s, _, _| v.acabar_nota(s));
                            })
                            .build(&l.k)
                            .key("guardar-nota"),
                    ),
            );
        Some(
            row()
                .key("escribir-nota")
                .pin(Some(0.0), None, Some(0.0), Some(64.0))
                .justify_center()
                .child(cristal(l, caja)),
        )
    }
}

/// «Español» de «es-ES». Del que no se sabe, su código.
fn en_que_idioma(codigo: &str) -> String {
    let raiz = codigo.split(['-', '_']).next().unwrap_or(codigo);
    match raiz.to_ascii_lowercase().as_str() {
        "es" | "spa" => t!("Español"),
        "en" | "eng" => t!("Inglés"),
        "fr" => t!("Francés"),
        "de" => t!("Alemán"),
        "it" => t!("Italiano"),
        "pt" => t!("Portugués"),
        "ca" => t!("Catalán"),
        "gl" => t!("Gallego"),
        "eu" => t!("Euskera"),
        "la" => t!("Latín"),
        "ja" => t!("Japonés"),
        "zh" => t!("Chino"),
        "ru" => t!("Ruso"),
        _ => return codigo.to_owned(),
    }
    .to_owned()
}

/// Lo que mide un mando dentro de un panel de los que cuelgan.
fn ancho_de_mando(l: &Lienzo) -> f32 {
    if l.compacto { l.ancho - 56.0 } else { 264.0 }
}

/// Unas muestras de las que se elige una: con el teclado son una sola parada, y dentro se va con las flechas.
fn opciones(nombre: &'static str) -> El {
    row()
        .role("radiogroup")
        .label(crate::idioma::dicho(nombre))
        .focus_group()
}

/// Un subrayado para quien no lo ve: cómo empieza, y su nota si la tiene.
fn como_se_dice(dice: &str, nota: &str) -> String {
    const PALABRAS: usize = 8;
    let mut palabras = dice.split_whitespace();
    let mut empieza = palabras
        .by_ref()
        .take(PALABRAS)
        .collect::<Vec<_>>()
        .join(" ");
    if palabras.next().is_some() {
        empieza.push('…');
    }
    match (empieza.is_empty(), nota.is_empty()) {
        (true, true) => t!("Subrayado").to_owned(),
        (true, false) => tf!("Subrayado con nota: {nota}"),
        (false, true) => tf!("Subrayado: «{empieza}»"),
        (false, false) => tf!("Subrayado con nota: «{empieza}». {nota}"),
    }
}

/// Un mando con su nombre encima.
fn con_nombre(l: &Lienzo, nombre: &str, mando: El) -> El {
    col()
        .key(format!("mando-{nombre}"))
        .w_full()
        .gap(5.0)
        .child(
            text(nombre.to_owned())
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1]),
        )
        .child(mando)
}

/// Las letras que se ofrecen, la que se haya cogido de este Mac y cómo coger otra.
fn elegir_letra(s: &State, l: &Lienzo, capas: &mut Vec<El>, g: &Gusto) -> El {
    const CLAVE: &str = "letra-libro";
    let otra = Letra::Propia.nombre();
    let mut nombres: Vec<&str> = Letra::TODAS.iter().map(|x| x.nombre()).collect();
    if !g.propia.is_empty() {
        nombres.push(&g.propia);
    }
    let puesta = match g.letra {
        Letra::Propia => g.propia.as_str(),
        una => una.nombre(),
    };
    nombres.push(otra);
    Select::new(CLAVE, &nombres)
        .label(t!("Letra"))
        .appearance(SelectAppearance::Field)
        .width(ancho_de_mando(l))
        .current(Some(puesta))
        .open(s.selectores.abierto == Some(CLAVE))
        .on_toggle(|s: &mut State| {
            s.selectores.abierto = (s.selectores.abierto != Some(CLAVE)).then_some(CLAVE);
        })
        .on_close(|s: &mut State| s.selectores.abierto = None)
        .on_choose(move |s: &mut State, valor: &str, tx: &mut Tx| {
            s.selectores.abierto = None;
            if valor == otra {
                letras_del_mac(s, tx);
                return;
            }
            let suya = Letra::TODAS.into_iter().find(|x| x.nombre() == valor);
            llegar::<Lector>(s, |v, s, _| {
                v.cambiar(s, |g| g.letra = suya.unwrap_or(Letra::Propia));
            });
        })
        .build(&l.k, capas)
}

/// Todas las que la persona tiene puestas en su Mac. No se carga ninguna de un archivo: es un programa de fuera.
fn letras_del_mac(s: &mut State, tx: &mut Tx) {
    const LETRA: &str = "letra:";
    let lineas = crate::reproduccion::aspecto::familias().iter();
    let lineas = lineas.map(|f| Linea::nueva(format!("{LETRA}{f}"), f.as_str()));
    let hoja = crate::menus::Hoja::de(lineas.collect());
    let donde = "letra-libro-trigger".to_owned();
    crate::menus::abrir_hoja(s, hoja, donde, tx, |s: &mut State, elegida, _| {
        if let Some(letra) = elegida.strip_prefix(LETRA) {
            llegar::<Lector>(s, |v, s, _| {
                v.cambiar(s, |g| {
                    g.letra = Letra::Propia;
                    g.propia = letra.to_owned();
                });
            });
        }
    });
}

/// Un desplegable de los de Ajustes.
fn elegir(
    s: &State,
    l: &Lienzo,
    capas: &mut Vec<El>,
    (clave, nombre): (&'static str, &str),
    opciones: &[&str],
    va: Option<usize>,
    hacer: fn(&mut Lector, &mut State, usize),
) -> El {
    let todas: Vec<String> = opciones.iter().map(|o| (*o).to_owned()).collect();
    Select::new(clave, opciones)
        .label(crate::idioma::dicho(nombre))
        .appearance(SelectAppearance::Field)
        .width(ancho_de_mando(l))
        .current(va.map(|i| opciones[i]))
        .open(s.selectores.abierto == Some(clave))
        .on_toggle(move |s: &mut State| {
            s.selectores.abierto = (s.selectores.abierto != Some(clave)).then_some(clave);
        })
        .on_close(|s: &mut State| s.selectores.abierto = None)
        .on_choose(move |s: &mut State, valor: &str, _| {
            s.selectores.abierto = None;
            if let Some(i) = todas.iter().position(|v| v == valor) {
                llegar::<Lector>(s, |v, s, _| hacer(v, s, i));
            }
        })
        .build(&l.k, capas)
}

/// Lo que no es peso ni cursiva: tachado, subrayado del propio libro, y lo que sube o baja.
/// Parte un enlace por donde lo cruza lo señalado, que viene en orden. Dice de cada trozo si va encima de algo.
fn por_trozos(
    enlace: std::ops::Range<usize>,
    senalado: &[std::ops::Range<usize>],
) -> Vec<(std::ops::Range<usize>, bool)> {
    let mut hay = Vec::new();
    let mut va = enlace.start;
    for s in senalado {
        let encima = s.start.max(va)..s.end.min(enlace.end);
        if encima.is_empty() {
            continue;
        }
        hay.extend((va < encima.start).then_some((va..encima.start, false)));
        va = encima.end;
        hay.push((encima, true));
    }
    hay.extend((va < enlace.end).then_some((va..enlace.end, false)));
    hay
}

fn adornos(mut x: El, e: &Escrito, p: &Parrafo, tinta: Color) -> El {
    for t in &p.tramos {
        let r = e.pintado(t.de as usize)..e.pintado(t.a as usize);
        if t.estilo & estilo::TACHADO != 0 {
            x = x.strike(r.start, r.end, Some(tinta));
        }
        if t.estilo & estilo::SUBRAYADO != 0 {
            x = x.text_decoration(rune::text::TextDecoration::underline(r.clone()));
        }
        if t.estilo & estilo::SUBIDO != 0 {
            x = x.span_baseline_offset(r, e.estilo.size * 0.34);
        } else if t.estilo & estilo::BAJADO != 0 {
            x = x.span_baseline_offset(r, e.estilo.size * -0.14);
        }
    }
    x
}

/// Lo de una casilla, con sus enlaces puestos.
fn con_enlaces(mut x: El, t: Tinta, c: &Celda, clave: &str) -> El {
    if c.enlaces.is_empty() {
        return x;
    }
    let mut luces = Vec::new();
    for (i, e) in c.enlaces.iter().enumerate() {
        let r = e.de as usize..e.a as usize;
        let mut suyo = Link::new(r.clone(), format!("{clave}-{i}"))
            .role("link")
            .hover(LinkPaint::new().underline(t.acento));
        if let Destino::Fuera(web) = &e.destino {
            suyo = suyo.help(crate::idioma::dicho(web.clone()));
        }
        x = x.link(suyo);
        luces.push(
            TextHighlight::new(r, Color::TRANSPARENT)
                .color(t.acento)
                .pad(0.0),
        );
    }
    x.text_highlights(luces)
        .on_link(|s: &mut State, cual: &str, tx: &mut Tx| {
            let cual = cual.to_owned();
            sin_despertar::<Lector>(s, tx, |v, s, _, tx| v.enlace(s, tx, &cual));
        })
}

fn rejilla(t: Tinta, r: &Rejilla, donde: &Donde) -> El {
    let mut tabla = col().w(r.anchos.iter().sum()).role("table");
    // De una de miles de filas solo se montan las que se ven: las demás dejan su hueco.
    let (mut y, mut hueco) = (0.0, 0.0);
    for (i, f) in r.filas.iter().enumerate() {
        let arriba = y;
        y += f.alto;
        if y <= donde.se_ve.start + 0.5 || arriba >= donde.se_ve.end - 0.5 {
            hueco += f.alto;
            continue;
        }
        if hueco > 0.0 {
            tabla = tabla.child(el().h(std::mem::take(&mut hueco)));
        }
        let mut fila = row().h(f.alto).role("row");
        if i > 0 {
            fila = fila.border_sides(
                [1.0, 0.0, 0.0, 0.0],
                Color {
                    a: 0.14,
                    ..t.hoja.tinta
                },
            );
        }
        let mut va = 0;
        for (casilla, c) in f.celdas.iter().enumerate() {
            let ancho = usize::from(c.ancho);
            let mide: f32 = r.anchos.iter().skip(va).take(ancho).sum();
            va += ancho;
            fila = fila.child(
                el().w(mide)
                    .h(f.alto)
                    .pt(6.0)
                    .role(if c.cabecera { "columnheader" } else { "cell" })
                    .clip_rounded(0.0)
                    .child(con_enlaces(
                        rune::text(c.texto.clone())
                            .font(de_celda(r.estilo, c))
                            .color(t.hoja.tinta)
                            .wrap_anywhere()
                            .w(mide - AIRE)
                            .selectable(true),
                        t,
                        c,
                        &format!("celda-{}-{}-{i}-{casilla}", donde.capitulo, donde.bloque),
                    )),
            );
        }
        tabla = tabla.child(fila);
    }
    // Las de detrás también ocupan, aunque no se monten.
    if hueco > 0.0 {
        tabla = tabla.child(el().h(hueco));
    }
    tabla
}

#[cfg(test)]
mod pruebas {
    use super::por_trozos;

    #[test]
    fn lo_encontrado_dentro_de_un_enlace_se_parte_por_donde_lo_cruza() {
        assert_eq!(por_trozos(5..20, &[]), [(5..20, false)]);
        assert_eq!(
            por_trozos(5..20, &[0..8, 10..12, 11..14, 18..30, 40..50]),
            [
                (5..8, true),
                (8..10, false),
                (10..12, true),
                (12..14, true),
                (14..18, false),
                (18..20, true),
            ]
        );
    }
}
