//! Cómo se ve el visor de imágenes.

use crate::idioma::text;
use rune::{Color, Drag, El, Phase, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Slider};
use undaload_engines::taller::{Detalle, Formato, Toma};

use super::super::mandos::{self, CON_MINIS, SIN_MINIS};
use super::super::mesa::{self, Extras, Rotulos};
use super::super::{Partes, Pase, abierto_como, con, sin_despertar};
use super::{Asa, GUARDAR, Imagen, Panel, retocar};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::state::State;
use crate::vista::tira::{self, Cabida};
use crate::vista::{CABECERA, Lienzo, espera_de_visor, principal};

textos! { /// Lados mayores que se ofrecen al guardar más pequeña.
const LADOS: [(&str, Option<u32>); 4] = [
    (t!("El suyo"), None),
    ("4096", Some(4096)),
    ("2048", Some(2048)),
    ("1024", Some(1024)),
]; }
/// Lo que se agarra de una asa del recorte.
const ASA: f32 = 28.0;

pub(super) fn pintar(v: &Imagen, s: &State, l: &Lienzo, pase: &Pase) -> Partes {
    let Some(hoja) = v.mesa.hojas.get(v.va) else {
        return Partes::de(espera_de_visor(
            s,
            l,
            &icons::grande::IMAGEN,
            t!("Abriendo la imagen"),
        ));
    };
    let hay = v.cuantas();
    let nombre = |i: usize| {
        let hoja = v.mesa.hojas.get(i);
        hoja.map_or_else(String::new, |h| h.nombre.clone())
    };
    let mesa = mesa::pintar::<Imagen>(&v.mesa, l, &Extras::default(), &Rotulos::nuevos(s, &nombre));
    let mut escenario = el().w_full().h_full().child(mesa);
    if hoja.medida.is_none() && hoja.fallo.is_none() {
        escenario = escenario.child(el().absolute(0.0, 0.0).w_full().h_full().inert().child(
            espera_de_visor(s, l, &icons::grande::IMAGEN, t!("Abriendo la imagen")),
        ));
    }
    escenario = escenario
        .children(la_otra(v, l))
        .children(raya(v, l))
        .children(recorte(v, l))
        .children(v.letrero.as_ref().map(|(que, _)| mandos::letrero(l, que)));
    let mut capas = Vec::new();
    match v.panel {
        Some(Panel::Ficha) => capas.push(v.regreso.en(mandos::ficha_al_lado(
            l,
            t!("Información"),
            |s, tx| con::<Imagen>(s, tx, |v, _, _, _| v.panel = None),
            ficha(v, &l.en_vidrio(), pase),
        ))),
        Some(Panel::Guardar) => {
            let titulo = if v.recorte.is_some_and(|r| r != super::ENTERA) {
                t!("Guardar el recorte")
            } else {
                t!("Guardar una copia")
            };
            let capsula = if con_tira(v) { CON_MINIS } else { SIN_MINIS };
            let encima = capsula + if l.compacto { 2.0 } else { 12.0 };
            capas.push(v.regreso.en(mandos::panel(l, GUARDAR, titulo, encima, |l| {
                guardar(v, l, titulo)
            })));
        }
        None if v.recorte.is_some() => {
            let capsula = if con_tira(v) { CON_MINIS } else { SIN_MINIS };
            let encima = capsula + if l.compacto { 2.0 } else { 12.0 };
            let nombre = t!("Recortar y retocar");
            let panel = mandos::panel(l, retocar::CLAVE, nombre, encima, |l| retocar::panel(v, l));
            capas.push(if l.compacto {
                panel
            } else {
                panel.pin(None, None, Some(retocar::BORDE), Some(encima))
            });
        }
        None => {}
    }
    Partes {
        escenario,
        detalle: Some(detalle(v, hay, l.compacto)),
        acciones: acciones(v, s, l),
        capsula: Some(capsula(v, l)),
        abraza: !con_tira(v),
        capas,
        fijos: v.panel.is_some() || v.recorte.is_some(),
    }
}

fn con_tira(v: &Imagen) -> bool {
    v.tira && v.cuantas() > 1
}

/// «3 de 48 · 4032 × 3024 · 100 %». En estrecho no cabe entero, y lo que mide ya está en los datos.
fn detalle(v: &Imagen, hay: usize, estrecho: bool) -> String {
    let mut dicho = Vec::new();
    if hay > 1 {
        dicho.push(tf!("{} de {hay}", v.va + 1));
    }
    let hoja = &v.mesa.hojas[v.va];
    if let Some([w, h]) = hoja.medida.filter(|_| hoja.fallo.is_none()) {
        if !estrecho {
            dicho.push(format!("{w:.0} × {h:.0}"));
        }
        dicho.extend(v.mesa.tamano().map(porcentaje));
    }
    dicho.join(" · ")
}

fn porcentaje(n: f32) -> String {
    tf!("{:.0} %", n * 100.0)
}

fn acciones(v: &Imagen, s: &State, l: &Lienzo) -> Vec<El> {
    if v.solo_muestra {
        return vec![mandos::pantalla_completa(s, l)];
    }
    let informacion = mandos::boton(&icons::INFO, t!("Información e histograma (I)"))
        .pressed(v.panel == Some(Panel::Ficha))
        .on_press(|s: &mut State, tx: &mut Tx| {
            con::<Imagen>(s, tx, |v, _, _, tx| v.abrir_panel(tx, Panel::Ficha));
        })
        .build(&l.k)
        .key("informacion-imagen");
    vec![informacion, mandos::pantalla_completa(s, l)]
}

fn ir(s: &mut State, tx: &mut Tx, cual: usize, _: bool) {
    con::<Imagen>(s, tx, |v, s, pase, _| match &mut v.comparar {
        // Comparando, la tira elige con qué otra.
        Some(c) if cual != v.va => {
            c.con = cual;
            v.recolocar = true;
        }
        _ => v.ir(s, pase, cual, None),
    });
    tx.instant();
}

fn capsula(v: &Imagen, l: &Lienzo) -> El {
    let vidrio = &l.en_vidrio();
    let caja = if con_tira(v) { col().w_full() } else { col() };
    let mut caja = caja
        .gap(8.0)
        .role("toolbar")
        .label(t!("Controles de la imagen"))
        .on_background_press(|_: &mut State| {});
    if con_tira(v) {
        caja = caja.child(mandos::minis(
            &v.mesa,
            vidrio,
            v.va,
            Vec::new(),
            |i| tf!("Ver la imagen {}", i + 1),
            ir,
            |s, a_la_vista| {
                if let Some(v) = abierto_como::<Imagen>(s) {
                    v.mesa.minis_a_la_vista.set(a_la_vista);
                }
            },
        ));
    }
    caja.child(mandos_de_abajo(v, vidrio))
}

type Hacer = fn(&mut Imagen, &mut State, &mut Pase, &mut Tx);

fn mandos_de_abajo(v: &Imagen, l: &Lienzo) -> El {
    let boton = |icono, nombre: &str, clave: &'static str, puesto: bool, hacer: Hacer| {
        mandos::boton(icono, nombre)
            .pressed(puesto)
            .on_press(move |s: &mut State, tx: &mut Tx| con::<Imagen>(s, tx, hacer))
            .build(&l.k)
            .key(clave)
    };
    let tamano = |texto: &str, clave: &'static str, puesto: bool, hacer: Hacer| {
        Button::new(crate::idioma::dicho(texto))
            .variant(if puesto {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            })
            .on_press(move |s: &mut State, tx: &mut Tx| con::<Imagen>(s, tx, hacer))
            .build(&l.k)
            .font_features([(*b"tnum", 1)])
            .key(clave)
    };
    let caben = Caben::en(l, v.anima.is_some());
    let cerca = v.mesa.de_cerca();
    let al_cien = cerca && v.mesa.tamano().is_some_and(|t| (t - 1.0).abs() < 0.005);
    let varias = v.cuantas() > 1;
    let ajustar: Hacer = |v, s, _, _| v.mesa.encajar(false, s.oceano.quieto.get());
    let ajustar = if caben.con_nombre || v.solo_muestra {
        tamano(t!("Ajustar"), "ajustar-imagen", !cerca, ajustar)
    } else {
        boton(
            &icons::AJUSTAR,
            t!("Ajustar"),
            "ajustar-imagen",
            !cerca,
            ajustar,
        )
    };
    let mut fila = row()
        .gap(2.0)
        .items_center()
        .justify_center()
        .child(ajustar);
    if v.solo_muestra {
        if !l.compacto {
            fila = fila.child(tamano("100 %", "imagen-al-100", al_cien, |v, s, _, _| {
                v.mesa.a_tamano(1.0, None, s.oceano.quieto.get());
            }));
        }
        return fila.child(boton(
            &icons::GIRAR,
            t!("Girar (R)"),
            "girar-imagen",
            false,
            |v, _, _, _| v.girar(1),
        ));
    }
    if !l.compacto {
        fila = fila.child(tamano("100 %", "imagen-al-100", al_cien, |v, s, _, _| {
            v.mesa.a_tamano(1.0, None, s.oceano.quieto.get());
        }));
    }
    fila = fila.child(raya_entre(l));
    if let Some(a) = &v.anima {
        let (icono, nombre) = if a.parada {
            (&icons::SEGUIR, t!("Mover (espacio)"))
        } else {
            (&icons::PAUSAR, t!("Parar (espacio)"))
        };
        fila = fila.child(boton(
            icono,
            nombre,
            "mover-imagen",
            false,
            |v, _, _, tx| {
                v.alternar_animacion(tx);
            },
        ));
    }
    fila = fila.child(boton(
        &icons::GIRAR,
        t!("Girar (R)"),
        "girar-imagen",
        false,
        |v, _, _, _| v.girar(1),
    ));
    if !l.compacto {
        fila = fila.child(boton(
            &icons::ESPEJO,
            t!("Dar la vuelta (E)"),
            "espejo-imagen",
            v.espejo,
            |v, _, _, _| v.voltear(),
        ));
        if varias {
            fila = fila
                .child(boton(
                    &icons::COMPARAR,
                    t!("Comparar con otra (C)"),
                    "comparar-imagen",
                    v.comparar.is_some(),
                    |v, _, _, tx| v.alternar_comparar(tx),
                ))
                .child(boton(
                    &icons::PASE,
                    if v.pase.is_some() {
                        t!("Parar el pase")
                    } else {
                        t!("Pase de diapositivas")
                    },
                    "pase-imagen",
                    v.pase.is_some(),
                    |v, _, _, tx| v.alternar_pase(tx),
                ));
        }
    }
    if l.compacto {
        fila = fila.child(lo_demas(l));
    }
    let copiar = caben.copiar.then(|| {
        boton(
            &icons::COPIAR,
            t!("Copiar (⌘C)"),
            "copiar-imagen",
            false,
            |v, s, _, tx| v.copiar_al_portapapeles(s, tx),
        )
    });
    let enviar = caben.enviar.then(|| {
        mandos::boton(&icons::COMPARTIR, t!("Enviar a alguien"))
            .on_press(super::super::enviar)
            .build(&l.k)
            .key("enviar-imagen")
    });
    fila.child(boton(
        &icons::RECORTAR,
        t!("Recortar y retocar (X)"),
        "recortar-imagen",
        v.recorte.is_some(),
        |v, s, _, _| v.alternar_recorte(s),
    ))
    .child(raya_entre(l))
    .children(copiar)
    .child(boton(
        &icons::DESCARGA,
        t!("Guardar una copia (S)"),
        "abrir-guardar-imagen",
        v.panel == Some(Panel::Guardar),
        |v, _, _, tx| v.abrir_panel(tx, Panel::Guardar),
    ))
    .children(enviar)
    .child(boton(
        &icons::PAPELERA,
        t!("Mandar a la Papelera (Suprimir)"),
        "tirar-imagen",
        false,
        |v, s, pase, tx| v.tirar(s, pase, tx),
    ))
}

/// Qué se ve de la barra en una ventana estrecha, con esa letra y en ese idioma. Lo que cede está también en «Más».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Caben {
    /// «Ajustar» con su nombre; si no, solo su dibujo.
    con_nombre: bool,
    copiar: bool,
    enviar: bool,
}

impl Caben {
    fn en(l: &Lienzo, se_mueve: bool) -> Self {
        let nombre = t!("Ajustar");
        let nombre = rune::text::measure(nombre, &[], l.k.ty.ui_medium, None).0 + 30.0;
        // Lo que dejan el borde de la ventana y el de la cápsula.
        let sitio = l.ancho - 48.0;
        Self::con(
            sitio,
            nombre,
            28.0 + (l.k.text_scale() - 1.0) * 16.0,
            se_mueve,
        )
    }

    /// Con `lado` de cada botón de dibujo.
    fn con(sitio: f32, nombre: f32, lado: f32, se_mueve: bool) -> Self {
        const HUECO: f32 = 2.0;
        const RAYAS: f32 = 2.0 * (13.0 + HUECO);
        // Girar, más, recortar, copiar, guardar, enviar y papelera.
        let dibujos = 7 + usize::from(se_mueve);
        let ocupan =
            |ajustar: f32, dibujos: usize| ajustar + dibujos as f32 * (lado + HUECO) + RAYAS;
        Self {
            con_nombre: ocupan(nombre, dibujos) <= sitio,
            enviar: ocupan(lado, dibujos) <= sitio,
            copiar: ocupan(lado, dibujos - 1) <= sitio,
        }
    }
}

/// En estrecho, lo que no cabe en la barra: el mismo menú que el del botón derecho.
fn lo_demas(l: &Lienzo) -> El {
    mandos::boton(&icons::MAS_OPCIONES, t!("Más"))
        .on_press(|s: &mut State, tx: &mut Tx| menus::abrir(s, Sobre::Visor, "mas-de-imagen", tx))
        .build(&l.k)
        .key("mas-de-imagen")
}

fn raya_entre(l: &Lienzo) -> El {
    el().w(1.0).h(16.0).mx(6.0).fill(l.tk.line[2]).a11y_hidden()
}

fn guardar(v: &Imagen, l: &Lienzo, titulo: &str) -> El {
    let g = &v.guardar;
    let ancho = mandos::PANEL.min(l.ancho - 20.0) - 32.0;
    let nombres = Formato::TODOS.map(Formato::nombre);
    let cual = Formato::TODOS.iter().position(|f| *f == g.formato);
    let lado = LADOS.iter().position(|(_, n)| *n == g.lado);
    let rotulo = |t: &str| {
        text(t.to_owned())
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
    };
    let mut hay = col()
        .w_full()
        .gap(8.0)
        .child(
            text(titulo.to_owned())
                .role("heading")
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0]),
        )
        .child(rotulo(t!("Formato")))
        .child(
            tira::elegir(
                l,
                t!("Formato"),
                &nombres,
                None,
                cual,
                Cabida::Todo(ancho),
                |s, i, tx| {
                    con::<Imagen>(s, tx, |v, _, _, _| v.guardar.formato = Formato::TODOS[i]);
                },
            )
            .key("formato-de-copia"),
        );
    if matches!(g.formato, Formato::Jpeg | Formato::Heic | Formato::Avif) {
        let regulador = Slider::new("calidad-de-copia", g.calidad)
            .control_size(ControlSize::Small)
            .range(0.3..=1.0)
            .keyboard_step(0.05)
            .label(t!("Calidad"))
            .hide_label()
            .value_text(porcentaje(g.calidad))
            .on_change_tx(|s: &mut State, valor: f32, _, tx: &mut Tx| {
                con::<Imagen>(s, tx, |v, _, _, _| v.guardar.calidad = valor);
            })
            .build(&l.k)
            .w_full();
        hay = hay.child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(rotulo(t!("Calidad")).w(l.k.text_size(48.0)).a11y_hidden())
                .child(el().grow(1.0).min_w(0.0).child(regulador))
                .child(
                    text(porcentaje(g.calidad))
                        .font(l.k.ty.text_small)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[0])
                        .a11y_hidden(),
                ),
        );
    }
    let botones = row()
        .w_full()
        .gap(8.0)
        .mt(4.0)
        .child(
            Button::new(crate::idioma::dicho(if v.guardando {
                t!("Guardando")
            } else {
                t!("Guardar…")
            }))
            .skin(principal(&l.k, &l.tk))
            .disabled(v.guardando)
            .on_press(|s: &mut State, tx: &mut Tx| {
                con::<Imagen>(s, tx, |v, _, pase, tx| v.guardar_como(pase, tx));
            })
            .build(&l.k)
            .key("guardar-copia"),
        )
        .child(
            Button::new(t!("Fondo de escritorio"))
                .on_press(|s: &mut State, tx: &mut Tx| {
                    con::<Imagen>(s, tx, |v, s, _, tx| v.poner_de_fondo(s, tx));
                })
                .build(&l.k)
                .label(t!("Poner de fondo de escritorio"))
                .key("poner-de-fondo"),
        );
    hay.child(rotulo(t!("Lado mayor, en píxeles")))
        .child(
            tira::elegir(
                l,
                t!("Lado mayor, en píxeles"),
                &LADOS.map(|(n, _)| n),
                None,
                lado,
                Cabida::Todo(ancho),
                |s, i, tx| {
                    con::<Imagen>(s, tx, |v, _, _, _| v.guardar.lado = LADOS[i].1);
                },
            )
            .key("lado-de-copia"),
        )
        .child(
            text(t!(
                "El original no se toca. La copia no lleva los datos de la cámara ni el sitio."
            ))
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap(),
        )
        .child(botones)
}

fn ficha(v: &Imagen, l: &Lienzo, pase: &Pase) -> El {
    let mut hay = col().w_full().gap(9.0);
    let nota = |t: String| text(t).font(l.k.ty.ui).color(l.tk.tinta[1]).wrap();
    match v.detalles.get(&v.va) {
        Some(Ok(d)) => {
            hay = hay.child(histograma(l, d));
            let datos = datos(d);
            hay = hay.children(datos.into_iter().map(|(que, x)| mandos::dato(l, que, x)));
        }
        Some(Err(motivo)) => hay = hay.child(nota(tf!("Esta imagen {motivo}"))),
        None => {
            hay = hay.child(nota(t!("Mirándola").to_owned()).live_region(rune::LiveRegion::Polite));
        }
    }
    let mut botones = row().w_full().gap(8.0).flex_wrap().mt(4.0).child(
        Button::new(t!("Mostrar en el Finder"))
            .icon(&icons::CARPETA)
            .on_press(super::super::mostrar_en_finder)
            .build(&l.k)
            .key("finder-imagen"),
    );
    if pase.hermanos.len() > 1 {
        botones = botones.child(
            Button::new(t!("Leer como cómic"))
                .icon(&icons::DOBLE_PAGINA)
                .on_press(super::super::leer_como_comic)
                .build(&l.k)
                .label(t!("Leer esta carpeta como un cómic"))
                .key("leer-como-comic"),
        );
    }
    let archivo = v.mesa.hojas[v.va].nombre.clone();
    hay.child(mandos::dato(l, t!("Archivo"), archivo))
        .child(botones)
}

/// Lo que se sabe de una foto, dicho como se dice.
fn datos(d: &Detalle) -> Vec<(&'static str, String)> {
    let mide = format!("{:.0} × {:.0} px", d.medida.ancho, d.medida.alto);
    let mut hay = vec![(t!("Tamaño"), mide)];
    let mut color: Vec<String> = d.perfil.clone().into_iter().collect();
    color.extend(d.bits.map(|b| tf!("{b} bits")));
    if !color.is_empty() {
        hay.push((t!("Color"), color.join(" · ")));
    }
    hay.push((t!("Formato"), nombre_del_formato(&d.formato)));
    if d.cuadros.len() > 1 {
        let dura = formato::decimal(d.cuadros.iter().map(|t| f64::from(*t)).sum());
        let cuadros = d.cuadros.len();
        hay.push((t!("Animación"), tf!("{cuadros} cuadros · {dura} s")));
    }
    let Toma {
        camara,
        objetivo,
        exposicion,
        apertura,
        iso,
        focal,
        fecha,
        con_sitio,
    } = &d.toma;
    hay.extend(camara.clone().map(|c| (t!("Cámara"), c)));
    hay.extend(objetivo.clone().map(|o| (t!("Objetivo"), o)));
    let mut toma = Vec::new();
    toma.extend(focal.map(|f| format!("{f:.0} mm")));
    toma.extend(apertura.map(|a| format!("f/{}", formato::decimal(a))));
    toma.extend(exposicion.map(|e| {
        if e < 0.4 {
            format!("1/{:.0} s", 1.0 / e)
        } else {
            format!("{} s", formato::decimal(e))
        }
    }));
    if !toma.is_empty() {
        hay.push((t!("Toma"), toma.join(" · ")));
    }
    hay.extend(iso.map(|i| ("ISO", i.to_string())));
    let fecha = fecha.as_deref().and_then(fecha_escrita);
    hay.extend(fecha.map(|f| (t!("Fecha"), f)));
    if *con_sitio {
        hay.push((t!("Sitio"), t!("Lleva dónde se hizo").to_owned()));
    }
    hay
}

/// «2026:12:18 08:14:03» es «18 dic 2026 · 08:14».
fn fecha_escrita(cruda: &str) -> Option<String> {
    let (dia, hora) = cruda.split_once(' ')?;
    let mut partes = dia.split([':', '-']);
    let ano: i64 = partes.next()?.parse().ok()?;
    let mes: usize = partes.next()?.parse().ok()?;
    let dia: i64 = partes.next()?.parse().ok()?;
    let hora = hora.get(..5)?;
    ((1..=31).contains(&dia) && (1..=12).contains(&mes))
        .then(|| format!("{} · {hora}", undaload_idioma::fecha(ano, mes, dia)))
}

fn nombre_del_formato(tipo: &str) -> String {
    match tipo {
        "public.jpeg" => "JPEG",
        "public.png" => "PNG",
        "public.heic" | "public.heif" => "HEIC",
        "public.avif" => "AVIF",
        "public.jpeg-xl" => t!("JPEG XL"),
        "public.tiff" => "TIFF",
        "com.compuserve.gif" => "GIF",
        "org.webmproject.webp" => "WebP",
        "com.microsoft.bmp" => "BMP",
        "com.adobe.photoshop-image" => "PSD",
        "public.svg-image" => "SVG",
        t if t.contains("raw") => "RAW",
        t => return t.rsplit('.').next().unwrap_or(t).to_uppercase(),
    }
    .to_owned()
}

/// Cuánta luz hay de cada color, con las tintas de la marea.
fn histograma(l: &Lienzo, d: &Detalle) -> El {
    const ALTO: f32 = 68.0;
    let [rojo, _, azul, verde] = l.tk.marea;
    let mut caja = el()
        .w_full()
        .h(ALTO)
        .radius(l.tk.r_ctl)
        .clip_rounded(l.tk.r_ctl)
        .fill(Color {
            a: 0.35,
            ..Color::BLACK
        })
        .role("img")
        .label(t!("Histograma: cuánta luz hay de rojo, verde y azul"));
    for (canal, tinta) in d.histograma.iter().zip([rojo, verde, azul]) {
        let columnas = canal.iter().map(|n| {
            el().grow(1.0).h(ALTO).child(
                el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                    // La raíz deja ver también lo poco.
                    .h(n.sqrt() * (ALTO - 6.0))
                    .fill(Color { a: 0.55, ..tinta }),
            )
        });
        caja = caja.child(
            row()
                .absolute(0.0, 0.0)
                .w_full()
                .h(ALTO)
                .gap(0.5)
                .inert()
                .children(columnas),
        );
    }
    caja
}

fn sombra_suave() -> Color {
    Color {
        a: 0.5,
        ..Color::BLACK
    }
}

/// Cómo se llama la otra, a su lado de la raya. El nombre de la que se está viendo ya va en la cabecera.
fn la_otra(v: &Imagen, l: &Lienzo) -> Option<El> {
    /// Lo que se separa de la raya y del borde.
    const AIRE: f32 = 14.0;
    /// Con menos sitio, de ella casi no se ve nada: tampoco su nombre.
    const CABE: f32 = 90.0;
    let c = v.comparar?;
    let desde = l.ancho * c.raya + AIRE;
    let ancho = l.ancho - desde - AIRE;
    let hoja = v.mesa.hojas.get(c.con).filter(|_| ancho >= CABE)?;
    let nombre = super::super::titulo(std::path::Path::new(&hoja.nombre));
    let letrero = text(nombre)
        .font(l.k.ty.text_small_medium)
        .color(Color::WHITE)
        .truncate()
        .px(8.0)
        .py(3.0)
        .radius(l.tk.r_chip)
        .fill(Color {
            a: 0.6,
            ..Color::BLACK
        });
    Some(
        row()
            .key("nombre-de-la-otra")
            // Debajo de la sombra de la cabecera, que lo apagaría.
            .absolute(desde, CABECERA + 48.0)
            .w(ancho)
            .inert()
            .child(letrero),
    )
}

/// La raya que separa las dos que se comparan. Se arrastra.
fn raya(v: &Imagen, l: &Lienzo) -> Option<El> {
    let c = v.comparar?;
    let mandos = if con_tira(v) { CON_MINIS } else { SIN_MINIS };
    let linea = el()
        .absolute(ASA / 2.0 - 1.0, CABECERA)
        // De la cabecera a los mandos: ni tacha el nombre ni pasa por detrás de los botones.
        .size(2.0, l.alto - CABECERA - mandos)
        .fill(Color::WHITE)
        .shadow(0.0, 6.0, sombra_suave())
        .inert();
    let tirador = el()
        .absolute(ASA / 2.0 - 11.0, l.alto / 2.0 - 11.0)
        .size(22.0, 22.0)
        .radius(11.0)
        .fill(Color::WHITE)
        .shadow(1.0, 6.0, sombra_suave())
        .inert();
    Some(
        el().key("raya-de-comparar")
            .role("slider")
            .label(t!("Cuánto se ve de cada una"))
            .range_value(f64::from(c.raya) * 100.0, 0.0, 100.0)
            .range_step(5.0)
            .focusable(true)
            .absolute(l.ancho * c.raya - ASA / 2.0, 0.0)
            .size(ASA, l.alto)
            .cursor(rune::Cursor::ResizeEw)
            .child(linea)
            .child(tirador)
            .on_step(|s: &mut State, pasos, tx: &mut Tx| {
                con::<Imagen>(s, tx, |v, _, _, _| v.mover_raya(pasos as f32 * 0.05));
            })
            .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
                let [antes, _] = d.data_xy();
                let dx = d.dx - antes;
                d.set_data_xy([d.dx, 0.0]);
                if d.phase != Phase::Down {
                    sin_despertar::<Imagen>(s, tx, |v, _, _, _| {
                        v.mover_raya(dx / v.mesa.ventana()[0].max(1.0));
                    });
                    tx.instant();
                }
            }),
    )
}

/// El recorte: lo de fuera a oscuras, y ocho asas. Con la luz y el color no se recorta, y las asas estorban a lo que
/// se está mirando: queda solo lo de fuera.
fn recorte(v: &Imagen, l: &Lienzo) -> Option<El> {
    let [x, y, w, h] = v.recorte?;
    let suya = v.mesa.mide(v.va, [0.0, 0.0, 1.0, 1.0], v.giro)?;
    // De cerca también vale: el recorte va pegado a la foto.
    let foto = v.foto();
    let [cx, cy, cw, ch] = [
        foto[0] + x * foto[2],
        foto[1] + y * foto[3],
        w * foto[2],
        h * foto[3],
    ];
    let sombra = |x: f32, y: f32, w: f32, h: f32| {
        el().absolute(x, y)
            .size(w.max(0.0), h.max(0.0))
            .fill(Color {
                a: 0.6,
                ..Color::BLACK
            })
            .inert()
            .a11y_hidden()
    };
    let (derecha, fondo) = (foto[0] + foto[2], foto[1] + foto[3]);
    let mut hay = el()
        .key("recorte")
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .child(sombra(foto[0], foto[1], foto[2], cy - foto[1]))
        .child(sombra(foto[0], cy + ch, foto[2], fondo - cy - ch))
        .child(sombra(foto[0], cy, cx - foto[0], ch))
        .child(sombra(cx + cw, cy, derecha - cx - cw, ch));
    if v.retocando.pestana == retocar::Pestana::Color {
        return Some(hay);
    }
    hay = hay.child(
        asa(Asa::Dentro, t!("Mover el recorte"), [cx, cy, cw, ch], foto).border(1.0, Color::WHITE),
    );
    for (a, b, nombre) in [
        (0, -1, t!("Borde de arriba")),
        (0, 1, t!("Borde de abajo")),
        (-1, 0, t!("Borde izquierdo")),
        (1, 0, t!("Borde derecho")),
        (-1, -1, t!("Esquina de arriba a la izquierda")),
        (1, -1, t!("Esquina de arriba a la derecha")),
        (-1, 1, t!("Esquina de abajo a la izquierda")),
        (1, 1, t!("Esquina de abajo a la derecha")),
    ] {
        let en = |de: f32, mide: f32, que: i8| de + mide * (f32::from(que) + 1.0) / 2.0;
        let donde = [
            en(cx, cw, a) - ASA / 2.0,
            en(cy, ch, b) - ASA / 2.0,
            ASA,
            ASA,
        ];
        let punto = el()
            .absolute(ASA / 2.0 - 5.0, ASA / 2.0 - 5.0)
            .size(10.0, 10.0)
            .radius(5.0)
            .fill(Color::WHITE)
            .shadow(1.0, 4.0, sombra_suave())
            .inert();
        hay = hay.child(asa(Asa::Borde(a, b), nombre, donde, foto).child(punto));
    }
    // Lo que mide, en píxeles de la foto.
    let dicho = format!("{:.0} × {:.0}", w * suya[0], h * suya[1]);
    Some(
        hay.child(
            row()
                .absolute(cx + cw / 2.0 - 80.0, (cy + ch - 34.0).max(cy))
                .w(160.0)
                .justify_center()
                .inert()
                .child(mandos::etiqueta(l, dicho)),
        ),
    )
}

/// Lo que se puede mover el puntero entre apretar y soltar para que siga siendo un toque.
const UN_TOQUE: f32 = 4.0;

fn asa(que: Asa, nombre: &str, [x, y, w, h]: [f32; 4], foto: [f32; 4]) -> El {
    el().key(format!("asa-{que:?}"))
        .role("slider")
        .label(crate::idioma::dicho(nombre.to_owned()))
        .focusable(true)
        .absolute(x, y)
        .size(w, h)
        .on_key(move |s: &mut State, ev: &rune::KeyEvent, tx: &mut Tx| {
            let (dx, dy) = match ev.key {
                rune::Key::Left => (-0.01, 0.0),
                rune::Key::Right => (0.01, 0.0),
                rune::Key::Up => (0.0, -0.01),
                rune::Key::Down => (0.0, 0.01),
                _ => return false,
            };
            con::<Imagen>(s, tx, |v, _, _, _| v.mover_recorte(que, dx, dy));
            true
        })
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let [ax, ay] = d.data_xy();
            let (dx, dy) = ((d.dx - ax) / foto[2], (d.dy - ay) / foto[3]);
            d.set_data_xy([d.dx, d.dy]);
            if d.phase == Phase::Move {
                con::<Imagen>(s, tx, |v, _, _, _| v.mover_recorte(que, dx, dy));
                tx.instant();
            }
            // Pulsar dentro, sin arrastrar, lleva ahí la esquina más cercana.
            let quieto = d.dx.hypot(d.dy) <= UN_TOQUE && !d.cancelled();
            if d.phase == Phase::Up && que == Asa::Dentro && quieto {
                let punto = [(x + d.x - foto[0]) / foto[2], (y + d.y - foto[1]) / foto[3]];
                con::<Imagen>(s, tx, |v, _, _, _| v.recortar_hasta(punto));
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_barra_estrecha_no_se_sale_con_ninguna_letra() {
        for lado in [28.0, 30.4, 36.0] {
            for nombre in [60.0, 110.0, 150.0] {
                for se_mueve in [false, true] {
                    let c = Caben::con(342.0, nombre, lado, se_mueve);
                    let dibujos =
                        5 + usize::from(se_mueve) + usize::from(c.copiar) + usize::from(c.enviar);
                    let ajustar = if c.con_nombre { nombre } else { lado };
                    let ocupa = ajustar + dibujos as f32 * (lado + 2.0) + 30.0;
                    assert!(ocupa <= 342.0, "{lado} {nombre} {se_mueve}: {ocupa}");
                }
            }
        }
        // En una ventana ancha no cede nada.
        let ancha = Caben::con(700.0, 150.0, 36.0, true);
        assert!(ancha.con_nombre && ancha.copiar && ancha.enviar);
    }

    #[test]
    fn los_datos_se_dicen_como_se_dicen() {
        assert_eq!(
            fecha_escrita("2026:12:18 08:14:03").as_deref(),
            Some("18 dic 2026 · 08:14")
        );
        assert_eq!(fecha_escrita("0000:00:00 00:00:00"), None);
        assert_eq!(fecha_escrita("ñ"), None);
        assert_eq!(nombre_del_formato("com.adobe.raw-image"), "RAW");
        assert_eq!(nombre_del_formato("public.jpeg-xl"), "JPEG XL");
    }
}
