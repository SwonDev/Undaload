//! Una serie de la Biblioteca por dentro: de qué va, sus temporadas con lo que se tiene y lo que falta, y el cuadro
//! para decir que no es esa.

use std::collections::BTreeMap;

use crate::idioma::text;
use rune::{Align, El, Tx, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, SegmentedControl, TextInput,
};
use undaload_sources::fichas::detalle::{Candidata, Dato, Detalle, Fuente};

use super::{Filas, con_gestos, pega, portada_que_se_hojea, que_se_recorre, raya};
use crate::biblioteca::corregir::{self, Correccion};
use crate::biblioteca::obras::{self, Averiguada, Capitulo, Temporada};
use crate::biblioteca::{self, Clase, Entrada, Reja, acciones, averiguar};
use crate::formato;
use crate::icons;
use crate::seguidos::NoElegida;
use crate::state::{Dialogo, State};
use crate::vista::Lienzo;
use crate::vista::bloques::{ENTRE, superficie};
use crate::vista::dialogos::{Partes, botones};
use crate::vista::piezas::Dice as _;
use crate::vista::piezas::{ancho_panel, ayuda, dato, grupo, linea, margen, principal};
use crate::vista::resultados::DOS_COLUMNAS;
use crate::vista::siguiendo::no_elegidas;

/// Con más episodios que estos, solo se abre la temporada por la que se va.
const TODAS_ABIERTAS: usize = 30;
/// Los episodios de una temporada que se dibujan de una vez: con más, se entra por el buscador.
const FILAS: usize = 400;
const PUNTO: f32 = 9.0;

/// ¿Se está dentro de una serie?
pub(super) fn es_serie(s: &State) -> bool {
    let b = &s.biblioteca;
    b.buscar.text.trim().is_empty()
        && b.dentro.as_ref().is_some_and(|g| {
            b.fichas.iter().any(|f| {
                f.obra
                    .as_ref()
                    .is_some_and(|o| o.serie && o.clave == g.clave)
            })
        })
}

pub(super) fn pagina(s: &State, l: &Lienzo, filas: &Filas) -> El {
    let b = &s.biblioteca;
    let Some(g) = &b.dentro else { return el() };
    b.por_fila.set(1);
    // Aquí no se elige con un marco: las filas no están todas a la misma distancia.
    b.reja.set(Reja::default());
    let hoy = averiguar::hoy();
    let temporadas = obras::temporadas(b, &g.clave, &hoy);
    let detalle = b.saber.detalle(&g.clave).cloned();
    let ficha = if b.abierta.is_some() && l.ancho >= DOS_COLUMNAS {
        s.ancho_detalle + 1.0
    } else {
        0.0
    };
    let ancho = ancho_panel(s, l) - ficha - 2.0 * margen(l) - 2.0;
    let p = Pagina {
        s,
        l,
        filas,
        clave: &g.clave,
        nombre: &g.titulo,
        ancho,
        hoy: &hoy,
        porques: porques_de(s, &g.titulo),
    };
    let total: usize = temporadas.iter().map(|t| t.capitulos.len()).sum();
    let toca = p.por_donde_va(&temporadas);
    let bloques = temporadas.iter().map(|t| {
        let abierta = b
            .plegadas
            .get(&(g.clave.clone(), t.numero))
            .copied()
            .unwrap_or_else(|| {
                let queda = t.capitulos.iter().any(|c| !p.visto(c));
                toca == Some(t.numero) || temporadas.len() == 1 || total <= TODAS_ABIERTAS && queda
            });
        p.temporada(t, abierta)
    });
    let dentro = col()
        .key("obra")
        .on_secondary_press({
            let suyos: Vec<i64> = temporadas.iter().flat_map(Temporada::ids).collect();
            move |s: &mut State, donde, tx: &mut Tx| {
                acciones::abrir_menu(s, suyos.clone(), donde, tx);
            }
        })
        .w_full()
        .gap(ENTRE)
        .child(p.cabecera(detalle.as_deref(), &temporadas))
        .children(p.cual_es())
        .children(bloques)
        .children(detalle.as_deref().and_then(|d| fuentes(l, d)));
    que_se_recorre(s, l, dentro)
}

/// De lo que se sigue, por el nombre con el que se sigue: puede no ser el de su ficha.
fn porques_de(s: &State, titulo: &str) -> BTreeMap<(u32, u32), Vec<NoElegida>> {
    let clave = s.biblioteca.dentro.as_ref().map(|g| g.clave.as_str());
    let suyas = s.preferencias.series.iter().map(String::as_str);
    let mut nombres: Vec<&str> = suyas
        .filter(|n| s.biblioteca.clave_de_serie(n).as_deref() == clave)
        .collect();
    nombres.push(titulo);
    crate::faltan::por_que_no(s, &nombres)
}

struct Pagina<'a> {
    s: &'a State,
    l: &'a Lienzo,
    filas: &'a Filas,
    clave: &'a str,
    nombre: &'a str,
    ancho: f32,
    hoy: &'a str,
    /// Por qué no se eligieron otras copias, de los episodios de los que se sabe.
    porques: BTreeMap<(u32, u32), Vec<NoElegida>>,
}

impl Pagina<'_> {
    fn visto(&self, c: &Capitulo) -> bool {
        !c.falta() && corregir::vistos(self.s, &c.ids[..1])
    }

    /// La temporada del primero que queda por ver.
    fn por_donde_va(&self, temporadas: &[Temporada]) -> Option<Option<u32>> {
        temporadas
            .iter()
            .filter(|t| t.numero != Some(0))
            .find(|t| t.capitulos.iter().any(|c| !c.falta() && !self.visto(c)))
            .or(temporadas.first())
            .map(|t| t.numero)
    }

    fn cabecera(&self, d: Option<&Detalle>, temporadas: &[Temporada]) -> El {
        let (s, l) = (self.s, self.l);
        let compacta = self.ancho < 520.0;
        let ids: Vec<i64> = temporadas.iter().flat_map(Temporada::ids).collect();
        let faltan: usize = temporadas.iter().map(|t| t.faltan().len()).sum();
        let portada = (!compacta).then(|| self.portada(&ids)).flatten();
        let mut datos = col().grow(1.0).min_w(0.0).gap(10.0);
        if let Some(d) = d {
            datos = datos.child(dato(l, lo_que_es(d)).max_lines(0));
            if !d.sinopsis.is_empty() {
                datos = datos.child(
                    text(formato::juntas(&d.sinopsis))
                        .key("sinopsis")
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .selectable(true)
                        .wrap()
                        .max_w(680.0)
                        .max_lines(if compacta { 5 } else { 6 })
                        .help_when_truncated(d.sinopsis.clone()),
                );
            }
            let salen: Vec<&str> = d
                .reparto
                .iter()
                .take(5)
                .map(|q| q.nombre.as_str())
                .collect();
            datos = datos
                .children(personas(l, t!("Con"), &salen))
                .children(como_esta(l, d));
        }
        let tengo: usize = temporadas.iter().map(Temporada::tengo).sum();
        let cuantos = match (tengo, faltan) {
            (n, 0) => formato::mayuscula(&Clase::Series.cuenta(n)),
            (n, f) => tf!(
                "{} de {} capítulos",
                formato::cantidad(n as u64),
                formato::cantidad((n + f) as u64)
            ),
        };
        let sale = d
            .and_then(|d| obras::proximo(d, self.hoy))
            .map(|(t, e, dia)| tf!("El siguiente, T{t} · E{e}, sale el {}", dia_dicho(&dia)));
        datos = datos.child(
            dato(
                l,
                [Some(cuantos), sale]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
            )
            .max_lines(0),
        );
        datos = datos.child(self.botones(&ids, temporadas, faltan));
        let _ = s;
        row()
            .w_full()
            .gap(20.0)
            .items_start()
            .children(portada)
            .child(datos)
    }

    fn portada(&self, ids: &[i64]) -> Option<El> {
        let b = &self.s.biblioteca;
        let f = b.ficha(*ids.first()?)?;
        let e = Entrada {
            clave: format!("g:{}", self.clave),
            titulo: self.nombre.to_owned(),
            clase: Clase::Series,
            ids: ids.to_vec(),
            tamano: 0,
            anadido: 0,
            avance: None,
        };
        let limpia = pega(self.s, self.filas, f).is_none();
        Some(portada_que_se_hojea(
            self.s,
            self.l,
            &e,
            limpia,
            [150.0, 210.0],
            self.l.tk.r_card,
            "obra",
        ))
    }

    fn botones(&self, ids: &[i64], temporadas: &[Temporada], faltan: usize) -> El {
        let (s, l) = (self.s, self.l);
        let b = &s.biblioteca;
        let toca = temporadas
            .iter()
            .filter(|t| t.numero != Some(0))
            .flat_map(|t| &t.capitulos)
            .find(|c| !c.falta() && !self.visto(c))
            .and_then(|c| c.ids.first().copied());
        let nombre = |id: i64| {
            b.ficha(id)
                .and_then(|f| f.l.parte.clone())
                .unwrap_or_default()
        };
        let (rotulo, cual) = match toca {
            Some(id) => (
                format!("{} {}", t!("Ver"; "un vídeo"), nombre(id)),
                Some(id),
            ),
            None => (
                t!("Ver desde el principio").to_owned(),
                ids.first().copied(),
            ),
        };
        let mut fila = row().w_full().gap(8.0).items_center().flex_wrap();
        if let Some(id) = cual {
            fila = fila.child(
                Button::new(crate::idioma::dicho(rotulo))
                    .control_size(ControlSize::Large)
                    .skin(principal(&l.k, &l.tk))
                    .icon(&icons::SEGUIR)
                    .on_press(move |s: &mut State, tx: &mut Tx| acciones::abrir(s, &[id], tx))
                    .build(&l.k)
                    .key("obra-ver"),
            );
        }
        if faltan > 0 {
            let buscada = self.nombre.to_owned();
            fila = fila.child(
                Button::new(crate::idioma::dicho(if faltan == 1 {
                    t!("Buscar el que falta").to_owned()
                } else {
                    tf!("Buscar los {} que faltan", formato::cantidad(faltan as u64))
                }))
                .control_size(ControlSize::Large)
                .icon(&icons::LUPA)
                .on_press(move |s: &mut State| crate::runtime::buscar_texto(s, &buscada))
                .build(&l.k)
                .key("obra-faltan"),
            );
        }
        let suyos = ids.to_vec();
        fila.child(
            IconButton::new(&icons::MAS_OPCIONES)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .dice_corto(t!("Más opciones"), tf!("Más opciones de {}", self.nombre))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    acciones::abrir_menu(s, suyos.clone(), "obra-mas", tx);
                })
                .build(&l.k)
                .key("obra-mas"),
        )
    }

    /// Hay varias que se llaman así: que lo diga la persona, en un gesto.
    fn cual_es(&self) -> Option<El> {
        let l = self.l;
        let b = &self.s.biblioteca;
        let Averiguada::Varias(v) = b.saber.averiguadas.get(self.clave)? else {
            return None;
        };
        let ids: Vec<i64> = b
            .fichas
            .iter()
            .filter(|f| f.obra.as_ref().is_some_and(|o| o.clave == self.clave))
            .map(|f| f.e.id)
            .collect();
        let botones = v.iter().take(4).enumerate().map(|(i, c)| {
            let (c, ids) = (c.clone(), ids.clone());
            let dicho = if c.dato.is_empty() {
                c.nombre.clone()
            } else {
                formato::mayuscula(&c.dato)
            };
            Button::new(crate::idioma::dicho(dicho))
                .on_press(move |s: &mut State| {
                    corregir::proponer(s, &ids);
                    corregir::elegir(s, &c);
                })
                .build(&l.k)
                .key(format!("cual-{i}"))
        });
        Some(
            superficie(l)
                .key("cual-es")
                .py(12.0)
                .gap(8.0)
                .child(
                    text(tf!("Hay varias que se llaman «{}». ¿Cuál es?", self.nombre))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .wrap(),
                )
                .child(row().w_full().gap(8.0).flex_wrap().children(botones)),
        )
    }

    fn temporada(&self, t: &Temporada, abierta: bool) -> El {
        let l = self.l;
        let titulo = t.titulo();
        let faltan = t.faltan();
        let dicho = if faltan.is_empty() {
            tf!("{} · la tienes entera", Clase::Series.cuenta(t.tengo()))
        } else {
            tf!("Tienes {} de {}", t.tengo(), t.capitulos.len())
        };
        // Sin ficha no se sabe si está entera.
        let dicho = if t.capitulos.iter().any(|c| c.fecha.is_some()) || !faltan.is_empty() {
            dicho
        } else {
            Clase::Series.cuenta(t.tengo())
        };
        let (clave, numero) = (self.clave.to_owned(), t.numero);
        let cabecera = row()
            .key(format!("temporada-{}", t.numero.unwrap_or(0)))
            .role("button")
            .label(crate::idioma::dicho(format!("{titulo}: {dicho}")))
            .expanded(abierta)
            .focusable(true)
            .focus_ring(2.0, 0.0, l.tk.accent)
            .w_full()
            .min_h(l.k.text_size(30.0))
            .px(4.0)
            .gap(10.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .hover_fill(l.tk.fill[0])
            .on_press(move |s: &mut State| {
                let llave = (clave.clone(), numero);
                s.biblioteca.plegadas.insert(llave, !abierta);
            })
            .child(
                icon(&icons::DESPLEGAR, l.dibujo(11.0))
                    .color(l.tk.tinta[2])
                    .rotate(if abierta {
                        std::f32::consts::FRAC_PI_2
                    } else {
                        0.0
                    }),
            )
            .child(grupo(l, &titulo))
            .child(
                dato(l, dicho)
                    .font_features([(*b"tnum", 1)])
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            );
        let mut todo = col()
            .w_full()
            .gap(8.0)
            .child(cabecera)
            .child(self.puntos(t));
        if abierta {
            let mut lista = superficie(l).px(6.0).py(4.0);
            for (i, c) in t.capitulos.iter().take(FILAS).enumerate() {
                if i > 0 {
                    lista = lista.child(linea(l));
                }
                lista = lista.child(self.capitulo(t.numero, c));
            }
            let sobran = t.capitulos.len().saturating_sub(FILAS);
            todo = todo.child(lista.children((sobran > 0).then(|| {
                dato(l, tf!("Y {sobran} más: búscalos por su número"))
                    .px(10.0)
                    .py(8.0)
            })));
        }
        todo
    }

    /// Un punto por episodio: lleno el visto, con borde el que se tiene, apagado el que falta.
    fn puntos(&self, t: &Temporada) -> El {
        let l = self.l;
        let caben = ((self.ancho - 26.0) / (PUNTO + 5.0)).floor().max(1.0) as usize * 3;
        if t.capitulos.len() > caben {
            let parte = t.tengo() as f32 / t.capitulos.len() as f32;
            return el().pl(25.0).a11y_hidden().child(raya(
                l,
                parte,
                (self.ancho - 25.0).min(420.0),
            ));
        }
        row()
            .w_full()
            .pl(25.0)
            .gap(5.0)
            .flex_wrap()
            .a11y_hidden()
            .children(t.capitulos.iter().map(|c| {
                let punto = el().w(PUNTO).h(PUNTO).radius(PUNTO / 2.0);
                if c.falta() {
                    punto.border(1.0, l.tk.line[1])
                } else if self.visto(c) {
                    punto.fill(l.tk.accent)
                } else {
                    punto.fill(l.tk.accent.alpha(0.35))
                }
            }))
    }

    fn capitulo(&self, temporada: Option<u32>, c: &Capitulo) -> El {
        let l = self.l;
        let numero = if c.numero == c.hasta || c.de_fecha {
            c.numero.to_string()
        } else {
            format!("{}-{}", c.numero, c.hasta)
        };
        let base = row()
            .w_full()
            .min_h(l.k.text_size(38.0))
            .px(8.0)
            .gap(12.0)
            .items_center()
            .radius(l.tk.r_ctl);
        let cifra = |n: String, tinta| {
            text(n)
                .font(l.k.ty.ui)
                .font_features([(*b"tnum", 1)])
                .color(tinta)
                .w(l.k.text_size(34.0))
                .align(Align::End)
        };
        let dia = c.fecha.as_deref().map(dia_dicho);
        if c.falta() {
            let buscada = match temporada {
                Some(t) => format!("{} S{t:02}E{:02}", self.nombre, c.numero),
                None => format!("{} {}", self.nombre, c.numero),
            };
            let fila = base
                .key(format!("falta-{}-{}", temporada.unwrap_or(0), c.numero))
                .child(cifra(numero.clone(), l.tk.tinta[2]))
                .child(
                    dato(
                        l,
                        dia.map_or(t!("No lo tienes").to_owned(), |d| {
                            tf!("No lo tienes · se emitió el {d}")
                        }),
                    )
                    .max_lines(0)
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(
                    Button::new(t!("Buscar"))
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut State| crate::runtime::buscar_texto(s, &buscada))
                        .build(&l.k)
                        .label(crate::idioma::dicho(match temporada {
                            Some(t) => tf!("Buscar el episodio {numero} de la temporada {t}"),
                            None => tf!("Buscar el episodio {numero}"),
                        }))
                        .key(format!("buscar-{}-{}", temporada.unwrap_or(0), c.numero)),
                );
            return self.con_porques(fila, temporada, c, false);
        }
        let b = &self.s.biblioteca;
        let id = c.ids[0];
        let Some(f) = b.ficha(id) else { return base };
        let clave = format!("e:{id}");
        let i = b.entradas.iter().position(|e| e.clave == clave);
        let visto = self.visto(c);
        let titulo = titulo_del_episodio(f);
        // La persona no quiere leer el de lo que no ha visto.
        let (titulo, tapado) = if self.s.preferencias.tapar_titulos && !visto {
            (None, titulo)
        } else {
            (titulo, None)
        };
        let nombre = titulo.unwrap_or_else(|| tf!("Episodio {numero}"));
        let mut detras = f.l.como.clone();
        if c.ids.len() > 1 {
            detras.push(tf!("{} copias", c.ids.len()));
        }
        detras.push(formato::tamano(f.e.tamano));
        if f.de_servidor() {
            detras.extend(crate::servidores::nombre_de(self.s, &f.e.ruta).map(str::to_owned));
        }
        let mal = pega(self.s, self.filas, f);
        // Lo que se lee es lo que se ve: si algo va mal, va en lugar de cómo es la copia.
        let dicho = mal
            .as_ref()
            .map_or_else(|| detras.join(", "), |(_, d)| d.clone());
        let elegida = b.elegidas.contains(&clave);
        let mut fila = base
            .key(clave.clone())
            .role("option")
            .label(crate::idioma::dicho(format!(
                "{numero} {nombre}, {}{}{}",
                // Hay un episodio 1 por temporada.
                temporada.map_or_else(String::new, |t| tf!("temporada {t}, ")),
                dicho,
                if visto { t!(", visto") } else { "" }
            )))
            .a11y_selected(elegida)
            .hover_fill(l.tk.fill[1])
            .hover_group()
            .child(cifra(numero, l.tk.tinta[1]))
            .child({
                let dicho = |t: String| {
                    text(t)
                        .font(l.k.ty.ui)
                        .color(if visto { l.tk.tinta[1] } else { l.tk.tinta[0] })
                        .truncate()
                };
                crate::vista::entera::hasta_senalarlo(dicho(nombre), tapado.map(dicho))
            });
        if elegida {
            fila = fila.fill(super::suave(l));
        }
        if let Some((icono, dicho)) = mal {
            fila = fila
                .child(icon(icono, l.dibujo(14.0)).color(l.tk.warn))
                .child(dato(l, dicho));
        } else if self.ancho >= 460.0 {
            fila = fila.child(dato(l, detras.join(" · ")).font_features([(*b"tnum", 1)]));
        }
        let suyos = c.ids.clone();
        fila = fila.child(
            row()
                .key(format!("visto-{id}"))
                .role("button")
                .label(crate::idioma::dicho(format!(
                    "{}: {}",
                    if visto {
                        t!("Marcar como no visto")
                    } else {
                        t!("Marcar como visto")
                    },
                    f.l.titulo
                )))
                .help(crate::idioma::dicho(if visto {
                    t!("Marcar como no visto")
                } else {
                    t!("Marcar como visto")
                }))
                .focusable(true)
                .focus_ring(2.0, 0.0, l.tk.accent)
                .w(l.k.text_size(26.0))
                .h(l.k.text_size(26.0))
                .center()
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[1])
                .on_press(move |s: &mut State| crate::vistos::marcar(s, &suyos, !visto))
                .child(if visto {
                    icon(&icons::HECHO, l.dibujo(15.0)).color(l.tk.accent)
                } else {
                    el().w(12.0).h(12.0).radius(6.0).border(1.5, l.tk.tinta[2])
                }),
        );
        let fila = match i {
            Some(i) => {
                b.dibujadas.borrow_mut().push(i);
                let fila = con_gestos(fila, i, &clave, false);
                super::con_la_ola(self.s, l, fila, &c.ids, None)
            }
            None => fila,
        };
        // De lo que ya se tiene solo se cuenta al elegirlo: en una temporada entera sería una línea por episodio.
        if elegida {
            self.con_porques(fila, temporada, c, true)
        } else {
            fila
        }
    }

    /// El episodio y, plegado debajo, por qué no se eligieron las demás copias que había.
    fn con_porques(&self, fila: El, temporada: Option<u32>, c: &Capitulo, tiene: bool) -> El {
        let suyas = temporada.and_then(|t| self.porques.get(&(t, c.numero)));
        let clave = format!("{}-{}-{}", self.clave, temporada.unwrap_or(0), c.numero);
        let porque = suyas.and_then(|v| no_elegidas(self.s, self.l, clave, v, tiene));
        match porque {
            Some(porque) => col()
                .w_full()
                .child(fila)
                // A la altura del nombre, detrás del número.
                .child(porque.pl(self.l.k.text_size(34.0) + 14.0)),
            None => fila,
        }
    }
}

/// «The Janitors Boy», de «Silo (2023) - S01E05 - The Janitors Boy»: lo que va detrás del número y no es una etiqueta.
fn titulo_del_episodio(f: &biblioteca::Ficha) -> Option<String> {
    let tallo = f.e.ruta.file_stem()?.to_str()?;
    let (_, detras) = tallo.rsplit_once(" - ")?;
    let limpio = detras.split(['[', '(']).next()?.trim();
    let dice = limpio.chars().filter(|c| c.is_alphabetic()).count() > 2;
    let otro = undaload_sources::archivo::leer(&f.e.ruta)
        .is_some_and(|o| undaload_sources::publicacion::nombre_llano(limpio).join(" ") == o.llano);
    (dice && !otro && !limpio.contains('.')).then(|| limpio.to_owned())
}

/// «Serie de televisión · 2023 · 8,1 sobre 10». Los géneros y quien la dirige van debajo, donde se pulsan.
fn lo_que_es(d: &Detalle) -> String {
    let mut partes = vec![d.que_es.clone()];
    if let Some(a) = d.año.map(|a| a.to_string()) {
        if !d.que_es.contains(&a) {
            partes.push(a);
        } else if !d.direccion.is_empty() {
            // «Película de 1927 dirigida por Fritz Lang»: que es película y de quién ya se lee al lado.
            partes = vec![a];
        }
    }
    if let Some(m) = d.minutos {
        partes.push(formato::duracion(u64::from(m) * 60));
    }
    if let Some(n) = d.nota {
        partes.push(formato::sobre_diez(n));
    }
    partes.retain(|p| !p.is_empty());
    partes.join(" · ")
}

/// «2026-03-14» dicho: «14 mar 2026».
pub(super) fn dia_dicho(fecha: &str) -> String {
    const MESES: [&str; 12] = [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
    ];
    let mut p = fecha.split('-').filter_map(|x| x.parse::<usize>().ok());
    match (p.next(), p.next(), p.next()) {
        (Some(a), Some(m @ 1..=12), Some(d)) if undaload_idioma::en_espanol() => {
            format!("{d} {} {a}", MESES[m - 1])
        }
        (Some(a), Some(m @ 1..=12), Some(d)) => undaload_idioma::fecha(a as i64, m, d as i64),
        _ => fecha.to_owned(),
    }
}

/// De quién es lo que se lee: la licencia pide nombrarlo y enlazarlo.
pub(super) fn fuentes(l: &Lienzo, d: &Detalle) -> Option<El> {
    if d.fuentes.is_empty() {
        return None;
    }
    let enlaces = d.fuentes.iter().enumerate().map(|(i, f)| {
        let leido = que_se_ha_leido(f);
        if f.url.is_empty() {
            let suya = dato(l, f.nombre.clone());
            return match leido {
                Some(dicho) => suya.help(crate::idioma::dicho(dicho)),
                None => suya,
            };
        }
        let url = f.url.clone();
        let abrir = tf!("Abrir su página en {}", f.nombre);
        let boton = Button::new(crate::idioma::dicho(f.nombre.clone()))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                crate::navegador::puente::abrir_web(s, &url, tx);
            })
            .build(&l.k)
            .label(crate::idioma::dicho(match &leido {
                Some(dicho) => format!("{abrir}. {dicho}"),
                None => abrir,
            }))
            .key(format!("fuente-obra-{i}"));
        match leido {
            Some(dicho) => boton.help(crate::idioma::dicho(dicho)),
            None => boton,
        }
    });
    Some(de_que_nombres(l, t!("Datos de"), enlaces).key("fuentes-obra"))
}

/// «De qué va, género. Leído el 25 dic 2026»: al dejar el puntero sobre la fuente, y con VoiceOver. De lo que se guardó antes
/// de apuntarlo no se dice nada.
fn que_se_ha_leido(f: &Fuente) -> Option<String> {
    let datos: Vec<&str> = f
        .que
        .iter()
        .map(|d| match d {
            Dato::Fecha => t!("Fecha"),
            Dato::DeQueVa => t!("De qué va"),
            Dato::Genero => t!("Género"),
            Dato::Direccion => t!("Quién la dirige"),
            Dato::Reparto => t!("Quién sale"),
            Dato::Duracion => t!("Duración"),
            Dato::Nota => t!("Nota"),
            Dato::Episodios => t!("Episodios"),
            Dato::Idioma => t!("Idioma original"),
            Dato::Saga => t!("Saga"),
            Dato::Autoria => t!("Quién la ha hecho"),
            Dato::Editor => t!("Quién la publica"),
            Dato::Plataformas => t!("Dónde funciona"),
            Dato::Licencia => t!("Licencia"),
        })
        .collect();
    let datos = datos.join(", ");
    match (datos.is_empty(), f.cuando) {
        (true, _) => None,
        (_, 0) => Some(datos),
        (_, cuando) => Some(tf!("{datos}. Leído el {}", formato::fecha(cuando))),
    }
}

/// «Con», y los nombres que se pulsan en su columna: todos los renglones empiezan en el mismo sitio.
pub(super) fn de_que_nombres(l: &Lienzo, que: &str, nombres: impl IntoIterator<Item = El>) -> El {
    // El texto de un botón va metido 12: así empieza donde la columna.
    const DENTRO: f32 = 12.0;
    row()
        .w_full()
        .gap(8.0)
        .items_start()
        .child(
            dato(l, que.to_owned())
                .min_w(l.k.text_size(60.0))
                .shrink_by(0.0)
                .mt(l.k.text_size(2.0)),
        )
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .ml(-DENTRO)
                .items_center()
                .flex_wrap()
                .children(nombres),
        )
}

/// Lo averiguado de una película, para su ficha.
pub(super) fn de_que_va(s: &State, l: &Lienzo, e: &Entrada) -> Option<El> {
    let b = &s.biblioteca;
    let o = b.ficha(e.ids[0])?.obra.as_ref()?;
    let d = b.saber.detalle(&o.clave)?;
    let mut todo = col()
        .key("de-que-va")
        .w_full()
        .gap(4.0)
        .child(dato(l, lo_que_es(d)).max_lines(0).pb(4.0));
    if !d.sinopsis.is_empty() {
        todo = todo.child(
            text(formato::juntas(&d.sinopsis))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[0])
                .selectable(true)
                .wrap()
                .max_lines(12)
                .pb(6.0),
        );
    }
    let de: Vec<&str> = d.direccion.iter().map(String::as_str).collect();
    let salen: Vec<&str> = d
        .reparto
        .iter()
        .take(6)
        .map(|q| q.nombre.as_str())
        .collect();
    todo = todo
        .children(personas(l, t!("De"), &de))
        .children(personas(l, t!("Con"), &salen))
        .children(como_esta(l, d));
    Some(todo.children(fuentes(l, d)))
}

/// Quién la hace o quién sale: al pulsar un nombre, lo demás suyo que se tiene.
fn personas(l: &Lienzo, como: &str, nombres: &[&str]) -> Option<El> {
    if nombres.is_empty() {
        return None;
    }
    let botones = nombres.iter().enumerate().map(|(i, n)| {
        let suyo = (*n).to_owned();
        Button::new(crate::idioma::dicho(suyo.clone()))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State| biblioteca::de_una_persona(s, &suyo))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Ver lo que tienes de {n}")))
            .key(format!("persona-{como}-{i}"))
    });
    Some(de_que_nombres(l, como, botones))
}

/// Otras como esta: las que se tienen de cada uno de sus géneros.
fn como_esta(l: &Lienzo, d: &Detalle) -> Option<El> {
    if d.generos.is_empty() {
        return None;
    }
    let botones = d.generos.iter().take(4).enumerate().map(|(i, g)| {
        let suyo = g.clone();
        let dicho = undaload_idioma::rotulo(g);
        Button::new(crate::idioma::dicho(dicho.clone()))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State| biblioteca::del_genero(s, &suyo))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Ver otras de {}",
                formato::minuscula(&dicho)
            )))
            .key(format!("genero-{i}"))
    });
    Some(de_que_nombres(l, t!("Género"), botones))
}

/// Las estrellas: se pulsa la que sea, y otra vez para quitarlas.
pub(super) fn estrellas(s: &State, l: &Lienzo, e: &Entrada) -> Option<El> {
    let b = &s.biblioteca;
    let f = b.ficha(e.ids[0])?;
    let puestas = corregir::estrellas_de(s, f).unwrap_or(0);
    Some(
        row()
            .key("estrellas")
            .role("group")
            .label(crate::idioma::dicho(match puestas {
                0 => t!("Sin estrellas").to_owned(),
                1 => t!("1 estrella").to_owned(),
                n => tf!("{n} estrellas"),
            }))
            .gap(0.0)
            .items_center()
            .children((1..=5_u8).map(|n| {
                let ids = e.ids.clone();
                let (dibujo, tinta) = if n <= puestas {
                    (&icons::lleno::ESTRELLA, l.tk.accent)
                } else {
                    (&icons::ESTRELLA, l.tk.tinta[2])
                };
                row()
                    .key(format!("estrella-{n}"))
                    .role("button")
                    .label(crate::idioma::dicho(if n == 1 {
                        t!("Poner 1 estrella").to_owned()
                    } else {
                        tf!("Poner {n} estrellas")
                    }))
                    .focusable(true)
                    .focus_ring(2.0, 0.0, l.tk.accent)
                    .w(l.k.text_size(26.0))
                    .h(l.k.text_size(26.0))
                    .center()
                    .radius(l.tk.r_ctl)
                    .hover_fill(l.tk.fill[1])
                    .press_scale(0.94)
                    .on_press(move |s: &mut State| corregir::puntuar(s, &ids, n))
                    .child(icon(dibujo, l.dibujo(17.0)).color(tinta))
            })),
    )
}

fn escribiendo(
    s: &mut State,
    cual: fn(&mut Correccion) -> &mut rune::TextEdit,
) -> &mut rune::TextEdit {
    match &mut s.dialogo {
        Some(Dialogo::Biblioteca(acciones::Cuadro::Obra(c))) => cual(c),
        _ => &mut s.biblioteca.buscar,
    }
}

/// «No es esta»: se escribe o se elige, y nada más.
pub(super) fn corregir(s: &State, l: &Lienzo, c: &Correccion) -> Partes {
    let campo = |clave: &'static str,
                 nombre: &'static str,
                 texto: &rune::TextEdit,
                 ancho: Option<f32>,
                 cual: fn(&mut Correccion) -> &mut rune::TextEdit| {
        let campo = TextInput::new(texto)
            .plain()
            .label(crate::idioma::dicho(nombre))
            .placeholder(ayuda(nombre))
            .width(None)
            .on_edit(move |s: &mut State| escribiendo(s, cual))
            .on_submit(|s: &mut State, _: &mut Tx| corregir::buscar(s))
            .build(&l.k)
            .key(clave);
        let campo = crate::vista::dialogos::hueco(l, campo);
        match ancho {
            Some(ancho) => campo.w(l.k.text_size(ancho)),
            None => campo,
        }
    };
    let que = SegmentedControl::new(&[t!("Serie"), t!("Película")], Some(usize::from(!c.serie)))
        .label(t!("Qué es"))
        .on_pick(|s: &mut State, i, _: &mut Tx| corregir::cambiar_que(s, i == 0))
        .build(&l.k)
        .key("obra-que");
    let mut linea_corta = row()
        .w_full()
        .gap(8.0)
        // Lo que se escribe lleva encima qué es: «2x1» solo no dice nada.
        .items_end()
        .flex_wrap()
        .child(que);
    if !c.serie {
        let año = campo("obra-ano", t!("Año"), &c.año, Some(90.0), |c| &mut c.año);
        linea_corta = linea_corta.child(con_su_nombre(l, t!("Año"), año));
    } else if let Some(p) = &c.parte {
        let parte = campo("obra-parte", t!("Episodio: 1x03"), p, Some(150.0), |c| {
            c.parte.get_or_insert_with(|| rune::TextEdit::new(""))
        });
        linea_corta = linea_corta.child(con_su_nombre(l, t!("Temporada y capítulo"), parte));
    }
    let buscar = Button::new(t!("Buscar"))
        .icon(&icons::LUPA)
        .on_press(corregir::buscar_otra_vez)
        .build(&l.k)
        .key("obra-buscar");
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(el().grow(1.0).min_w(0.0).child(campo(
                    "obra-titulo",
                    t!("Título"),
                    &c.titulo,
                    None,
                    |c| &mut c.titulo,
                )))
                .child(buscar),
        )
        .child(linea_corta)
        .child(halladas(s, l, c))
        .child(
            Button::new(t!("No es una serie ni una película"))
                .variant(ButtonVariant::Ghost)
                .on_press(corregir::no_es_ninguna)
                .build(&l.k)
                .key("obra-ninguna"),
        );
    let guardar = Button::new(t!("Usar lo escrito"))
        .skin(principal(&l.k, &l.tk))
        .on_press(corregir::guardar)
        .build(&l.k)
        .key("aceptar-biblioteca");
    (
        t!("¿Qué es?"),
        t!("Elige la buena o escríbela. Tus archivos no se tocan, y se puede deshacer."),
        cuerpo,
        botones(l, guardar),
    )
}

/// Un campo con su nombre encima.
fn con_su_nombre(l: &Lienzo, nombre: &'static str, campo: El) -> El {
    col()
        .gap(4.0)
        .child(dato(l, nombre).a11y_hidden())
        .child(campo)
}

/// Entre las que se elige.
fn halladas(s: &State, l: &Lienzo, c: &Correccion) -> El {
    let caja = col()
        .key("halladas")
        .w_full()
        .min_h(l.k.text_size(96.0))
        .gap(2.0);
    if !s.preferencias.fichas_de_casa {
        return caja.child(
            dato(
                l,
                t!("Con «Fichas de tu Biblioteca» puesto en Ajustes, aquí sale entre cuáles elegir."),
            )
            .max_lines(0),
        );
    }
    if c.buscado.is_none() {
        let dicho = t!("Su título no sale de este Mac hasta que pulses Buscar.");
        return caja.child(dato(l, dicho).max_lines(0));
    }
    let suyas = s
        .biblioteca
        .averiguando
        .candidatas
        .as_ref()
        .filter(|(pedido, _)| c.buscado.as_ref() == Some(pedido));
    match suyas {
        None => caja.child(
            row()
                .gap(10.0)
                .items_center()
                .child(crate::vista::marea::olita(l))
                .child(dato(l, t!("Buscando"))),
        ),
        Some((_, Err(e))) => caja
            .child(dato(l, tf!("{}. Puedes escribirla tú.", formato::mayuscula(e))).max_lines(0)),
        Some((_, Ok(v))) if v.is_empty() => caja.child(
            dato(
                l,
                t!("No hay ninguna con ese título. Prueba con el original, o usa lo escrito."),
            )
            .max_lines(0),
        ),
        Some((_, Ok(v))) => caja.children(
            v.iter()
                .take(6)
                .enumerate()
                .map(|(i, h)| una_hallada(l, i, h)),
        ),
    }
}

fn una_hallada(l: &Lienzo, i: usize, h: &Candidata) -> El {
    let suya = h.clone();
    row()
        .key(format!("hallada-{i}"))
        .role("button")
        .label(crate::idioma::dicho(tf!("Es {}, {}", h.nombre, h.dato)))
        .focusable(true)
        .focus_ring(2.0, 0.0, l.tk.accent)
        .w_full()
        .min_h(l.k.text_size(34.0))
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State| corregir::elegir(s, &suya))
        .child(
            text(h.nombre.clone())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .truncate()
                .max_w(220.0),
        )
        .child(dato(l, h.dato.clone()).truncate().grow(1.0).min_w(0.0))
}
