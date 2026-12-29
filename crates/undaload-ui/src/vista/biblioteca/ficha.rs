//! La ficha de lo elegido: qué es, una sola acción principal, cómo está y dónde. Lo demás, en su menú.

use crate::idioma::text;
use rune::{El, ScrollSpec, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant};

use super::{Filas, pega, placa, portada_que_se_hojea, raya};
use crate::biblioteca::lectura::ESPECIALES;
use crate::biblioteca::{self, Entrada, Ficha, acciones};
use crate::descarga::{self, Que};
use crate::formato;
use crate::icons;
use crate::state::State;
use crate::visor::{self, Cosa, Especie};
use crate::vista::Lienzo;
use crate::vista::bloques::{bloque, con_boton, par_que_se_copia, par_que_se_pulsa, superficie};
use crate::vista::piezas::Dice as _;
use crate::vista::piezas::{
    apagada, barra_de_ficha, dato, ficha_con_barra, margen, principal, sin_verse,
};
use crate::vista::resultados::DOS_COLUMNAS;

/// Los de un grupo que se enumeran en su ficha: con más, se entra en él.
const ENUMERADOS: usize = 60;

/// `mide` es el ancho que tiene.
pub(super) fn ficha(s: &State, l: &Lienzo, filas: &Filas, mide: f32) -> Option<El> {
    let b = &s.biblioteca;
    let mut e = b.de_clave(b.abierta.as_deref()?)?;
    let primera = b.ficha(e.ids[0])?;
    // En Música se llama como en su lista: del archivo, muchas veces solo se sabe «06».
    if crate::musica::en_su_seccion(s)
        && !e.junta()
        && let Some(i) = s.musica.indice.en(&primera.e.ruta)
    {
        e.titulo.clone_from(&s.musica.indice.dicho[i].titulo);
    }
    let sola = l.ancho < DOS_COLUMNAS;
    let ancho = mide - 2.0 * margen(l);
    let titulo = e.titulo.clone();
    let se_va = s.yendose.se_van(&e.ids);
    let cuerpo = col()
        .key("ficha-biblioteca")
        .w_full()
        .h_full()
        .px(margen(l))
        .pt(l.barra_ficha + 12.0)
        .pb(24.0)
        .gap(16.0)
        .scroll(ScrollSpec::default())
        .child(portada(s, l, &e, pega(s, filas, primera).is_none(), ancho))
        .child(sin_verse(botones(s, l, filas, &e), se_va))
        .child(que_es(l, &e, primera))
        .children(super::obra::estrellas(s, l, &e))
        .children(estados(s, l, filas, &e))
        .children(super::obra::de_que_va(s, l, &e))
        .children(de_quien(l, primera))
        .children(los_que_faltan(s, l, &e))
        .child(tabla(s, l, filas, &e, primera))
        // Desplegada, son diez líneas: aquí no se lleva por delante nada de lo que se pulsa.
        .children(
            (!e.junta())
                .then(|| crate::vista::cine::tecnica(s, l, &primera.e.ruta))
                .flatten(),
        )
        .children(e.junta().then(|| dentro(s, l, &e)))
        .children(tambien_venia(s, l));
    let cuerpo = apagada(cuerpo, se_va);
    Some(ficha_con_barra(
        l,
        |v| {
            barra_de_ficha(
                v,
                titulo.clone(),
                titulo,
                sola.then_some(t!("Volver a la Biblioteca")),
                |s, _| biblioteca::al_lado::cerrar(s),
            )
        },
        cuerpo,
    ))
}

fn portada(s: &State, l: &Lienzo, e: &Entrada, limpia: bool, ancho: f32) -> El {
    let ancho = ancho.min(420.0);
    let alto = (ancho * 0.58).round();
    let mut p = el()
        .w(ancho)
        .h(alto)
        .radius(l.tk.r_card)
        .child(portada_que_se_hojea(
            s,
            l,
            e,
            limpia,
            [ancho, alto],
            l.tk.r_card,
            "ficha",
        ));
    let tapada = s.hojeo.tapa(super::se_hojea(s, e).as_ref(), "ficha");
    if let Some(avance) = e.avance.filter(|_| !tapada) {
        p = p.child(
            el().absolute(12.0, alto - 14.0)
                .child(raya(l, avance, ancho - 24.0).key("por-donde-iba")),
        );
    }
    p
}

/// Qué es, con palabras: el nombre ya va en la barra.
fn que_es(l: &Lienzo, e: &Entrada, f: &Ficha) -> El {
    let mut partes = vec![e.clase.uno().to_owned()];
    if e.junta() {
        partes.push(super::cuantos_trae(e));
    } else {
        partes.push(f.formato());
    }
    partes.extend(f.l.como.iter().cloned());
    dato(l, partes.join(" · ")).max_lines(0)
}

/// Lo primero que se querría hacer, marcarlo y lo demás.
fn botones(s: &State, l: &Lienzo, filas: &Filas, e: &Entrada) -> El {
    let b = &s.biblioteca;
    // La que se abriría.
    let toca = b
        .ficha(e.ids[0])
        .map(|f| descarga::opciones_de(s, biblioteca::fila_de(filas, &f.e), f))
        .unwrap_or_default();
    let mejor = b
        .ficha(e.ids[0])
        .and_then(|f| descarga::lo_que_toca_de_suyo(s, &f.e.ruta, &toca))
        .and_then(|que| descarga::ofrece(&toca, que));
    let mut fila = row().w_full().gap(8.0).items_center();
    if let Some(carpeta) = b.ficha(e.ids[0]).and_then(|f| b.fuera(&f.e.ruta)) {
        // Con su disco fuera no hay nada que abrir: lo que toca es decir dónde está ahora.
        fila = fila.child(
            Button::new(t!("Buscar carpeta…"))
                .icon(&icons::CARPETA)
                .control_size(ControlSize::Large)
                .skin(principal(&l.k, &l.tk))
                .on_press(buscarla(carpeta))
                .build(&l.k)
                .key("buscar-carpeta")
                .grow(1.0)
                .min_w(0.0),
        );
    } else if let Some(o) = mejor {
        let que = o.que;
        let nombre = match e.avance {
            Some(a) if que == Que::Ver && a < 1.0 => tf!("Seguir ({:.0} %)", a * 100.0),
            _ => o.nombre.clone(),
        };
        let ids = e.ids.clone();
        let mut boton = Button::new(crate::idioma::dicho(nombre.clone()))
            .control_size(ControlSize::Large)
            .skin(principal(&l.k, &l.tk));
        if que == Que::Ver && crate::vista::piezas::suena_o_se_ve(&o.nombre) {
            boton = boton.icon(&icons::SEGUIR);
        }
        fila = fila.child(
            boton
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if que == Que::Ver {
                        acciones::abrir(s, &ids, tx);
                    } else {
                        acciones::hacer(s, &ids[..1], que, tx);
                    }
                })
                .build(&l.k)
                .label(crate::idioma::dicho(format!("{nombre}: {}", e.titulo)))
                .key("ficha-principal")
                .grow(1.0)
                .min_w(0.0),
        );
    }
    let favorita = b.suyas(e).all(|f| f.e.favorito);
    let (para_favorito, para_menu) = (e.ids.clone(), e.ids.clone());
    fila.child(
        IconButton::new(if favorita {
            &icons::lleno::FAVORITO
        } else {
            &icons::FAVORITO
        })
        .variant(if favorita {
            IconButtonVariant::Neutral
        } else {
            IconButtonVariant::Ghost
        })
        .control_size(ControlSize::Large)
        .dice(if favorita {
            t!("Quitar de Favoritos (⌘L)")
        } else {
            t!("Añadir a Favoritos (⌘L)")
        })
        .on_press(move |s: &mut State| acciones::favorito(s, &para_favorito, !favorita))
        .build(&l.k)
        .key("ficha-favorito"),
    )
    .child(
        IconButton::new(&icons::MAS_OPCIONES)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            // A su lado está la fila, con el suyo.
            .dice_corto(
                t!("Más opciones"),
                tf!("Más opciones de {}, en su ficha", e.titulo),
            )
            .on_press(move |s: &mut State, tx: &mut Tx| {
                acciones::abrir_menu(s, para_menu.clone(), "ficha-mas", tx);
            })
            .build(&l.k)
            .key("ficha-mas"),
    )
}

/// Pregunta dónde está ahora esa carpeta.
fn buscarla(carpeta: &std::path::Path) -> impl Fn(&mut State, &mut Tx) + 'static + use<> {
    let carpeta = carpeta.to_owned();
    move |_, tx| acciones::buscar_carpeta(tx, carpeta.clone())
}

/// Lo que conviene saber de un vistazo, en fichas.
fn estados(s: &State, l: &Lienzo, filas: &Filas, e: &Entrada) -> Option<El> {
    let b = &s.biblioteca;
    let mut fichas = Vec::new();
    // De un grupo, lo del primero que tenga algo que decir.
    if let Some((icono, dicho)) = b.suyas(e).find_map(|f| pega(s, filas, f)) {
        fichas.push(placa(l, &dicho, Some(icono), l.tk.warn));
        // Si la primera está fuera, ya es el botón de arriba.
        let arriba = b.fuera(&b.ficha(e.ids[0])?.e.ruta).is_some();
        let otra = b.suyas(e).find_map(|f| b.fuera(&f.e.ruta));
        fichas.extend(otra.filter(|_| !arriba).map(|carpeta| {
            Button::new(t!("Buscar carpeta…"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(buscarla(carpeta))
                .build(&l.k)
                .key("buscar-carpeta")
        }));
    } else if b.suyas(e).all(|f| f.e.bajado) {
        fichas.push(placa(
            l,
            t!("Sin malware conocido"),
            Some(&icons::HECHO),
            l.tk.ok,
        ));
    }
    if let Some(sitio) = super::en_que_servidor(s, e) {
        fichas.push(placa(l, &sitio, Some(&icons::SERVIDOR), l.tk.tinta[1]));
    } else if b.suyas(e).any(|f| f.e.solo_lectura && !f.de_servidor()) {
        fichas.push(placa(l, t!("Solo lectura"), None, l.tk.tinta[1]));
    }
    let etiquetas: std::collections::BTreeSet<&String> =
        b.suyas(e).flat_map(|f| &f.e.etiquetas).collect();
    fichas.extend(
        etiquetas
            .into_iter()
            .take(8)
            .map(|t| placa(l, t, Some(&icons::ETIQUETA), l.tk.tinta[1])),
    );
    (!fichas.is_empty()).then(|| {
        row()
            .key("ficha-estados")
            .w_full()
            .gap(6.0)
            .items_center()
            .flex_wrap()
            .children(fichas)
    })
}

/// Quien lo escribió: al pulsarlo, todo lo suyo.
fn de_quien(l: &Lienzo, f: &Ficha) -> Option<El> {
    let nombre = f.de_quien()?.to_owned();
    let suyo = nombre.clone();
    let boton = Button::new(crate::idioma::dicho(nombre.clone()))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(move |s: &mut State| biblioteca::de_una_persona(s, &suyo))
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Ver todo lo de {nombre}")))
        .key("ficha-autor");
    Some(super::obra::de_que_nombres(l, t!("De"), [boton]))
}

/// Los números que faltan entre el primero y el último que se tienen de un cómic.
fn los_que_faltan(s: &State, l: &Lienzo, e: &Entrada) -> Option<El> {
    if e.clase != biblioteca::Clase::Comics || !e.junta() {
        return None;
    }
    let tengo: std::collections::BTreeSet<u32> = s
        .biblioteca
        .suyas(e)
        // Los anuales y los especiales llevan otra cuenta.
        .filter_map(|f| f.l.puesto.filter(|(de, _)| *de < ESPECIALES).zip(Some(f)))
        .flat_map(|((_, n), f)| n..=f.l.hasta.unwrap_or(n).min(n + 2_000))
        .collect();
    let (primero, ultimo) = (*tengo.first()?, *tengo.last()?);
    // Con saltos así no es una serie seguida.
    if ultimo - primero > 2_000 {
        return None;
    }
    let faltan: Vec<u32> = (primero..=ultimo).filter(|n| !tengo.contains(n)).collect();
    if faltan.is_empty() {
        return None;
    }
    let dicho = crate::entera::tramos(faltan.iter().copied());
    let buscado = e.titulo.clone();
    let boton = Button::new(t!("Buscarlos"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(move |s: &mut State| crate::runtime::buscar_texto(s, &buscado))
        .build(&l.k)
        .key("buscar-numeros");
    let fila = row()
        .key("numeros-que-faltan")
        .w_full()
        .gap(8.0)
        .items_center();
    let dicho = dato(l, tf!("Entre medias faltan {dicho}")).max_lines(0);
    Some(fila.child(dicho.grow(1.0).min_w(0.0)).child(boton))
}

fn tabla(s: &State, l: &Lienzo, filas: &Filas, e: &Entrada, f: &Ficha) -> El {
    let b = &s.biblioteca;
    let acabado = crate::vistos::acabado(f, e.avance);
    let mut datos: Vec<(&str, String)> = Vec::new();
    if let Some(a) = e.avance {
        datos.push((
            &acabado,
            if a >= 1.0 {
                t!("Entero").to_owned()
            } else {
                tf!("{:.0} %", a * 100.0)
            },
        ));
    }
    let suyo =
        f.e.descarga
            .clone()
            .unwrap_or_else(|| crate::programas::visto::clave_de_ruta(&f.e.ruta));
    if let Some((k, _)) = crate::de_windows::guardado(s, &suyo) {
        datos.extend(crate::de_windows::como_esta(s, k).map(|d| (t!("En tu Mac"), d)));
        let jugado = crate::tiempo_jugado::etiqueta(s, &crate::tiempo_jugado::de_windows(k));
        datos.extend(jugado.map(|t| (t!("Tiempo jugado"), t)));
    } else if let Some(d) = crate::de_windows::como_esta(s, &suyo) {
        datos.push((t!("En tu Mac"), d));
    }
    datos.push((t!("Tamaño"), formato::tamano(e.tamano)));
    datos.push((t!("Añadido"), formato::fecha(e.anadido)));
    if let Some(d) = biblioteca::fila_de(filas, &f.e) {
        let se_comparte = d.viva && d.estado == undaload_engines::EstadoDescarga::Completada;
        let como = match d.motor {
            undaload_engines::EngineKind::Rqbit if se_comparte => t!("Torrent, y lo compartes"),
            undaload_engines::EngineKind::Rqbit => t!("Torrent, sin compartir"),
            undaload_engines::EngineKind::Amule => t!("eD2k, y lo compartes"),
            undaload_engines::EngineKind::Directa => t!("Una web"),
            undaload_engines::EngineKind::Video => t!("Un vídeo de una web"),
        };
        datos.push((t!("De dónde"), como.to_owned()));
    } else if f.e.bajado {
        datos.push((t!("De dónde"), t!("Lo descargó Undaload").to_owned()));
    }
    let en: Vec<&str> = b
        .colecciones
        .iter()
        .filter(|c| e.ids.iter().any(|id| c.elementos.contains(id)))
        .map(|c| c.nombre.as_str())
        .collect();
    if !en.is_empty() {
        datos.push((t!("Colecciones"), en.join(", ")));
    }
    let carpeta = f.e.ruta.parent().unwrap_or(&f.e.ruta);
    if let biblioteca::Donde::EnServidor(nombre) = biblioteca::donde(s, None, &f.e) {
        datos.push((t!("Dónde"), tf!("En tu servidor «{nombre}»")));
    } else {
        datos.push((t!("Carpeta"), formato::ruta_visible(carpeta)));
    }
    if !e.junta() && !f.de_servidor() {
        let nombre = f.e.ruta.file_name().unwrap_or_default();
        datos.push((t!("Archivo"), nombre.to_string_lossy().into_owned()));
    }
    let id = f.e.id;
    let filas = datos.into_iter().map(|(que, valor)| {
        if que != undaload_idioma::texto(t!("Carpeta")) || f.e.tirado != 0 {
            return par_que_se_copia(l, que, &valor);
        }
        par_que_se_pulsa(l, que, &formato::partible(&valor), |carpeta| {
            row()
                .key("ir-a-su-carpeta")
                .role("button")
                .label(crate::idioma::dicho(format!(
                    "{}: {}",
                    t!("Mostrar en el Finder"),
                    formato::juntas(&formato::partible(&valor))
                )))
                .help(t!("Mostrar en el Finder"))
                .max_w_full()
                .mx(-6.0)
                .px(6.0)
                .radius(l.tk.r_chip)
                .hover_fill(l.tk.fill[1])
                .press_scale(0.97)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    acciones::hacer(s, &[id], Que::Finder, tx);
                })
                .child(carpeta)
        })
    });
    bloque(l, t!("Datos"), filas).key("ficha-datos")
}

/// Lo que trae un grupo: cada uno se abre desde aquí.
fn dentro(s: &State, l: &Lienzo, e: &Entrada) -> El {
    let b = &s.biblioteca;
    let clave = e.clave.clone();
    let sobran = e.ids.len().saturating_sub(ENUMERADOS);
    let verlos = Button::new(if e.clase.cuenta_en_femenino() {
        t!("Verlas")
    } else {
        t!("Verlos")
    })
    .variant(ButtonVariant::Ghost)
    .control_size(ControlSize::Small)
    .on_press(move |s: &mut State| biblioteca::entrar(s, &clave))
    .build(&l.k)
    .label(crate::idioma::dicho(tf!("Ver lo que trae {}", e.titulo)))
    .key("ver-dentro");
    let titulo = formato::mayuscula(&e.clase.cuenta(e.ids.len()));
    let mut lista = superficie(l).px(8.0).py(6.0).gap(1.0);
    for f in b.suyas(e).take(ENUMERADOS) {
        let id = f.e.id;
        let nombre = f.l.parte.clone().unwrap_or_else(|| f.l.titulo.clone());
        lista = lista.child(
            row()
                .key(format!("dentro-{id}"))
                .role("button")
                .label(crate::idioma::dicho(tf!(
                    "Abrir {nombre}, {}",
                    formato::tamano(f.e.tamano)
                )))
                .w_full()
                .h(l.k.text_size(28.0))
                .px(6.0)
                .gap(8.0)
                .items_center()
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[1])
                .press_scale(0.99)
                .on_press(move |s: &mut State, tx: &mut Tx| acciones::abrir(s, &[id], tx))
                .on_secondary_press(move |s: &mut State, donde, tx: &mut Tx| {
                    acciones::abrir_menu(s, vec![id], donde, tx);
                })
                .child(icon(f.l.clase.icono(), l.dibujo(14.0)).color(l.tk.tinta[2]))
                .child(
                    text(nombre)
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(dato(l, formato::tamano(f.e.tamano)).color(l.tk.tinta[2])),
        );
    }
    let lista = lista.children((sobran > 0).then(|| dato(l, tf!("Y {sobran} más")).px(6.0)));
    con_boton(l, &titulo, Some(verlos), lista).key("ficha-dentro")
}

/// Lo que traía la descarga además de la obra: capturas, muestras, subtítulos y textos de quien la publicó.
fn tambien_venia(s: &State, l: &Lienzo) -> Option<El> {
    let hay = s.biblioteca.tambien.de_la_abierta(&s.biblioteca)?;
    let descarga = s
        .biblioteca
        .abierta
        .as_deref()
        .and_then(|c| s.biblioteca.de_clave(c))
        .and_then(|e| s.biblioteca.ficha(e.ids[0]))
        .and_then(|f| f.e.descarga.clone());
    let sobran = hay.len().saturating_sub(ENUMERADOS);
    let fila = |x: &biblioteca::junto::Suelto| {
        let nombre = x.ruta.file_name().unwrap_or_default().to_string_lossy();
        let ruta = x.ruta.clone();
        let clase = x.clase();
        let especie = Especie::de(&x.ruta);
        let reproducible = x.es_reproducible();
        let descarga = descarga.clone();
        let tamano = formato::tamano(x.tamano);
        let etiqueta = match (especie, clase) {
            (Especie::Video, Some(c)) => tf!("Ver {nombre}, {c}, {tamano}"),
            (Especie::Musica, Some(c)) => tf!("Escuchar {nombre}, {c}, {tamano}"),
            _ => tf!("Mostrar en el Finder {nombre}, {tamano}"),
        };
        let detalle = clase.map_or_else(|| tamano.clone(), |c| format!("{c} · {tamano}"));
        let icono = if reproducible {
            &icons::SEGUIR
        } else {
            x.icono()
        };
        let tinta = if reproducible {
            l.tk.tinta[1]
        } else {
            l.tk.tinta[2]
        };
        row()
            .key(format!("venia-{}", x.ruta.display()))
            .role("button")
            .label(crate::idioma::dicho(etiqueta))
            .w_full()
            .h(l.k.text_size(28.0))
            .px(6.0)
            .gap(8.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .hover_fill(l.tk.fill[1])
            .press_scale(0.99)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if reproducible {
                    match descarga.as_deref().and_then(|d| s.fila_por_id(d)) {
                        Some(fila) => visor::abrir(s, Cosa::DeDescarga(&fila, &ruta), tx),
                        None => visor::abrir(s, Cosa::Suya(&ruta), tx),
                    }
                } else {
                    crate::entregar::entregar_archivo(s, &ruta, Que::Finder, tx);
                }
            })
            .child(icon(icono, l.dibujo(14.0)).color(tinta))
            .child(
                text(nombre.into_owned())
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(dato(l, detalle).color(l.tk.tinta[2]))
    };
    let lista = superficie(l)
        .px(8.0)
        .py(6.0)
        .gap(1.0)
        .children(hay.iter().take(ENUMERADOS).map(fila))
        .children((sobran > 0).then(|| dato(l, tf!("Y {sobran} más")).px(6.0)));
    Some(con_boton(l, t!("También venía"), None, lista).key("ficha-tambien"))
}
