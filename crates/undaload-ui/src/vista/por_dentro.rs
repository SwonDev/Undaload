//! Lo que una fuente cuenta de un resultado, dentro de su ficha: cómo empieza un libro y su índice, lo que cambia en cada
//! versión de un programa, los capítulos que se oyen, lo que opina la gente. Lo que no da la fuente no sale.
//!
//! Nada empuja lo que se está leyendo: lo que se sabe que va a llegar tiene su sitio guardado, y lo demás entra debajo.

use rune::{El, Family, SurfaceFit, TextStyle, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant};
use undaload_sources::por_dentro::{Parte, Pista, Publicada, Que, Resena};
use undaload_sources::{Category, SourceKind};

use super::Lienzo;
use super::bloques::{con_boton, superficie, titulado};
use super::escrito as texto;
use super::piezas::{Diana as _, dato, linea};
use super::vistazo::{Cifra, Contenido};
use crate::caratulas;
use crate::consultor::InfraRed;
use crate::escrito;
use crate::formato;
use crate::icons;
use crate::idioma::text;
use crate::state::{Resultado, State};

/// Con qué se guarda cómo empieza un libro, y lo nuevo de una versión.
pub(crate) const COMIENZO: &str = "comienzo";
/// Partes de un índice que se ven sin desplegarlo.
const PARTES: usize = 4;
/// Y capítulos de cada una.
const CAPITULOS: usize = 5;

pub(crate) fn novedades_de(v: &Publicada) -> String {
    format!("novedades-{}", v.nombre)
}

fn suyo<'a>(s: &'a State, r: &Resultado) -> Option<&'a Contenido> {
    s.detalle_vistazo.get(&r.clave())
}

/// Despliega o recoge una parte de la ficha abierta.
/// ¿Falta por llegar lo que cuenta su fuente? Sin red, o si la persona no deja preguntar, no va a llegar nada y no se le
/// guarda sitio.
fn vendra(s: &State, r: &Resultado) -> bool {
    match suyo(s, r) {
        Some(c) => !c.llegado,
        None => !s.sin_red && caratulas::se_pregunta(s),
    }
}

/// El permiso que dice su ficha, cuando la búsqueda no lo sabía: con palabras, o vacío si aún está por llegar.
pub(super) fn licencia(s: &State, r: &Resultado) -> Option<String> {
    if r.hit.source != SourceKind::Gutenberg || r.hit.procedencia.licencia.is_some() {
        return None;
    }
    match suyo(s, r).and_then(|c| c.dentro.licencia.as_deref()) {
        Some(suya) => Some(crate::procedencia::licencia_legible(suya)),
        None => vendra(s, r).then(String::new),
    }
}

fn alternar(s: &mut State, clave: &str, cual: &str) {
    if let Some(c) = s.detalle_vistazo.get_mut(clave)
        && !c.abiertos.remove(cual)
    {
        c.abiertos.insert(cual.to_owned());
    }
}

/// Qué es, de quién y dónde está, y «Traducir» para toda la ficha. Sale desde el principio, con lo que ya se sabe.
pub(super) fn de_quien(
    s: &State,
    l: &Lienzo,
    r: &Resultado,
    que_es: &str,
    ancho: f32,
) -> Option<El> {
    if !InfraRed::hay_vistazo(r) {
        return None;
    }
    let autor = crate::procedencia::de(r).autor.filter(|a| !a.is_empty())?;
    let nombre = text(formato::partible(&autor))
        .font(l.k.ty.text_small_medium)
        .color(l.tk.tinta[0])
        .truncate();
    let (suyo_es, dicho) = (r.clone(), tf!("Ver todo lo de {autor}"));
    let quien = el()
        .key("de-su-autor")
        .diana()
        .role("button")
        .label(crate::idioma::dicho(dicho.clone()))
        .help(crate::idioma::dicho(dicho))
        .shrink_by(0.0)
        .max_w(texto::para_el_autor(l, ancho))
        .radius(l.tk.r_chip)
        .press_scale(0.98)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| de_su_autor(s, &suyo_es, tx))
        .child(nombre);
    let suelto = |t: String| dato(l, t).shrink_by(0.0);
    let clave = r.clave();
    let contenido = suyo(s, r);
    let textos = contenido.map(|c| c.textos()).unwrap_or_default();
    Some(
        col()
            .key("de-quien")
            .w_full()
            .gap(4.0)
            .child(
                row()
                    .w_full()
                    .min_h(l.k.text_size(24.0))
                    .gap(5.0)
                    .items_center()
                    .child(suelto(format!("{que_es} ·")))
                    .child(quien)
                    .child(
                        dato(
                            l,
                            format!("· {}", undaload_idioma::texto(r.hit.source.label())),
                        )
                        .truncate()
                        .shrink_by(1.0),
                    )
                    .child(el().grow(1.0))
                    .children(texto::traducir(
                        s,
                        l,
                        &clave,
                        contenido.is_some_and(|c| c.ajena),
                        ancho < texto::ESTRECHA,
                        move || textos.clone(),
                    )),
            )
            .children(texto::sin_traducir(s, l, &clave)),
    )
}

/// A todo lo de su autor. En una forja, a su página; en las demás, a lo que se encuentra con su nombre. Se puede volver.
fn de_su_autor(s: &mut State, r: &Resultado, tx: &mut rune::Tx) {
    if let Some(web) = r.hit.procedencia.autor_url.clone() {
        return super::buscar::abrir_web(web)(s, tx);
    }
    match &r.proyecto {
        Some(p) => {
            let casa = p.web.split('/').take(3).collect::<Vec<_>>().join("/");
            super::buscar::abrir_web(format!("{casa}/{}", p.autor))(s, tx);
        }
        None => {
            if let Some(autor) = crate::procedencia::de(r).autor {
                buscar(s, &autor, r.hit.category);
            }
        }
    }
}

/// Busca otra cosa desde la ficha: atrás devuelve a ella.
fn buscar(s: &mut State, que: &str, categoria: Category) {
    crate::donde::guardar_la_busqueda(s, true);
    s.abierto = None;
    s.consulta = rune::TextEdit::new(que);
    s.categoria = Some(categoria).filter(|c| *c != Category::Otros);
    crate::runtime::buscar(s);
}

/// Un libro, abierto por donde empieza: su portada y al lado sus primeras líneas. Mide lo mismo antes de llegar.
pub(super) fn como_empieza(s: &State, l: &Lienzo, r: &Resultado, entera: bool) -> Option<El> {
    // Sin nada que leer, ni ahora ni luego, vale la de siempre.
    let hay = suyo(s, r).is_some_and(|c| c.leidos.contains_key(COMIENZO));
    if !hay && !vendra(s, r) {
        return None;
    }
    if r.hit.source != SourceKind::Gutenberg {
        return None;
    }
    let ancho = if entera { 200.0 } else { 112.0 };
    let alto = ancho * 1.5;
    let dibujo = super::vistazo::portada_sin_nombre(s, l, r, [ancho, alto], l.tk.r_ctl);
    let portada = match crate::consultor::portada_de_gutenberg(r) {
        Some(url) => {
            let url = &url;
            let _ = s.caratulas.ejemplo(r.hit.source, url, true, false);
            dibujo.children(caratulas::ejemplo_grande(s, url).map(|imagen| {
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(l.tk.r_ctl)
                    .children(
                        s.caratulas
                            .orillas(url, true)
                            .map(|o| super::portadas::lados(l, &o, alto, l.tk.r_ctl)),
                    )
                    .child(
                        el().absolute(0.0, 0.0)
                            .w_full()
                            .h_full()
                            .pixels_fit(imagen.pixels(), SurfaceFit::Fit),
                    )
            }))
        }
        None => dibujo,
    };
    let contenido = suyo(s, r);
    let clave = r.clave();
    let comienzo = contenido.and_then(|c| c.leidos.get(COMIENZO));
    let abierto = contenido.is_some_and(|c| c.abiertos.contains(COMIENZO));
    // La letra con la que se lee un libro en su visor.
    let mide = if entera { 16.0 } else { 14.0 };
    let letra =
        l.k.text(TextStyle::new(mide, 400.0))
            .family(Family::Named(".New York, New York, ui-serif, Georgia"));
    let hueco = alto - l.k.text_size(24.0);
    let caben = (hueco / l.k.text_size((mide * 1.5).round()))
        .floor()
        .max(3.0) as usize;
    let hojas = comienzo.map(|leido| {
        let leido = escrito::el_que_se_ve(s, &clave, COMIENZO, leido);
        let parrafos: Vec<&str> = leido.bloques.iter().filter_map(|b| b.texto()).collect();
        rune::text(parrafos.join("\n\n"))
            .key("primeras-lineas")
            .font(letra)
            .color(l.tk.tinta[0])
            .w_full()
            .wrap()
            .max_lines(if abierto { 0 } else { caben })
            .selectable(true)
    });
    let pagina = col()
        .min_w(0.0)
        .grow(1.0)
        .gap(6.0)
        .child(dato(l, t!("Así empieza")))
        .child(match hojas {
            Some(hojas) if abierto => hojas,
            Some(hojas) => el().w_full().h(hueco).child(hojas),
            None => el().w_full().h(hueco),
        });
    let seguir = comienzo.map(|_| {
        let clave = clave.clone();
        row().child(
            Button::new(if abierto {
                t!("Recoger")
            } else {
                t!("Seguir leyendo")
            })
            .icon(&icons::LIBRO)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State| alternar(s, &clave, COMIENZO))
            .build(&l.k)
            .key("seguir-leyendo"),
        )
    });
    Some(
        col()
            .key("como-empieza")
            .w_full()
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .gap(if entera { 28.0 } else { 16.0 })
                    .items_start()
                    .child(portada.shrink_by(0.0))
                    .child(pagina),
            )
            // Su sitio está guardado desde el principio.
            .child(el().w_full().h(l.k.text_size(26.0)).children(seguir)),
    )
}

/// De qué va, justo debajo de lo que se puede hacer. Su sitio está guardado: al llegar no empuja nada.
pub(super) fn de_que_va(s: &State, l: &Lienzo, r: &Resultado, ancho: f32) -> Option<El> {
    const RENGLONES: f32 = 5.0;
    if r.hit.source != SourceKind::Gutenberg {
        return None;
    }
    let cual = Que::DeQueVa.clave();
    let contenido = suyo(s, r);
    let clave = r.clave();
    let abierto = contenido.is_some_and(|c| c.abiertos.contains(cual));
    let alto = l.k.text_size(19.0) * RENGLONES;
    // Con lo que mide una letra de media: si cabe de sobra, no hay nada que desplegar.
    let letras = (ancho - 28.0) / l.k.text_size(5.8);
    // En la entera, lo de debajo llega a la vez: puede medir algo más sin empujar nada que se esté leyendo.
    let renglones = if ancho < texto::ESTRECHA {
        RENGLONES
    } else {
        RENGLONES + 3.0
    };
    let cabe = contenido
        .and_then(|c| c.leidos.get(cual))
        .is_some_and(|leido| {
            let leido = escrito::el_que_se_ve(s, &clave, cual, leido);
            let cuantas: usize = leido
                .bloques
                .iter()
                .filter_map(|b| b.texto())
                .map(|t| t.chars().count() + 1)
                .sum();
            (cuantas as f32 / letras).ceil() <= renglones
        });
    let dentro = match contenido.and_then(|c| c.leidos.get(cual)) {
        Some(leido) => {
            let leido = escrito::el_que_se_ve(s, &clave, cual, leido);
            if abierto || cabe {
                texto::cuerpo(l, cual, &leido.bloques)
            } else {
                let todo: Vec<&str> = leido.bloques.iter().filter_map(|b| b.texto()).collect();
                el().w_full().h(alto).child(
                    rune::text(todo.join(" "))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[1])
                        .w_full()
                        .wrap()
                        .max_lines(5),
                )
            }
        }
        // Ha contestado y no lo dice, o no va a contestar.
        None if !vendra(s, r) => return None,
        None => el().w_full().h(alto),
    };
    let de_programa = contenido.is_some_and(|c| c.dentro.resumen_de_programa);
    let clave_suya = clave.clone();
    let mas = Button::new(if abierto {
        t!("Leer menos")
    } else {
        t!("Leer más")
    })
    .variant(ButtonVariant::Ghost)
    .control_size(ControlSize::Small)
    .disabled(!contenido.is_some_and(|c| c.llegado))
    .on_press(move |s: &mut State| alternar(s, &clave_suya, Que::DeQueVa.clave()))
    .build(&l.k)
    .key("leer-de-que-va");
    Some(
        con_boton(
            l,
            t!("De qué va"),
            (!cabe).then_some(mas),
            superficie(l)
                .py(12.0)
                .gap(6.0)
                .min_h(alto + 24.0)
                .child(dentro)
                .children((de_programa && (abierto || cabe)).then(|| {
                    dato(
                        l,
                        t!("Gutenberg avisa de que este resumen lo ha escrito un programa"),
                    )
                    .max_lines(0)
                })),
        )
        .key("de-que-va"),
    )
}

/// Lo que se mira y se lee: lo nuevo de la versión elegida, lo que cuenta su autor, el índice, lo que se oye y lo que opina
/// la gente.
pub(super) fn para_leer(s: &State, l: &Lienzo, r: &Resultado) -> Vec<El> {
    let Some(c) = suyo(s, r) else {
        return Vec::new();
    };
    let clave = r.clave();
    let bloque = |cual: String, titulo: String| {
        let leido = c.leidos.get(&cual)?;
        let leido = escrito::el_que_se_ve(s, &clave, &cual, leido);
        let (de, suya) = (clave.clone(), cual.clone());
        Some(texto::bloque(
            l,
            &cual,
            &titulo,
            leido,
            c.abiertos.contains(&cual),
            move |s: &mut State| alternar(s, &de, &suya),
        ))
    };
    let novedades = c.dentro.versiones.get(c.version).and_then(|v| {
        bloque(
            novedades_de(v),
            tf!("Novedades de la {}", v.nombre.trim_start_matches('v')),
        )
    });
    // De una obra ajena no habla su autor, sino quien la sube.
    let de_otro = matches!(
        r.hit.source,
        SourceKind::LibriVox | SourceKind::InternetArchive
    );
    let cuenta = bloque(
        Que::Cuenta.clave().to_owned(),
        if de_otro {
            t!("De qué va").to_owned()
        } else {
            t!("Lo que cuenta su autor").to_owned()
        },
    );
    let abierto = |cual: &str| c.abiertos.contains(cual);
    // El de un libro de Gutenberg ya va arriba, en su sitio guardado.
    let de_que_va = (r.hit.source != SourceKind::Gutenberg)
        .then(|| bloque(Que::DeQueVa.clave().to_owned(), t!("De qué va").to_owned()))
        .flatten();
    [
        de_que_va,
        reparto(l, &c.dentro.reparto),
        novedades,
        cuenta,
        indice(l, &clave, &c.dentro.indice, abierto("indice")),
        pistas(s, l, r, &c.dentro.pistas, abierto("pistas")),
        resenas(l, &clave, c, abierto("resenas")),
        etiquetas(l, r, &c.dentro.etiquetas),
        segun(l, &c.dentro.segun),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Quién sale y de qué hace.
fn reparto(l: &Lienzo, quienes: &[(String, Option<String>)]) -> Option<El> {
    if quienes.is_empty() {
        return None;
    }
    let mut dentro = superficie(l).py(4.0);
    for (nombre, papel) in quienes {
        dentro = dentro.child(
            row()
                .w_full()
                .min_h(l.k.text_size(28.0))
                .gap(12.0)
                .items_center()
                .child(
                    rune::text(nombre.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .min_w(0.0)
                        .grow(1.0),
                )
                .children(
                    papel
                        .clone()
                        .map(|p| dato(l, p).max_w(l.k.text_size(180.0))),
                ),
        );
    }
    Some(titulado(l, t!("Quién sale"), dentro).key("quien-sale"))
}

/// De dónde sale lo que se cuenta, con su enlace: sus licencias piden que se diga.
fn segun(l: &Lienzo, fuentes: &[(String, String)]) -> Option<El> {
    if fuentes.is_empty() {
        return None;
    }
    Some(
        row()
            .key("segun-quien-lo-cuenta")
            .w_full()
            .gap(4.0)
            .items_center()
            .flex_wrap()
            .child(dato(l, t!("Lo cuentan")).shrink_by(0.0))
            .children(fuentes.iter().enumerate().map(|(i, (nombre, web))| {
                super::buscar::boton_web(l, nombre, web.clone(), &format!("segun-{i}"))
            })),
    )
}

/// «Ver los 31», «Recoger»: lo que hay detrás de lo que se enseña de entrada.
fn desplegar(l: &Lienzo, clave: &str, cual: &'static str, dicho: String, que: &str) -> El {
    let clave = clave.to_owned();
    Button::new(crate::idioma::dicho(dicho.clone()))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(move |s: &mut State| alternar(s, &clave, cual))
        .build(&l.k)
        .label(crate::idioma::dicho(format!("{dicho}: {que}")))
        .key(format!("desplegar-{cual}"))
}

/// El índice: por partes, con los primeros capítulos de cada una. Con más de cuatro partes, plegado.
fn indice(l: &Lienzo, clave: &str, partes: &[Parte], abierto: bool) -> Option<El> {
    let total: usize = partes.iter().map(|p| p.capitulos.len()).sum();
    if total < 2 {
        return None;
    }
    let caben = if abierto {
        partes.len()
    } else {
        partes.len().min(PARTES)
    };
    // Un libro sin partes enseña más capítulos: son una lista seguida.
    let por_parte = match (abierto, partes.len()) {
        (true, _) => usize::MAX,
        (false, 1) => 2 * CAPITULOS,
        _ => CAPITULOS,
    };
    let sigue = caben < partes.len() || partes.iter().any(|p| p.capitulos.len() > por_parte);
    let mut dentro = superficie(l);
    for (i, parte) in partes.iter().take(caben).enumerate() {
        if i > 0 {
            dentro = dentro.child(linea(l));
        }
        let faltan = parte.capitulos.len().saturating_sub(por_parte);
        dentro = dentro.child(
            col()
                .w_full()
                .py(l.aire(10.0))
                .gap(3.0)
                .children((!parte.titulo.is_empty()).then(|| {
                    rune::text(parte.titulo.clone())
                        .font(l.k.ty.text_small_medium)
                        .color(l.tk.tinta[2])
                        .wrap()
                }))
                .children(parte.capitulos.iter().take(por_parte).map(|c| {
                    rune::text(c.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[1])
                        .w_full()
                        .wrap_anywhere()
                        .max_lines(2)
                }))
                .children((faltan > 0).then(|| {
                    dato(
                        l,
                        if faltan == 1 {
                            t!("y uno más").to_owned()
                        } else {
                            tf!("y {faltan} más")
                        },
                    )
                })),
        );
    }
    let boton = (sigue || abierto).then(|| {
        let dicho = if abierto {
            t!("Recoger").to_owned()
        } else {
            tf!("Ver los {total}")
        };
        desplegar(l, clave, "indice", dicho, t!("Índice"))
    });
    Some(con_boton(l, (t!("Índice"), total), boton, dentro).key("indice"))
}

/// Lo que se oye, pista a pista.
fn pistas(s: &State, l: &Lienzo, r: &Resultado, pistas: &[Pista], abierto: bool) -> Option<El> {
    const DE_ENTRADA: usize = 6;
    // Una sola ya tiene su botón arriba.
    if pistas.len() < 2 {
        return None;
    }
    let caben = if abierto {
        pistas.len()
    } else {
        pistas.len().min(DE_ENTRADA)
    };
    let mut dentro = superficie(l).py(4.0);
    for (i, p) in pistas.iter().take(caben).enumerate() {
        let (url, titulo) = (p.url.clone(), p.titulo.clone());
        let (kind, pagina) = (r.hit.source, r.hit.source_url.clone());
        dentro = dentro.child(
            row()
                .key(format!("pista-{i}"))
                .w_full()
                .min_h(l.k.text_size(34.0))
                .gap(8.0)
                .items_center()
                .child(
                    IconButton::new(&icons::SEGUIR)
                        .variant(IconButtonVariant::GhostMuted)
                        .label(crate::idioma::dicho(tf!(
                            "Escuchar un trozo de {}",
                            p.titulo
                        )))
                        .disabled(s.sin_red)
                        .on_press(move |s: &mut State| {
                            crate::reproduccion::ver_un_trozo(
                                s,
                                kind,
                                pagina.clone(),
                                url.clone(),
                                titulo.clone(),
                                true,
                            );
                        })
                        .build(&l.k)
                        .key("oir"),
                )
                .child(
                    rune::text(p.titulo.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .help_when_truncated(p.titulo.clone())
                        .min_w(0.0)
                        .grow(1.0),
                )
                .children(p.segundos.map(|n| {
                    dato(l, formato::reloj(u64::from(n)))
                        .font_features([(*b"tnum", 1)])
                        .shrink_by(0.0)
                })),
        );
    }
    let boton = (pistas.len() > DE_ENTRADA).then(|| {
        let dicho = if abierto {
            t!("Recoger").to_owned()
        } else {
            tf!("Ver las {}", pistas.len())
        };
        desplegar(l, &r.clave(), "pistas", dicho, t!("Para escuchar"))
    });
    Some(con_boton(l, (t!("Para escuchar"), pistas.len()), boton, dentro).key("pistas"))
}

/// Lo que dice la gente en su fuente.
fn resenas(l: &Lienzo, clave: &str, c: &Contenido, abierto: bool) -> Option<El> {
    const DE_ENTRADA: usize = 2;
    let todas = &c.dentro.resenas;
    if todas.is_empty() {
        return None;
    }
    let caben = if abierto {
        todas.len()
    } else {
        todas.len().min(DE_ENTRADA)
    };
    let mut dentro = superficie(l);
    for (i, o) in todas.iter().take(caben).enumerate() {
        if i > 0 {
            dentro = dentro.child(linea(l));
        }
        dentro = dentro.child(una_resena(l, o, abierto));
    }
    let titulo = match c.dentro.nota {
        Some((media, cuantas)) if cuantas > 1 => {
            tf!(
                "Lo que dice la gente: {} de 5",
                formato::decimal(f64::from(media))
            )
        }
        _ => t!("Lo que dice la gente").to_owned(),
    };
    let boton = (todas.len() > DE_ENTRADA).then(|| {
        let dicho = if abierto {
            t!("Recoger").to_owned()
        } else {
            tf!("Ver las {}", todas.len())
        };
        desplegar(l, clave, "resenas", dicho, t!("Lo que dice la gente"))
    });
    Some(con_boton(l, &titulo, boton, dentro).key("resenas"))
}

fn una_resena(l: &Lienzo, o: &Resena, entera: bool) -> El {
    let firma: Vec<String> = o
        .nota
        .map(|n| tf!("{n} de 5"))
        .into_iter()
        .chain((!o.quien.is_empty()).then(|| o.quien.clone()))
        .chain(o.fecha.map(formato::fecha_publicada))
        .collect();
    col()
        .w_full()
        .py(l.aire(10.0))
        .gap(3.0)
        .children((!o.titulo.is_empty()).then(|| {
            rune::text(o.titulo.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap_anywhere()
        }))
        .child(
            rune::text(o.texto.clone())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .w_full()
                .wrap_anywhere()
                .max_lines(if entera { 0 } else { 4 })
                .selectable(true),
        )
        .children((!firma.is_empty()).then(|| dato(l, firma.join(" · "))))
}

/// De qué trata: cada tema busca lo que lo lleva.
fn etiquetas(l: &Lienzo, r: &Resultado, etiquetas: &[String]) -> Option<El> {
    if etiquetas.is_empty() {
        return None;
    }
    let categoria = r.hit.category;
    Some(
        row()
            .key("etiquetas")
            .role("group")
            .label(t!("Etiquetas"))
            .w_full()
            .gap(6.0)
            .flex_wrap()
            .children(etiquetas.iter().enumerate().map(|(i, texto)| {
                let suya = texto.clone();
                el().key(format!("etiqueta-{i}"))
                    .diana()
                    .role("button")
                    .label(crate::idioma::dicho(tf!("Buscar {texto}")))
                    .px(10.0)
                    .py(4.0)
                    .max_w_full()
                    .radius(l.tk.r_chip)
                    .fill(l.tk.fill[1])
                    .hover_fill(l.tk.fill[2])
                    .press_scale(0.97)
                    .on_press(move |s: &mut State| buscar(s, &suya, categoria))
                    .child(
                        rune::text(texto.clone())
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[0])
                            .truncate(),
                    )
            })),
    )
}

/// Las versiones que ha publicado un programa: al elegir una se lee qué cambió en ella.
pub(super) fn publicadas(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    const DE_ENTRADA: usize = 4;
    let c = suyo(s, r)?;
    let todas = &c.dentro.versiones;
    if todas.len() < 2 {
        return None;
    }
    let abierto = c.abiertos.contains("versiones") || c.version >= DE_ENTRADA;
    let caben = if abierto {
        todas.len()
    } else {
        todas.len().min(DE_ENTRADA)
    };
    let clave = r.clave();
    let filas = todas.iter().take(caben).enumerate().map(|(i, v)| {
        let puesta = i == c.version;
        let detalle: Vec<String> = v
            .fecha
            .map(formato::fecha_publicada)
            .into_iter()
            .chain(v.de_prueba.then(|| t!("de prueba").to_owned()))
            .collect();
        let detalle = detalle.join(" · ");
        let ocupa = v.tamano.map(formato::tamano).unwrap_or_default();
        let de = clave.clone();
        let fila = row()
            .key(format!("publicada-{i}"))
            .role("radio")
            .checked(puesta)
            .label(crate::idioma::dicho(format!(
                "{}, {detalle} {ocupa}",
                v.nombre
            )))
            .w_full()
            .px(10.0)
            .py(l.aire(7.0))
            .gap(10.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .on_press(move |s: &mut State| {
                if let Some(c) = s.detalle_vistazo.get_mut(&de) {
                    c.version = i;
                }
            })
            .child(
                col()
                    .min_w(0.0)
                    .grow(1.0)
                    .gap(1.0)
                    .child(
                        rune::text(v.nombre.clone())
                            .font(l.k.ty.ui_medium)
                            .color(l.tk.tinta[0])
                            .truncate(),
                    )
                    .children((!detalle.is_empty()).then(|| dato(l, detalle))),
            )
            .child(
                text(ocupa)
                    .font(l.k.ty.ui)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[1])
                    .shrink_by(0.0),
            );
        if puesta {
            fila.fill(l.tk.fill[2])
        } else {
            fila.hover_fill(l.tk.fill[0])
        }
    });
    let boton = (caben < todas.len()).then(|| {
        desplegar(
            l,
            &clave,
            "versiones",
            tf!("Ver las {}", todas.len()),
            t!("Versiones"),
        )
    });
    Some(
        con_boton(
            l,
            t!("Versiones"),
            boton,
            superficie(l).px(4.0).py(4.0).child(
                col()
                    .role("radiogroup")
                    .label(t!("Versiones"))
                    .w_full()
                    .gap(2.0)
                    .children(filas),
            ),
        )
        .key("versiones-publicadas"),
    )
}

/// Lo demás de quien firma un libro. Se abre su ficha, y de ahí a todo lo suyo.
pub(super) fn del_mismo_autor(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    let c = suyo(s, r)?;
    let (obras, total) = &c.del_autor;
    if obras.is_empty() {
        return None;
    }
    let mut dentro = superficie(l).px(4.0).py(4.0);
    for (i, hit) in obras.iter().enumerate() {
        let titulo = formato::titulo(&hit.title);
        // «Marianela - Benito Pérez Galdós»: de quién es ya se sabe.
        let autor = hit.procedencia.autor.as_deref().unwrap_or_default();
        let titulo = titulo
            .strip_suffix(autor)
            .map_or(titulo.as_str(), |t| {
                t.trim_end_matches([' ', '-', '·', ','])
            })
            .to_owned();
        let hit = hit.clone();
        dentro = dentro.child(
            el().key(format!("del-autor-{i}"))
                .role("button")
                .label(crate::idioma::dicho(tf!("Ver la ficha de {titulo}")))
                .w_full()
                .px(10.0)
                .py(l.aire(7.0))
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[0])
                .on_press(move |s: &mut State| {
                    let suya = crate::consultor::de_hit(hit.clone());
                    s.abrir_ficha(&suya);
                })
                .child(
                    rune::text(titulo)
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                ),
        );
    }
    let este = r.clone();
    let boton = (*total > obras.len() + 1).then(|| {
        Button::new(crate::idioma::dicho(tf!("Ver los {total}")))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State, tx: &mut rune::Tx| de_su_autor(s, &este, tx))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Ver los {total} de su autor")))
            .key("todo-lo-del-autor")
    });
    Some(con_boton(l, t!("Del mismo autor"), boton, dentro).key("del-mismo-autor"))
}

/// Las cifras que da su fuente y que no trae la búsqueda. Su hueco está desde el principio, con el nombre puesto.
pub(super) fn cifras(s: &State, r: &Resultado) -> Vec<Cifra> {
    let c = suyo(s, r);
    if r.hit.source == SourceKind::LibriVox {
        return de_un_audiolibro(c, vendra(s, r), r);
    }
    if r.hit.source != SourceKind::Gutenberg {
        return Vec::new();
    }
    let al_mes = c.and_then(|c| c.dentro.al_mes);
    // «Spanish (Spain)»: de dónde es ya se dice en la lista, y aquí hay que ver las tres.
    let idioma = undaload_idioma::texto(r.hit.idioma.label());
    let idioma = idioma.split(['(', '（']).next().unwrap_or_default().trim();
    let mut idioma = Cifra::nueva(idioma.to_owned(), t!("Idioma")).a_su_medida();
    idioma.fila = t!("Idioma");
    let formato_suyo = Cifra::nueva("EPUB".to_owned(), t!("Formato"));
    let veces = match al_mes {
        Some(n) => Some(formato::cantidad(n)),
        None => vendra(s, r).then(String::new),
    };
    [idioma, formato_suyo]
        .into_iter()
        .chain(veces.map(|v| Cifra::nueva(v, t!("Al mes"))))
        .collect()
}

/// Lo que ocupa, cuántos capítulos trae y lo que dura entero. Lo que aún no se sabe deja su sitio.
fn de_un_audiolibro(c: Option<&Contenido>, vendra: bool, r: &Resultado) -> Vec<Cifra> {
    let pistas = c.map(|c| c.dentro.pistas.as_slice()).unwrap_or_default();
    let segundos: u64 = pistas
        .iter()
        .filter_map(|p| p.segundos)
        .map(u64::from)
        .sum();
    let si_hay = |hay: bool, valor: String, de: &str| {
        (hay || vendra).then(|| Cifra::nueva(if hay { valor } else { String::new() }, de))
    };
    let mut ocupa = r
        .hit
        .size
        .map(|b| Cifra::nueva(formato::tamano(b), t!("Tamaño")));
    if let Some(cifra) = &mut ocupa {
        cifra.fila = t!("Tamaño");
    }
    ocupa
        .into_iter()
        .chain(si_hay(
            !pistas.is_empty(),
            formato::cantidad(pistas.len() as u64),
            t!("Capítulos"),
        ))
        .chain(
            si_hay(segundos > 0, formato::duracion(segundos), t!("Duración"))
                .map(Cifra::a_su_medida),
        )
        .collect()
}

/// Los archivos que trae, con lo que ocupan.
pub(super) fn archivos(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    const DE_ENTRADA: usize = 6;
    let c = suyo(s, r)?;
    let todos = &c.dentro.archivos;
    if todos.is_empty() {
        return None;
    }
    let abierto = c.abiertos.contains("archivos");
    let caben = if abierto {
        todos.len()
    } else {
        todos.len().min(DE_ENTRADA)
    };
    let filas = todos.iter().take(caben).map(|(nombre, ocupa)| {
        row()
            .w_full()
            .min_h(l.k.text_size(28.0))
            .gap(12.0)
            .items_center()
            .child(
                rune::text(nombre.clone())
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[0])
                    .truncate_middle()
                    .help_when_truncated(nombre.clone())
                    .min_w(0.0)
                    .grow(1.0),
            )
            .children(ocupa.map(|b| dato(l, formato::tamano(b)).shrink_by(0.0)))
    });
    let boton = (todos.len() > DE_ENTRADA).then(|| {
        let dicho = if abierto {
            t!("Recoger").to_owned()
        } else {
            tf!("Ver los {}", todos.len())
        };
        desplegar(l, &r.clave(), "archivos", dicho, t!("Archivos"))
    });
    let dentro = superficie(l).py(6.0).children(filas);
    Some(con_boton(l, (t!("Archivos"), todos.len()), boton, dentro).key("archivos-de-dentro"))
}

/// Los datos que da su fuente y que la búsqueda no sabía.
pub(super) fn datos(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    let c = suyo(s, r)?;
    let autor = crate::procedencia::de(r).autor.unwrap_or_default();
    let arriba = r.hit.source == SourceKind::LibriVox && !c.dentro.pistas.is_empty();
    let suyos: Vec<(&str, &str)> = c
        .dentro
        .datos
        .iter()
        .filter(|(nombre, _)| !(arriba && *nombre == "Duración"))
        .filter_map(|(nombre, valor)| {
            if *nombre != "Autor" {
                return Some((*nombre, valor.as_str()));
            }
            // Su nombre ya está arriba: aquí, solo lo que no se ha dicho de él.
            match valor.strip_prefix(autor.as_str()) {
                _ if autor.is_empty() => Some((*nombre, valor.as_str())),
                Some(resto) => {
                    let resto = resto.trim_start_matches([',', ' ']);
                    (!resto.is_empty()).then_some(("Sobre el autor", resto))
                }
                None => valor
                    .contains(char::is_numeric)
                    .then_some((*nombre, valor.as_str())),
            }
        })
        .collect();
    if suyos.is_empty() {
        return None;
    }
    let filas = suyos
        .into_iter()
        .map(|(nombre, valor)| super::bloques::par(l, &undaload_idioma::rotulo(nombre), valor));
    let mut dentro = superficie(l);
    for (i, fila) in filas.enumerate() {
        if i > 0 {
            dentro = dentro.child(linea(l));
        }
        dentro = dentro.child(fila);
    }
    Some(titulado(l, t!("Más datos"), dentro).key("mas-datos-de-la-fuente"))
}
