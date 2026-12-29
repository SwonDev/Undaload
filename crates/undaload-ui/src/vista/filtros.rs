//! Las hojas de filtros: la de cada columna, que también ordena, y la que los tiene todos. Y las fichas de lo que está
//! puesto, que se quitan de una pulsación.

use rune::{Align, El, HasPopup, Side, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, RangeHandle, RangeSlider, TextInput};
use undaload_sources::SourceKind;

use super::Lienzo;
use super::piezas::{Desliza as _, cristal, cuenta, dato, de_alto, linea};
use super::resultados;
use crate::criba::{self, Columna, Criba, Por, Tramo};
use crate::formato;
use crate::icons;
use crate::idioma::text;
use crate::state::{Busqueda, Orden, Pantalla, Respuesta, State};

const ANCHO: f32 = 300.0;
const ANCHO_DE_TODOS: f32 = 380.0;
/// Con más fuentes que estas, hay un campo para encontrarla.
const CON_CAMPO: usize = 12;
/// La clave del botón que abre la hoja de todos.
const TODOS: &str = "filtrar-todo";

/// La hoja abierta, si hay alguna.
pub(super) fn capa(s: &State, l: &Lienzo) -> Option<El> {
    let abierta = s.filtrando.as_ref()?;
    let b = s
        .busqueda
        .as_ref()
        .filter(|_| s.pantalla == Pantalla::Buscar)?;
    let l = &l.en_vidrio();
    let (ancho, nombre) = match abierta.columna {
        Some(c) => (ANCHO, nombre_de_columna(s, c)),
        None => (ANCHO_DE_TODOS, t!("Filtrar")),
    };
    // Al estrechar la ventana su columna se va: la hoja pasa al botón que las tiene todas. Ese queda a la izquierda si hay
    // columnas, y a la derecha si no las hay.
    let columna = abierta
        .columna
        .filter(|c| resultados::se_ve_la_columna(s, l, *c));
    let (ancla, lado) = match columna {
        Some(c) => (de_que_cuelga(c), Align::End),
        None if resultados::filtrar_a_la_izquierda(s, l) => (TODOS.to_owned(), Align::Start),
        None => (TODOS.to_owned(), Align::End),
    };
    let ancho = l.k.text_size(ancho).min(l.ancho - 20.0);
    let mut cuerpo = col()
        .key("cuerpo-filtros")
        .w_full()
        .shrink()
        .min_h(0.0)
        .px(8.0)
        .gap(2.0)
        .deslizar(l);
    let por: &[Por] = match abierta.columna {
        Some(c) => {
            cuerpo = cuerpo.child(sentidos(s, l, c));
            c.por()
        }
        None => &Por::TODOS,
    };
    let hay: Vec<(Por, El)> = por
        .iter()
        .filter_map(|p| Some((*p, apartado(s, l, b, *p)?)))
        .collect();
    let varios = abierta.columna.is_none() || hay.len() > 1;
    for (i, (p, apartado)) in hay.into_iter().enumerate() {
        let detras_de_algo = i > 0 || abierta.columna.is_some();
        cuerpo = cuerpo
            .children(detras_de_algo.then(|| linea(l).my(6.0)))
            .children(varios.then(|| rotulo(l, nombre_de(s, p))))
            .child(apartado);
    }
    let puestos = por.iter().any(|p| b.criba.lleva(*p));
    let pie = row()
        .w_full()
        .px(16.0)
        .pt(8.0)
        .gap(8.0)
        .items_center()
        .child(
            dato(l, s.cuantos_quedan())
                .key("quedan")
                .grow(1.0)
                .min_w(0.0),
        )
        .children(puestos.then(|| {
            let suyos = por.to_vec();
            Button::new(if suyos.len() == 1 {
                t!("Quitar el filtro")
            } else {
                t!("Quitar filtros")
            })
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                for p in &suyos {
                    s.cribar(*p, |c| c.quitar(*p));
                }
                tx.instant();
            })
            .build(&l.k)
            .key("quitar-de-la-hoja")
        }))
        .child(
            Button::new(t!("Listo"))
                .control_size(ControlSize::Small)
                .on_press(|s: &mut State| s.filtrando = None)
                .build(&l.k)
                .key("cerrar-filtros"),
        );
    Some(
        cristal(l, col().w(ancho).py(12.0))
            .key("panel-filtros")
            .role("dialog")
            .label(crate::idioma::dicho(match abierta.columna {
                Some(_) => tf!("Ordenar y filtrar por {}", nombre.to_lowercase()),
                None => nombre.to_owned(),
            }))
            .anchored_fit(ancla, Side::Bottom, lado, 6.0)
            .modal(true, |s: &mut State| s.filtrando = None)
            .child(cuerpo)
            .child(pie),
    )
}

/// Cómo se llama la columna en la cabecera.
pub(super) fn nombre_de_columna(s: &State, c: Columna) -> &'static str {
    match c {
        Columna::Calidad => t!("Calidad e idioma"),
        Columna::Fuente => t!("Fuente"),
        Columna::Gente => gente(s),
        Columna::Tamano => t!("Tamaño"),
        Columna::Fecha => t!("Fecha"),
    }
}

/// Los proyectos no se comparten: se cuentan sus estrellas, y con torrents en medio valen las dos.
fn gente(s: &State) -> &'static str {
    if s.resultados.iter().any(|r| r.proyecto.is_some()) {
        t!("Populares")
    } else {
        t!("Más compartidos")
    }
}

fn nombre_de(s: &State, por: Por) -> &'static str {
    match por {
        Por::Fuente => t!("Fuente"),
        Por::Calidad => t!("Calidad"),
        Por::Idioma => t!("Idioma"),
        Por::Formato => t!("Formato"),
        Por::Gente => gente(s),
        Por::Tamano => t!("Tamaño"),
        Por::Fecha => t!("Fecha"),
        Por::Licencia => t!("Licencia"),
    }
}

fn rotulo(l: &Lienzo, nombre: &'static str) -> El {
    text(nombre)
        .role("heading")
        .font(l.k.ty.text_small_medium)
        .color(l.tk.tinta[1])
        .px(8.0)
        .pt(4.0)
        .pb(2.0)
}

/// En qué orden, en los dos sentidos de esa columna.
fn sentidos(s: &State, l: &Lienzo, c: Columna) -> El {
    let nombres = match c {
        Columna::Calidad => [t!("La mejor primero"), t!("La peor primero")],
        Columna::Fuente => [t!("La que tiene lo mejor, primero"), t!("Por su nombre")],
        Columna::Gente | Columna::Tamano => [t!("De más a menos"), t!("De menos a más")],
        Columna::Fecha => [t!("Lo más nuevo primero"), t!("Lo más antiguo primero")],
    };
    let ordenes = [c.orden(), c.orden().al_reves()];
    col()
        .key("sentidos")
        .role("radiogroup")
        .label(t!("Orden"))
        .w_full()
        .children(ordenes.into_iter().zip(nombres).map(|(orden, nombre)| {
            Opcion {
                clave: format!("orden-{}", orden.id()),
                nombre: nombre.to_owned(),
                cuantos: None,
                puesta: s.orden == orden,
                una_sola: true,
                apartado: None,
            }
            .ver(l, move |s: &mut State, tx: &mut Tx| {
                resultados::poner_orden(s, orden, tx);
            })
        }))
}

/// Una opción de una lista: con una casilla si se pueden marcar varias, o con una marca si es una sola.
struct Opcion {
    clave: String,
    nombre: String,
    /// Cuántos quedarían; nada si no hay qué contar.
    cuantos: Option<usize>,
    puesta: bool,
    una_sola: bool,
    /// De qué es, si el nombre se repite en otro apartado: «Sin decirlo» lo tienen varios.
    apartado: Option<&'static str>,
}

impl Opcion {
    fn ver(self, l: &Lienzo, al_pulsar: impl Fn(&mut State, &mut Tx) + 'static) -> El {
        let cifra = self.cuantos.map(|n| cuenta(l, n));
        self.sin_cifra(l, al_pulsar).children(cifra)
    }

    /// Lo mismo, y la cifra la pone quien la enseña. Quien lo oye la oye igual.
    fn sin_cifra(self, l: &Lienzo, al_pulsar: impl Fn(&mut State, &mut Tx) + 'static) -> El {
        let lado = l.dibujo(15.0);
        let vacia = self.cuantos == Some(0) && !self.puesta;
        let marca = if self.una_sola {
            el().w(lado).h(lado).children(
                self.puesta
                    .then(|| rune::icon(&icons::HECHO, lado).color(l.tk.accent)),
            )
        } else {
            let casilla = el()
                .w(lado)
                .h(lado)
                .items_center()
                .justify_center()
                .radius(4.0);
            if self.puesta {
                casilla.fill(l.tk.accent_fill).child(
                    rune::icon(&icons::HECHO, l.dibujo(11.0))
                        .color(rune::Color::srgb_u8(255, 255, 255)),
                )
            } else {
                casilla.border(1.0, l.tk.tinta[2])
            }
        };
        let dicho = match self.cuantos {
            Some(n) => format!("{}, {}", self.nombre, formato::cantidad(n as u64)),
            None => self.nombre.clone(),
        };
        let dicho = match self.apartado {
            Some(de) => format!("{dicho}, {de}"),
            None => dicho,
        };
        row()
            .key(self.clave)
            .role(if self.una_sola { "radio" } else { "checkbox" })
            .label(crate::idioma::dicho(dicho))
            .checked(self.puesta)
            .w_full()
            .min_h(l.k.text_size(28.0))
            .px(8.0)
            .gap(8.0)
            .items_center()
            .radius(l.tk.r_chip)
            .hover_fill(l.tk.fill[1])
            .on_press(al_pulsar)
            .child(marca)
            .child(
                text(self.nombre)
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[if vacia { 2 } else { 0 }])
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
    }
}

/// Cambia un filtro y enseña el principio de lo que queda.
fn cambiar(por: Por, cambio: impl Fn(&mut Criba) + 'static) -> impl Fn(&mut State, &mut Tx) {
    move |s, tx| {
        s.cribar(por, |c| cambio(c));
        tx.instant();
    }
}

/// Con qué se puede filtrar por eso en esta búsqueda; nada si todos dicen lo mismo y no hay qué quitar.
fn apartado(s: &State, l: &Lienzo, b: &Busqueda, por: Por) -> Option<El> {
    let (f, c) = (&s.facetas, &b.criba);
    let grupo = || {
        col()
            .key(format!("por-{}", por.id()))
            .role("group")
            .label(crate::idioma::dicho(nombre_de(s, por)))
            .w_full()
    };
    let casilla = |clave: String, nombre: String, cuantos: usize, puesta: bool| Opcion {
        clave: format!("{}-{clave}", por.id()),
        nombre,
        cuantos: Some(cuantos),
        puesta,
        una_sola: false,
        apartado: Some(nombre_de(s, por)),
    };
    let sin_decirlo = |cuantos: usize, puesta: bool, cambio: fn(&mut Criba)| {
        (cuantos > 0 || puesta).then(|| {
            casilla(
                "sin-decir".to_owned(),
                t!("Sin decirlo").to_owned(),
                cuantos,
                puesta,
            )
            .ver(l, cambiar(por, cambio))
        })
    };
    let hay_que_elegir = |opciones: usize| opciones > 1 || c.lleva(por);
    match por {
        Por::Fuente => hay_que_elegir(f.fuentes.len()).then(|| fuentes(s, l, b)),
        Por::Calidad => hay_que_elegir(f.calidades.len()).then(|| {
            grupo().children(f.calidades.iter().map(|(suya, n)| {
                let suya = *suya;
                let nombre = criba::nombre_de_calidad(suya).to_owned();
                let clave = suya.map_or("sin-decir".to_owned(), |q| format!("{q:?}"));
                casilla(clave, nombre, *n, c.calidades.contains(&suya))
                    .ver(l, cambiar(por, move |c| c.alternar_calidad(suya)))
            }))
        }),
        Por::Idioma => hay_que_elegir(f.idiomas.len()).then(|| {
            grupo().children(f.idiomas.iter().map(|(suyo, n)| {
                let suyo = *suyo;
                let nombre = criba::nombre_de_idioma(suyo).to_owned();
                casilla(suyo.id().to_owned(), nombre, *n, c.idiomas.contains(&suyo))
                    .ver(l, cambiar(por, move |c| c.alternar_idioma(suyo)))
            }))
        }),
        Por::Formato => hay_que_elegir(f.formatos.len()).then(|| {
            grupo().children(f.formatos.iter().map(|(suyo, n)| {
                let nombre = criba::nombre_de_formato(suyo.as_deref());
                let clave = suyo.clone().unwrap_or_else(|| "sin-decir".to_owned());
                let puesta = c.formatos.contains(suyo);
                let suyo = suyo.clone();
                casilla(clave, nombre, *n, puesta)
                    .ver(l, cambiar(por, move |c| c.alternar_formato(suyo.clone())))
            }))
        }),
        Por::Gente => hay_que_elegir(f.gente.len()).then(|| {
            let puesto = c.gente.desde;
            grupo()
                .children(f.gente.iter().map(|(n, cuantos)| {
                    let n = *n;
                    let suya = puesto == Some(n);
                    Opcion {
                        clave: format!("gente-{n}"),
                        nombre: tf!("{} o más", formato::cantidad(n)),
                        cuantos: Some(*cuantos),
                        puesta: suya,
                        una_sola: true,
                        apartado: None,
                    }
                    .ver(
                        l,
                        cambiar(por, move |c| {
                            c.gente.hasta = None;
                            c.gente.desde = (!suya).then_some(n);
                        }),
                    )
                }))
                .children(sin_decirlo(f.sin_gente, c.gente.sin_decir, |c| {
                    c.gente.sin_decir = !c.gente.sin_decir;
                }))
                .children(directas(s).then(|| {
                    dato(l, t!("Lo que se descarga de una web no depende de cuánta gente lo comparta: sale siempre."))
                        .max_lines(0)
                        .px(8.0)
                        .py(4.0)
                }))
        }),
        Por::Tamano => {
            let limites = f.tamanos.filter(|(min, max)| max > min);
            (limites.is_some() || c.lleva(por)).then(|| {
                grupo()
                    .children(limites.map(|limites| tamano(l, c.tamano, limites)))
                    .children(sin_decirlo(f.sin_tamano, c.tamano.sin_decir, |c| {
                        c.tamano.sin_decir = !c.tamano.sin_decir;
                    }))
            })
        }
        Por::Fecha => (!f.plazos.is_empty() || c.lleva(por)).then(|| {
            grupo()
                .children(f.plazos.iter().map(|(plazo, cuantos)| {
                    let plazo = *plazo;
                    let suyo = c.plazo == Some(plazo);
                    Opcion {
                        clave: format!("fecha-{plazo:?}"),
                        nombre: plazo.nombre().to_owned(),
                        cuantos: Some(*cuantos),
                        puesta: suyo,
                        una_sola: true,
                        apartado: None,
                    }
                    .ver(
                        l,
                        cambiar(por, move |c| c.plazo = (!suyo).then_some(plazo)),
                    )
                }))
                .children(sin_decirlo(f.sin_fecha, c.sin_fecha, |c| {
                    c.sin_fecha = !c.sin_fecha;
                }))
        }),
        Por::Licencia => (f.con_licencia > 0 || c.con_licencia).then(|| {
            grupo().child(
                casilla(
                    "conocida".to_owned(),
                    t!("Con licencia").to_owned(),
                    f.con_licencia,
                    c.con_licencia,
                )
                .ver(l, cambiar(por, |c| c.con_licencia = !c.con_licencia))
                .help(t!(
                    "Solo con licencia conocida: esconde lo que no la declara"
                )),
            )
        }),
    }
}

fn directas(s: &State) -> bool {
    s.resultados.iter().any(|r| {
        r.hit.seeders.is_none() && r.proyecto.is_none() && r.hit.descarga_directa.is_some()
    })
}

/// Las fuentes con algo, y aparte las que no han contestado.
fn fuentes(s: &State, l: &Lienzo, b: &Busqueda) -> El {
    let hay = &s.facetas.fuentes;
    let campo = s.filtrando.as_ref().filter(|_| hay.len() > CON_CAMPO);
    let buscado = campo.map_or_else(String::new, |f| formato::llano(f.buscar.text.trim()));
    let casa = |f: SourceKind| buscado.is_empty() || formato::llano(f.label()).contains(&buscado);
    let mut lista = col()
        .key("por-fuente")
        .role("group")
        .label(t!("Fuente"))
        .w_full()
        .children(
            campo
                .map(|f| {
                    TextInput::new(&f.buscar)
                        .label(t!("Buscar una fuente"))
                        .placeholder(super::piezas::ayuda(t!("Buscar una fuente")))
                        .width(None)
                        .on_edit(|s: &mut State| {
                            // La hoja que lo enseña está abierta: el de recambio no llega a usarse.
                            &mut s
                                .filtrando
                                .get_or_insert_with(criba::Filtrando::default)
                                .buscar
                        })
                        .build(&l.k)
                        .key("buscar-fuente")
                })
                .map(|campo| {
                    row()
                        .key("campo-de-fuentes")
                        .w_full()
                        .px(8.0)
                        .pb(4.0)
                        .child(campo.grow(1.0).min_w(0.0))
                }),
        );
    if buscado.is_empty() {
        let todas = Opcion {
            clave: "elegir-todas".to_owned(),
            nombre: t!("Todas").to_owned(),
            cuantos: None,
            puesta: !b.criba.lleva(Por::Fuente),
            una_sola: true,
            apartado: None,
        };
        lista = lista.child(todas.ver(l, cambiar(Por::Fuente, |c| c.quitar(Por::Fuente))));
    }
    let mut ninguna = true;
    for (fuente, cuantos) in hay.iter().filter(|(f, _)| casa(*f)) {
        ninguna = false;
        lista = lista.child(una_fuente(l, &b.criba, *fuente, *cuantos));
    }
    if ninguna {
        lista = lista.child(
            dato(l, t!("Ninguna fuente se llama así"))
                .key("ninguna-fuente")
                .px(8.0)
                .py(6.0),
        );
    }
    let calladas: Vec<(SourceKind, &'static str)> = b
        .fuentes
        .iter()
        .filter_map(|(f, r)| match r {
            Respuesta::Esperando => Some((*f, t!("aún no ha contestado"))),
            Respuesta::Fallo(_) => Some((*f, t!("no ha respondido"))),
            Respuesta::Lista(_) => None,
        })
        .filter(|(f, _)| casa(*f) && hay.iter().all(|(x, _)| x != f))
        .collect();
    if calladas.is_empty() {
        return lista;
    }
    lista
        .child(rotulo(l, t!("Sin respuesta")).key("sin-respuesta").pt(8.0))
        .children(calladas.into_iter().map(|(f, que)| {
            row()
                .key(format!("callada-{}", f.id()))
                .w_full()
                .min_h(l.k.text_size(24.0))
                .px(8.0)
                .gap(8.0)
                .items_center()
                .child(dato(l, f.nombre()).grow(1.0).min_w(0.0))
                .child(dato(l, que).shrink_by(0.0))
        }))
}

/// Su casilla y, al señalarla o llegar con el teclado, «Solo esta».
fn una_fuente(l: &Lienzo, c: &Criba, fuente: SourceKind, cuantos: usize) -> El {
    let casilla = Opcion {
        clave: format!("elegir-{}", fuente.id()),
        nombre: fuente.nombre().to_owned(),
        cuantos: Some(cuantos),
        puesta: c.fuentes.contains(&fuente),
        una_sola: false,
        apartado: None,
    };
    let sola = c.unica_fuente() == Some(fuente);
    row()
        .key(format!("fila-{}", fuente.id()))
        .w_full()
        .gap(2.0)
        .items_center()
        .hover_group()
        .child(
            casilla
                .sin_cifra(l, cambiar(Por::Fuente, move |c| c.alternar_fuente(fuente)))
                .grow(1.0)
                .min_w(0.0),
        )
        .child({
            let boton = Button::new(t!("Solo esta"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(cambiar(Por::Fuente, move |c| c.fuentes = vec![fuente]))
                .build(&l.k)
                .key(format!("solo-{}", fuente.id()))
                .label(crate::idioma::dicho(tf!(
                    "Ver solo lo de {}",
                    fuente.label()
                )))
                // Escrito en todas las filas sería ruido: sale al señalar la suya o llegar con el teclado.
                .group_opacity(0.0, if sola { 0.0 } else { 1.0 });
            if sola { boton.inert() } else { boton }
        })
        // Al borde, como en las demás hojas: «Solo esta» va por dentro.
        .child(cuenta(l, cuantos).mr(8.0))
}

/// Cuántos pasos tiene el mando del tamaño.
const PASOS: f32 = 200.0;

/// Desde y hasta, entre lo que menos y lo que más ocupa. Va por proporción: de 1 MB a 2 hay lo mismo que de 1 GB a 2.
fn tamano(l: &Lienzo, puesto: Tramo, limites: (u64, u64)) -> El {
    let (min, max) = limites;
    let base = (min.max(1) as f64, max as f64);
    let razon = (base.1 / base.0).ln();
    let a_paso = move |n: u64| ((n.max(1) as f64 / base.0).ln() / razon * f64::from(PASOS)) as f32;
    let a_bytes = move |paso: f32| (base.0 * (razon * f64::from(paso / PASOS)).exp()) as u64;
    let desde = puesto.desde.map_or(0.0, a_paso).clamp(0.0, PASOS);
    let hasta = puesto.hasta.map_or(PASOS, a_paso).clamp(desde, PASOS);
    let dichos = [
        formato::tamano(puesto.desde.unwrap_or(min)),
        formato::tamano(puesto.hasta.unwrap_or(max)),
    ];
    let cifra = |que: &str| {
        text(que.to_owned())
            .font(l.k.ty.text_small)
            .font_features([(*b"tnum", 1)])
            .color(l.tk.tinta[0])
    };
    col()
        .w_full()
        .px(8.0)
        .py(4.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(cifra(&dichos[0]))
                .child(cifra(&dichos[1])),
        )
        .child(
            RangeSlider::new("tamano-entre", desde, hasta)
                .control_size(ControlSize::Small)
                .range(0.0..=PASOS)
                .step(1.0)
                .fill()
                .label(t!("Tamaño"))
                .hide_label()
                .low_label(t!("Tamaño desde"))
                .high_label(t!("Tamaño hasta"))
                .low_value_text(dichos[0].clone())
                .high_value_text(dichos[1].clone())
                .on_change_tx(move |s: &mut State, cual, paso: f32, _, tx: &mut Tx| {
                    // En un extremo no acota: lo que llegue después más grande también entra.
                    s.cribar(Por::Tamano, |c| match cual {
                        RangeHandle::Low => c.tamano.desde = (paso > 0.0).then(|| a_bytes(paso)),
                        RangeHandle::High => c.tamano.hasta = (paso < PASOS).then(|| a_bytes(paso)),
                    });
                    tx.instant();
                })
                .build(&l.k),
        )
}

/// Lo que ocupa la punta de una cabecera. Se pulsa en más, y eso no mueve su columna.
pub(super) const PUNTA: f32 = 16.0;
const SE_PULSA: f32 = 24.0;
/// El margen que la saca de su columna sin moverla de donde se dibuja.
pub(super) const FUERA: f32 = -PUNTA - (SE_PULSA - PUNTA) / 2.0;

/// La punta de una cabecera: abre su hoja. Con algo filtrado es un embudo, y se ve.
pub(super) fn punta(s: &State, l: &Lienzo, c: Columna) -> El {
    let puesto = s
        .criba()
        .is_some_and(|criba| c.por().iter().any(|p| criba.lleva(*p)));
    let nombre = nombre_de_columna(s, c).to_lowercase();
    let abierta = s.filtrando.as_ref().is_some_and(|f| f.columna == Some(c));
    let (icono, tinta) = if puesto {
        (&icons::EMBUDO, l.tk.accent)
    } else {
        (&icons::PUNTA_ABAJO, l.tk.tinta[2])
    };
    de_alto(l, row())
        .key(c.ancla())
        .role("button")
        .has_popup(HasPopup::Dialog)
        .expanded(abierta)
        .label(crate::idioma::dicho(if puesto {
            tf!("Ordenar y filtrar por {nombre}. Hay un filtro puesto")
        } else {
            tf!("Ordenar y filtrar por {nombre}")
        }))
        .shrink_by(0.0)
        .w(SE_PULSA)
        .mx((PUNTA - SE_PULSA) / 2.0)
        .items_center()
        .justify_center()
        .radius(l.tk.r_chip)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State| s.abrir_filtros(Some(c)))
        .child(
            row()
                .key(de_que_cuelga(c))
                .w(PUNTA)
                .h_full()
                .items_center()
                .justify_center()
                .child(rune::icon(icono, 12.0).color(tinta)),
        )
}

/// De dónde cuelga la hoja de una columna: de lo que ocupa su punta, y no de lo que se pulsa, que es más ancho y la
/// correría.
fn de_que_cuelga(c: Columna) -> String {
    format!("{}-punta", c.ancla())
}

/// «Filtrar»: abre la hoja con todos.
pub(super) fn boton(s: &State, l: &Lienzo) -> El {
    let puestos = s.criba().map_or(0, |c| {
        Por::TODOS.into_iter().filter(|p| c.lleva(*p)).count()
    });
    let abierta = s.filtrando.as_ref().is_some_and(|f| f.columna.is_none());
    let nombre = t!("Filtrar");
    let boton = Button::new(nombre)
        .icon(&icons::EMBUDO)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut State| s.abrir_filtros(None));
    let (boton, dicho) = if puestos == 0 {
        (boton, nombre.to_owned())
    } else {
        let dicho = format!("{nombre} {puestos}");
        (boton.trailing(cuenta(l, puestos)), dicho)
    };
    boton
        .build(&l.k)
        .label(crate::idioma::dicho(dicho))
        .has_popup(HasPopup::Dialog)
        .expanded(abierta)
        .key(TODOS)
}

/// Una ficha por filtro puesto, que se quita al pulsarla, y «Quitar filtros».
pub(super) fn fichas(s: &State, l: &Lienzo) -> Option<El> {
    let c = s.criba().filter(|c| c.puesta())?;
    let puestos: Vec<Por> = Por::TODOS.into_iter().filter(|p| c.lleva(*p)).collect();
    let ficha = |por: Por| {
        let dicho = c.dicho(por);
        let ayuda = if por == Por::Fuente {
            let nombres: Vec<&str> = c.fuentes.iter().map(|f| f.label()).collect();
            tf!("Quitar el filtro: {}", formato::enumerar(&nombres))
        } else {
            tf!("Quitar el filtro: {dicho}")
        };
        row()
            .key(format!("filtro-{}", por.id()))
            .role("button")
            .label(crate::idioma::dicho(ayuda.clone()))
            .help(crate::idioma::dicho(ayuda))
            .shrink_by(0.0)
            .h(l.k.text_size(24.0))
            .px(8.0)
            .gap(6.0)
            .items_center()
            .radius(l.tk.r_chip)
            .fill(l.tk.fill[1])
            .hover_fill(l.tk.fill[2])
            .press_scale(0.97)
            .on_press(cambiar(por, move |c| c.quitar(por)))
            .child(
                text(dicho)
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[0])
                    .max_w(l.k.text_size(240.0))
                    .truncate(),
            )
            .child(rune::icon(&icons::QUITAR, 12.0).color(l.tk.tinta[1]))
    };
    Some(
        row()
            .key("fichas-de-filtros")
            .role("group")
            .label(t!("Filtros puestos"))
            .w_full()
            .px(12.0)
            .pb(6.0)
            .deslizar_de_lado()
            // En su fila: lo que va solo en una tira que se desliza se estira hasta llenarla.
            .child(
                row()
                    .gap(6.0)
                    .items_center()
                    .children(puestos.iter().copied().map(ficha))
                    // Con uno solo, ya lo quita su ficha.
                    .children((puestos.len() > 1).then(|| quitar_todos(l))),
            ),
    )
}

pub(super) fn quitar_todos(l: &Lienzo) -> El {
    Button::new(t!("Quitar filtros"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.quitar_criba();
            tx.instant();
        })
        .build(&l.k)
        .shrink_by(0.0)
        .key("quitar-filtros")
}

/// No queda ninguno: cuál los ha escondido, y quitarlo ahí mismo.
pub(super) fn nada_pasa(s: &State, l: &Lienzo) -> El {
    let hay = formato::cantidad(s.facetas.total as u64);
    let criba = s.criba().cloned().unwrap_or_default();
    let Some((por, vuelven)) = s.facetas.estorba else {
        return super::piezas::mensaje(
            s,
            l,
            t!("Los filtros lo esconden todo"),
            &tf!("Entre todos no dejan ver ninguno de los {hay} que han llegado."),
            Some(quitar_todos(l).key("quitar-todos-los-filtros")),
        );
    };
    let cual = criba.dicho(por);
    let sin_el = if s.facetas.total == 1 {
        t!("Sin ese filtro se ve lo único que ha llegado.").to_owned()
    } else if vuelven == s.facetas.total {
        tf!("Sin ese filtro se ven los {hay} que han llegado.")
    } else {
        tf!(
            "Es el filtro que más esconde: sin él se ven {} de los {hay} que han llegado.",
            formato::cantidad(vuelven as u64)
        )
    };
    super::piezas::mensaje(
        s,
        l,
        &tf!("Nada con «{cual}»"),
        &sin_el,
        Some(
            Button::new(crate::idioma::dicho(tf!("Quitar «{cual}»")))
                .on_press(cambiar(por, move |c| c.quitar(por)))
                .build(&l.k)
                .key("quitar-el-que-estorba"),
        ),
    )
}

/// ¿Manda el orden de esa columna, en cualquiera de sus dos sentidos?
pub(super) fn ordena_por(s: &State, orden: Orden) -> bool {
    s.orden.derecho() == orden
}
