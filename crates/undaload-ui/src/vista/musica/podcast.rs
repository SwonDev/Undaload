//! La pestaña de los pódcast y las emisoras: los que se siguen, añadir otro y los episodios del que se abre.

use std::sync::Arc;

use rune::{El, GrowthSpec, TextStyle, Tx, col, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, TextInput};
use undaload_sources::Category;
use undaload_sources::podcast::{Episodio, Hallado};

use super::super::Lienzo;
use super::super::marea::olita;
use super::super::piezas::{grupo, mensaje, principal};
use super::cuadro;
use super::seccion::{ANCHO, DeMusica, SALE, abrir_menu, deslizar, deslizar_filas};
use crate::estampas::{Foto, obra};
use crate::formato;
use crate::icons;
use crate::idioma::text;
use crate::menus;
use crate::musica::listas::volver;
use crate::musica::podcast::{self, Buscando, Seguido};
use crate::state::State;
use crate::vista::piezas::Dice as _;

/// Alto de una fila, con la letra de siempre.
const FILA: f32 = 64.0;
const TAPA: f32 = 48.0;

/// El que se sigue en esa dirección.
pub(super) fn seguido<'a>(s: &'a State, url: &str) -> Option<&'a Seguido> {
    s.musica.podcast.seguidos.iter().find(|x| x.url == url)
}

/// El programa que se está mirando.
pub(super) fn abierto(s: &State) -> Option<&Seguido> {
    seguido(s, s.musica.podcast.abierto.as_deref()?)
}

pub(super) fn pestana(s: &State, l: &Lienzo) -> El {
    let p = &s.musica.podcast;
    let mut cuerpo = col()
        .w_full()
        .max_w(ANCHO + 2.0 * SALE)
        .gap(4.0)
        .child(anadir(s, l));
    if let Some(x) = &p.quitado {
        cuerpo = cuerpo.child(
            row().w_full().py(4.0).child(
                Button::new(crate::idioma::dicho(tf!("Recuperar «{}»", x.titulo)))
                    .icon(&icons::DESHACER)
                    .variant(ButtonVariant::Ghost)
                    .on_press(podcast::recuperar)
                    .build(&l.k)
                    .key("recuperar-podcast"),
            ),
        );
    }
    // Mientras se escribe un nombre quedan los que lo llevan; Intro lo busca fuera.
    let escrito = p.escrito.text.trim();
    let palabras: Vec<String> = if p.buscando == Buscando::Nada && !escrito.contains("://") {
        let llano = formato::llano(escrito);
        llano.split_whitespace().map(str::to_owned).collect()
    } else {
        Vec::new()
    };
    let casa = |x: &&Seguido| {
        let dice = formato::llano(&format!(
            "{} {}",
            x.titulo,
            x.autor.as_deref().unwrap_or("")
        ));
        palabras.iter().all(|w| dice.contains(w.as_str()))
    };
    let suyos: Vec<El> = p
        .seguidos
        .iter()
        .filter(casa)
        .map(|x| fila_de_seguido(s, l, x))
        .collect();
    // Debajo de lo encontrado hay que decir dónde empieza lo que ya se sigue.
    if matches!(p.buscando, Buscando::Hallados(_)) && !suyos.is_empty() {
        cuerpo = cuerpo.child(grupo(l, t!("Siguiendo")).px(10.0));
    }
    let nada = suyos.is_empty().then(|| {
        if p.seguidos.is_empty() {
            t!(
                "Aquí se quedan los pódcast y las emisoras que sigas. No se pide nada hasta que los abres."
            )
        } else {
            t!("Ninguno de los que sigues se llama así. Pulsa Intro para buscarlo")
        }
    });
    let nada = nada.filter(|_| p.buscando == Buscando::Nada);
    cuerpo = cuerpo
        .child(
            col()
                .w_full()
                .role("list")
                .label(t!("Pódcast y radio"))
                .children(suyos),
        )
        .children(nada.map(|dicho| {
            text(dicho)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .px(10.0)
                .py(12.0)
                .wrap()
        }));
    deslizar_filas(l, "podcast-seguidos").child(cuerpo)
}

/// El campo para añadir uno, y lo que ha salido.
fn anadir(s: &State, l: &Lienzo) -> El {
    let p = &s.musica.podcast;
    let en_claro = matches!(&p.buscando, Buscando::SinCifrar(url) if *url == p.escrito.text.trim());
    let preguntando = p.buscando == Buscando::Preguntando;
    let campo = TextInput::new(&p.escrito)
        .label(t!("Pódcast o emisora"))
        .placeholder(super::super::piezas::ayuda(t!(
            "Busca un pódcast o pega su dirección"
        )))
        .width(None)
        .on_edit(|s: &mut State| &mut s.musica.podcast.escrito)
        .on_submit(move |s: &mut State, _: &mut Tx| podcast::anadir(s, en_claro))
        .build(&l.k);
    let campo = super::super::campo::de_aqui(s, campo, "podcast-nuevo", &p.escrito, None)
        .grow(1.0)
        .min_w(180.0);
    // El de arriba, que siempre está, también se llama «Buscar».
    let (nombre, dice) = if en_claro {
        (t!("Seguir sin cifrar"), t!("Seguir sin cifrar"))
    } else if p.escrito.text.contains("://") {
        (t!("Añadir"), t!("Añadir pódcast o emisora"))
    } else {
        (t!("Buscar"), t!("Buscar pódcast"))
    };
    let boton = Button::new(nombre)
        .disabled(preguntando || p.escrito.text.trim().is_empty())
        .on_press(move |s: &mut State| podcast::anadir(s, en_claro))
        .build(&l.k)
        .label(dice)
        .key("anadir-podcast");
    let caja = col().w_full().gap(8.0).pb(8.0).child(
        row()
            .w_full()
            .max_w(560.0 + 2.0 * SALE)
            .px(SALE)
            .gap(8.0)
            .items_center()
            .flex_wrap()
            .child(campo)
            .child(boton),
    );
    let dicho = |que: String, color| {
        text(que)
            .font(l.k.ty.ui)
            .color(color)
            .live_region(rune::LiveRegion::Polite)
            .wrap()
            .px(SALE + 2.0)
    };
    match &p.buscando {
        Buscando::Nada => caja,
        Buscando::Preguntando => caja.child(
            row()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dicho(t!("Buscando").to_owned(), l.tk.tinta[1])),
        ),
        Buscando::SinCifrar(_) => caja.child(dicho(
            t!("Esa web no cifra: por el camino se puede ver qué oyes, o cambiarlo.").to_owned(),
            l.tk.warn,
        )),
        Buscando::No(no) => caja.child(dicho(no.clone(), l.tk.warn)),
        Buscando::Hallados(hay) => caja.child(
            col()
                .w_full()
                .gap(4.0)
                .child(grupo(l, t!("Encontrados")).px(10.0).pt(4.0))
                .child(
                    col()
                        .w_full()
                        .role("list")
                        .label(t!("Encontrados"))
                        .children(hay.iter().enumerate().map(|(i, h)| hallado(s, l, i, h))),
                ),
        ),
    }
}

fn tapa(s: &State, l: &Lienzo, imagen: Option<&str>, titulo: &str, lado: f32) -> El {
    let foto = imagen.map_or(Foto::No, |url| crate::caratulas::foto_de_fuera(s, url));
    cuadro(s, l, foto, obra(Category::Music, titulo), lado, 8.0)
}

/// Lo de dentro de una fila: la tapa y dos renglones.
fn renglones(l: &Lienzo, tapa: El, titulo: &str, debajo: String) -> [El; 2] {
    let letrero = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(titulo.to_owned())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .truncate(),
        )
        .child(
            text(debajo)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1])
                .truncate(),
        );
    [tapa, letrero]
}

fn fila(l: &Lienzo, clave: String, dicho: String) -> El {
    row()
        .key(clave)
        .role("button")
        .label(crate::idioma::dicho(dicho))
        .grow(1.0)
        .min_w(0.0)
        .h(l.k.text_size(FILA))
        .px(10.0)
        .gap(14.0)
        .items_center()
        .radius(l.tk.r_ctl)
}

fn hallado(s: &State, l: &Lienzo, i: usize, h: &Hallado) -> El {
    let autor = h.autor.clone().unwrap_or_default();
    let tapa = tapa(s, l, h.imagen.as_deref(), &h.titulo, TAPA);
    fila(
        l,
        format!("hallado-{i}"),
        tf!("Seguir {}, {autor}", h.titulo),
    )
    .w_full()
    .hover_fill(l.tk.fill[1])
    .on_press(move |s: &mut State| podcast::seguir_hallado(s, i))
    .children(renglones(l, tapa, &h.titulo, autor))
    .child(
        rune::icon(&icons::MAS, 16.0)
            .color(l.tk.tinta[1])
            .a11y_hidden(),
    )
}

/// «hace 3 días»; lo de hace más de un mes, con su fecha.
fn cuando(unix: i64) -> String {
    match (crate::consultor::ahora() - unix).max(0) / 86_400 {
        0 => t!("hoy").to_owned(),
        1 => t!("ayer").to_owned(),
        dias @ 2..=30 => tf!("hace {} días", dias),
        _ => formato::fecha_publicada(unix),
    }
}

/// «Lo último, hace 3 días · 52 min». Nada, si aún no se sabe.
fn lo_ultimo(x: &Seguido) -> Option<String> {
    let u = x.ultimo?;
    let mut datos = vec![tf!("Lo último, {}", cuando(u.publicado?))];
    datos.extend(u.duracion.map(|d| formato::duracion(d.into())));
    Some(datos.join(" · "))
}

/// Está llegando para oírlo.
fn llegando(s: &State, x: &Seguido) -> bool {
    s.musica.podcast.por_oir.as_deref() == Some(x.url.as_str())
}

fn mas(l: &Lienzo, x: &Seguido, clave: String) -> El {
    let (sobre, ancla) = (DeMusica::Podcast(x.url.clone()), clave.clone());
    IconButton::new(&icons::MAS_OPCIONES)
        .variant(IconButtonVariant::Ghost)
        .dice(tf!("Más opciones de {}", x.titulo))
        .on_press(move |s: &mut State, tx: &mut Tx| abrir_menu(s, &sobre, &ancla, tx))
        .build(&l.k)
        .key(clave)
}

fn fila_de_seguido(s: &State, l: &Lienzo, x: &Seguido) -> El {
    let autor = x.autor.clone();
    let debajo = match lo_ultimo(x) {
        _ if x.radio => t!("Emisora").to_owned(),
        // En estrecho no caben los dos, y de quién es no cambia.
        Some(ultimo) if l.compacto => ultimo,
        Some(ultimo) => autor.map_or_else(|| ultimo.clone(), |a| format!("{a} · {ultimo}")),
        None => autor.unwrap_or_else(|| t!("Pódcast").to_owned()),
    };
    let (abrir, tocar) = (x.url.clone(), x.url.clone());
    let hace = if x.radio {
        format!("{} · {}", x.titulo, t!("Emisora"))
    } else {
        format!("{}. {debajo}", tf!("Ver los episodios de {}", x.titulo))
    };
    let tapa = tapa(s, l, x.imagen.as_deref(), &x.titulo, TAPA);
    let llegando = llegando(s, x);
    let suena = move |s: &mut State| podcast::escuchar(s, &tocar);
    let escuchar = if l.compacto {
        IconButton::new(&icons::SEGUIR)
            .variant(IconButtonVariant::Neutral)
            .dice(tf!("Escuchar {}", x.titulo))
            .disabled(llegando)
            .on_press(suena)
            .build(&l.k)
    } else {
        Button::new(if llegando {
            t!("Abriendo")
        } else {
            t!("Escuchar")
        })
        .icon(&icons::SEGUIR)
        .disabled(llegando)
        .on_press(suena)
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Escuchar {}", x.titulo)))
    };
    row()
        .key(format!("seguido-{}", x.url))
        .role("listitem")
        .w_full()
        .pr(8.0)
        .gap(6.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .on_secondary_press(menus::al_pulsar(menus::Sobre::Musica(DeMusica::Podcast(
            x.url.clone(),
        ))))
        .child(
            fila(l, "abrir-podcast".to_owned(), hace)
                .on_press(move |s: &mut State| podcast::abrir(s, &abrir))
                .children(renglones(l, tapa, &x.titulo, debajo)),
        )
        .child(escuchar.key("escuchar-podcast"))
        .child(mas(l, x, format!("mas-podcast-{}", x.url)))
}

/// Un programa abierto, con la cabecera de un disco y sus episodios.
pub(super) fn dentro(s: &State, l: &Lienzo, x: &Seguido) -> El {
    let hay = s
        .musica
        .podcast
        .programas
        .get(&x.url)
        .and_then(Option::as_ref);
    let programa = hay.and_then(|r| r.as_ref().ok());
    let lado = if l.compacto { 96.0 } else { 148.0 };
    let cuantos = programa.map(|p| match p.episodios.len() {
        1 => t!("1 episodio").to_owned(),
        n => tf!("{} episodios", formato::cantidad(n as u64)),
    });
    let datos: Vec<String> = x.autor.iter().cloned().chain(cuantos).collect();
    let suya = x.url.clone();
    let botones = row()
        .pt(8.0)
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(
            Button::new(t!("Escuchar lo último"))
                .icon(&icons::SEGUIR)
                .skin(principal(&l.k, &l.tk))
                .disabled(llegando(s, x) || programa.is_none_or(|p| p.episodios.is_empty()))
                .on_press(move |s: &mut State| podcast::escuchar(s, &suya))
                .build(&l.k)
                .key("escuchar-lo-ultimo"),
        )
        .child(mas(l, x, "mas-de-podcast".to_owned()));
    let cabeza = row()
        .w_full()
        .gap(if l.compacto { 14.0 } else { 22.0 })
        .items_center()
        .pt(4.0)
        .pb(12.0)
        .child(
            tapa(s, l, x.imagen.as_deref(), &x.titulo, lado)
                .radius(l.tk.r_card)
                .border(1.0, l.tk.line[1]),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(x.titulo.clone())
                        .role("heading")
                        .font(TextStyle::new(if l.compacto { 18.0 } else { 24.0 }, 650.0))
                        .color(l.tk.tinta[0])
                        .wrap_anywhere()
                        .max_lines(2),
                )
                .child(
                    text(datos.join(" · "))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[1])
                        .truncate(),
                )
                .children(
                    programa
                        .filter(|p| !p.descripcion.is_empty() && !l.compacto)
                        .map(|p| {
                            text(p.descripcion.clone())
                                .font(l.k.ty.text_small)
                                .color(l.tk.tinta[1])
                                .max_lines(2)
                        }),
                )
                .child(botones),
        );
    let cuerpo = col().w_full().max_w(ANCHO).child(cabeza);
    let sitio = deslizar(l, "podcast-abierto").on_escape(|s: &mut State, _: &mut Tx| volver(s));
    let dentro = match hay {
        None => row()
            .gap(10.0)
            .px(12.0)
            .py(12.0)
            .items_center()
            .live_region(rune::LiveRegion::Polite)
            .child(olita(l))
            .child(
                text(t!("Pidiendo los episodios"))
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1]),
            ),
        Some(Err(no)) => {
            let otra_vez = Button::new(t!("Volver a intentarlo"))
                .on_press(podcast::volver_a_pedir)
                .build(&l.k)
                .key("otra-vez-podcast");
            return sitio.child(cuerpo.child(mensaje(
                s,
                l,
                t!("No han llegado los episodios"),
                no,
                Some(otra_vez),
            )));
        }
        Some(Ok(p)) => {
            let suyos: Arc<[Episodio]> = p.episodios.as_slice().into();
            let (claves, lienzo) = (Arc::clone(&suyos), l.clone());
            col()
                .w_full()
                .role("list")
                .label(t!("Episodios"))
                .growth(GrowthSpec::default())
                .virtual_rows(
                    suyos.len(),
                    l.k.text_size(FILA),
                    move |_: &State, i| format!("episodio-{}", claves[i].url).into(),
                    move |_: &State, i| episodio(&lienzo, &suyos[i]),
                )
        }
    };
    sitio.child(cuerpo.child(dentro))
}

fn episodio(l: &Lienzo, e: &Episodio) -> El {
    let mut datos: Vec<String> = e
        .publicado
        .map(formato::fecha_publicada)
        .into_iter()
        .collect();
    datos.extend(e.duracion.map(|d| formato::duracion(d.into())));
    let debajo = datos.join(" · ");
    let (oir, bajar) = (e.clone(), e.clone());
    let [icono, letrero] = renglones(
        l,
        rune::icon(&icons::SEGUIR, 18.0).color(l.tk.tinta[1]),
        &e.titulo,
        debajo.clone(),
    );
    row()
        .role("listitem")
        .w_full()
        .pr(8.0)
        .gap(4.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .child(
            fila(
                l,
                "oir-episodio".to_owned(),
                tf!("Escuchar {}, {debajo}", e.titulo),
            )
            .on_press(move |s: &mut State| podcast::oir(s, &oir))
            .child(icono)
            .child(letrero),
        )
        .child(
            IconButton::new(&icons::DESCARGA)
                .variant(IconButtonVariant::Ghost)
                .dice(tf!("Descargar {}", e.titulo))
                .on_press(move |s: &mut State| podcast::bajar(s, &bajar))
                .build(&l.k)
                .key("bajar-episodio"),
        )
}
