//! Lo que hay en la página pegada en «Añadir»: el vídeo, con las calidades que tiene de verdad y lo que
//! pesa cada una, o la lista, para quitar lo que no se quiera.

use std::borrow::Cow;

use crate::idioma::text;
use rune::{El, FocusGroupAxis, GrowthSpec, LiveRegion, ScrollSpec, SurfaceFit, Tx, col, el, row};
use rune_kit::{
    Button, ButtonVariant, Checkbox, ControlSize, Placement, Select, SelectAppearance, TextInput,
};
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_engines::metalink::DeMetalink;
use undaload_engines::video::{
    Calidad, Dentro, ElementoLista, Ficha, Lista, Origen, Peso, Subtitulo, Subtitulos,
};

use super::ajustes::alternar_lista;
use super::dialogos::{hueco, interior, parte_de_videos, preparando_videos};
use super::marea::olita;
use super::piezas::{DIANA, avance_largo, dato, estado};
use super::vidrio::{HACIA_ABAJO, desplegar};
use super::{Lienzo, Turno, por_turnos};
use crate::formato;
use crate::icons;
use crate::lista_web::{self, Todos};
use crate::paginas::{self, CamposTrozo, Emitida, Pagina, QueHay};
use crate::reproduccion::{Directo, idioma_en_frase, nombre_de_idioma};
use crate::seguir_webs::Seguido;
use crate::state::{Dialogo, State};

/// Lo que mide la miniatura.
const ANCHO_MINIATURA: f32 = 144.0;
const ALTO_FILA: f32 = 32.0;
/// La de una imagen lleva su miniatura.
const ALTO_FILA_IMAGEN: f32 = 56.0;
const MINIATURA_DE_FILA: f32 = 48.0;
/// La casilla de una fila y su aire.
const CASILLA: f32 = 30.0;
/// Lo que se ve de una lista sin desplazarla.
const FILAS_A_LA_VISTA: usize = 6;

const CALIDAD: &str = "pagina-calidad";
const SUBTITULOS: &str = "pagina-subtitulos";
const SONIDO: &str = "pagina-sonido";
const SECCION: &str = "pagina-seccion";
const DESDE: &str = "pagina-desde";

textos! { /// El botón de una página que hay que ver para seguir.
pub(super) const ABRIRLA: &str = t!("Abrir su página"); }

/// ¿Hay que abrir su página para seguir? Es de un alojamiento que se conoce y no ha dado el archivo. Sin
/// conexión, o si su servidor falla, tampoco se abriría: ahí se vuelve a intentar.
pub(super) fn hay_que_abrirla(p: &Pagina) -> bool {
    use undaload_engines::salud::{falla_su_servidor, sin_conexion};
    matches!(&p.que, Some(Err(motivo)) if !sin_conexion(motivo) && !falla_su_servidor(motivo)
        && !undaload_engines::video::ya_no_esta(motivo))
        && undaload_engines::enlaces::reconocer(&p.url).is_some()
}

/// La abre en el navegador de Undaload.
pub(super) fn abrirla(s: &mut State, tx: &mut Tx) {
    if let Some(p) = &s.pagina {
        let url = crate::enlace::url_para_web(&p.url);
        crate::navegador::puente::abrir_web(s, &url, tx);
    }
}

/// Qué hay en la página pegada, y cómo se quiere.
pub(super) fn pagina(s: &State, l: &Lienzo) -> El {
    let Some(p) = &s.pagina else {
        return dato(l, t!("Undaload ve qué hay antes de descargar nada"));
    };
    match &p.que {
        None => mirando(s, l),
        Some(Err(motivo)) => {
            let dicho = estado(l, &icons::ALERTA, motivo.clone(), l.tk.warn).items_start();
            let pide_cuenta = undaload_engines::video::pide_cuenta(motivo);
            let cuenta = pide_cuenta.then(|| {
                Button::new(t!("Entrar con tu cuenta"))
                    .on_press(crate::cuentas_web::desde_anadir)
                    .build(&l.k)
                    .key("entrar-con-la-cuenta")
            });
            col().w_full().items_start().child(dicho).children(cuenta)
        }
        // El aviso va debajo, con lo demás que hay que saber antes de pulsar.
        Some(Ok(QueHay::SinCifrar)) => dato(l, t!("Todavía no ha salido nada sin cifrar")),
        Some(Ok(QueHay::FaltanVideos)) => dato(
            l,
            tf!(
                "Para saber qué hay en esa página hay que instalar antes las herramientas de \
                 vídeo: {} de descarga, solo la primera vez.",
                paginas::peso_de_videos(s)
            ),
        )
        .max_lines(0),
        Some(Ok(QueHay::FaltanGalerias)) => dato(
            l,
            tf!(
                "Es una web de imágenes. Para ver las que hay y elegir cuáles descargar hace falta \
                 gallery-dl ({}), solo la primera vez.",
                formato::tamano(undaload_engines::componentes::bytes_de_galerias())
            ),
        )
        .max_lines(0),
        Some(Ok(QueHay::Archivo {
            nombre,
            tamano,
            google_sin_analizar,
            ..
        })) => {
            let nombre = nombre.clone().unwrap_or_else(|| {
                let sin_consulta = p.url.split(['?', '#']).next().unwrap_or(&p.url);
                sin_consulta.rsplit('/').next().unwrap_or(&p.url).to_owned()
            });
            col()
                .w_full()
                .gap(6.0)
                .child(titulo(l, nombre))
                .child(dato(
                    l,
                    tamano.map_or_else(|| t!("Un archivo").to_owned(), formato::tamano),
                ))
                .children(google_sin_analizar.then(|| {
                    estado(
                        l,
                        &icons::ALERTA,
                        t!("Google no lo ha analizado; lo analizará Undaload"),
                        l.tk.warn,
                    )
                }))
        }
        Some(Ok(QueHay::Emision(e))) => emision(s, l, p, e),
        Some(Ok(QueHay::Copias(lista))) => copias(l, lista),
        Some(Ok(QueHay::Video(f))) => video(s, l, p, f),
        Some(Ok(QueHay::Lista(lista))) => una_lista(s, l, p, lista),
    }
}

/// Una emisora o una cámara: cómo se llama y en qué suena.
fn emision(s: &State, l: &Lienzo, p: &Pagina, e: &Emitida) -> El {
    let que = match e.directo {
        Directo::Radio => t!("Emisora"),
        Directo::Imagen => t!("Emisión"),
    };
    let mut datos = vec![que.to_owned()];
    datos.extend(e.genero.clone());
    datos.extend(e.kbps.map(|k| format!("{k} kbps")));
    let camara = undaload_engines::video::es_emision_suelta(&p.url);
    let listo = s.entorno.motores().videos().is_some_and(|v| v.listo());
    // Antes de instalar nada se dice cuánto es.
    let instala = (!listo).then(|| {
        let cuanto = paginas::peso_de_videos(s);
        match e.directo {
            Directo::Radio => {
                tf!("La primera vez se descarga lo que hace falta para oírla: {cuanto}.")
            }
            Directo::Imagen => {
                tf!("La primera vez se descarga lo que hace falta para verla: {cuanto}.")
            }
        }
    });
    col()
        .w_full()
        .gap(6.0)
        .child(titulo(l, e.titulo(&p.url)))
        .child(dato(l, datos.join(" · ")).max_lines(0))
        .children(camara.then(|| {
            dato(
                l,
                t!("No va cifrada: por el camino alguien podría ver lo mismo que tú."),
            )
            .max_lines(0)
        }))
        .children(instala.map(|dicho| dato(l, dicho).max_lines(0)))
}

/// Lo que trae un `.metalink`: qué es, lo que ocupa y de cuántos sitios se baja.
fn copias(l: &Lienzo, lista: &[DeMetalink]) -> El {
    let total: u64 = lista.iter().filter_map(|a| a.tamano).sum();
    let nombre = match lista {
        [uno] => uno.nombre.clone(),
        varios => tf!("{} archivos", varios.len()),
    };
    let sitios = lista.iter().map(|a| a.copias.len()).max().unwrap_or(0);
    let con_huella = lista.iter().all(|a| a.huella.is_some());
    let mut datos = Vec::new();
    datos.extend((total > 0).then(|| formato::tamano(total)));
    datos.push(match sitios {
        1 => t!("de un sitio").to_owned(),
        n => tf!("de {n} sitios a la vez"),
    });
    datos.extend(con_huella.then(|| t!("se comprobará al terminar").to_owned()));
    col()
        .w_full()
        .gap(6.0)
        .child(titulo(l, nombre))
        .child(dato(l, datos.join(" · ")).max_lines(0))
}

fn titulo(l: &Lienzo, texto: String) -> El {
    text(texto)
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(2)
}

fn mirando(s: &State, l: &Lienzo) -> El {
    let preparando = Componente::VIDEO.iter().any(|c| {
        matches!(
            s.componentes.get(c),
            Some(EstadoComponente::Preparando { .. })
        )
    });
    let galerias = match s.componentes.get(&Componente::Galerias) {
        Some(EstadoComponente::Preparando { progreso, .. }) => Some(*progreso),
        _ => None,
    };
    let parte = if preparando {
        Some(parte_de_videos(s))
    } else {
        galerias
    };
    let dicho = if preparando {
        preparando_videos(s)
    } else if let Some(progreso) = galerias {
        tf!(
            "Preparando gallery-dl, {:.0} %. Solo la primera vez.",
            progreso * 100.0
        )
    } else {
        t!("Viendo qué hay en esa página").to_owned()
    };
    if let Some(parte) = parte {
        return col()
            .w_full()
            .gap(8.0)
            .child(dato(l, dicho.clone()).max_lines(0))
            .child(avance_largo(s, l, parte, dicho));
    }
    row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(olita(l))
        .child(
            dato(l, dicho)
                .max_lines(0)
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0),
        )
}

// -------------------------------------------------------------------------------------------- un vídeo

fn video(s: &State, l: &Lienzo, p: &Pagina, f: &Ficha) -> El {
    let ahora = crate::consultor::ahora();
    let mut datos: Vec<String> = f.autor.iter().cloned().collect();
    datos.extend(f.duracion.map(|d| formato::reloj(d.as_secs())));
    datos.extend(f.emision.map(|e| crate::grabar::que_es(&e, ahora)));
    let letrero = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(titulo(l, f.titulo.clone()))
        .child(dato(l, datos.join(" · ")))
        .children(lleva_dentro(p, f).map(|dicho| dato(l, dicho).max_lines(0)));
    let cabecera = row()
        .w_full()
        .gap(14.0)
        .items_start()
        .children(miniatura(s, l, f))
        .child(letrero);
    // Está al final de la lista, y sin decirlo nadie sabe que se puede.
    let solo_audio = ofrece_solo_audio(p, f).then(|| {
        Button::new(crate::idioma::dicho(
            Calidad::SoloAudio.nombre().into_owned(),
        ))
        .control_size(ControlSize::Small)
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut State| {
            if let Some(p) = &mut s.pagina {
                p.calidad = Calidad::SoloAudio;
            }
        })
        .build(&l.k)
        .key("solo-audio")
    });
    let selector = calidades(s, l, p, &f.calidades());
    let ajustes = tiene_mas(p, f).then(|| {
        Button::new(crate::idioma::dicho(if p.mas {
            t!("Menos opciones")
        } else {
            t!("Más opciones")
        }))
        .control_size(ControlSize::Small)
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut State| {
            if let Some(p) = &mut s.pagina {
                p.mas = !p.mas;
            }
        })
        .build(&l.k)
        .expanded(p.mas)
        .key("mas-opciones")
    });
    col()
        .w_full()
        .gap(10.0)
        .child(cabecera)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .children(selector.map(|x| x.build_trigger(&l.k)))
                .children(desde_cuando(s, l, p, f).map(|x| x.build_trigger(&l.k)))
                .children(solo_audio)
                .children(ajustes)
                .flex_wrap(),
        )
        .children(f.emision.map(|e| {
            dato(
                l,
                if e.por_empezar {
                    t!("Se grabará sola cuando empiece, con Undaload abierta. Puedes pararla cuando quieras.")
                } else {
                    t!("Se graba hasta que acabe o la pares. Lo grabado se guarda siempre.")
                },
            )
            .max_lines(0)
        }))
        .children(p.mas.then(|| {
            por_turnos(
                mas_opciones(s, l, p, f).key("opciones-del-video"),
                Turno::Aparta,
                s.oceano.quieto.get(),
            )
        }))
}

/// ¿Se ofrece bajar solo el sonido sin abrir la lista? De lo que se emite no: ahí se elige desde cuándo.
fn ofrece_solo_audio(p: &Pagina, f: &Ficha) -> bool {
    f.emision.is_none() && !p.calidad.es_audio() && f.calidades().contains(&Calidad::SoloAudio)
}

/// La imagen del vídeo, con el signo de verlo sin descargar. Mientras llega, o si no la hay, su dibujo de puntos. De lo que
/// se emite solo sale si tiene la suya, y sin el signo: su botón de ver está abajo.
fn miniatura(s: &State, l: &Lienzo, f: &Ficha) -> Option<El> {
    let url = f.miniatura.as_deref();
    if url.is_none() && f.emision.is_some() {
        return None;
    }
    let ancho = if l.compacto { 104.0 } else { ANCHO_MINIATURA };
    let alto = ancho * 9.0 / 16.0;
    let hueco = el()
        .key("miniatura")
        .w(ancho)
        .h(alto)
        .radius(l.tk.r_ctl)
        .clip_rounded(l.tk.r_ctl);
    let suya = match &s.pagina {
        // Lo que se emite no tiene un principio del que sacar un fotograma, y lo que solo suena, ninguno.
        Some(p) if f.emision.is_none() && !paginas::solo_suena(f) => {
            let pagina = paginas::con_lo_sabido(s, &p.url);
            s.caratulas.de_un_video_de_pagina(url, &pagina)
        }
        _ => url.and_then(|url| s.caratulas.de_una_pagina(url)),
    };
    let obra = crate::estampas::obra(undaload_sources::Category::Movies, &f.titulo);
    let tema = super::portadas::Tema {
        // De lo que se emite no lleva el signo de ver.
        tapada: if f.emision.is_none() {
            super::portadas::BOTON / 2.0
        } else {
            0.0
        },
        ..super::portadas::Tema::de(obra, &f.titulo)
    };
    let dibujo = super::portadas::portada(s, l, tema, [ancho, alto], l.tk.r_ctl);
    // La de verdad llega encima del dibujo y lo va tapando: ni hueco ni salto.
    let imagen = hueco.child(dibujo).children(suya.map(|imagen| {
        let entra = el()
            .key("de-verdad")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .pixels_fit(imagen.pixels(), SurfaceFit::Fill);
        por_turnos(entra, Turno::Releva, s.oceano.quieto.get())
    }));
    if f.emision.is_some() {
        return Some(imagen.inert().a11y_hidden());
    }
    // El signo de ver de las portadas de la Biblioteca, y hace lo mismo que allí.
    let suya = crate::estampas::obra(undaload_sources::Category::Movies, &f.titulo);
    let lado = super::portadas::BOTON;
    let (corto, entero) = if paginas::solo_suena(f) {
        (
            t!("Escuchar sin descargar"),
            tf!("Escuchar sin descargar {}", f.titulo),
        )
    } else {
        (
            t!("Ver sin descargar"),
            tf!("Ver sin descargar {}", f.titulo),
        )
    };
    Some(
        imagen
            .role("button")
            .label(crate::idioma::dicho(entero))
            .help(corto)
            .focusable(true)
            .focus_ring(2.0, 0.0, l.tk.accent)
            .on_press(|s: &mut State, _: &mut Tx| paginas::ver_sin_descargar(s))
            .child(
                el().absolute((ancho - lado) / 2.0, (alto - lado) / 2.0)
                    .size(lado, lado)
                    .inert()
                    .a11y_hidden()
                    .child(super::portadas::boton(
                        l,
                        &suya,
                        super::portadas::Signo::Ver,
                    )),
            ),
    )
}

/// Lo que se va a guardar dentro sin haberlo pedido.
fn lleva_dentro(p: &Pagina, f: &Ficha) -> Option<String> {
    let mut partes = Vec::new();
    if f.emision.is_some() {
        return None;
    }
    if !p.calidad.es_audio() {
        let elegidos = f.elegir_subtitulos(&p.opciones.subtitulos);
        if !elegidos.is_empty() {
            let nombres: Vec<String> = elegidos.iter().map(nombre_de_subtitulo).collect();
            partes.push(tf!("Con subtítulos en {}", juntar(&nombres)));
        }
    }
    if f.capitulos.len() > 1 {
        partes.push(tf!("{}\u{a0}capítulos", f.capitulos.len()));
    }
    (!partes.is_empty()).then(|| partes.join(" · "))
}

fn juntar(nombres: &[String]) -> String {
    match nombres {
        [todos @ .., ultimo] if !todos.is_empty() => tf!("{} y {ultimo}", todos.join(", ")),
        _ => nombres.concat(),
    }
}

/// Lo que se cuenta de lo que un vídeo ya bajado lleva dentro: lo que hay y lo que no se ha podido poner.
pub(super) fn lo_de_dentro(d: &Dentro) -> Vec<(&'static str, String)> {
    let nombres =
        |de: &[Subtitulo]| juntar(&de.iter().map(nombre_de_subtitulo).collect::<Vec<_>>());
    let mut datos = Vec::new();
    match (d.subtitulos.is_empty(), d.faltan.is_empty()) {
        (true, true) => {}
        (false, true) => datos.push((
            t!("Subtítulos"),
            formato::mayuscula(&nombres(&d.subtitulos)),
        )),
        (true, false) => datos.push((
            t!("Subtítulos"),
            tf!("La página no ha querido dar los de {}", nombres(&d.faltan)),
        )),
        (false, false) => datos.push((
            t!("Subtítulos"),
            tf!(
                "{}. La página no ha querido dar los de {}",
                formato::mayuscula(&nombres(&d.subtitulos)),
                nombres(&d.faltan)
            ),
        )),
    }
    if d.con_patrocinios {
        datos.push((
            t!("Patrocinios"),
            t!("Siguen: no se pudo saber cuáles son").to_owned(),
        ));
    }
    if d.sin_adornos {
        datos.push((
            t!("Carátula"),
            t!("No se ha podido poner, ni los capítulos").to_owned(),
        ));
    }
    datos
}

/// «español, automáticos»: de quién son importa, porque los de una máquina se equivocan.
fn nombre_de_subtitulo(s: &Subtitulo) -> String {
    let idioma = idioma_en_frase(&s.codigo);
    match s.origen {
        Origen::Autor => idioma,
        Origen::Automaticos => tf!("{idioma} (automáticos)"),
        Origen::Traducidos => tf!("{idioma} (traducidos a máquina)"),
    }
}

fn abierto(s: &State, clave: &str) -> bool {
    s.selectores.abierto == Some(clave)
}

/// Un desplegable de este cuadro. Lo que se elige llega por su puesto.
fn desplegable(
    s: &State,
    l: &Lienzo,
    clave: &'static str,
    nombre: &'static str,
    valores: &[String],
    actual: usize,
    elegir: impl Fn(&mut State, usize) + Clone + 'static,
) -> Select {
    let todos = valores.to_vec();
    Select::new(clave, valores)
        .label(crate::idioma::dicho(nombre))
        .appearance(SelectAppearance::Field)
        .width(if l.compacto { 200.0 } else { 250.0 })
        .current(valores.get(actual).map(String::as_str))
        .open(abierto(s, clave))
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| alternar_lista(s, tx, clave, actual))
        .on_close(|s: &mut State| s.selectores.abierto = None)
        .on_choose(move |s: &mut State, valor: &str, _: &mut Tx| {
            s.selectores.abierto = None;
            if let Some(i) = todos.iter().position(|v| v == valor) {
                elegir(s, i);
            }
        })
}

/// Lo que mide la lista de calidades con «Solo audio» y «Menos opciones» a su lado, en el mismo renglón.
const CALIDAD_CON_AUDIO: f32 = 236.0;

/// Las calidades, cada una con lo que ocupa.
fn calidades(s: &State, l: &Lienzo, p: &Pagina, todas: &[Calidad]) -> Option<Select> {
    // Con su botón al lado, aquí sobra. Al elegirlo el botón se va, y la lista vuelve a traerlo: ahí está el MP3.
    let con_audio = p.video().is_some_and(|f| ofrece_solo_audio(p, f));
    let en_la_lista = |c: &&Calidad| !(con_audio && c.es_audio());
    let todas: Vec<Calidad> = todas.iter().filter(en_la_lista).copied().collect();
    if todas.is_empty() {
        return None;
    }
    let nombres: Vec<String> = todas.iter().map(|c| nombre_de_calidad(p, *c)).collect();
    let actual = todas.iter().position(|c| *c == p.calidad).unwrap_or(0);
    let entero = l.compacto && p.video().is_some_and(|f| f.emision.is_none());
    Some(desplegable(
        s,
        l,
        CALIDAD,
        t!("Calidad"),
        &nombres,
        actual,
        move |s, i| {
            if let Some(p) = &mut s.pagina {
                p.calidad = todas[i];
            }
        },
    ))
    // Encima de su botón y pegada a él: debajo están el nombre y la carpeta, que es lo que se está rellenando, y al lado del
    // cuadro taparía el lateral.
    .map(|x| {
        // Las que caben encima en la ventana más baja: con más, la que asoma a medias dice que sigue.
        const ENCIMA: f32 = 9.0;
        let fila = l.k.text_size(28.0) + 2.0;
        let todas = nombres.len() as f32;
        x.placement(Placement::TopStart)
            .max_height(if todas <= ENCIMA {
                todas * fila + 8.0
            } else {
                (ENCIMA - 0.3) * fila
            })
    })
    // En estrecho, lo que pesa no cabría.
    .map(|x| match (entero, con_audio) {
        (true, _) => x.width(interior(l)),
        (_, true) => x.width(CALIDAD_CON_AUDIO),
        _ => x,
    })
}

fn nombre_de_calidad(p: &Pagina, calidad: Calidad) -> String {
    let opciones = p.elegido().unwrap_or_else(|_| p.opciones.clone());
    let version = p
        .video()
        .and_then(|f| f.formatos.version(calidad, &opciones));
    let Some(version) = version else {
        return calidad.nombre().into_owned();
    };
    let mut nombre = match version.alto {
        // Por su resolución y no por «La mejor»: es lo que hay.
        Some(alto) => {
            let alto = u16::try_from(alto).map_or(calidad, Calidad::Hasta).nombre();
            match version.fps {
                Some(fps) => tf!("{alto} a {fps}"),
                None => alto.into_owned(),
            }
        }
        None => match calidad {
            Calidad::SoloAudio => t!("Solo audio, original").to_owned(),
            otra => otra.nombre().into_owned(),
        },
    };
    if let Some(por_segundo) = version.por_segundo.filter(|_| p.emision().is_some()) {
        // De una emisión no se sabe cuánto va a durar.
        let por_hora = formato::tamano(por_segundo.saturating_mul(3_600));
        nombre.push_str(&tf!(" · {por_hora} por hora"));
    } else if let Some(peso) = version.peso {
        nombre.push_str(" · ");
        nombre.push_str(&dicho(peso));
    }
    nombre
}

/// Lo que no ha dicho la página es una cuenta, y se nota.
fn dicho(peso: Peso) -> String {
    let tamano = formato::tamano(peso.bytes);
    if peso.exacto {
        tamano
    } else {
        tf!("unos {tamano}")
    }
}

/// Desde cuándo se graba, si se puede elegir.
fn desde_cuando(s: &State, l: &Lienzo, p: &Pagina, f: &Ficha) -> Option<Select> {
    f.emision.filter(|e| e.desde_el_principio)?;
    let nombres = [t!("Desde ahora"), t!("Desde el principio")].map(str::to_owned);
    Some(
        desplegable(
            s,
            l,
            DESDE,
            t!("Desde cuándo se graba"),
            &nombres,
            usize::from(p.desde_el_principio),
            |s, i| {
                if let Some(p) = &mut s.pagina {
                    p.desde_el_principio = i == 1;
                }
            },
        )
        .width(170.0),
    )
}

/// ¿Hay algo más que elegir?
fn tiene_mas(p: &Pagina, f: &Ficha) -> bool {
    if f.emision.is_some() {
        return false;
    }
    f.duracion.is_some_and(|d| d.as_secs() > 1)
        || f.capitulos.len() > 1
        || !p.calidad.es_audio() && (!f.subtitulos.is_empty() || ahorra(p, f).is_some())
        || !f.formatos.sonidos().is_empty()
}

/// Lo que ocuparía con el códec que menos gasta, si de verdad ocupa menos.
fn ahorra(p: &Pagina, f: &Ficha) -> Option<Peso> {
    let peso = |ligero| {
        let opciones = undaload_engines::video::Opciones {
            ligero,
            ..p.elegido().unwrap_or_else(|_| p.opciones.clone())
        };
        f.formatos.version(p.calidad, &opciones)?.peso
    };
    let (normal, ligero) = (peso(false)?, peso(true)?);
    (ligero.bytes < normal.bytes / 10 * 9).then_some(ligero)
}

/// Un renglón «qué — cuál» de las opciones.
fn opcion(l: &Lienzo, nombre: &str, control: El) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(nombre)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .grow(1.0)
                .min_w(0.0)
                .a11y_hidden(),
        )
        .child(control)
}

fn mas_opciones(s: &State, l: &Lienzo, p: &Pagina, f: &Ficha) -> El {
    let mut hoja = col().w_full().gap(8.0);
    if let Some(selector) = subtitulos(s, l, p, f) {
        hoja = hoja.child(opcion(l, t!("Subtítulos"), selector.build_trigger(&l.k)));
    }
    if let Some(selector) = sonidos(s, l, p, f) {
        hoja = hoja.child(opcion(l, t!("Se oye en"), selector.build_trigger(&l.k)));
    }
    if let Some(peso) = ahorra(p, f).filter(|_| !p.calidad.es_audio()) {
        hoja = hoja.child(
            Checkbox::new(p.opciones.ligero)
                .label(crate::idioma::dicho(tf!(
                    "Que ocupe menos: {}",
                    dicho(peso)
                )))
                .description(t!(
                    "Se ve igual aquí. Una tele o un móvil antiguos pueden no abrirlo."
                ))
                .wrap()
                .on_toggle(|s: &mut State| {
                    if let Some(p) = &mut s.pagina {
                        p.opciones.ligero = !p.opciones.ligero;
                    }
                })
                .build(&l.k)
                .min_h(DIANA)
                .key("ligero"),
        );
    }
    hoja = hoja.child(trozo(l, p));
    if f.capitulos.len() > 1 && p.trozo.is_none() {
        hoja = hoja.child(
            Checkbox::new(p.opciones.partir)
                .label(t!("Cada capítulo en su archivo"))
                .description(tf!(
                    "Quedan {} archivos numerados, en una carpeta con el nombre del vídeo",
                    f.capitulos.len()
                ))
                .wrap()
                .on_toggle(|s: &mut State| {
                    if let Some(p) = &mut s.pagina {
                        p.opciones.partir = !p.opciones.partir;
                    }
                })
                .build(&l.k)
                .min_h(DIANA)
                .key("partir"),
        );
    }
    hoja
}

/// «Solo un trozo», con sus dos campos si se marca.
fn trozo(l: &Lienzo, p: &Pagina) -> El {
    let casilla = Checkbox::new(p.trozo.is_some())
        .label(t!("Solo un trozo"))
        .on_toggle_tx(|s: &mut State, tx: &mut Tx| {
            if let Some(p) = &mut s.pagina {
                p.trozo = match p.trozo {
                    Some(_) => None,
                    None => {
                        tx.focus("trozo-desde", true);
                        Some(CamposTrozo::default())
                    }
                };
            }
        })
        .build(&l.k)
        .min_h(DIANA)
        .key("solo-un-trozo");
    let caja = col().w_full().gap(8.0).child(casilla);
    let Some(campos) = &p.trozo else {
        return caja;
    };
    let fin = p.video().and_then(|f| f.duracion).map_or_else(
        || t!("al final").to_owned(),
        |d| formato::reloj(d.as_secs()),
    );
    let campo = |clave: &'static str,
                 nombre: &'static str,
                 texto: &rune::TextEdit,
                 ayuda: String,
                 cual: fn(&mut CamposTrozo) -> &mut rune::TextEdit| {
        hueco(
            l,
            TextInput::new(texto)
                .plain()
                .label(crate::idioma::dicho(nombre))
                .placeholder(ayuda)
                .width(None)
                .on_edit(move |s: &mut State| {
                    match s.pagina.as_mut().and_then(|p| p.trozo.as_mut()) {
                        Some(campos) => cual(campos),
                        None => &mut s.consulta,
                    }
                })
                .on_submit(|s: &mut State, _: &mut Tx| crate::runtime::anadir(s))
                .build(&l.k)
                .key(clave),
        )
        .grow(1.0)
        .min_w(0.0)
        .max_w(120.0)
    };
    let palabra = |dicho: &str| {
        text(dicho.to_owned())
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
            .a11y_hidden()
    };
    caja.child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(palabra(t!("Desde")))
            .child(campo(
                "trozo-desde",
                t!("Desde qué minuto"),
                &campos.desde,
                "0:00".to_owned(),
                |c| &mut c.desde,
            ))
            .child(palabra(t!("hasta")))
            .child(campo(
                "trozo-hasta",
                t!("Hasta qué minuto"),
                &campos.hasta,
                fin,
                |c| &mut c.hasta,
            )),
    )
    .children(p.elegido().err().map(|motivo| {
        estado(l, &icons::ALERTA, motivo, l.tk.warn)
            .live_region(LiveRegion::Polite)
            .key("trozo-mal")
    }))
}

/// Los del idioma de la persona, ninguno, todos los de su autor, o uno.
fn subtitulos(s: &State, l: &Lienzo, p: &Pagina, f: &Ficha) -> Option<Select> {
    if f.subtitulos.is_empty() || p.calidad.es_audio() {
        return None;
    }
    let suyos: Vec<String> = f
        .elegir_subtitulos(&Subtitulos::Suyos)
        .iter()
        .map(nombre_de_subtitulo)
        .collect();
    let suyos = if suyos.is_empty() {
        t!("No los hay en tu idioma").to_owned()
    } else {
        tf!("Los tuyos: {}", juntar(&suyos))
    };
    let mut valores = vec![(Subtitulos::Suyos, suyos)];
    valores.push((Subtitulos::Ninguno, t!("Ninguno").to_owned()));
    let de_autor: Vec<String> = f
        .subtitulos
        .iter()
        .filter(|x| x.origen == Origen::Autor)
        .map(|x| x.codigo.clone())
        .collect();
    if de_autor.len() > 1 {
        let todos = tf!("Los {} de su autor", de_autor.len());
        valores.push((Subtitulos::Estos(de_autor), todos));
    }
    for x in &f.subtitulos {
        let nombre = formato::mayuscula(&nombre_de_subtitulo(x));
        // Dos variantes del mismo idioma se distinguen por su código.
        let nombre = if valores.iter().any(|(_, n)| *n == nombre) {
            format!("{nombre} · {}", x.codigo)
        } else {
            nombre
        };
        valores.push((Subtitulos::Estos(vec![x.codigo.clone()]), nombre));
    }
    let actual = valores
        .iter()
        .position(|(v, _)| *v == p.opciones.subtitulos)
        .unwrap_or(0);
    let (valores, nombres): (Vec<Subtitulos>, Vec<String>) = valores.into_iter().unzip();
    Some(desplegable(
        s,
        l,
        SUBTITULOS,
        t!("Subtítulos"),
        &nombres,
        actual,
        move |s, i| {
            if let Some(p) = &mut s.pagina {
                p.opciones.subtitulos = valores[i].clone();
            }
        },
    ))
}

fn sonidos(s: &State, l: &Lienzo, p: &Pagina, f: &Ficha) -> Option<Select> {
    let codigos = f.formatos.sonidos();
    let (original, _) = codigos.split_first()?;
    let nombres: Vec<String> = codigos
        .iter()
        .map(|c| {
            let nombre = nombre_de_idioma(c);
            if c == original {
                tf!("{nombre}, el original")
            } else {
                nombre
            }
        })
        .collect();
    let actual = p
        .opciones
        .sonido
        .as_ref()
        .and_then(|x| codigos.iter().position(|c| c == x))
        .unwrap_or(0);
    let codigos = codigos.clone();
    Some(desplegable(
        s,
        l,
        SONIDO,
        t!("Se oye en"),
        &nombres,
        actual,
        move |s, i| {
            if let Some(p) = &mut s.pagina {
                p.opciones.sonido = (i > 0).then(|| codigos[i].clone());
            }
        },
    ))
}

// -------------------------------------------------------------------------------------------- una lista

/// Lo que dice el botón con una lista delante.
pub(super) fn boton_de_lista(p: &Pagina, lista: &Lista) -> String {
    if p.al_acabar {
        return t!("Se descargará al acabar de leerla").to_owned();
    }
    let elegidos = p.eleccion.elegidos(lista).len();
    if lista.archivos_directos {
        return match elegidos {
            0 => t!("Descargar").to_owned(),
            1 => t!("Descargar un archivo").to_owned(),
            _ if p.llegando && p.eleccion.todos(lista) == Todos::Todos => {
                t!("Descargar todos los archivos").to_owned()
            }
            n => tf!("Descargar {} archivos", formato::cantidad(n as u64)),
        };
    }
    // Unos vídeos, unas imágenes.
    let (uno, todos, los) = if lista.imagenes {
        (t!("una"), t!("todas"), t!("las"))
    } else {
        (t!("uno"), t!("todos"), t!("los"))
    };
    match elegidos {
        0 => t!("Descargar").to_owned(),
        1 => tf!("Descargar {uno}"),
        // Aún llegan: el número se quedaría corto.
        _ if p.llegando && p.eleccion.todos(lista) == Todos::Todos => tf!("Descargar {todos}"),
        n => tf!("Descargar {los} {}", formato::cantidad(n as u64)),
    }
}

/// Lo que dice el botón con un vídeo delante.
pub(super) fn boton_de_video(p: &Pagina) -> &'static str {
    match p.emision() {
        Some(e) if e.por_empezar => t!("Grabar cuando empiece"),
        Some(_) => t!("Grabar"),
        None if p.trozo.is_some() => t!("Descargar el trozo"),
        None => t!("Descargar"),
    }
}

/// ¿Está el botón sin nada que hacer?
pub(super) fn nada_que_bajar(p: &Pagina) -> bool {
    match &p.que {
        None => true,
        Some(Ok(QueHay::Lista(lista))) => p.al_acabar || p.eleccion.elegidos(lista).is_empty(),
        // Lo que está mal escrito ya se dice debajo de su campo.
        Some(Ok(QueHay::Video(_))) => p.elegido().is_err(),
        _ => false,
    }
}

/// Las calidades en que se puede pedir. Una imagen solo tiene la suya.
fn de_lista(lista: &Lista) -> &'static [Calidad] {
    if lista.imagenes || lista.archivos_directos {
        &[]
    } else {
        &Calidad::DE_LISTA
    }
}

fn una_lista(s: &State, l: &Lienzo, p: &Pagina, lista: &Lista) -> El {
    let visibles = p.eleccion.a_la_vista(lista);
    let cuantos = lista.elementos.len();
    let cuenta = if p.llegando {
        let van = formato::cantidad(cuantos as u64);
        match lista.total.filter(|t| *t > cuantos as u64) {
            Some(total) => tf!("Van llegando: {van} de {}", formato::cantidad(total)),
            None => tf!("Van llegando: {van}"),
        }
    } else {
        let mut datos = vec![format!(
            "{} {}",
            formato::cantidad(cuantos as u64),
            match (lista.archivos_directos, lista.imagenes, cuantos) {
                (true, _, 1) => "archivo",
                (true, _, _) => "archivos",
                (false, true, _) if lista.trae_videos() => t!("archivos, entre imágenes y vídeos"),
                (false, true, 1) => t!("imagen"),
                (false, true, _) => t!("imágenes"),
                (false, false, 1) => t!("vídeo"),
                (false, false, _) => t!("vídeos"),
            }
        )];
        let segundos: u64 = lista
            .elementos
            .iter()
            .filter_map(|e| e.duracion)
            .map(|d| d.as_secs())
            .sum();
        if segundos > 0 {
            datos.push(formato::duracion(segundos));
        }
        if !lista.completa {
            datos.push(t!("la página se ha cortado y puede haber más").to_owned());
        }
        datos.join(" · ")
    };
    let mut caja = col()
        .w_full()
        .gap(8.0)
        .child(titulo(l, lista.titulo.clone()))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .children(p.llegando.then(|| olita(l)))
                .child(dato(l, cuenta).max_lines(0).live_region(LiveRegion::Polite)),
        );
    if let Some(selector) = calidades(s, l, p, de_lista(lista)) {
        caja = caja.child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(selector.build_trigger(&l.k))
                .children(partes(s, l, p, lista).map(|x| x.build_trigger(&l.k))),
        );
    }
    if cuantos >= lista_web::SE_BUSCA_DESDE {
        caja = caja.child(hueco(
            l,
            crate::vista::campo::de_aqui(
                s,
                TextInput::new(&p.eleccion.filtro)
                    .plain()
                    .label(t!("Buscar en los títulos"))
                    .placeholder(super::piezas::ayuda(t!("Buscar en los títulos")))
                    .width(None)
                    .on_edit(|s: &mut State| match &mut s.pagina {
                        Some(p) => &mut p.eleccion.filtro,
                        None => &mut s.consulta,
                    })
                    .build(&l.k),
                "filtro-de-lista",
                &p.eleccion.filtro,
                None,
            ),
        ));
    }
    if visibles.is_empty() {
        return caja.child(dato(l, t!("Ningún título lleva eso")));
    }
    let casilla = p.eleccion.todos(lista);
    let nombre = if lista.archivos_directos {
        match (visibles.len() == cuantos, visibles.len()) {
            (true, _) => t!("Todos los archivos").to_owned(),
            (false, 1) => t!("El archivo que se ve").to_owned(),
            (false, n) => tf!("Los {} archivos que se ven", formato::cantidad(n as u64)),
        }
    } else {
        match (visibles.len() == cuantos, visibles.len(), lista.imagenes) {
            (true, _, false) => t!("Todos").to_owned(),
            (true, _, true) => t!("Todas").to_owned(),
            (false, 1, false) => t!("El que se ve").to_owned(),
            (false, 1, true) => t!("La que se ve").to_owned(),
            (false, n, false) => tf!("Los {} que se ven", formato::cantidad(n as u64)),
            (false, n, true) => tf!("Las {} que se ven", formato::cantidad(n as u64)),
        }
    };
    let todos = Checkbox::new(casilla == Todos::Todos)
        .indeterminate(casilla == Todos::Algunos)
        .label(crate::idioma::dicho(nombre))
        .on_toggle(lista_web::alternar_todos)
        .build(&l.k)
        .min_h(DIANA)
        .key("todos-los-de-la-lista");
    let siguiendo = s.preferencias.personas.iter().any(|x| {
        x.bajar
            && matches!(
                Seguido::leer(&x.id),
                Some(Seguido::Canal(url) | Seguido::Lista(url)) if url == p.url
            )
    });
    let seguir = (!siguiendo && !lista.imagenes && !lista.archivos_directos).then(|| {
        Checkbox::new(p.seguir)
            .label(t!("Descargar también lo que vaya saliendo"))
            .on_toggle(|s: &mut State| {
                if let Some(p) = &mut s.pagina {
                    p.seguir = !p.seguir;
                }
            })
            .build(&l.k)
            .min_h(DIANA)
            .key("seguir-lista")
    });
    caja.child(todos)
        .child(filas(l, lista, visibles))
        .children(seguir)
}

fn partes(s: &State, l: &Lienzo, p: &Pagina, lista: &Lista) -> Option<Select> {
    let secciones = lista_web::secciones(lista);
    if secciones.is_empty() {
        return None;
    }
    let mut nombres = vec![t!("Todo el canal").to_owned()];
    nombres.extend(secciones.iter().map(|x| lista_web::nombre_de_seccion(x)));
    let actual = p
        .eleccion
        .seccion
        .as_ref()
        .and_then(|x| secciones.iter().position(|y| y == x))
        .map_or(0, |i| i + 1);
    Some(
        desplegable(
            s,
            l,
            SECCION,
            t!("Qué parte del canal"),
            &nombres,
            actual,
            move |s, i| {
                let cual = i.checked_sub(1).map(|i| secciones[i].clone());
                lista_web::elegir_seccion(s, cual);
            },
        )
        .width(150.0),
    )
}

fn filas(l: &Lienzo, lista: &Lista, visibles: Vec<usize>) -> El {
    let puntos = if lista.imagenes && !lista.archivos_directos {
        ALTO_FILA_IMAGEN
    } else {
        ALTO_FILA
    };
    let alto = l.k.text_size(puntos);
    let cuantas = visibles.len();
    let lienzo = l.clone();
    let visibles = std::rc::Rc::new(visibles);
    let claves = visibles.clone();
    let cifras = lista.elementos.len().to_string().len();
    let cuerpo = col()
        .key("videos-de-la-lista")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            cuantas,
            alto,
            move |_: &State, i| Cow::Owned(format!("de-lista-{}", claves[i])),
            move |s: &State, i| fila(s, &lienzo, visibles[i], alto, cifras),
        )
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .focus_group_memory(true);
    col()
        .key("lista-de-la-pagina")
        .role("list")
        .label(crate::idioma::dicho(if lista.archivos_directos {
            t!("Archivos de la carpeta compartida")
        } else if lista.imagenes {
            t!("Imágenes de la galería")
        } else {
            t!("Vídeos de la lista")
        }))
        .w_full()
        .h(alto * cuantas.min(caben(l.alto, puntos)) as f32)
        .scroll(ScrollSpec::default())
        .child(cuerpo)
}

/// Las filas que caben sin que el cuadro se salga de la ventana.
fn caben(ventana: f32, alto: f32) -> usize {
    let sitio = FILAS_A_LA_VISTA as f32 * ALTO_FILA + ventana - 740.0;
    let mas = (FILAS_A_LA_VISTA + 5) as f32 * ALTO_FILA;
    ((sitio.min(mas) / alto).floor() as usize).max(3)
}

fn fila(s: &State, l: &Lienzo, i: usize, alto: f32, cifras: usize) -> El {
    let Some(p) = &s.pagina else { return el() };
    let Some(Ok(QueHay::Lista(lista))) = &p.que else {
        return el();
    };
    let Some(e) = lista.elementos.get(i) else {
        return el();
    };
    let marcado = p.eleccion.marcado(lista, i);
    let tinta = if marcado {
        l.tk.tinta[0]
    } else {
        l.tk.tinta[2]
    };
    let duracion = e.duracion.map(|d| formato::reloj(d.as_secs()));
    let tamano = lista
        .archivos_directos
        .then(|| e.tamano.map(formato::tamano))
        .flatten();
    let puesto = (!lista.canal && !lista.imagenes && !lista.archivos_directos)
        .then(|| dato(l, format!("{}", i + 1)).w(8.0 * cifras as f32 + 4.0));
    let nombre = titulo_de(e);
    // La casilla envuelve lo suyo sin estirarlo: el ancho se le dice.
    let texto = row()
        .w(interior(l) - l.k.text_size(CASILLA))
        .gap(10.0)
        .items_center()
        .children(puesto)
        .children((lista.imagenes && !lista.archivos_directos).then(|| miniatura_de_fila(s, l, e)))
        .child(
            text(nombre.clone())
                .font(l.k.ty.ui)
                .color(tinta)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children(duracion.clone().map(|d| dato(l, d)))
        .children(tamano.clone().map(|t| dato(l, t)));
    let oido = match (&duracion, e.cerrado) {
        (_, true) => tf!("{nombre}: no se puede descargar"),
        (Some(d), _) => format!("{nombre}, {d}"),
        (None, _) if lista.archivos_directos => {
            tamano.map_or(nombre.clone(), |t| format!("{nombre}, {t}"))
        }
        (None, _) => nombre,
    };
    Checkbox::new(marcado)
        .label(crate::idioma::dicho(oido))
        .hide_label()
        .disabled(e.cerrado)
        .content(texto)
        .on_toggle(move |s: &mut State| lista_web::alternar(s, i))
        .build(&l.k)
        .min_h(DIANA)
        .key(format!("de-lista-{i}"))
        .w_full()
        .h(alto)
}

/// La imagen en pequeño. Solo se piden las de las filas que se ven.
fn miniatura_de_fila(s: &State, l: &Lienzo, e: &ElementoLista) -> El {
    let hueco = el()
        .key("miniatura")
        .w(MINIATURA_DE_FILA * 1.25)
        .h(MINIATURA_DE_FILA)
        .radius(l.tk.r_ctl)
        .fill(l.tk.fill[1])
        .a11y_hidden();
    let imagen = e
        .miniatura
        .as_deref()
        .and_then(|url| s.caratulas.de_una_pagina(url));
    match imagen {
        Some(imagen) => hueco.inert().pixels_fit(imagen.pixels(), SurfaceFit::Fill),
        None => hueco,
    }
}

fn titulo_de(e: &ElementoLista) -> String {
    match e.titulo.as_str() {
        "[Private video]" => t!("Vídeo privado").to_owned(),
        "[Deleted video]" => t!("Vídeo borrado").to_owned(),
        otro => otro.to_owned(),
    }
}

// ------------------------------------------------------------------------------------ los desplegables

/// Las listas de los desplegables, por encima del cuadro.
pub(super) fn capas(s: &State, l: &Lienzo, capas: &mut Vec<El>) {
    let (Some(Dialogo::Anadir { .. }), Some(p)) = (&s.dialogo, &s.pagina) else {
        return;
    };
    let todos = match &p.que {
        Some(Ok(QueHay::Video(f))) => vec![
            calidades(s, l, p, &f.calidades()),
            desde_cuando(s, l, p, f),
            p.mas.then(|| subtitulos(s, l, p, f)).flatten(),
            p.mas.then(|| sonidos(s, l, p, f)).flatten(),
        ],
        Some(Ok(QueHay::Lista(lista))) => {
            vec![calidades(s, l, p, de_lista(lista)), partes(s, l, p, lista)]
        }
        _ => return,
    };
    for select in todos.into_iter().flatten() {
        desplegar(l, capas, HACIA_ABAJO, |k, capas| {
            select.build_overlay(k, capas);
        });
    }
}
