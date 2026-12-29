//! La semana: corta, con la ola delante y lo que ha pasado detrás.

use crate::idioma::text;
use rune::{El, TextStyle, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::portada_que_se_hojea;
use crate::biblioteca::semana::{self, Semana};
use crate::biblioteca::{self, Clase, acciones};
use crate::formato;
use crate::state::State;
use crate::visor::Cosa;
use crate::vista::Lienzo;
use crate::vista::ola::{Lugar, ola_viva};
use crate::vista::piezas::{ANCHO_AJUSTES, cuerpo, dato, linea, vacio, ver};

pub(super) fn hoja(s: &State, l: &Lienzo) -> El {
    let Some(semana) = &s.biblioteca.semana else {
        return vacio(
            s,
            l,
            t!("Esta semana ha sido tranquila"),
            t!("Lo que llegue y lo que estrene lo que sigues saldrá aquí."),
            None,
        );
    };
    cuerpo(l, "semana").items_center().child(
        col()
            .w_full()
            .max_w(ANCHO_AJUSTES)
            .gap(32.0)
            .pt(8.0)
            .child(cara(s, l, semana))
            .children((!semana.ultimas.is_empty()).then(|| ha_llegado(s, l, semana)))
            .children((!semana.por_ver.is_empty()).then(|| por_ver(s, l, semana)))
            .children((semana.estrenos > 0).then(|| estrena(s, l)))
            .children((!semana.por_salir.is_empty()).then(|| por_salir(l, semana)))
            .child(
                row().child(
                    Button::new(t!("No enseñarla más"))
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(semana::alternar)
                        .build(&l.k)
                        .key("apagar-semana"),
                ),
            ),
    )
}

/// La ola y lo que ha dado de sí, en una frase y dos cifras.
fn cara(s: &State, l: &Lienzo, semana: &Semana) -> El {
    let ola = ola_viva(s, l, Lugar::Dialogo, if l.compacto { 150.0 } else { 210.0 });
    let titular = match (semana.llegado, semana.estrenos) {
        (0, 0) => t!("Lo que viene de tus series").to_owned(),
        (0, 1) => t!("Hay un estreno").to_owned(),
        (0, n) => tf!("Hay {n} estrenos"),
        (1, _) => t!("Ha llegado una cosa").to_owned(),
        (n, _) => tf!("Han llegado {} cosas", formato::cantidad(n as u64)),
    };
    let mut partes: Vec<String> = semana
        .clases
        .iter()
        .take(3)
        .map(|(c, n)| de_clase(*c, *n))
        .collect();
    if semana.bytes > 0 {
        partes.push(formato::tamano(semana.bytes));
    }
    let textos = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(
            text(titular)
                .role("heading")
                .font(TextStyle::new(26.0, 600.0))
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .children((!partes.is_empty()).then(|| dato(l, partes.join(" · ")).max_lines(0)))
        .children((semana.vistas > 0).then(|| {
            let dicho = match semana.vistas {
                1 => t!("Una ya la has empezado").to_owned(),
                n => tf!("{n} ya las has empezado"),
            };
            dato(l, dicho)
        }));
    if l.compacto {
        return col().w_full().gap(12.0).child(ola).child(textos.w_full());
    }
    row()
        .w_full()
        .gap(28.0)
        .items_center()
        .child(ola)
        .child(textos)
}

/// «3 películas», «1 disco».
fn de_clase(c: Clase, n: usize) -> String {
    let (uno, varios) = match c {
        Clase::Peliculas => (t!("película"), t!("películas")),
        Clase::Series => (
            t!("capítulo"; "de una serie"),
            t!("capítulos"; "de una serie"),
        ),
        Clase::Videos => (t!("vídeo"), t!("vídeos")),
        Clase::Musica => (t!("disco"), t!("discos")),
        Clase::Comics => (t!("cómic"), t!("cómics")),
        Clase::Libros => (t!("libro"), t!("libros")),
        Clase::Imagenes => (t!("álbum"), t!("álbumes")),
        Clase::Juegos => (t!("juego"), t!("juegos")),
        Clase::Programas => (t!("programa"), t!("programas")),
        Clase::Modelos => (t!("modelo"), t!("modelos")),
        Clase::Documentos => (t!("documento"), t!("documentos")),
        Clase::Recursos => (t!("material"), t!("materiales")),
        Clase::Android => (t!("aplicación de Android"), t!("aplicaciones de Android")),
        Clase::Otros => (t!("archivo"), t!("archivos")),
    };
    format!("{n} {}", if n == 1 { uno } else { varios })
}

fn titulo(l: &Lienzo, nombre: &str, cuenta: Option<String>) -> El {
    row()
        .w_full()
        .gap(10.0)
        .items_baseline()
        .child(
            text(nombre.to_owned())
                .role("heading")
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0]),
        )
        .children(cuenta.map(|c| dato(l, c).color(l.tk.tinta[2])))
}

fn ha_llegado(s: &State, l: &Lienzo, semana: &Semana) -> El {
    let ancho = if l.compacto { 92.0 } else { 118.0 };
    let medidas = [ancho, ancho * 1.38];
    col()
        .key("ha-llegado")
        .w_full()
        .gap(12.0)
        .child(titulo(l, t!("Lo último en llegar"), None))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .flex_wrap()
                .children(semana.ultimas.iter().filter_map(|id| {
                    let id = *id;
                    let f = s.biblioteca.ficha(id)?;
                    let e = s.biblioteca.uno(id)?;
                    let nombre = f.l.grupo.as_ref().map_or(&f.l.titulo, |g| &g.titulo);
                    Some(
                        col()
                            .key(format!("llegado-{id}"))
                            .role("button")
                            .label(crate::idioma::dicho(tf!("{nombre}, recién llegado: abrir")))
                            .w(ancho)
                            .gap(6.0)
                            .press_scale(0.98)
                            .on_press(move |s: &mut State, tx: &mut Tx| {
                                acciones::abrir(s, &[id], tx);
                            })
                            .child(portada_que_se_hojea(s, l, &e, true, medidas, 8.0, "semana"))
                            .child(
                                // En dos renglones, como en la rejilla: al final suele ir el año.
                                dato(l, nombre.clone())
                                    .color(l.tk.tinta[0])
                                    .wrap()
                                    .max_lines(2),
                            ),
                    )
                })),
        )
}

fn por_ver(s: &State, l: &Lienzo, semana: &Semana) -> El {
    let mas = semana.sin_ver - semana.por_ver.len();
    let cuenta = (mas > 0).then(|| tf!("y {mas} más"));
    let filas = semana.por_ver.iter().enumerate().filter_map(|(i, id)| {
        let id = *id;
        let f = s.biblioteca.ficha(id)?;
        let titulo = f.l.titulo.clone();
        let palabra = crate::visor::como_se_abre(s, Cosa::Suya(&f.e.ruta)).verbo;
        Some(
            row()
                .key(format!("por-ver-{id}"))
                .role("listitem")
                .w_full()
                .min_h(l.k.text_size(46.0))
                .gap(12.0)
                .items_center()
                .children((i > 0).then(|| el().absolute(0.0, 0.0).w_full().inert().child(linea(l))))
                .child(
                    rune::icon(f.l.clase.icono(), l.dibujo(16.0))
                        .color(l.tk.tinta[1])
                        .a11y_hidden(),
                )
                .child(
                    text(titulo.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    ver(palabra)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            acciones::abrir(s, &[id], tx);
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(format!("{palabra} {titulo}")))
                        .key("abrir-sin-ver"),
                ),
        )
    });
    col()
        .key("sin-ver")
        .w_full()
        .gap(6.0)
        .child(titulo(l, t!("Sin empezar"), cuenta))
        .child(
            col()
                .role("list")
                .label(t!("Sin empezar"))
                .w_full()
                .children(filas),
        )
}

/// Lo que viene de las series que se tienen: al pulsarlo, la serie. Si no ha pasado otra cosa ya lo dice el titular, y no se
/// repite encima.
fn por_salir(l: &Lienzo, semana: &Semana) -> El {
    let filas = semana.por_salir.iter().enumerate().map(|(i, p)| {
        let clave = p.clave.clone();
        let cual = format!("T{} · E{}", p.temporada, p.episodio);
        let dia = super::obra::dia_dicho(&p.dia);
        row()
            .key(format!("por-salir-{i}"))
            .role("button")
            .label(crate::idioma::dicho(tf!(
                "{}, {cual}, sale el {dia}",
                p.serie
            )))
            .focusable(true)
            .focus_ring(2.0, 0.0, l.tk.accent)
            .w_full()
            .min_h(l.k.text_size(34.0))
            .px(8.0)
            .gap(12.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .hover_fill(l.tk.fill[1])
            .on_press(move |s: &mut State| biblioteca::entrar_en_obra(s, &clave))
            .child(
                text(p.serie.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(dato(l, cual))
            .child(dato(l, dia).font_features([(*b"tnum", 1)]))
    });
    let caja = crate::vista::bloques::superficie(l).px(6.0).py(4.0);
    col()
        .key("por-salir")
        .w_full()
        .gap(8.0)
        .children(
            ((semana.llegado, semana.estrenos) != (0, 0))
                .then(|| titulo(l, t!("Lo que viene"), None)),
        )
        .child(caja.children(filas))
}

/// Lo nuevo de lo que se sigue, con el mismo botón que en Descargas.
fn estrena(s: &State, l: &Lienzo) -> El {
    let hoy = crate::consultor::ahora();
    col()
        .key("estrena")
        .w_full()
        .gap(6.0)
        .child(titulo(l, t!("Estrena lo que sigues"), None))
        .children(crate::novedades::obras(s, hoy).map(|e| crate::vista::seguir::aviso(l, e)))
        .child(col().w_full().children(
            crate::novedades::episodios(s, hoy).map(|r| crate::vista::descargas::novedad(s, l, r)),
        ))
}
