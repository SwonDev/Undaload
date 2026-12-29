//! Los ajustes de aspecto: la identidad, con una muestra dibujada con su propia ola, el icono de la
//! app y cuánto se ve a través de la ventana.

use std::sync::Arc;

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::{El, SurfaceFit, Tx, col, el, row};
use rune_kit::Slider;

use super::Lienzo;
use super::ajustes::Ajuste;
use super::marea;
use super::piezas::{dato, linea, margen};
use super::portadas;
use crate::apariencia::{AMPLIACIONES, Cual, Densidad, Efectos, Letra};
use crate::icono::Icono;
use crate::menus::{self, Sobre};
use crate::mis_temas;
use crate::runtime;
use crate::state::{State, Tono};
use crate::temas::Identidad;
use crate::theme::{Aspecto, juegos};
use crate::transparencia;
use crate::vista::tira::{self, Cabida};
use undaload_idioma::Idioma;
use undaload_sources::Category;

/// Lo que le quitan al ancho el marco del bloque y su aire.
const MARCO: f32 = 28.0;
const MUESTRA: [f32; 2] = [104.0, 64.0];
/// La miniatura de una fila de Descargas.
const PORTADA: [f32; 2] = [56.0, 40.0];

/// Cómo queda una lista con lo elegido, sin tener que ir a mirarla.
pub(super) fn previa(s: &State, l: &Lienzo) -> El {
    let fila = |titulo: &str, clase, parte: f32, dicho: &str| {
        // La misma portada que en Descargas: es donde más se nota el agua del tema.
        let tema = portadas::Tema {
            lleno: parte,
            ..portadas::Tema::de(crate::estampas::obra(clase, titulo), titulo)
        };
        row()
            .w_full()
            .py(l.aire(12.0))
            .gap(16.0)
            .items_center()
            .child(portadas::portada(s, l, tema, PORTADA, l.tk.r_chip))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(6.0)
                    .child(
                        text(titulo.to_owned())
                            .font(l.k.ty.ui_medium)
                            .color(l.tk.tinta[0])
                            .truncate(),
                    )
                    .children((parte < 1.0).then(|| {
                        el().w_full()
                            .h(4.0)
                            .radius(2.0)
                            .fill(l.tk.fill[3])
                            .child(el().h(4.0).radius(2.0).w_frac(parte).fill(l.tk.accent))
                    }))
                    .child(dato(l, dicho)),
            )
    };
    col()
        .key("previa")
        // Es un dibujo: quien no lo ve ya sabe por cada mando lo que hay puesto.
        .a11y_hidden()
        .inert()
        .w_full()
        .my(6.0)
        .gap(6.0)
        .child(
            text(t!("Vista previa"))
                .font(l.k.ty.text_small_medium)
                .color(l.tk.tinta[2])
                .px(4.0),
        )
        .child(
            col()
                .w_full()
                .px(18.0)
                .py(4.0)
                .radius(l.tk.r_card)
                .fill(l.tk.fill[0])
                .border(1.0, l.tk.line[0])
                .child(fila(
                    "Metropolis (1927)",
                    Category::Movies,
                    0.64,
                    t!("64 % de 6,4 GB · quedan 4 min"),
                ))
                .child(linea(l))
                .child(fila(
                    t!("Nina Simone, Little Girl Blue"),
                    Category::Music,
                    1.0,
                    t!("1,1 GB · analizado"),
                )),
        )
}

/// Lo que se puede elegir en un ajuste.
struct Opciones<'a> {
    nombres: &'a [&'a str],
    puesta: usize,
    /// Cuál es la de macOS, y cómo se dice entera: en Ajustes hay varias «Del Mac», y cada una es de una cosa.
    del_mac: Option<(usize, &'a str)>,
}

/// Un ajuste que se elige entre pocas opciones, todas a la vista. `clave` no cambia con el idioma: si lo hiciera, al
/// elegir otro con el teclado se perdería el foco.
fn eleccion(
    l: &Lienzo,
    clave: &str,
    nombre: &'static str,
    nota: &str,
    opciones: Opciones<'_>,
    elegir: fn(&mut State, usize),
) -> Ajuste {
    let Opciones {
        nombres,
        puesta,
        del_mac,
    } = opciones;
    // Donde el mando va debajo del nombre lo tiene todo para él.
    let debajo = l.panel < 700.0 * l.k.text_scale();
    let sitio = if debajo {
        let bloque = (l.panel - 2.0 * margen(l)).min(super::ajustes::ANCHO) - MARCO;
        Cabida::Hasta(bloque)
    } else {
        super::ajustes::para_el_mando(l)
    };
    let mando = if !tira::caben_iguales(l, nombres, sitio.ancho()) {
        tira::elegir(l, nombre, nombres, del_mac, Some(puesta), sitio, {
            let suya = clave.to_owned();
            move |s: &mut State, i, tx: &mut Tx| {
                elegir(s, i);
                no_perder_el_foco(tx, &suya, i);
            }
        })
    } else {
        tira::mando(l, nombres, del_mac, Some(puesta))
            .label(crate::idioma::dicho(nombre))
            .fit()
            .on_pick({
                let suya = clave.to_owned();
                move |s: &mut State, i: usize, tx: &mut Tx| {
                    elegir(s, i);
                    no_perder_el_foco(tx, &suya, i);
                }
            })
            .build(&l.k)
    };
    let textos = col().min_w(0.0).gap(2.0).child(titulo(l, nombre)).child(
        text(nota.to_owned())
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[2])
            .wrap(),
    );
    // El mando no cede: donde no cabe al lado del nombre, va debajo.
    let fila = if debajo {
        col()
            .py(l.aire(12.0))
            .gap(10.0)
            .items_start()
            .child(textos.w_full())
            .child(mando.max_w_full())
    } else {
        row()
            .min_h(l.fila(52.0))
            .py(l.aire(8.0))
            .gap(16.0)
            .items_center()
            .child(textos.grow(1.0))
            .child(mando)
    };
    Ajuste::nuevo(
        &tf!(
            "{nombre} {nota} letra tamaño filas efectos animaciones movimiento vidrio accesibilidad"
        ),
        fila.key(format!("ajuste-{clave}")).w_full(),
    )
}

/// Al ampliar o cambiar la letra la pantalla puede pasar a la forma estrecha, que se monta de nuevo, y el teclado se quedaba en
/// el aire: no había manera de seguir con las flechas hasta la siguiente opción.
fn no_perder_el_foco(tx: &mut Tx, clave: &str, i: usize) {
    if tx.focus_visible() {
        tx.focus_when_shown_in(format!("ajuste-{clave}"), format!("segment{i}"), true);
    }
}

pub(super) fn idioma(s: &State, l: &Lienzo) -> Ajuste {
    let [espanol, ingles, chino] = Idioma::TODOS.map(Idioma::nombre);
    let puesto =
        crate::idioma::elegido(s).and_then(|suyo| Idioma::TODOS.iter().position(|i| *i == suyo));
    eleccion(
        l,
        "Idioma",
        t!("Idioma"),
        t!("Se cambia al momento"),
        Opciones {
            nombres: &[t!("Del Mac"), espanol, ingles, chino],
            puesta: puesto.map_or(0, |i| i + 1),
            del_mac: Some((0, t!("Del Mac: el idioma de macOS"))),
        },
        |s, i| {
            let suyo = i.checked_sub(1).map(|i| Idioma::TODOS[i]);
            crate::idioma::elegir(s, suyo);
        },
    )
    .llamado(t!("Idioma"))
    // Quien no entienda el que hay puesto lo busca en el suyo.
    .tambien(t!(
        "language lengua lenguaje español castellano spanish inglés english chino chinese 语言 中文"
    ))
}

pub(super) fn letra(s: &State, l: &Lienzo) -> Ajuste {
    let puesta = Letra::TODAS.iter().position(|x| *x == s.apariencia.letra);
    eleccion(
        l,
        "Tamaño del texto",
        t!("Tamaño del texto"),
        t!("Sigue al de macOS"),
        Opciones {
            nombres: &Letra::TODAS.map(Letra::nombre),
            puesta: puesta.unwrap_or(1),
            del_mac: Letra::TODAS
                .iter()
                .position(|x| *x == Letra::ComoEnElMac)
                .map(|i| (i, t!("Del Mac: el tamaño de macOS"))),
        },
        |s, i| {
            s.apariencia.letra = Letra::TODAS[i];
            runtime::preferir(s, |p| p.letra = Letra::TODAS[i].id().to_owned());
        },
    )
}

/// Amplía o reduce un paso. Con un documento delante que sabe hacerlo, es suyo.
pub(crate) fn cambiar_ampliacion(s: &mut State, mas: bool, tx: &mut Tx) {
    if crate::visor::ampliar_dentro(s, mas, tx) {
        return;
    }
    if let Some(otra) = s.apariencia.otra_ampliacion(mas) {
        poner_ampliacion(s, otra);
        s.anuncios
            .push(tf!("Todo al {} %", s.apariencia.ampliado()));
    } else if mas && s.apariencia.ampliado() < tope() {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("En esta ventana no cabe más grande. Hazla mayor y vuelve a ampliar"),
        );
    }
}

fn tope() -> u16 {
    AMPLIACIONES[AMPLIACIONES.len() - 1]
}

pub(crate) fn poner_ampliacion(s: &mut State, cuanta: u16) {
    s.apariencia.ampliacion = cuanta;
    runtime::preferir(s, |p| p.ampliacion = cuanta);
}

pub(super) fn ampliacion(s: &State, l: &Lienzo) -> Ajuste {
    let puesta = s.apariencia.ampliacion;
    let se_ve = s.apariencia.ampliado();
    let nota = if se_ve < puesta {
        tf!("En esta ventana cabe al {se_ve} %. Más grande, si la ensanchas")
    } else {
        t!("La letra, los iconos y los botones a la vez, hasta el doble").to_owned()
    };
    eleccion(
        l,
        "Ampliar todo",
        t!("Ampliar todo"),
        &nota,
        Opciones {
            nombres: &AMPLIACIONES
                .map(|a| tf!("{a} %"))
                .each_ref()
                .map(String::as_str),
            puesta: AMPLIACIONES.iter().position(|a| *a == puesta).unwrap_or(0),
            del_mac: None,
        },
        |s, i| poner_ampliacion(s, AMPLIACIONES[i]),
    )
    .tambien(t!(
        "zoom agrandar aumentar lupa doble 200 vista ampliación reducir"
    ))
}

pub(super) fn densidad(s: &State, l: &Lienzo) -> Ajuste {
    let puesta = Densidad::TODAS
        .iter()
        .position(|x| *x == s.apariencia.densidad);
    eleccion(
        l,
        "Densidad",
        t!("Densidad"),
        t!("Cuánto sitio se da a cada fila"),
        Opciones {
            nombres: &Densidad::TODAS.map(Densidad::nombre),
            puesta: puesta.unwrap_or(1),
            del_mac: None,
        },
        |s, i| {
            s.apariencia.densidad = Densidad::TODAS[i];
            runtime::preferir(s, |p| p.densidad = Densidad::TODAS[i].id().to_owned());
        },
    )
}

pub(super) fn efectos(s: &State, l: &Lienzo) -> Ajuste {
    let puestos = Efectos::TODOS
        .iter()
        .position(|x| *x == s.apariencia.efectos);
    eleccion(
        l,
        "Agua viva y transparencias",
        t!("Agua viva y transparencias"),
        if s.apariencia.el_mac_reduce.get() {
            t!("Tu Mac pide reducirlos, en Accesibilidad. Aquí decides tú")
        } else {
            t!("El mar, Undine y lo que se ve a través de la ventana")
        },
        Opciones {
            nombres: &Efectos::TODOS.map(Efectos::nombre),
            puesta: puestos.unwrap_or(0),
            del_mac: None,
        },
        |s, i| {
            s.apariencia.efectos = Efectos::TODOS[i];
            runtime::preferir(s, |p| p.efectos = Efectos::TODOS[i].id().to_owned());
        },
    )
}

fn titulo(l: &Lienzo, nombre: &str) -> El {
    text(nombre).font(l.k.ty.ui).color(l.tk.tinta[0])
}

pub(super) fn temas(s: &State, l: &Lienzo) -> Ajuste {
    let hueco = if l.compacto { 8.0 } else { 14.0 };
    let sitio = (l.panel - 2.0 * margen(l)).min(super::ajustes::ANCHO) - MARCO;
    // Las que caben se reparten todo el ancho.
    let [ancho, alto] = MUESTRA;
    let caben = ((sitio + hueco) / (ancho + hueco)).floor().clamp(1.0, 5.0);
    let mide = ((sitio + hueco) / caben - hueco).floor();
    let mide = [mide, (mide * alto / ancho).round()];
    let filas = col()
        .w_full()
        .py(14.0)
        .gap(12.0)
        .child(titulo(l, t!("Tema")))
        .child(
            row()
                .key("temas")
                .role("radiogroup")
                .label(t!("Tema"))
                .w_full()
                .flex_wrap()
                .gap(hueco)
                .children(Identidad::TODAS.map(|i| muestra(s, l, &Cual::DeSerie(i), mide)))
                .children(
                    s.mis_temas
                        .todos
                        .iter()
                        .map(|t| muestra(s, l, &Cual::Suyo(Arc::clone(t)), mide)),
                ),
        );
    Ajuste::nuevo(t!("Tema color colores identidad"), filas)
}

/// Una ventana en pequeño con los colores del tema y su ola, quieta.
fn muestra(s: &State, l: &Lienzo, cual: &Cual, [ancho, alto]: [f32; 2]) -> El {
    let elegida = s.apariencia.cual() == cual;
    let [juego, _] = juegos(l.tk.dark, l.tk.vista, Aspecto::con(cual, l.tk.dark));
    let tk = juego.tk;
    let radio = l.tk.r_card;
    let mut caja = el()
        .size(ancho, alto)
        .radius(radio)
        .clip_rounded(radio)
        .fill(tk.bg[2])
        .child(marea::muestra(&tk, ancho, alto))
        // El acento, como lo llevaría un botón.
        .child(
            el().absolute(10.0, 10.0)
                .size(26.0, 7.0)
                .radius(3.5)
                .fill(tk.aspecto.paleta.acento),
        )
        .child(
            el().absolute(41.0, 10.0)
                .size(18.0, 7.0)
                .radius(3.5)
                .fill(tk.fill[3]),
        );
    caja = caja.child(
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .radius(radio)
            .border(1.0, l.tk.line[2]),
    );
    // El anillo de lo elegido viaja de una muestra a otra.
    let anillo = elegida.then(|| {
        el().key("anillo")
            .absolute(-4.0, -4.0)
            .size(ancho + 8.0, alto + 8.0)
            .radius(radio + 4.0)
            .inert()
            .border(2.0, l.tk.accent)
            .matched("tema-elegido")
    });
    let nombre = cual.nombre();
    let hecha = col()
        .key(format!("tema-{}", mis_temas::id_de(cual)))
        .role("radio")
        .label(crate::idioma::dicho(nombre))
        .checked(elegida)
        .gap(8.0)
        .items_center()
        .press_scale(0.97)
        .child(el().size(ancho, alto).child(caja).children(anillo))
        .child(pie(l, nombre, elegida).max_w(ancho).truncate());
    match cual {
        Cual::DeSerie(i) => {
            let i = *i;
            hecha.on_press(move |s: &mut State| elegir(s, i))
        }
        Cual::Suyo(t) => {
            let id = t.id.clone();
            hecha
                .on_secondary_press(menus::al_pulsar(Sobre::MiTema(id.clone())))
                .on_press(move |s: &mut State| mis_temas::elegir(s, &id))
        }
    }
}

/// Los iconos de la app, al tamaño más grande con que salen en el Dock.
pub(super) fn iconos(s: &State, l: &Lienzo) -> Ajuste {
    let filas = col()
        .w_full()
        .py(14.0)
        .gap(16.0)
        .child(
            col().gap(2.0).child(titulo(l, t!("Icono"))).child(
                text(t!("Cambia en el Dock mientras la app está abierta. En el Finder se queda la ola de puntos"))
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[2])
                    .wrap(),
            ),
        )
        .child(
            row()
                .key("iconos")
                .role("radiogroup")
                .label(t!("Icono"))
                .w_full()
                .flex_wrap()
                .gap(20.0)
                .children(Icono::TODOS.map(|i| icono(s, l, i))),
        );
    Ajuste::nuevo(t!("Icono de la app Dock"), filas)
}

fn icono(s: &State, l: &Lienzo, cual: Icono) -> El {
    /// La mitad de los píxeles de la imagen: cada punto del dibujo cae en los suyos.
    const LADO: f32 = 128.0;
    /// El dibujo deja un margen para la sombra.
    const MARGEN: f32 = 12.0;
    const PIEZA: f32 = LADO - 2.0 * MARGEN;
    let elegido = Icono::de(s) == cual;
    let anillo = elegido.then(|| {
        let radio = PIEZA * 0.225 + 5.0;
        el().key("anillo")
            .absolute(-5.0, -5.0)
            .size(PIEZA + 10.0, PIEZA + 10.0)
            .radius(radio)
            .inert()
            .border(2.0, l.tk.accent)
            .matched("icono-elegido")
    });
    col()
        .key(format!("icono-{}", cual.id()))
        .role("radio")
        .label(crate::idioma::dicho(cual.nombre()))
        .checked(elegido)
        .gap(10.0)
        .items_center()
        .press_scale(0.97)
        .on_press(move |s: &mut State| crate::icono::elegir(s, cual))
        .child(
            el().size(PIEZA, PIEZA)
                .child(
                    el().absolute(-MARGEN, -MARGEN)
                        .size(LADO, LADO)
                        .pixels_fit(cual.muestra(), SurfaceFit::Fit),
                )
                .children(anillo),
        )
        .child(pie(l, cual.nombre(), elegido))
}

/// El nombre bajo una muestra.
fn pie(l: &Lienzo, nombre: &str, elegida: bool) -> El {
    text(nombre.to_owned())
        .font(if elegida {
            l.k.ty.text_small_medium
        } else {
            l.k.ty.text_small
        })
        .color(l.tk.tinta[usize::from(!elegida)])
}

/// Pasa a esa identidad y la guarda.
pub(crate) fn elegir(s: &mut State, identidad: Identidad) {
    s.apariencia.poner(identidad);
    runtime::preferir(s, |p| p.identidad = identidad.id().to_owned());
}

/// Cambia cuánto se transparenta. Si el tema es suyo y trae la suya, se guarda en él; si no, en los ajustes.
pub(crate) fn transparentar(s: &mut State, nivel: f32, hecho: bool) {
    s.apariencia.transparentar(nivel);
    // Al arrastrar se ve al momento; al disco va solo lo que se deja puesto.
    if !hecho {
        return;
    }
    if let Cual::Suyo(t) = s.apariencia.cual()
        && t.mandos.transparencia.is_some()
    {
        let suyo = (**t).clone();
        let cual = Sujeto::llamado(&suyo.nombre);
        if let Err(motivo) = mis_temas::cambiar(s, suyo) {
            s.avisar(Tono::Mal(cual), motivo);
        }
        return;
    }
    let nivel = s.apariencia.nivel();
    runtime::preferir(s, |p| p.transparencia = nivel);
}

pub(super) fn transparencia(s: &State, l: &Lienzo) -> Ajuste {
    let nivel = s.apariencia.nivel();
    let manda = !l.tk.translucido();
    let nota = if manda {
        t!(
            "Con «Reducir transparencia» o «Aumentar contraste», en los ajustes de macOS, nada se transparenta"
        )
    } else {
        t!("Cuánto se ve lo que hay detrás de la ventana")
    };
    let nombre = transparencia::nombre(nivel);
    let mando = Slider::new("transparencia", nivel)
        .label(t!("Transparencia"))
        .hide_label()
        .keyboard_step(0.1)
        .value_text(nombre)
        .width(if l.compacto { 180.0 } else { 210.0 })
        .disabled(manda)
        .on_change(|s: &mut State, nivel, hecho| transparentar(s, nivel, hecho))
        .build(&l.k);
    let mut fila = if l.compacto {
        col().items_start().gap(10.0)
    } else {
        row().items_center().gap(16.0)
    }
    .w_full()
    .py(12.0);
    let textos = col()
        .min_w(0.0)
        .gap(2.0)
        .child(titulo(l, t!("Transparencia")))
        .child(
            text(nota)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
                .wrap(),
        );
    fila = fila.child(if l.compacto {
        textos.w_full()
    } else {
        textos.grow(1.0)
    });
    let fila = fila.child(
        row()
            .gap(12.0)
            .items_center()
            .child(
                text(nombre)
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .a11y_hidden(),
            )
            .child(mando),
    );
    Ajuste::nuevo(&tf!("Transparencia vidrio {nota}"), fila)
}
