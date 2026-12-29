//! Buscar: el buscador, la lista y, al lado, el detalle de lo elegido.

use crate::idioma::text;
use rune::{
    Align, El, LiveRegion, ScrollSnapAlign, ScrollSnapType, ScrollSpec, TextStyle, Tx, col, el, row,
};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, TextInput};
use undaload_sources::Category;
use undaload_sources::abierto::{self, Adjunto, Proyecto, Version};
use undaload_sources::category::Recurso;
use undaload_sources::explorar::{Encaje, plan};
use undaload_sources::huggingface::Elegido;
use undaload_sources::obra::DE_FOTOS;
use undaload_sources::source::SourceKind;
use undaload_sources::texto::al_derecho;

use super::bloques::{self, ENTRE, Titulo, bloque};
use super::brillos::con_haz;
use super::descargas;
use super::explorar::Lado;
use super::filtros;
use super::marea::{Mar, olita};
use super::ola::{Lugar, ola_viva};
use super::piezas::{
    Desliza, ancho_panel, barra_de_ficha_con, con_ficha, cristal, dato, estado, ficha_con_barra,
    linea, margen, mensaje, paso_de_la_ficha, principal, sin_respuesta,
};
pub use super::resultados::fila;
use super::resultados::{self, DOS_COLUMNAS};
use super::tira::{self, Cabida};
use super::{Lienzo, Turno, marco, por_dentro, por_turnos, vistazo};
use crate::consultor::{self, Condiciones};
use crate::formato;
use crate::icons;
use crate::juegos;
use crate::marcados;
use crate::mas;
use crate::menus::{self, Sobre};
use crate::obra;
use crate::programas::{self, Origen, Que};
use crate::reglas::{self, LoNuevo};
use crate::runtime;
use crate::sin_nada::{self, Paso};
use crate::state::{Busqueda, Fila, Orden, Pantalla, PreviaTorrent, Respuesta, Resultado, State};
use crate::vista::piezas::Dice as _;
use crate::web_escrita;

/// El icono de una categoría y el que lleva cuando está elegida.
pub(super) fn icono_de_categoria(categoria: Option<Category>) -> [&'static rune::Icon; 2] {
    use icons::lleno;
    match categoria {
        None => [&icons::TODO, &lleno::TODO],
        Some(Category::Movies) => [&icons::PELICULA, &lleno::PELICULA],
        Some(Category::Tv) => [&icons::SERIE, &lleno::SERIE],
        Some(Category::Anime) => [&icons::ANIME, &lleno::ANIME],
        Some(Category::Music) => [&icons::MUSICA, &lleno::MUSICA],
        Some(Category::Games) => [&icons::JUEGO, &lleno::JUEGO],
        Some(Category::Libros) => [&icons::LIBRO, &lleno::LIBRO],
        Some(Category::Programas) => [&icons::PROGRAMA, &lleno::PROGRAMA],
        Some(Category::Modelos) => [&icons::MODELO, &lleno::MODELO],
        Some(Category::Recursos) => [&icons::RECURSO, &lleno::RECURSO],
        Some(Category::Android) => [&icons::MOVIL, &lleno::MOVIL],
        Some(Category::Otros) => [&icons::OTROS, &lleno::OTROS],
        Some(Category::Adult) => [&icons::ADULTOS, &lleno::ADULTOS],
    }
}

textos! { const CATEGORIAS: [(Option<Category>, &str); 13] = [
    (None, t!("Todo")),
    (Some(Category::Movies), t!("Películas")),
    (Some(Category::Tv), t!("Series")),
    (Some(Category::Anime), t!("Anime")),
    (Some(Category::Music), t!("Música")),
    (Some(Category::Games), t!("Juegos")),
    (Some(Category::Libros), t!("Libros")),
    (Some(Category::Programas), t!("Programas")),
    (Some(Category::Modelos), t!("Modelos de IA")),
    (Some(Category::Recursos), t!("Recursos")),
    (Some(Category::Android), t!("Android")),
    (Some(Category::Otros), t!("Otros")),
    (Some(Category::Adult), t!("Adultos")),
]; }

pub fn pantalla(s: &State, l: &Lienzo) -> El {
    let al_lado = l.ancho >= DOS_COLUMNAS;
    s.cabe_al_lado.set(al_lado);
    if let Some(abierto) = s.ficha()
        && (!al_lado || s.ficha_sola() || s.ficha_entera())
    {
        return ella_sola(s, l, abierto);
    }
    if s.busqueda.is_none() {
        // En estrecho la ficha de un modelo ocupa la pantalla.
        if !al_lado
            && en_explorar(s)
            && let Some(ficha) = super::explorar::ficha(s, l, true)
        {
            return ficha;
        }
        return portada(s, l);
    }
    let por_obra = se_ve_por_obra(s);
    let con_filas = !s.resultados.is_empty() || por_obra;
    // Aunque un filtro no deje ninguna, la cabecera se queda: en ella se quita, y es donde se ancla su hoja.
    let con_orden = con_filas || s.cribado_del_todo();
    let mut interior_enc = col()
        // En ancho el buscador vive en la barra superior; en estrecho, aquí.
        .children(l.compacto.then(|| buscador(s, l)))
        .child(categorias(s, l))
        .children(origenes(s, l))
        .children(materiales(s, l))
        .children(de_android(s, l))
        .children(s.busqueda.as_ref().and_then(|b| que_sera(l, b)));
    if let Some(busqueda) = s.busqueda.as_ref().filter(|_| con_orden) {
        let resumen_y_orden = por_turnos(
            col()
                .key("resumen-y-orden")
                .w_full()
                .children(errata(l, busqueda))
                .child(resumen(s, l, busqueda))
                .children(no_va_por_tor(s, l))
                .children(filtros::fichas(s, l))
                // Con su nombre: si no, al entrar o salir el renglón de encima sería otra, y se verían las dos.
                .child(super::al_paso(
                    resultados::orden(s, l, por_obra).key("orden-de-resultados"),
                    s.oceano.quieto.get(),
                )),
            Turno::Releva,
            s.oceano.quieto.get(),
        );
        interior_enc = interior_enc.child(marco::tras_el_buscador(s, resumen_y_orden));
    } else if let Some(suyos) = s.busqueda.as_ref().and_then(|b| los_de_adultos(s, l, b)) {
        interior_enc = interior_enc.child(row().px(12.0).pb(4.0).child(suyos));
    }
    let mut encabezado = col()
        .key("cristal")
        .w_full()
        .px(margen(l) - 12.0)
        .child(resultados::en_su_sitio(s, l, interior_enc).key("cabecera-de-resultados"));
    if con_filas {
        encabezado = encabezado.child(linea(l).key("raya-del-cristal").mx(-(margen(l) - 12.0)));
    }
    encabezado = encabezado.absolute(0.0, 0.0).paint_order(1);
    let (clave, contenido) = if con_filas {
        // Las filas pasan por debajo de la cabecera, que es de cristal.
        encabezado = encabezado
            .backdrop_blur(30.0)
            .fill(l.tk.cristal())
            .clip_corners([l.tk.r_panel, l.tk.r_panel, 0.0, 0.0]);
        if por_obra {
            ("por-obra", resultados::por_obra(s, l))
        } else {
            ("con-filas", resultados::filas(s, l))
        }
    } else {
        let falta = super::explorar::falta_al_buscar(s, l)
            .map(|f| row().w_full().px(margen(l)).pt(10.0).child(f));
        let sitio = col().w_full().h_full().pt(l.cristal).children(falta);
        (
            "sin-filas",
            sitio.child(el().w_full().grow(1.0).min_h(0.0).child(contenido(s, l))),
        )
    };
    let barra = barra_de_marcados(s, l).filter(|_| con_filas && !por_obra);
    let pie = if barra.is_some() {
        super::descargas::BARRA
    } else {
        0.0
    };
    let lista = el()
        .key("lista")
        .child(encabezado)
        .child(por_turnos(
            el().key(clave).w_full().h_full().pb(pie).child(contenido),
            Turno::Releva,
            s.oceano.quieto.get(),
        ))
        .children(barra);
    let ficha = s.ficha().map(|r| detalle(s, l, r, false));
    con_ficha(s, l, ancho_panel(s, l), lista, ficha)
}

/// Lo que se puede hacer con lo marcado, sobre la lista. Con uno solo no sale: para uno están su fila y su menú.
fn barra_de_marcados(s: &State, l: &Lienzo) -> Option<El> {
    use super::descargas::{barra_de_lo_elegido, boton_de_la_barra};
    if !s.marcados.varios() {
        return None;
    }
    let v = &l.en_vidrio();
    let suyos = marcados::marcados(s);
    let ocupan: u64 = suyos.iter().filter_map(|r| r.hit.size).sum();
    let estrecha = l.panel < 700.0 || s.ficha().is_some() && l.panel < 1100.0;
    let botones = marcados::Obra::TODAS
        .into_iter()
        .filter(|obra| marcados::se_puede(s, &suyos, *obra))
        .map(|obra| {
            let icono = match obra {
                marcados::Obra::Descargar => &icons::DESCARGA,
                marcados::Obra::Seguir => &icons::CAMPANA,
                marcados::Obra::Copiar => &icons::ENLACE,
            };
            let hacer = move |s: &mut State, tx: &mut Tx| marcados::hacer(s, obra, tx);
            boton_de_la_barra(v, estrecha, obra.clave(), obra.nombre(), icono, hacer)
        })
        .collect();
    let dicho = marcados::cuenta(s.marcados.cuantos());
    let cuantos = if estrecha {
        formato::cantidad(s.marcados.cuantos() as u64)
    } else if ocupan > 0 {
        format!("{dicho} · {}", formato::tamano(ocupan))
    } else {
        dicho.clone()
    };
    let soltar = |s: &mut State| {
        marcados::soltar(s);
    };
    Some(barra_de_lo_elegido(
        s, v, estrecha, cuantos, dicho, botones, soltar,
    ))
}

/// Lo que mide como mucho una ficha sola: más ancha, los renglones se pierden.
const SOLA: f32 = 760.0;

/// La ficha ocupa el panel: no cabe nada a su lado, o no hay qué poner.
pub(super) fn ella_sola(s: &State, l: &Lienzo, r: &Resultado) -> El {
    let ficha = col()
        .w_full()
        .h_full()
        .max_w(if l.ancho >= DOS_COLUMNAS && !s.ficha_entera() {
            SOLA
        } else {
            f32::INFINITY
        })
        .child(detalle(s, l, r, true));
    col().w_full().h_full().items_center().child(ficha)
}

/// ¿Se enseña por obra? Si no hay ninguna que ordenar, sale la lista.
pub(crate) fn se_ve_por_obra(s: &State) -> bool {
    if !s.preferencias.por_obra || s.cribado_del_todo() {
        return false;
    }
    match (&s.entera, &s.busqueda) {
        (Some(obra), _) => obra.sirve() || obra.sigue && s.resultados.is_empty(),
        (None, Some(b)) => {
            b.pendientes() > 0
                && s.resultados.is_empty()
                && crate::entera::va_por_obra(b.categoria, &b.texto)
        }
        (None, None) => false,
    }
}

/// El estado del mar según la búsqueda.
pub fn mar(s: &State) -> Mar {
    match &s.busqueda {
        // Con sus fichas y el orden encima, el mensaje queda más bajo que en los demás vacíos: se mide.
        Some(_) if s.cribado_del_todo() => s.oceano.orilla.get(),
        Some(b) if (b.pendientes() > 0 || b.ed2k_pendiente()) && s.resultados.is_empty() => {
            Mar::Oleaje
        }
        // Con algo que enseñar se retira; sin nada, la que quepa: lo mide la vista.
        None if en_escaparate(s) || en_explorar(s) => s.oceano.orilla.get(),
        // Con algo que continuar, el agua queda por debajo de sus letreros.
        None if !crate::continuar::a_la_vista(s).is_empty() => Mar::Remanso,
        // No ha contestado ni la mitad: el agua se retira.
        Some(b) if s.resultados.is_empty() && b.fallidas() * 2 >= b.preguntadas() => {
            Mar::Calma.en_bajamar()
        }
        // Con cuatro botones debajo, en una ventana baja no queda sitio para toda: se mide.
        Some(_) if s.resultados.is_empty() => s.oceano.orilla.get(),
        _ if s.resultados.is_empty() => Mar::Calma,
        _ => s.oceano.orilla.get(),
    }
}

/// ¿Es la portada, con su ola y su buscador, y no el escaparate de una categoría?
pub(crate) fn en_portada(s: &State) -> bool {
    s.pantalla == Pantalla::Buscar
        && s.busqueda.is_none()
        && !s.ficha_sola()
        && !en_escaparate(s)
        && !en_explorar(s)
}

/// ¿Se está en Juegos sin haber buscado nada? Entonces se enseña lo que hay.
pub(crate) fn en_escaparate(s: &State) -> bool {
    s.busqueda.is_none() && s.categoria == Some(Category::Games)
}

/// ¿Se está en Modelos de IA sin haber buscado nada? Entonces se explora.
pub(crate) fn en_explorar(s: &State) -> bool {
    s.pantalla == Pantalla::Buscar && s.busqueda.is_none() && s.categoria == Some(Category::Modelos)
}

/// Lo que miden el buscador de la portada y lo que va debajo, para que vayan a una.
fn ancho_de_portada(s: &State, l: &Lienzo) -> f32 {
    if en_explorar(s) {
        super::explorar::sitio(s, l)
    } else {
        super::juegos::sitio(s, l)
    }
    .min(820.0)
}

/// Lo que mide la caja del buscador, en estrecho: la de antes de buscar o la de la cabecera, que va entre dos márgenes.
pub(super) fn ancho_de_la_caja(s: &State, l: &Lienzo) -> f32 {
    if s.busqueda.is_none() {
        ancho_de_portada(s, l)
    } else {
        ancho_panel(s, l) - 2.0 * (margen(l) - 12.0 + margen(l))
    }
}

fn caja_de_portada(s: &State, l: &Lienzo) -> El {
    let ancho = ancho_de_portada(s, l);
    let vidrio = &l.en_vidrio();
    col()
        .key("buscador-portada")
        .w(ancho)
        .pt(16.0)
        .pb(14.0)
        .px(18.0)
        .gap(16.0)
        .child(marco::viaja_la_caja(cristal(l, el()).key("caja-portada")))
        .child(campo(s, vidrio))
        .child(marco::viaja_lo_de_debajo(
            categorias(s, vidrio).px(0.0).pt(0.0).pb(0.0),
        ))
}

/// La entrada: la marca y un buscador de cristal flotando sobre la marea. Al buscar, el mismo
/// buscador vuela a la cabecera.
fn portada(s: &State, l: &Lienzo) -> El {
    let suya = en_portada(s).then(|| l.solo_colores());
    let l = suya.as_ref().unwrap_or(l);
    let caja = con_haz(l, &s.brillos, super::piezas::VIDRIO, caja_de_portada(s, l));
    if en_explorar(s) {
        let ficha = super::explorar::ficha(s, l, false);
        paso_de_la_ficha(s, ficha.is_some());
        s.recogida.que_corra();
        let modelos = col()
            .key("explorar-hoja")
            .w_full()
            .h_full()
            .items_center()
            .px(margen(l))
            .pt(if l.compacto { 16.0 } else { 28.0 })
            .pb(28.0)
            .gap(22.0)
            .deslizar(l)
            .child(caja)
            .child(super::explorar::cuerpo(s, l));
        let entrada = el()
            .key("explorar-de-entrada")
            .w_full()
            .h_full()
            .child(con_ficha(s, l, ancho_panel(s, l), modelos, ficha));
        return el().key("portada").w_full().h_full().child(por_turnos(
            entrada,
            Turno::Releva,
            s.oceano.quieto.get(),
        ));
    }
    if en_escaparate(s) {
        let juegos = col()
            .key("juegos-y-buscador")
            .w_full()
            .h_full()
            .items_center()
            .px(margen(l))
            .pt(if l.compacto { 16.0 } else { 28.0 })
            .pb(28.0)
            .gap(32.0)
            .deslizar(l)
            .child(caja)
            .child(super::juegos::escaparate(s, l));
        // De aquí se puede abrir una ficha sin haber buscado.
        let ficha = s.ficha().map(|r| detalle(s, l, r, false));
        let entrada = el()
            .key("juegos-de-entrada")
            .w_full()
            .h_full()
            .child(con_ficha(s, l, ancho_panel(s, l), juegos, ficha));
        return el().key("portada").w_full().h_full().child(por_turnos(
            entrada,
            Turno::Releva,
            s.oceano.quieto.get(),
        ));
    }
    let tira = super::continuar::tira(s, l, ancho_de_portada(s, l));
    // Con poco alto, la marca cede su sitio a lo que se puede continuar.
    let marca = match &tira {
        None => 112.0,
        Some(_) if l.alto >= 700.0 => 84.0,
        Some(_) => 0.0,
    };
    let ofrece = super::undine::gesto::lo_que_ofrece(s, l);
    let centrada = col()
        .key("portada-centrada")
        .w_full()
        .h_full()
        .window_drag()
        .center()
        .gap(14.0)
        // Lo que se añade debajo no mueve el buscador: arriba queda lo mismo.
        .children(super::undine::gesto::contrapeso(s, l))
        .children((marca > 0.0).then(|| {
            let ancho = marca * 1.875;
            // El día de Año Nuevo, después de los fuegos, en su sitio está ella; y la primera vez, también.
            let hueco = [ancho, super::ola::alto_de(ancho)];
            super::undine::fiesta::en_la_portada(s, l, hueco)
                .or_else(|| super::undine::gesto::en_la_portada(s, l, hueco))
                .unwrap_or_else(|| {
                    super::undine::gesto::cede(s, ola_viva(s, l, Lugar::Portada, ancho))
                })
        }))
        .child(
            text(if s.encuentro.saludando() {
                t!("Hola, soy Undine.")
            } else {
                t!("¿Qué buscas?")
            })
            .key("que-buscas")
            .role("heading")
            .font(l.k.text(TextStyle::new(26.0, 600.0)))
            .color(l.tk.tinta[0]),
        )
        .child(caja.mt(10.0))
        .children(ofrece)
        .children(tira.map(|t| t.mt(18.0)));
    el().key("portada").w_full().h_full().child(por_turnos(
        centrada,
        Turno::Releva,
        s.oceano.quieto.get(),
    ))
}

fn buscador(s: &State, l: &Lienzo) -> El {
    row()
        .key("cabecera")
        .w_full()
        .pt(12.0)
        .px(margen(l))
        .window_drag()
        .child(
            // Arriba, el campo va hundido en el vidrio de la cabecera.
            row()
                .w_full()
                .pl(14.0)
                .pr(6.0)
                .py(6.0)
                .child(marco::viaja_la_caja(marco::esmerilada_en_vuelo(
                    s,
                    el().key("caja-cabecera")
                        .radius(14.0)
                        .fill(l.tk.fill[1])
                        .border(1.0, l.tk.line[1]),
                )))
                .child(marco::sin_nada_debajo())
                .child(campo(s, l)),
        )
}

/// El campo y su botón; los mismos en la portada y en la cabecera. Lleno solo en la portada y mientras llega
/// de ella: con algo debajo, lo que manda está ahí.
pub fn campo(s: &State, l: &Lienzo) -> El {
    let boton = if en_portada(s) || s.en_portada.get().1.en_curso() {
        Button::new(t!("Buscar")).skin(principal(&l.k, &l.tk))
    } else {
        Button::new(t!("Buscar"))
    };
    row()
        .key("campo")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(marco::viaja_lo_escrito(
            TextInput::new(&s.consulta)
                .label(t!("Buscar"))
                .placeholder(super::piezas::ayuda(t!("Título, artista, juego o modelo")))
                .plain()
                .width(None)
                .on_edit(|s: &mut State| &mut s.consulta)
                .on_change(|s: &mut State, _: &mut Tx| {
                    s.brillos.teclear();
                    crate::runtime::al_escribir_en_buscar(s);
                    web_escrita::mirar(s);
                })
                .on_focus_change(|s: &mut State, foco, _| {
                    if !foco {
                        web_escrita::quitar(s);
                    }
                })
                .on_key_preview(marco::tecla)
                .on_submit(|s: &mut State, _: &mut Tx| web_escrita::aceptar(s))
                .build(&l.k)
                .key("consulta")
                .grow(1.0)
                .min_w(0.0),
        ))
        .child(marco::viaja_el_boton(
            boton
                .control_size(rune_kit::ControlSize::Large)
                .on_press(|s: &mut State| runtime::buscar(s))
                .build(&l.k)
                .label(t!("Buscar en las fuentes"))
                .key("boton-buscar"),
        ))
}

/// En Programas se distingue lo que publica su autor de lo que circula por P2P.
fn origenes(s: &State, l: &Lienzo) -> Option<El> {
    (s.categoria == Some(Category::Programas)).then(|| {
        let aviso = (s.origen == Origen::P2p).then(|| {
            dato(
                l,
                t!("No viene de su autor: puede no ser lo que dice su nombre."),
            )
            .max_lines(0)
        });
        let elegido = Origen::TODOS.iter().position(|o| *o == s.origen);
        let sitio = l.k.text_size(350.0).min(l.ancho - 24.0);
        let nombres = Origen::NOMBRES.map(undaload_idioma::texto);
        // «Todo» a secas ya es una categoría.
        let todo = format!("{}: {}", t!("Origen"), nombres[0]);
        let mando = tira::elegir(
            l,
            t!("Origen"),
            &nombres,
            Some((0, &todo)),
            elegido,
            Cabida::Todo(sitio),
            |s: &mut State, i: usize, _: &mut Tx| {
                if s.origen != Origen::TODOS[i] {
                    s.origen = Origen::TODOS[i];
                    runtime::repetir(s);
                }
            },
        );
        col()
            .key("origenes")
            .px(12.0)
            .pb(10.0)
            .gap(6.0)
            .child(mando)
            .children(aviso)
    })
}

/// En «Recursos» se puede quedar con una sola clase de material.
fn materiales(s: &State, l: &Lienzo) -> Option<El> {
    (s.categoria == Some(Category::Recursos)).then(|| {
        let tira = tira_de_clases("materiales", t!("Clase de material")).pb(10.0);
        let clases = std::iter::once(None).chain(Recurso::ALL.map(Some));
        tira.children(clases.map(|clase| {
            let nombre = clase.map_or(t!("Todo el material"), Recurso::label);
            ficha_de_clase(l, nombre, s.recurso == clase, move |s: &mut State| {
                s.recurso = clase;
                s.reordenar();
            })
            .key(format!("material-{nombre}"))
            .label(crate::idioma::dicho(tf!("Ver {}", nombre.to_lowercase())))
        }))
    })
}

/// La tira de fichas de debajo de las categorías.
fn tira_de_clases(clave: &'static str, dicho: &'static str) -> El {
    row()
        .key(clave)
        .role("group")
        .label(dicho)
        .w_full()
        .deslizar_de_lado()
        .gap(4.0)
        .px(12.0)
}

/// Una de ellas: sin borde ni fondo mientras no es la elegida.
fn ficha_de_clase(
    l: &Lienzo,
    nombre: &'static str,
    elegida: bool,
    al_pulsar: impl Fn(&mut State) + 'static,
) -> El {
    let ficha = el()
        .role("button")
        .checked(elegida)
        .shrink_by(0.0)
        .h(l.k.text_size(24.0))
        .px(8.0)
        .center()
        .radius(l.tk.r_chip)
        .press_scale(0.97)
        .on_press(al_pulsar)
        .child(text(nombre).font(l.k.ty.text_small).color(if elegida {
            l.tk.tinta[0]
        } else {
            l.tk.tinta[1]
        }));
    if elegida {
        ficha.fill(l.tk.fill[2])
    } else {
        ficha.hover_fill(l.tk.fill[1])
    }
}

/// Que nadie crea que un APK sirve en este ordenador.
fn de_android(s: &State, l: &Lienzo) -> Option<El> {
    (s.categoria == Some(Category::Android)).then(|| {
        col().key("de-android").px(12.0).pb(10.0).child(
            dato(
                l,
                t!("Son aplicaciones para Android: se descargan, pero no se abren en un Mac."),
            )
            .max_lines(0),
        )
    })
}

/// El nombre con el que la fila enseña una categoría.
pub fn nombre_categoria(categoria: Option<Category>) -> &'static str {
    CATEGORIAS
        .iter()
        .find(|(c, _)| *c == categoria)
        .map_or(t!("Todo"), |(_, nombre)| nombre)
}

fn categorias(s: &State, l: &Lienzo) -> El {
    let tira = row()
        .key("categorias")
        .role("group")
        .label(t!("Categoría"))
        .w_full();
    // Siempre una sola línea que se desliza: si pasara a dos, la lista bajaría al abrir una ficha.
    // Se difumina solo el lado por el que queda algo escondido.
    // Y se para en el borde de una: por la izquierda no asoma media palabra. El margen es lo que puede
    // moverse al pararse, para que la elegida se siga viendo entera.
    let tira = tira
        .scroll_x()
        .scroll_margin(84.0)
        .scroll_edge_fade(24.0)
        .scroll_snap_type(ScrollSnapType::x_proximity())
        .scroll_padding_sides([0.0, 12.0, 0.0, 12.0]);
    // En estrecho la separación deja la última ficha a medias: se ve que hay más.
    tira.gap(if l.compacto { 8.0 } else { 4.0 })
        .px(12.0)
        .pt(10.0)
        .pb(10.0)
        .children(
            CATEGORIAS
                .into_iter()
                .filter(|(c, _)| crate::cobertura::se_ensena(s, *c))
                .map(|(categoria, nombre)| {
                    let elegida = s.categoria == categoria;
                    let [linea, relleno] = icono_de_categoria(categoria);
                    let tinta = l.tk.tinta[usize::from(!elegida)];
                    // El de fuera salía cortado: la tira se desplaza.
                    let mut ficha = super::piezas::anillo_por_dentro(l, row())
                        .key(format!("categoria-{nombre}"))
                        .role("button")
                        .scroll_snap_align(ScrollSnapAlign::Start)
                        .label(crate::idioma::dicho(tf!("Categoría {nombre}")))
                        .checked(elegida)
                        .h(l.k.text_size(26.0))
                        .px(8.0)
                        .gap(6.0)
                        .items_center()
                        .radius(l.tk.r_chip)
                        .press_scale(0.97)
                        .on_press(move |s: &mut State| {
                            if categoria == Some(Category::Adult) && crate::candado::tapado(s) {
                                return crate::candado::pedir(s, crate::candado::Para::Categoria);
                            }
                            if s.categoria != categoria {
                                s.categoria = categoria;
                                if categoria == Some(Category::Android) && !s.preferencias.privada {
                                    let infra = s.entorno.infra();
                                    s.entorno.lanzar(infra.tener_lo_de_android());
                                }
                                s.abierto = s.abierto.take().filter(|_| s.busqueda.is_some());
                                runtime::repetir(s);
                                if en_escaparate(s) {
                                    crate::juegos::mirar(s);
                                }
                            }
                        })
                        .child(rune::icon(if elegida { relleno } else { linea }, 16.0).color(tinta))
                        .child(text(nombre).font(l.k.ty.ui).color(tinta));
                    ficha = if elegida {
                        ficha.fill(l.tk.fill[2])
                    } else {
                        ficha.hover_fill(l.tk.fill[1])
                    };
                    ficha
                }),
        )
}

fn contenido(s: &State, l: &Lienzo) -> El {
    let Some(busqueda) = &s.busqueda else {
        return el();
    };
    // Un filtro puesto por la persona no es que no haya nada, aunque falte alguien por contestar.
    if s.cribado_del_todo() {
        return filtros::nada_pasa(s, l);
    }
    // Sin filas y con eD2k aún preguntando no se puede decir que no hay nada.
    if busqueda.pendientes() > 0 || busqueda.ed2k_pendiente() {
        return esperando(s, l, busqueda);
    }
    if busqueda.rondas.en_marcha() {
        return mensaje(
            s,
            l,
            &tf!("Nada todavía para «{}»", busqueda.texto),
            t!("Pregunto de otras maneras, con calma. Puedes seguir con otra cosa."),
            Some(super::asistente::a_fondo(l, &busqueda.rondas).justify_center()),
        );
    }
    let repetir = |titulo: &str| {
        Button::new(crate::idioma::dicho(titulo))
            .on_press(|s: &mut State| runtime::repetir(s))
            .build(&l.k)
            .key("repetir")
    };
    if let Some(por_que) = busqueda.sin_nadie() {
        return mensaje(
            s,
            l,
            &tf!("No hay a quién preguntar por «{}»", busqueda.texto),
            &por_que,
            Some(
                row()
                    .gap(8.0)
                    .flex_wrap()
                    .justify_center()
                    .child(
                        Button::new(t!("Añadir una fuente"))
                            .variant(ButtonVariant::Ghost)
                            .on_press(crate::webs::abrir)
                            .build(&l.k)
                            .key("anadir-fuente"),
                    )
                    .child(otra_web(l, t!("Buscar una web"), ButtonVariant::default())),
            ),
        );
    }
    let (fallidas, total) = (busqueda.fallidas(), busqueda.preguntadas());
    if total == 0 {
        return mensaje(
            s,
            l,
            t!("Aquí no hay ninguna fuente puesta"),
            t!("Dime qué buscas y encuentro una web que lo tenga."),
            Some(otra_web(l, t!("Buscar una web"), ButtonVariant::default())),
        );
    }
    if fallidas == total {
        return sin_respuesta(
            s,
            l,
            t!("No se pudo consultar ninguna fuente"),
            t!("Revisa tu conexión. En Fuentes verás qué ha respondido cada\u{a0}una."),
            Some(repetir(t!("Volver a intentarlo"))),
        );
    }
    let falta = busqueda.lo_que_falta();
    // Con tantas sin contestar no se sabe si no lo hay: lo primero es volver a preguntar.
    if fallidas * 2 >= total {
        return sin_respuesta(
            s,
            l,
            &tf!("Han fallado {fallidas} de {total} fuentes"),
            tf!(
                "Las demás no tienen nada para «{}». {}",
                busqueda.texto,
                busqueda.sin_ed2k().unwrap_or_default()
            )
            .trim_end(),
            Some(repetir(t!("Volver a intentarlo"))),
        );
    }
    let con_lo_que_falta = |dicho: &str| {
        if falta.is_empty() {
            dicho.to_owned()
        } else {
            format!("{falta} {dicho}")
        }
    };
    if let Some(categoria) = s.categoria {
        return mensaje(
            s,
            l,
            &tf!("Nada para «{}» en esta categoría", busqueda.texto),
            &con_lo_que_falta(t!("Puede que esté clasificado de otra forma.")),
            Some(con_lo_que_hay(
                l,
                categoria,
                &busqueda.texto,
                con_mas_a_fondo(
                    s,
                    l,
                    row()
                        .gap(8.0)
                        .flex_wrap()
                        .justify_center()
                        .child(otra_web(l, t!("Buscar otra web"), ButtonVariant::Ghost))
                        .child(
                            Button::new(t!("Buscar en todo"))
                                .on_press(|s: &mut State| {
                                    s.categoria = None;
                                    runtime::repetir(s);
                                })
                                .build(&l.k)
                                .key("buscar-en-todo"),
                        ),
                ),
            )),
        );
    }
    if let Some(paso) = sin_nada::de(s, busqueda) {
        let dicho = con_lo_que_falta(paso.dice());
        // «Hola» no es nada que buscar de otras maneras, ni que esperar.
        let salidas = if matches!(paso, Paso::Ejemplo(_) | Paso::Preguntar(_)) {
            el_paso(l, paso)
        } else {
            let otra = otra_web(l, t!("Buscar otra web"), ButtonVariant::Ghost);
            let suyos = row().gap(8.0).flex_wrap().justify_center();
            con_mas_a_fondo(s, l, suyos.child(el_paso(l, paso)).child(otra))
        };
        return mensaje(
            s,
            l,
            &tf!("Nada para «{}»", busqueda.texto),
            &dicho,
            Some(salidas),
        );
    }
    mensaje(
        s,
        l,
        &tf!("Nada para «{}»", busqueda.texto),
        &con_lo_que_falta(t!(
            "¿Quieres que busque otra web que lo tenga? La pruebo y tú decides si se añade."
        )),
        Some(con_mas_a_fondo(
            s,
            l,
            row()
                .gap(8.0)
                .flex_wrap()
                .justify_center()
                .child(
                    Button::new(t!("Preguntar a Undine"))
                        .icon(&icons::ASISTENTE)
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| {
                            if let Some(texto) = s.busqueda.as_ref().map(|b| b.texto.clone()) {
                                runtime::preguntar_esto(s, &texto);
                            }
                        })
                        .build(&l.k)
                        .key("preguntar-esto"),
                )
                .child(otra_web(l, t!("Buscar otra web"), ButtonVariant::default())),
        )),
    )
}

/// El siguiente paso, si hay uno mejor que los de siempre.
fn el_paso(l: &Lienzo, paso: Paso) -> El {
    Button::new(crate::idioma::dicho(paso.boton()))
        .on_press(move |s: &mut State| sin_nada::dar(s, &paso))
        .build(&l.k)
        .key("siguiente-paso")
}

/// Las salidas y, debajo, unos cuantos títulos que sí están en esa categoría.
fn con_lo_que_hay(l: &Lienzo, categoria: Category, buscado: &str, salidas: El) -> El {
    let hay = sin_nada::de_lo_que_hay(categoria, buscado);
    if hay.is_empty() {
        return salidas;
    }
    let titulos = hay.into_iter().map(|cual| {
        Button::new(cual)
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| sin_nada::buscar(s, cual))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Buscar «{}»", cual)))
            .key(cual)
    });
    let dicho = text(t!("De lo que hay aquí:"))
        .font(l.k.ty.ui)
        .color(l.tk.tinta[1]);
    let titulos = row()
        .key("de-lo-que-hay")
        .gap(4.0)
        .flex_wrap()
        .justify_center()
        .items_center()
        .child(dicho)
        .children(titulos);
    col().gap(12.0).items_center().child(salidas).child(titulos)
}

/// Que se busque en la web dónde está lo que se acaba de buscar.
fn otra_web(l: &Lienzo, dice: &'static str, peso: ButtonVariant) -> El {
    Button::new(dice)
        .icon(&icons::LUPA)
        .variant(peso)
        .on_press(crate::agente::investigar::pedir_lo_buscado)
        .build(&l.k)
        .key("buscar-otra-web")
}

/// Un botón y, si se puede, seguir buscando de otras maneras y enterarse de lo que salga.
fn con_mas_a_fondo(s: &State, l: &Lienzo, boton: El) -> El {
    let salidas = row()
        .gap(8.0)
        .flex_wrap()
        .justify_center()
        .children(resultados::mas_a_fondo(s, l, ButtonVariant::Ghost).map(El::justify_center))
        .child(boton)
        .children(resultados::seguir_esto(s, l));
    match resultados::kad_aparte(s, l) {
        Some(kad) => col()
            .w_full()
            .gap(12.0)
            .items_center()
            .child(salidas)
            .child(kad.justify_center()),
        None => salidas,
    }
}

/// «¿Buscabas WALL·E (2008)?», para pulsarlo. Está con resultados y sin ellos.
fn que_sera(l: &Lienzo, busqueda: &Busqueda) -> Option<El> {
    use crate::que_titulo::QueSera;
    let sera = busqueda.que_sera.as_ref()?;
    let dice = match sera {
        QueSera::Mirando => t!("Undine mira qué título puede ser."),
        QueSera::Es(_) => t!("¿Buscabas alguno de estos?"),
        QueSera::NoSeSabe => {
            t!("Undine no sabe qué título es. Prueba con el año o con quien sale.")
        }
    };
    let suyos: &[_] = match sera {
        QueSera::Es(suyos) => suyos,
        _ => &[],
    };
    let dice = match suyos {
        [_] => t!("¿Buscabas esto?"),
        _ => dice,
    };
    Some(
        row()
            .key("que-sera")
            .w_full()
            .px(12.0)
            .gap(4.0)
            // Dos títulos largos no caben al lado con la ventana estrecha: bajan de renglón.
            .min_h(l.k.text_size(28.0))
            .flex_wrap()
            .items_center()
            .child(
                text(dice)
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .min_w(0.0)
                    .shrink()
                    .live_region(LiveRegion::Polite),
            )
            .children(suyos.iter().enumerate().map(|(i, t)| {
                let nombre = match t.año {
                    Some(año) => format!("{} ({año})", t.nombre),
                    None => t.nombre.clone(),
                };
                Button::new(nombre)
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| crate::que_titulo::buscarlo(s, i))
                    .build(&l.k)
                    .key(format!("que-sera-{i}"))
            })),
    )
}

/// «Mostrando «metrópolis». Buscar «metropils»».
fn errata(l: &Lienzo, busqueda: &Busqueda) -> Option<El> {
    let e = busqueda.errata.as_ref()?;
    Some(
        row()
            .key("errata")
            .w_full()
            .px(12.0)
            .gap(4.0)
            .h(l.k.text_size(28.0))
            .items_center()
            .child(
                text(tf!("Mostrando «{}».", e.corregido))
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .min_w(0.0)
                    .shrink()
                    .live_region(LiveRegion::Polite),
            )
            .child(
                Button::new(crate::idioma::dicho(tf!("Buscar «{}»", e.escrito)))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| mas::buscar_lo_escrito(s))
                    .build(&l.k)
                    .key("buscar-lo-escrito"),
            ),
    )
}

/// Con la búsqueda privada puesta se busca y se descarga por Tor, menos lo que va de unos a otros. Se lee antes de descargar
/// nada.
fn no_va_por_tor(s: &State, l: &Lienzo) -> Option<El> {
    if !s.preferencias.privada || !s.resultados.iter().any(|r| r.entre_todos()) {
        return None;
    }
    let dice = t!(
        "Los torrents y eD2k no pueden ir por Tor: salen con tu conexión, y quienes los comparten ven tu dirección. Lo demás va por Tor"
    )
    .to_owned();
    // En estrecho se cortaría por lo que importa: lo que cabe, y entera al señalarla.
    let ayuda = crate::idioma::dicho(dice.clone());
    let dicho = if l.compacto {
        dato(l, t!("Torrents y eD2k: por tu conexión, no por Tor")).help(ayuda)
    } else {
        dato(l, dice).help_when_truncated(ayuda)
    };
    let quieto = s.oceano.quieto.get();
    let fila = row()
        .key("no-va-por-tor")
        .w_full()
        .px(12.0)
        .pb(4.0)
        .child(dicho.min_w(0.0).grow(1.0));
    Some(por_turnos(fila, Turno::Aparta, quieto))
}

/// Cuántos hay, qué fuentes faltan y el orden.
fn resumen(s: &State, l: &Lienzo, busqueda: &Busqueda) -> El {
    let total = formato::cantidad(s.resultados.len() as u64);
    let pendientes = busqueda.pendientes();
    // La que pide esperar contesta en un rato, y sus resultados se añaden solos: decir que ha fallado sería alarmar.
    let fallidas = busqueda.fallidas() - busqueda.en_pausa();
    // Un cero mientras faltan por contestar parecería que no lo hay. Con todo escondido por un filtro sí se dice.
    let sin_contestar = s.resultados.is_empty() && pendientes > 0 && s.facetas.total == 0;
    let mut frase = if sin_contestar {
        cuantos_han_respondido(l, busqueda)
    } else {
        match resultados::titulos_y_resultados(s) {
            // En estrecho se perdería el final, que es lo que importa. Lo buscado sigue en su campo.
            _ if busqueda.solo_dudosos && l.compacto => match s.resultados.len() {
                1 => t!("1 parecido").to_owned(),
                _ => tf!("{total} parecidos"),
            },
            _ if busqueda.solo_dudosos && s.resultados.len() == 1 => tf!(
                "Nada se llama «{}». Lo único que ha llegado se parece poco",
                busqueda.texto
            ),
            _ if busqueda.solo_dudosos => tf!(
                "Nada se llama «{}». Estos {total} se parecen poco",
                busqueda.texto
            ),
            _ if busqueda.criba.puesta() => s.cuantos_quedan(),
            Some((1, _)) => tf!("1 título · {total} resultados"),
            Some((obras, _)) => tf!(
                "{} títulos · {total} resultados",
                formato::cantidad(obras as u64)
            ),
            None if s.resultados.len() == 1 => t!("1 resultado").to_owned(),
            None => tf!("{total} resultados"),
        }
    };
    // Que es en español ya lo dice su ficha, que está al lado.
    let en_espanol = busqueda.filtros.idioma.as_deref() == Some("es");
    let condiciones = consultor::Filtros {
        idioma: busqueda.filtros.idioma.clone().filter(|_| !en_espanol),
        ..busqueda.filtros.clone()
    }
    .resumen();
    if !condiciones.is_empty() {
        frase.push_str(&format!(" · {condiciones}"));
    }
    if !sin_contestar {
        if let Some(bajan) = bajan_su_indice(s, busqueda) {
            frase.push_str(&format!(" · {bajan}"));
        } else if let Some(cuales) = quienes(busqueda, pendientes, |r| *r == Respuesta::Esperando) {
            frase.push_str(&if pendientes == 1 {
                tf!(" · falta {cuales}")
            } else {
                tf!(" · faltan {cuales}")
            });
        } else if pendientes > 0 {
            let verbo = if pendientes == 1 {
                t!("falta")
            } else {
                t!("faltan")
            };
            frase.push_str(&tf!(" · {verbo} {pendientes} por responder"));
        } else if busqueda.ed2k_pendiente() {
            frase.push_str(t!(" · eD2k sigue buscando"));
        } else if fallidas == 1 {
            let falla =
                |r: &Respuesta| matches!(r, Respuesta::Fallo(m) if !consultor::pide_esperar(m));
            frase.push_str(&match quienes(busqueda, 1, falla) {
                Some(quien) => tf!(" · {quien} no respondió"),
                None => t!(" · 1 fuente no respondió").to_owned(),
            });
        } else if fallidas > 1 {
            frase.push_str(&tf!(" · {fallidas} fuentes no respondieron"));
        } else if busqueda.sin_ed2k().is_some() {
            frase.push_str(t!(" · sin eD2k, que no estaba listo"));
        }
    }
    let boton = match s.condiciones {
        Condiciones::Cumplen { ocultos } if ocultos > 0 => Some(if ocultos == 1 {
            t!("Ver 1 más que no lo cumple").to_owned()
        } else {
            tf!(
                "Ver {} más que no lo cumplen",
                formato::cantidad(ocultos as u64)
            )
        }),
        Condiciones::Relajadas => Some(t!("Quitar los que no lo cumplen").to_owned()),
        Condiciones::NadieCumple if pendientes == 0 => {
            frase.push_str(t!(": ninguno dice cumplirlo; estos son los más parecidos"));
            None
        }
        _ => None,
    };
    // En estrecho no caben los dos, y quitar la ficha también los enseña todos.
    let boton = boton.filter(|_| !(l.compacto && en_espanol));
    row()
        .key("resumen")
        .w_full()
        .px(12.0)
        .pb(4.0)
        .gap(8.0)
        .h(l.k.text_size(28.0))
        .items_center()
        .children(sin_contestar.then(|| olita(l)))
        .child(
            dato(l, frase.clone())
                .help(crate::idioma::dicho(frase))
                .live_region(LiveRegion::Polite)
                .min_w(0.0)
                .grow(1.0),
        )
        .children(resultados::en_espanol(s, l))
        .children(los_de_adultos(s, l, busqueda))
        .children(sin_contestar.then(|| dejarlo(l)))
        // La lista no se mueve sola: lo mejor que llegó después se ve al pedirlo.
        .children((busqueda.mejores_nuevos > 0).then(|| {
            Button::new(t!("Ordenar con lo nuevo"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    s.soltar_orden();
                    tx.scroll_to_instant(resultados::LISTA, 0.0, 0.0);
                })
                .build(&l.k)
                .mx(-12.0)
                .key("lo-nuevo")
        }))
        .children(boton.map(|nombre| {
            Button::new(crate::idioma::dicho(nombre))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| {
                    if let Some(b) = &mut s.busqueda {
                        b.filtros.relajados = !b.filtros.relajados;
                        s.soltar_orden();
                    }
                })
                .build(&l.k)
                // Sin fondo, su texto sigue el margen de la lista.
                .mx(-12.0)
                .key("condiciones")
        }))
}

/// Cómo se llaman las que están así, si son `cuantas` y dos como mucho: «Gallica y Zenodo» dice más que una cifra. Los
/// buscadores de la persona van en uno solo, y su nombre no diría cuál es.
fn quienes(
    busqueda: &Busqueda,
    cuantas: usize,
    esta: impl Fn(&Respuesta) -> bool,
) -> Option<String> {
    let suyas = busqueda.fuentes.iter().filter(|(_, r)| esta(r));
    let suyas: Vec<SourceKind> = suyas
        .map(|(k, _)| *k)
        .filter(|k| *k != SourceKind::Ed2k)
        .collect();
    let de_la_persona = |k: &SourceKind| matches!(k, SourceKind::Torznab | SourceKind::Propio);
    if suyas.len() != cuantas || !(1..=2).contains(&cuantas) || suyas.iter().any(de_la_persona) {
        return None;
    }
    let nombres: Vec<&str> = suyas.iter().map(|k| k.nombre()).collect();
    Some(formato::enumerar(&nombres))
}

/// «14 de adultos · Verlos»: lo que ha salido buscando en «Todo», a una pulsación.
fn los_de_adultos(s: &State, l: &Lienzo, busqueda: &Busqueda) -> Option<El> {
    let cuantos = busqueda.de_adultos;
    let se_dice = cuantos > 0
        && busqueda.categoria.is_none()
        // Por obra solo sale lo que es de ella.
        && (!busqueda.con_adultos || se_ve_por_obra(s))
        && crate::candado::se_ensena(s, || true);
    se_dice.then(|| {
        let n = formato::cantidad(cuantos as u64);
        Button::new(crate::idioma::dicho(match cuantos {
            1 => t!("1 de adultos · Verlo").to_owned(),
            _ => tf!("{n} de adultos · Verlos"),
        }))
        .variant(ButtonVariant::Ghost)
        .on_press(mas::ver_los_de_adultos)
        .build(&l.k)
        .mx(-12.0)
        .key("los-de-adultos")
    })
}

pub(super) fn abrir_web(url: String) -> impl Fn(&mut State, &mut Tx) + 'static {
    move |s: &mut State, tx: &mut Tx| {
        crate::navegador::puente::abrir_web(s, &url, tx);
    }
}

/// Mientras no ha llegado nada, dejar de preguntar y volver a la portada.
fn dejarlo(l: &Lienzo) -> El {
    Button::new(t!("Cancelar"))
        .variant(ButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Small)
        .on_press(crate::donde::a_la_portada)
        .build(&l.k)
        .label(t!("Cancelar la búsqueda"))
        .key("cancelar-busqueda")
}

/// «Ver en la web», aquí y sin dejar rastro. Con el botón derecho, también en el navegador del Mac.
pub(super) fn boton_web(l: &Lienzo, nombre: &str, url: String, clave: &str) -> El {
    Button::new(crate::idioma::dicho(nombre))
        .icon(&icons::MUNDO)
        .variant(ButtonVariant::Ghost)
        .on_press(abrir_web(url.clone()))
        .build(&l.k)
        .key(clave.to_owned())
        .on_secondary_press(menus::al_pulsar(Sobre::Pagina(url)))
}

/// Lo que se dice si solo faltan fuentes que están descargando su índice: tarda, y pasa una vez.
fn bajan_su_indice(s: &State, busqueda: &Busqueda) -> Option<String> {
    let infra = s.entorno.infra();
    let faltan: Vec<_> = busqueda
        .fuentes
        .iter()
        .filter(|(_, r)| *r == Respuesta::Esperando)
        .map(|(k, _)| *k)
        .collect();
    if !faltan.iter().all(|k| infra.baja_su_indice(*k)) {
        return None;
    }
    match faltan.as_slice() {
        [] => None,
        [una] => Some(tf!(
            "descargando el índice de {}, solo esta vez",
            una.label()
        )),
        _ => Some(t!("descargando los índices de Android, solo esta vez").to_owned()),
    }
}

/// Mientras no ha llegado nada: quién falta y el hueco de las filas.
/// «Buscando en 86 sitios, han respondido 12».
fn cuantos_han_respondido(l: &Lienzo, busqueda: &Busqueda) -> String {
    let total = busqueda.preguntadas();
    let han = busqueda.contestadas() + busqueda.fallidas();
    if l.compacto {
        tf!("Buscando · {} de {total}", han)
    } else {
        tf!("Buscando en {total} sitios, han respondido {}", han)
    }
}

fn esperando(s: &State, l: &Lienzo, busqueda: &Busqueda) -> El {
    let esperando: Vec<&str> = busqueda
        .fuentes
        .iter()
        .filter(|(_, r)| *r == Respuesta::Esperando)
        .map(|(k, _)| k.label())
        .collect();
    // Al final, cuando queda una, se dice cuál: es la que hace esperar.
    let dicho = match esperando.as_slice() {
        _ if let Some(bajan) = bajan_su_indice(s, busqueda) => formato::mayuscula(&bajan),
        [una] => tf!("Preguntando a {una}"),
        _ => cuantos_han_respondido(l, busqueda),
    };
    // Los nombres de las columnas, la raya de la cabecera y su aire: las filas esperan donde van a estar.
    let cabecera = el().h(l.k.text_size(24.0) + 4.0 + 1.0 + 10.0);
    col().key("esperando").w_full().grow(1.0).min_h(0.0).child(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .clip_y()
            .px(margen(l) - 12.0)
            .child(resultados::en_su_sitio(
                s,
                l,
                col()
                    .px(12.0)
                    .child(
                        row()
                            .w_full()
                            .h(l.k.text_size(28.0))
                            .pb(4.0)
                            .gap(10.0)
                            .items_center()
                            .child(olita(l))
                            .child(
                                dato(l, dicho)
                                    .live_region(LiveRegion::Polite)
                                    .min_w(0.0)
                                    .grow(1.0),
                            )
                            .child(dejarlo(l)),
                    )
                    .child(cabecera)
                    .children((0..5).map(|i| resultados::hueso(s, l, i))),
            )),
    )
}

/// La categoría, o qué es el archivo si nadie lo ha clasificado.
fn categoria_de(r: &Resultado) -> String {
    if r.hit.category == Category::Otros {
        return obra::clase(r).to_owned();
    }
    r.hit.category.label().to_owned()
}

/// La abierta desde otra sección, al cerrarla, vuelve a donde se estaba. El teclado, a la fila de la que se abrió.
fn cerrar_la_ficha(s: &mut State, tx: &mut Tx, con_anillo: bool) {
    let de_fuera = std::mem::take(&mut s.ficha_de_fuera) || s.ficha_sola();
    s.abierto = None;
    let desde = s.ficha_desde.take();
    if let Some((fila, suyo)) = desde.as_deref().and_then(|p| p.rsplit_once('/')) {
        // La conversación se vuelve a poner entera, y empezaría por el final.
        let mensaje = fila.split('/').find(|t| t.starts_with("mensaje-"));
        if let Some(mensaje) = mensaje.filter(|_| s.donde.con_la_ficha_sola()) {
            tx.scroll_into_view_in("charla", mensaje);
        }
        if fila.contains('/') {
            tx.focus_in_path(fila, suyo, con_anillo);
        } else {
            // Es la clave de una fila, y no todo su camino.
            if s.pantalla == Pantalla::Asistente && s.donde.con_la_ficha_sola() {
                tx.scroll_into_view_in("charla", fila);
            }
            tx.focus_in(fila, suyo, con_anillo);
        }
    }
    if de_fuera {
        crate::donde::volver_de_la_ficha(s);
    }
}

/// Vuelve de la ficha que ocupa el panel: a su lado de la lista, si de ahí se agrandó, o a la lista. La fila es la misma, y
/// se ve.
pub(crate) fn volver_de_la_ficha(s: &mut State, tx: &mut Tx, con_anillo: bool) {
    let fila = s.fila_activa.clone().filter(|_| s.ficha_entera());
    if !s.encoger_la_ficha() {
        cerrar_la_ficha(s, tx, con_anillo);
    }
    if let Some(fila) = fila {
        tx.scroll_into_view(fila);
    }
}

/// La ficha de un resultado. `solo`, si ocupa el panel y no va al lado de nada.
pub(super) fn detalle(s: &State, l: &Lienzo, r: &Resultado, solo: bool) -> El {
    let entera = solo && s.ficha_entera() && l.ancho >= DOS_COLUMNAS;
    let barra = |l: &Lienzo| {
        barra_de_ficha_con(
            l,
            obra::de_resultado(r),
            r.hit.title.clone(),
            solo.then_some(if s.pantalla != Pantalla::Buscar || s.ficha_sola() {
                t!("Volver")
            } else {
                t!("Volver a los resultados")
            }),
            mandos_de_la_ficha(s, l, solo),
            |s, tx| {
                let con_teclas = tx.by_keys();
                volver_de_la_ficha(s, tx, con_teclas);
            },
        )
    };
    // Un modelo de los que se saben mirar por dentro. Si no se ha podido traer lo suyo, la ficha es la de siempre.
    let modelo = crate::explorar::la_del_resultado(s, r).filter(|a| !a.fallo());
    let mut cifras = por_dentro::cifras(s, r);
    if cifras.is_empty() {
        cifras = vistazo::cifras(s, l, r, solo);
    }
    let quitado = crate::descarga::ya_no_esta(s, r);
    let boton = || match (&r.proyecto, super::juegos::botones(s, l, r)) {
        (Some(p), _) => botones_proyecto(s, l, r, p),
        (None, Some(suyos)) => suyos,
        // Si se llegó a pedir, lo dice su descarga.
        (None, None) if quitado && s.descarga_de(r).is_none() => estado(
            l,
            &icons::FALTA,
            undaload_engines::video::YA_NO_ESTA,
            l.tk.tinta[1],
        )
        .items_start()
        .key("ya-no-esta"),
        (None, None) => boton_descargar(s, l, r),
    };
    let [ancho, de_decidir] = if entera {
        mitades(s, l)
    } else {
        [dentro_de_la_ficha(s, l, solo); 2]
    };
    let mut cuerpo = match modelo {
        Some(a) => {
            // Mientras llega lo suyo, y si ya se está bajando, el botón es el de siempre: la lista y la ficha dicen lo
            // mismo.
            let el_de_siempre = a.version().is_none() || s.descarga_de(r).is_some();
            let boton = el_de_siempre.then(boton);
            Piezas(super::explorar::del_resultado(
                s,
                l,
                a,
                (&r.clave(), ancho, entera),
                boton,
            ))
        }
        None => Piezas(Vec::new())
            .mirar(por_dentro::de_quien(s, l, r, &que_es(r), ancho))
            .mirar(
                por_dentro::como_empieza(s, l, r, entera)
                    .or_else(|| vistazo::galeria_de_un_programa(s, l, r, entera))
                    .or_else(|| Some(vistazo::de_ficha(s, l, r))),
            )
            .children(vistazo::tira(l, &cifras, Some(de_decidir)))
            .children(r.aviso.map(|a| advertencia(l, consultor::aviso_largo(a))))
            .children(
                r.proyecto
                    .as_ref()
                    .filter(|p| !p.descripcion.is_empty())
                    .map(|p| {
                        text(p.descripcion.clone())
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[1])
                            .wrap()
                            .selectable(true)
                    }),
            )
            .child(boton())
            .children(super::noche::boton(s, l, r).filter(|_| !quitado))
            .children(
                boton_ver(s, l, r)
                    .or_else(|| vistazo::escuchar_o_ver(s, l, r))
                    .filter(|_| !quitado),
            )
            .children(
                crate::cobertura::serie_para_seguir(s, r).map(|serie| seguir(s, l, r, serie, solo)),
            )
            .children(super::seguir::de_la_ficha(s, l, r))
            .mirar(por_dentro::de_que_va(s, l, r, ancho)),
    };
    if let Some(alta) = s.altas.get(&r.clave()) {
        let color = if alta.sigue { l.tk.warn } else { l.tk.bad };
        let porque = crate::altas::por_que_no_entra(alta, false).map(|porque| {
            row()
                .w_full()
                .gap(8.0)
                .items_start()
                .child(rune::icon(&icons::ALERTA, 16.0).color(color))
                .child(
                    text(porque)
                        .font(l.k.ty.ui)
                        .color(color)
                        .wrap()
                        .min_w(0.0)
                        .grow(1.0),
                )
        });
        // Aquí hay sitio para contar a quién se ha preguntado y qué contesta.
        let va = alta.sigue.then(|| crate::altas::como_va(alta));
        let va = va.into_iter().chain(crate::altas::con_detalle(alta));
        cuerpo = cuerpo
            .children(porque)
            .children(va.map(|dicho| dato(l, dicho).max_lines(0)));
    }
    let es_juego = r.juego.is_some() || r.hit.category == Category::Games;
    let tiempo_scummvm = r
        .partida()
        .and_then(crate::jugar::clave_de_partida)
        .and_then(|c| crate::tiempo_jugado::etiqueta(s, &crate::tiempo_jugado::de_scummvm(&c)));
    let mut datos: Vec<(&'static str, String)> = match &r.proyecto {
        Some(p) if es_juego => {
            let mut datos = juegos::datos(r);
            if let Some(tiempo) = tiempo_scummvm {
                datos.push((t!("Tiempo jugado"), tiempo));
            }
            // La licencia y el tamaño ya van arriba, con lo demás del juego.
            datos.extend(
                datos_proyecto(s, r, p)
                    .into_iter()
                    .filter(|(etiqueta, _)| *etiqueta != t!("Licencia")),
            );
            datos
        }
        None if es_juego => {
            let mut datos = juegos::datos(r);
            if let Some(tiempo) = tiempo_scummvm {
                datos.push((t!("Tiempo jugado"), tiempo));
            }
            datos.push((t!("Fuente"), r.hit.source.label().to_owned()));
            datos
        }
        Some(p) => datos_proyecto(s, r, p),
        None => {
            let mut datos = vec![(t!("Categoría"), categoria_de(r))];
            // De un programa, lo mismo que lo ordena: si va aquí y qué versión es.
            if crate::aqui::es_programa(r) {
                let aqui = crate::aqui::en_este_mac(r);
                let aqui = aqui.unwrap_or_else(|| t!("No consta").to_owned());
                datos.push((t!("En tu Mac"), aqui));
                datos.extend(crate::aqui::version(r).map(|v| (t!("Versión"), v)));
            }
            datos.push((t!("Fuente"), r.hit.source.label().to_owned()));
            let cita = undaload_sources::procedencia::cita(r.hit.source);
            datos.extend(cita.map(|c| (t!("Al usarlo, cita"), c.to_owned())));
            datos
        }
    };
    if let Some(video) = &r.hit.video {
        datos.retain(|(etiqueta, _)| {
            *etiqueta != t!("Categoría") || r.hit.category != Category::Otros
        });
        datos.extend(
            video
                .segundos
                .map(|s| (t!("Duración"), formato::reloj(u64::from(s)))),
        );
    }
    let arriba = |fila| cifras.len() > 1 && cifras.iter().any(|c| c.fila == fila);
    if r.proyecto.is_none() {
        let mut como_viene = obra::como_viene(r);
        como_viene.extend(obra::extras(r));
        if !como_viene.is_empty() && !es_juego {
            // Nadie lo ha abierto: es lo que dice quien lo publica.
            let segun = if r.hit.video.is_some() {
                t!("Según la página")
            } else if obra::lo_dice_su_catalogo(r) {
                t!("Idioma")
            } else {
                t!("Según su título")
            };
            datos.push((segun, como_viene.join(" · ")));
        }
        if r.hit.video.is_some() && s.queda.is_some() {
            let queda = crate::nombrar::el_que_queda(s, &r.hit.title);
            // Solo si no es el que ya se está leyendo arriba.
            if queda != obra::de_resultado(r) {
                datos.push((t!("Se guardará como"), queda));
            }
        }
        if obra::de_resultado(r) != r.hit.title {
            datos.push((t!("Nombre original"), al_derecho(&r.hit.title).to_string()));
        }
        if !r.otros_nombres.is_empty() {
            datos.push((t!("También se llama"), otros_nombres(&r.otros_nombres)));
        }
    }
    // De quién es y qué permite, igual para todo. Un juego ya lo dice con sus palabras arriba.
    if !es_juego {
        datos.retain(|(etiqueta, _)| {
            ![t!("Autor"), t!("Licencia")]
                .iter()
                .any(|t| undaload_idioma::texto(t) == *etiqueta)
        });
        let p = crate::procedencia::de(r);
        datos.extend(p.autor.map(|a| (t!("Autor"), a)));
        let permiso = crate::procedencia::frase(r);
        datos.push((
            t!("Licencia"),
            match p.licencia {
                None if let Some(suya) = por_dentro::licencia(s, r) => suya,
                Some(licencia) => {
                    format!(
                        "{} · {permiso}",
                        crate::procedencia::licencia_legible(&licencia)
                    )
                }
                None => permiso.to_owned(),
            },
        ));
    }
    if let Some(n) = r.hit.procedencia.estrellas {
        let cuantas = tf!("{}, en {}", formato::cantidad(n), r.hit.source.label());
        datos.push((t!("Estrellas"), cuantas));
    }
    if r.hit.procedencia.abandonado {
        datos.push((t!("Estado"), t!("Su autor ya no lo mantiene").to_owned()));
    }
    if r.hit.category == Category::Android && r.hit.descarga_directa.is_some() {
        let fuente = r.hit.source.label();
        let huella = match &r.hit.procedencia.huella {
            Some(_) => t!("Al terminar, para ver si es el archivo que se publicó").to_owned(),
            None => tf!("{fuente} no da con qué comprobarlo"),
        };
        datos.push((t!("Se comprueba"), huella));
        let firma = r.hit.procedencia.firma.as_ref();
        datos.extend(firma.map(|f| (t!("Firma"), tf!("Su autor la publica aparte: {f}"))));
    }
    let etiqueta_condicion = t!("Descarga");
    datos.extend(r.condiciones().map(|c| (etiqueta_condicion, c.to_owned())));
    if let Some(bytes) = r.hit.size.filter(|_| !es_juego && !arriba(t!("Tamaño"))) {
        datos.push((t!("Tamaño"), formato::tamano(bytes)));
    }
    if let Some(n) = r.hit.seeders {
        let bajando = r
            .hit
            .leechers
            .map(|b| tf!("{} descargando", formato::cantidad(b)));
        // La cuenta es de la fuente, y se dice aunque el número vaya arriba.
        let cuantos = (!arriba(t!("Lo comparten"))).then(|| r.cuantos(n));
        let partes: Vec<String> = cuantos.into_iter().chain(bajando).collect();
        if !partes.is_empty() {
            datos.push((
                if arriba(t!("Lo comparten")) {
                    t!("Ahora mismo")
                } else {
                    t!("Lo comparten")
                },
                match r.gente {
                    crate::recuento::Cuenta::Comprobada { .. } => {
                        let cuando = r.de_cuando_es_la_cuenta().unwrap_or_default();
                        format!("{}. {cuando}", partes.join(", "))
                    }
                    _ => tf!("{}, según la fuente", partes.join(", ")),
                },
            ));
        }
    }
    if r.hit.source == SourceKind::Ed2k && r.hit.seeders.is_none() {
        datos.push((t!("Lo comparten"), t!("No se sabe cuánta gente").to_owned()));
    }
    if let Some(unix) = r.hit.added.filter(|_| r.proyecto.is_none()) {
        datos.push((t!("Publicado"), formato::fecha_publicada(unix)));
    }
    if !r.hit.tambien_en.is_empty() {
        let otras: Vec<&str> = r.hit.tambien_en.iter().map(|k| k.label()).collect();
        datos.push((t!("También en"), otras.join(", ")));
    }
    // El mismo criterio que ordena la lista, dicho en palabras.
    if s.orden == Orden::Mejores
        && let Some(b) = &s.busqueda
    {
        let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
        // Cuántos lo comparten ya tiene su línea más arriba.
        let motivo = consultor::motivo_del_puesto(r, &claves, &s.aqui);
        // Que lleva lo buscado es lo normal: solo se cuenta lo que distingue a este.
        let motivo: Vec<&str> = motivo
            .split(" · ")
            .filter(|parte| {
                let compartida = crate::formato::cantidad(r.hit.seeders.unwrap_or_default());
                *parte != tf!("{} lo comparten", compartida)
                    && *parte != undaload_idioma::texto(t!("Lleva todo lo que buscas"))
                    && *parte != *consultor::NO_LO_DICE
            })
            .collect();
        if !motivo.is_empty() {
            datos.push((t!("Por qué aquí"), formato::mayuscula(&motivo.join(" · "))));
        }
    }
    if modelo.is_some() {
        // Lo demás ya lo cuenta su ficha, y mejor.
        let queda = [
            t!("Fuente"),
            t!("Por qué aquí"),
            t!("También en"),
            t!("Ahora mismo"),
            t!("Lo comparten"),
        ];
        datos.retain(|(etiqueta, _)| queda.iter().any(|q| undaload_idioma::texto(q) == *etiqueta));
    }
    // Lo que ya va arriba no se repite.
    if cifras.len() > 1 {
        datos = vistazo::sin_repetir(datos, &cifras);
    }
    // Fila a fila, cuatro «No consta» parecen cuatro fallos: lo que nadie dice se cuenta de una vez.
    let (no_consta, mut datos): (Vec<_>, Vec<_>) = datos
        .into_iter()
        .partition(|(_, valor)| valor == t!("No consta"));
    if !no_consta.is_empty() {
        let cuales: Vec<String> = no_consta
            .iter()
            .map(|(etiqueta, _)| {
                if *etiqueta == t!("En tu Mac") {
                    t!("si va en tu Mac").to_owned()
                } else {
                    etiqueta.to_lowercase()
                }
            })
            .collect();
        datos.push((t!("No consta"), formato::mayuscula(&cuales.join(", "))));
    }
    // Qué es, y de dónde sale: dos preguntas distintas, cada una en su sitio.
    let (origen, que_es): (Vec<_>, Vec<_>) = datos
        .into_iter()
        .partition(|(etiqueta, _)| modelo.is_some() || DE_DONDE.contains(etiqueta));
    let pares = |datos: Vec<(&'static str, String)>| -> Vec<El> {
        let fuente = r.hit.source;
        // Una ficha puede verse también sin ninguna búsqueda detrás, o donde filtrar sus resultados no se vería.
        let se_pulsa = s.busqueda.is_some() && s.pantalla == Pantalla::Buscar;
        let par = |(etiqueta, valor): (&str, String)| match etiqueta {
            _ if etiqueta == undaload_idioma::texto(t!("Fuente"))
                && se_pulsa
                && valor == fuente.label() =>
            {
                bloques::par_que_se_pulsa(l, etiqueta, &valor, |valor| {
                    resultados::solo_de(s, l, fuente, None, valor).key("solo-de-esta-fuente")
                })
            }
            // La dirá su ficha en un momento: se le guarda el sitio de la más corriente.
            _ if etiqueta == undaload_idioma::texto(t!("Licencia")) && valor.is_empty() => {
                bloques::par(l, etiqueta, t!("Dominio público en Estados Unidos"))
                    .opacity(0.0)
                    .a11y_hidden()
            }
            _ => bloques::par(l, etiqueta, &valor),
        };
        datos.into_iter().map(par).collect()
    };
    let mut que_es = pares(que_es);
    if !r.archivos.is_empty() {
        que_es.push(archivos(l, r));
    }
    if let Some(lista) = archivos_torrent(s, l, r) {
        que_es.push(lista);
    }
    let de_la_version = archivos_version(s, l, r).filter(|_| modelo.is_none());
    que_es.extend(de_la_version);
    let mut origen = pares(origen);
    origen.extend(enlaces(l, r).filter(|_| modelo.is_none()));
    let con_algo = |titulo: &str, filas: Vec<El>| {
        (!filas.is_empty()).then(|| bloque(l, titulo, filas).mt(ENTRE - 16.0))
    };
    let cuerpo = cuerpo
        .children(con_algo(t!("Qué es"), que_es))
        .children(con_algo(t!("De dónde sale"), origen))
        .children(
            versiones(s, l, r)
                .filter(|_| modelo.is_none())
                .map(|v| v.mt(ENTRE - 16.0)),
        )
        .children(por_dentro::publicadas(s, l, r))
        .mirar(por_dentro::para_leer(s, l, r))
        .children(por_dentro::del_mismo_autor(s, l, r))
        .children(por_dentro::datos(s, l, r))
        .children(por_dentro::archivos(s, l, r))
        .mirar(con_algo(t!("Por dentro"), vistazo::por_dentro(s, l, r)));
    ficha_con_barra(l, barra, cuerpo.montar(s, l, entera))
}

/// «Libro», «Programa»: en una palabra, qué es.
fn que_es(r: &Resultado) -> String {
    let clase = obra::clase(r);
    if clase.is_empty() {
        r.hit.category.label().to_owned()
    } else {
        clase.to_owned()
    }
}

/// Lo que va en una ficha, en el orden en que se lee en una columna, y en qué mitad va cada cosa si ocupa el panel.
struct Piezas(Vec<(Lado, El)>);

impl Piezas {
    fn child(self, pieza: El) -> Self {
        self.children([pieza])
    }

    fn children(mut self, piezas: impl IntoIterator<Item = El>) -> Self {
        self.0
            .extend(piezas.into_iter().map(|p| (Lado::Decidir, p)));
        self
    }

    fn mirar(mut self, piezas: impl IntoIterator<Item = El>) -> Self {
        self.0.extend(piezas.into_iter().map(|p| (Lado::Mirar, p)));
        self
    }

    fn montar(self, s: &State, l: &Lienzo, entera: bool) -> El {
        let hoja = col()
            .key("detalle")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(margen(l))
            .pb(24.0)
            .gap(16.0)
            .scroll(ScrollSpec::default());
        if !entera {
            return hoja.children(self.0.into_iter().map(|(_, p)| p));
        }
        let (mirar, decidir): (Vec<_>, Vec<_>) = self
            .0
            .into_iter()
            .partition(|(lado, _)| *lado == Lado::Mirar);
        let mitad = |clave: &'static str, ancho: f32, piezas: Vec<(Lado, El)>| {
            col()
                .key(clave)
                .w(ancho)
                .gap(16.0)
                .children(piezas.into_iter().map(|(_, p)| p))
        };
        let [izquierda, derecha] = mitades(s, l);
        hoja.items_center().child(
            row()
                .gap(ENTRE_MITADES)
                .items_start()
                .child(mitad("para-mirar", izquierda, mirar))
                .child(mitad("para-decidir", derecha, decidir)),
        )
    }
}

/// El aire entre las dos mitades de una ficha entera, y lo más ancha que llega a ser: más, y habría que girar la cabeza.
const ENTRE_MITADES: f32 = 32.0;
const ENTERA: f32 = 1_280.0;

/// Lo que miden las dos mitades de una ficha entera: la que se mira y la que ayuda a decidir.
pub(super) fn mitades(s: &State, l: &Lienzo) -> [f32; 2] {
    let hay = (ancho_panel(s, l) - 2.0 * margen(l)).min(ENTERA) - ENTRE_MITADES;
    let derecha = l.k.text_size(320.0).min(hay * 0.42).round();
    [(hay - derecha).round(), derecha]
}

/// Al lado de la lista, agrandarla. Cuando ya ocupa el panel, pasar al resultado de antes o al de después.
fn mandos_de_la_ficha(s: &State, l: &Lienzo, solo: bool) -> Vec<El> {
    if s.pantalla != Pantalla::Buscar || s.busqueda.is_none() {
        return Vec::new();
    }
    if !solo {
        return vec![
            IconButton::new(&icons::AMPLIAR)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(rune_kit::ControlSize::Large)
                .dice(t!("Ver la ficha entera"))
                .on_press(|s: &mut State| s.poner_entera(true))
                .build(&l.k)
                .key("ficha-entera"),
        ];
    }
    // Por obra no hay una lista que seguir.
    if se_ve_por_obra(s) {
        return Vec::new();
    }
    let hay = [false, true].map(|adelante| s.al_lado_de_la_ficha(adelante).is_some());
    if hay == [false, false] {
        return Vec::new();
    }
    [
        (
            false,
            &icons::ANTERIOR,
            t!("Resultado anterior"),
            "ficha-anterior",
        ),
        (
            true,
            &icons::DESPLEGAR,
            t!("Resultado siguiente"),
            "ficha-siguiente",
        ),
    ]
    .into_iter()
    .map(|(adelante, icono, dice, clave)| {
        IconButton::new(icono)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(rune_kit::ControlSize::Large)
            .dice(dice)
            .disabled(!hay[usize::from(adelante)])
            .on_press(move |s: &mut State| {
                s.pasar_ficha(adelante);
            })
            .build(&l.k)
            .key(clave)
    })
    .collect()
}

textos! { /// Lo que cuenta de dónde sale, y no qué es.
const DE_DONDE: [&str; 11] = [
    t!("Fuente"),
    t!("Autor"),
    t!("Proyecto"),
    t!("Licencia"),
    t!("Permiso"),
    t!("Regalo"),
    t!("Descarga"),
    t!("Ahora mismo"),
    t!("Lo comparten"),
    t!("Publicado"),
    t!("También en"),
]; }

/// Lo que se hace con su dirección, si la tiene.
fn enlaces(l: &Lienzo, r: &Resultado) -> Option<El> {
    let copiar = r.enlace_para_compartir().map(|magnet| {
        Button::new(t!("Copiar el enlace"))
            .icon(&icons::COPIAR)
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                tx.copy(magnet.clone());
                s.avisar(crate::state::Tono::Bien, t!("Enlace copiado"));
            })
            .build(&l.k)
            .key("copiar-magnet")
    });
    // Sin descarga, abrir su web ya es el botón principal.
    let web = r.web().filter(|_| r.descargable());
    let web = web.map(|url| boton_web(l, t!("Ver en la web"), url.to_owned(), "ver-web"));
    let p = &r.hit.procedencia;
    let autor = p.autor_url.clone();
    let autor = autor.map(|url| boton_web(l, t!("Más obras de este autor"), url, "mas-del-autor"));
    let licencia = p.licencia_url.clone();
    let licencia = licencia.map(|url| boton_web(l, t!("Leer la licencia"), url, "leer-licencia"));
    let hay = copiar.is_some() || web.is_some() || autor.is_some() || licencia.is_some();
    // Son botones sin fondo: su texto sigue el margen de las filas.
    hay.then(|| {
        row()
            .mx(-12.0)
            .py(4.0)
            .flex_wrap()
            .gap(4.0)
            .children(copiar)
            .children(web)
            .children(autor)
            .children(licencia)
    })
}

/// Lo que hay que saber antes de bajarlo.
fn advertencia(l: &Lienzo, texto: &str) -> El {
    row()
        .w_full()
        .gap(10.0)
        .px(12.0)
        .py(12.0)
        .radius(l.tk.r_ctl)
        .fill(l.tk.fill[1])
        .items_start()
        .child(rune::icon(&icons::ALERTA, 18.0).color(l.tk.warn))
        .child(
            text(texto.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap()
                .min_w(0.0)
                .grow(1.0),
        )
}

/// Los nombres que más se usan, y cuántos más hay.
fn otros_nombres(nombres: &[String]) -> String {
    const A_LA_VISTA: usize = 6;
    let mut lineas: Vec<String> = nombres
        .iter()
        .take(A_LA_VISTA)
        .map(|n| al_derecho(n).to_string())
        .collect();
    match nombres.len().saturating_sub(A_LA_VISTA) {
        0 => {}
        1 => lineas.push(t!("y otro más").to_owned()),
        n => lineas.push(tf!("y otros {n}")),
    }
    lineas.join("\n")
}

/// Lo que viene de una plataforma se puede ver sin esperar a tenerlo.
fn boton_ver(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    let publicacion = crate::reproduccion::Publicacion::de(s, r)?;
    let nombre = if publicacion.de_audio {
        t!("Escuchar sin descargar")
    } else {
        t!("Ver sin descargar")
    };
    Some(ver_aqui(s, l, publicacion, nombre))
}

/// Lo pone en el reproductor de la app, sin descargarlo.
pub(super) fn ver_aqui(
    s: &State,
    l: &Lienzo,
    publicacion: crate::reproduccion::Publicacion,
    nombre: &str,
) -> El {
    let mut nombre = nombre.to_owned();
    // Antes de instalar nada se dice cuánto es.
    if !s.entorno.motores().videos().is_some_and(|v| v.listo()) {
        nombre.push_str(&tf!(
            " · antes se descarga {}",
            crate::paginas::peso_de_videos(s)
        ));
    }
    Button::new(crate::idioma::dicho(nombre))
        .icon(&icons::SEGUIR)
        .control_size(rune_kit::ControlSize::Large)
        .on_press(move |s: &mut State| {
            crate::reproduccion::ver_en_linea(s, publicacion.clone());
        })
        .build(&l.k)
        .key("ver-sin-descargar")
        .w_full()
}

fn datos_proyecto(s: &State, r: &Resultado, p: &Proyecto) -> Vec<(&'static str, String)> {
    let mut datos = vec![(t!("Autor"), tf!("{}, en {}", p.autor, p.forja.label()))];
    match p.forja {
        // No cuentan a quién le gustan: un cero sería mentira.
        SourceKind::Homebrew | SourceKind::HomebrewCasks => {}
        SourceKind::HuggingFace => datos.push((t!("Me gusta"), formato::cantidad(p.estrellas))),
        _ => datos.push((t!("Estrellas"), formato::cantidad(p.estrellas))),
    }
    match s.versiones.get(&r.clave()) {
        None | Some(None) => datos.push((t!("Versión"), t!("Preguntando").to_owned())),
        Some(Some(Ok(Some(v)))) => datos.push((
            t!("Versión"),
            v.fecha.map_or_else(
                || v.etiqueta.clone(),
                |f| tf!("{}, del {}", v.etiqueta, formato::fecha_publicada(f)),
            ),
        )),
        Some(Some(Ok(None))) => {
            datos.push((t!("Versión"), t!("Solo publica el código").to_owned()))
        }
        Some(Some(Err(e))) => datos.push((t!("Versión"), e.clone())),
    }
    if p.forja == SourceKind::HomebrewCasks && s.entorno.infra().solo_para_intel(&p.id) {
        let dicho = crate::aqui::de_intel(programas::visto::hay_rosetta());
        datos.push((t!("En tu Mac"), dicho.to_owned()));
    }
    // Antes de bajarlo: después ya se mira en la propia app.
    if let Some(pide) = s
        .entorno
        .infra()
        .del_cask(&p.id, |c| c.macos.clone())
        .flatten()
    {
        datos.push(("macOS", tf!("{pide} o posterior")));
    }
    datos.extend(p.licencia.clone().map(|x| (t!("Licencia"), x)));
    datos.extend(p.lenguaje.clone().map(|x| (t!("Lenguaje"), x)));
    datos.extend(
        p.actualizado
            .map(|f| (t!("Último cambio"), formato::fecha_publicada(f))),
    );
    if p.archivado {
        datos.push((t!("Estado"), t!("Su autor ya no lo mantiene").to_owned()));
    }
    datos
}

/// La versión de un proyecto, si ya se sabe.
fn version_de<'a>(s: &'a State, r: &Resultado) -> Option<&'a Version> {
    match s.versiones.get(&r.clave()) {
        Some(Some(Ok(v))) => v.as_ref(),
        _ => None,
    }
}

/// Instalar, bajar el programa o el código. Lo principal es lo que sirve en este Mac.
pub(super) fn botones_proyecto(s: &State, l: &Lienzo, r: &Resultado, p: &Proyecto) -> El {
    // Bajando, o ya bajado y es un programa: lo que toca es instalarlo o abrirlo. De su código se ofrece lo demás.
    if let Some(d) = s.descarga_de(r)
        && (!d.terminada() || programas::visto::es_programa(s, &d.id))
    {
        return boton_descargar(s, l, r);
    }
    let en_marcha = s.altas.get(&r.clave()).is_some_and(|a| a.fallo.is_none());
    let sabida = matches!(s.versiones.get(&r.clave()), Some(Some(_)));
    let modelo = version_de(s, r).and_then(|v| programas::de_modelo(s, p, v));
    let mac = match &modelo {
        Some(elegido) => elegido.archivos.first(),
        None if p.forja == SourceKind::HuggingFace => None,
        None => version_de(s, r).and_then(|v| abierto::para_este_mac(p, v)),
    };
    let boton = |nombre: String, que: Que, instalar: bool, destacado: bool| {
        let destino = r.clone();
        let clave = format!("bajar-{nombre}");
        let mut b = Button::new(crate::idioma::dicho(nombre))
            .control_size(rune_kit::ControlSize::Large)
            .disabled(en_marcha)
            .on_press(move |s: &mut State| programas::bajar(s, &destino, que.clone(), instalar));
        if destacado {
            b = b.skin(principal(&l.k, &l.tk));
        }
        b.build(&l.k).key(clave)
    };
    let mut pila = col().w_full().gap(8.0);
    if !sabida {
        return pila.child(
            row()
                .h(l.k.text_size(32.0))
                .gap(10.0)
                .items_center()
                .child(super::marea::olita(l))
                .child(dato(l, t!("Viendo su última versión"))),
        );
    }
    let con_codigo = abierto::tiene_codigo(p);
    if let Some(a) = mac {
        // Un modelo en `zip` no es un programa.
        let se_instala = p.forja != SourceKind::HuggingFace
            && undaload_engines::instalar::instalable(std::path::Path::new(&a.nombre));
        let puesta = programas::visto::instalada_de(s, p).filter(|_| se_instala);
        let nueva = puesta.is_none_or(|suya| {
            version_de(s, r)
                .is_some_and(|v| programas::visto::hay_otra(&v.etiqueta, suya.version.as_deref()))
        });
        if se_instala && nueva {
            let dicho = if puesta.is_some() {
                t!("Actualizar")
            } else {
                t!("Descargar e instalar")
            };
            pila = pila.child(boton(dicho.into(), Que::ParaMac, true, true).w_full());
        }
        if let Some(suya) = puesta {
            let ruta = suya.ruta.clone();
            let mut abrir = Button::new(t!("Abrir"))
                .control_size(rune_kit::ControlSize::Large)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    programas::visto::abrir_instalada(s, &ruta, tx);
                });
            if !nueva {
                abrir = abrir.skin(principal(&l.k, &l.tk));
            }
            let dicho = match &suya.version {
                Some(v) if nueva => tf!("En Aplicaciones tienes la {v}"),
                _ => t!("Ya está en Aplicaciones").to_owned(),
            };
            pila = pila
                .child(abrir.build(&l.k).key("abrir-puesta").w_full())
                .child(dato(l, dicho));
        }
        let descargar = if se_instala {
            t!("Solo descargar")
        } else {
            t!("Descargar")
        };
        let mut fila = row().w_full().gap(8.0).child(
            boton(descargar.into(), Que::ParaMac, false, !se_instala)
                .grow(1.0)
                .flex_basis(0.0),
        );
        if con_codigo {
            fila = fila.child(
                boton(t!("Código fuente").into(), Que::Codigo, false, false)
                    .grow(1.0)
                    .flex_basis(0.0),
            );
        }
        pila = pila.child(fila);
        let detalle = a.tamano.map_or_else(
            || a.nombre.clone(),
            |bytes| format!("{} · {}", a.nombre, formato::tamano(bytes)),
        );
        return match &modelo {
            Some(elegido) => pila.children(del_modelo(l, elegido)),
            None => pila
                .children((!se_instala).then(|| {
                    let falta = t!("Solo se descarga: al terminar, lo abres y lo instalas tú");
                    dato(l, falta).max_lines(0).key("que-falta")
                }))
                .child(dato(l, detalle)),
        };
    }
    if let Some(web) = programas::visto::solo_su_web(s, r) {
        let falta = t!("Ahora mismo no publica un instalador para Mac que se pueda comprobar");
        return pila
            .child(a_su_web(l, &web, true).w_full())
            .child(dato(l, falta).max_lines(0));
    }
    if !con_codigo {
        let aviso = if version_de(s, r).is_some() && p.forja == SourceKind::HuggingFace {
            t!("Tiene varios archivos: elige cuál descargar en la lista")
        } else {
            t!("Ahora mismo no hay nada que descargar")
        };
        return pila.child(dato(l, aviso).max_lines(0));
    }
    // Lo que se quiere es la aplicación, aunque sea la de Intel: el código va detrás.
    if let Some(intel) = version_de(s, r).and_then(|v| abierto::para_mac_intel(p, v)) {
        return pila
            .child(
                boton(
                    t!("Descargar para Mac con Intel").into(),
                    Que::Archivo(intel.clone()),
                    false,
                    true,
                )
                .w_full(),
            )
            .child(boton(t!("Código fuente").into(), Que::Codigo, false, false).w_full())
            .child(dato(l, crate::aqui::de_intel(programas::visto::hay_rosetta())).max_lines(0));
    }
    pila.child(
        boton(
            t!("Descargar el código fuente").into(),
            Que::Codigo,
            false,
            true,
        )
        .w_full(),
    )
    .child(
        dato(
            l,
            if p.archivado {
                t!("No publica un programa para Mac y ya no se mantiene")
            } else {
                t!("No publica un programa para Mac listo para usar")
            },
        )
        .max_lines(0),
    )
}

/// Qué se baja de un modelo, por qué ese y si cabe. Con las palabras de Explorar, que hace la misma cuenta.
fn del_modelo(l: &Lienzo, elegido: &Elegido) -> Vec<El> {
    let mut que = vec![if elegido.opcion.juntos {
        elegido.opcion.nombre.clone()
    } else {
        elegido.archivos[0].nombre.clone()
    }];
    if elegido.archivos.len() > 1 {
        que.push(tf!("{} archivos", elegido.archivos.len()));
    }
    que.extend(elegido.opcion.tamano().map(formato::tamano));
    let porque = elegido.porque.map(|x| {
        let porque = undaload_idioma::frase(x);
        dato(l, tf!("La que conviene en tu Mac. {}", porque)).max_lines(0)
    });
    let encaje = undaload_idioma::frase(elegido.encaje.frase());
    let cabe = match elegido.encaje {
        Encaje::Justo => Some(estado(l, &icons::ALERTA, encaje, l.tk.warn)),
        Encaje::No => Some(estado(l, &icons::QUITAR, encaje, l.tk.bad)),
        Encaje::Bien | Encaje::ConSuBase | Encaje::NoSeSabe => None,
    };
    // Al final va cuánto ocupa: con un nombre largo sigue debajo, y no se corta.
    let que = dato(l, que.join(" · ")).wrap_anywhere().max_lines(0);
    std::iter::once(que)
        .chain(porque)
        .chain(cabe)
        .chain(super::explorar::de_la_pareja(l, &elegido.opcion))
        .collect()
}

/// Los demás archivos de la versión, por si se quiere otro.
fn archivos_version(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    let version = version_de(s, r).filter(|v| !v.archivos.is_empty())?;
    // Los pequeños que acompañan a un modelo se bajan con él, y sueltos no sirven.
    let a_la_vista = || version.archivos.iter().filter(|a| a.git.is_none());
    let mut lista = col()
        .role("list")
        .label(t!("Archivos de la versión"))
        .w_full()
        .py(l.aire(10.0))
        .gap(2.0)
        .child(Titulo::from((t!("Archivos"), a_la_vista().count())).pieza(l));
    let p = r.proyecto.as_ref();
    let juntos = p
        .and_then(|p| programas::de_modelo(s, p, version))
        .map_or_else(Vec::new, |e| e.archivos);
    // Delante, lo que se bajaría.
    let suyo = |a: &&Adjunto| juntos.contains(a);
    let (delante, detras) = (a_la_vista().filter(suyo), a_la_vista().filter(|a| !suyo(a)));
    let modelo = p.is_some_and(|p| p.forja == SourceKind::HuggingFace);
    for a in delante.chain(detras).take(MAX_ADJUNTOS) {
        let (destino, que) = (r.clone(), Que::Archivo(a.clone()));
        let anadiendo = s
            .altas
            .get(&programas::clave_de_alta(r, &que))
            .is_some_and(|a| a.fallo.is_none());
        lista = lista.child(
            row()
                .key(format!("adjunto-{}", a.nombre))
                .role("listitem")
                .w_full()
                .min_h(l.k.text_size(32.0))
                .gap(8.0)
                .items_center()
                .child(
                    text(a.nombre.clone())
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[0])
                        .truncate_middle()
                        .min_w(0.0)
                        .grow(1.0),
                )
                .children((modelo && plan::es_pickle(&a.nombre)).then(|| {
                    let aviso = crate::idioma::dicho(t!("Está en un formato antiguo que puede ejecutar cosas al abrirse. Se mira por dentro antes de ponerlo en su sitio"));
                    rune::icon(&icons::ALERTA, 13.0)
                        .color(l.tk.warn)
                        .role("img")
                        .label(aviso.clone())
                        .help(aviso)
                }))
                .child(
                    dato(
                        l,
                        a.tamano
                            .map_or_else(|| t!("Tamaño no publicado").to_owned(), formato::tamano),
                    )
                    .shrink_by(0.0),
                )
                .child(
                    IconButton::new(if anadiendo {
                        &icons::vacio::DESCARGA
                    } else {
                        &icons::DESCARGA
                    })
                    .variant(IconButtonVariant::GhostMuted)
                    .dice(if anadiendo {
                        tf!("Añadiendo {}", a.nombre)
                    } else {
                        tf!("Descargar {}", a.nombre)
                    })
                    .disabled(anadiendo)
                    .on_press(move |s: &mut State| {
                        programas::bajar(s, &destino, que.clone(), false);
                    })
                    .build(&l.k),
                ),
        );
    }
    Some(lista)
}

/// Archivos de una versión que se enseñan como mucho.
const MAX_ADJUNTOS: usize = 40;

/// Lo que deja una ficha para lo que va a todo su ancho.
fn dentro_de_la_ficha(s: &State, l: &Lienzo, sola: bool) -> f32 {
    let al_lado = super::piezas::lo_que_quita_la_ficha(s, l);
    let ancho = if !sola && al_lado > 0.0 {
        al_lado - 1.0
    } else if l.ancho >= DOS_COLUMNAS {
        ancho_panel(s, l).min(SOLA)
    } else {
        ancho_panel(s, l)
    };
    ancho - 2.0 * margen(l)
}

/// Seguir la serie desde la ficha de uno de sus episodios. Lo que se hace con lo nuevo, a la vista y con lo puesto.
fn seguir(s: &State, l: &Lienzo, r: &Resultado, serie: &str, sola: bool) -> El {
    let seguida = runtime::sigue_serie(s, serie);
    let nombre = if seguida {
        tf!("Dejar de seguir «{serie}»")
    } else {
        tf!("Seguir «{serie}»")
    };
    let motivo = s.motivos_seguido.get(serie).copied().filter(|_| seguida);
    let ya_lo_dice = descargable_aqui(s, r) && crate::sitio::no_cabe_aqui(s, r).is_some();
    let salida = motivo
        .and_then(crate::motivo::Motivo::salida)
        // El botón principal ya es ese.
        .filter(|salida| !(ya_lo_dice && *salida == crate::motivo::Salida::HacerSitio));
    let frase = match motivo {
        Some(motivo) => motivo.frase(),
        None if seguida => reglas::lo_nuevo_de(s, serie).frase().to_owned(),
        None => t!("Te aviso cuando salgan episodios nuevos").to_owned(),
    };
    // Sin ir a Ajustes: allí está lo de todas, y lo que se diga de una manda.
    let que_hacer = seguida.then(|| {
        let nombres = LoNuevo::TODOS.map(LoNuevo::nombre);
        let suyo = reglas::lo_nuevo_de(s, serie);
        let de_esta = serie.to_owned();
        super::tira::elegir(
            l,
            t!("Con los episodios nuevos"),
            &nombres,
            None,
            LoNuevo::TODOS.iter().position(|q| *q == suyo),
            super::tira::Cabida::Todo(dentro_de_la_ficha(s, l, sola)),
            move |s: &mut State, i: usize, _: &mut Tx| {
                reglas::elegir_lo_nuevo(s, &de_esta, LoNuevo::TODOS[i]);
            },
        )
        .key("lo-nuevo-de-la-serie")
    });
    let (esta, de_su_regla, suya) = (serie.to_owned(), serie.to_owned(), serie.to_owned());
    col()
        .key("seguir-serie-ficha")
        .w_full()
        .gap(4.0)
        .items_center()
        .child(
            Button::new(crate::idioma::dicho(nombre))
                .icon(if seguida {
                    &icons::lleno::CAMPANA
                } else {
                    &icons::CAMPANA
                })
                .on_press(move |s: &mut State| runtime::alternar_serie(s, &esta))
                .build(&l.k)
                .key("seguir-serie")
                .w_full(),
        )
        .children(que_hacer)
        .child(dato(l, frase.clone()).max_lines(0))
        .children(seguida.then(|| {
            Button::new(t!("Calidad y carpeta…"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| reglas::de_una_serie(s, &de_su_regla))
                .build(&l.k)
                .label(t!("Elegir la calidad y la carpeta de esta serie"))
                .key("regla-de-la-serie")
        }))
        .children(salida.map(|salida| {
            Button::new(crate::idioma::dicho(salida.nombre()))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| salida.ir(s, &suya))
                .build(&l.k)
                .label(crate::idioma::dicho(format!(
                    "{}: {frase}",
                    salida.nombre()
                )))
                .key("salida-del-motivo")
        }))
}

/// ¿Tiene «Descargar», sin haberlo pedido ya?
fn descargable_aqui(s: &State, r: &Resultado) -> bool {
    r.descargable()
        && r.proyecto.is_none()
        && r.partida().is_none()
        && s.descarga_de(r).is_none()
        && s.altas.get(&r.clave()).is_none_or(|a| a.fallo.is_some())
}

/// Lo primero cuando no cabe es que quepa: al haber sitio se baja desde allí, sin volver a buscarlo.
fn boton_hacer_sitio(l: &Lienzo, r: &Resultado, libre: u64) -> El {
    let (este, otra) = (r.clone(), r.clone());
    col()
        .key("no-cabe-aqui")
        .w_full()
        .gap(6.0)
        .child(
            Button::new(t!("Hacer sitio"))
                .icon(&icons::DISCO)
                .control_size(rune_kit::ControlSize::Large)
                .skin(principal(&l.k, &l.tk))
                .on_press(move |s: &mut State| crate::sitio::hacer_para(s, &este))
                .build(&l.k)
                .label(t!("Hacer sitio en el disco para descargarla"))
                .key("hacer-sitio-para-esta")
                .w_full(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    dato(
                        l,
                        match libre {
                            0 => t!("No queda sitio").to_owned(),
                            _ => tf!("Hay sitio para {}", formato::tamano(libre)),
                        },
                    )
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(
                    Button::new(t!("Otra carpeta…"))
                        .variant(ButtonVariant::Ghost)
                        .control_size(rune_kit::ControlSize::Small)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            crate::sitio::en_otra_para(s, &otra, tx);
                        })
                        .build(&l.k)
                        .label(t!("Descargarla en otra carpeta"))
                        .key("en-otra-carpeta"),
                ),
        )
}

/// De lo que no se descarga desde aquí, su web. El grande y lleno es el de la ficha.
pub(super) fn a_su_web(l: &Lienzo, url: &str, de_la_ficha: bool) -> El {
    let mut boton = Button::new(t!("Abrir su web"))
        .icon(&icons::ABRIR)
        .on_press(abrir_web(url.to_owned()));
    if de_la_ficha {
        boton = boton
            .control_size(rune_kit::ControlSize::Large)
            .skin(principal(&l.k, &l.tk));
    }
    boton.build(&l.k).key("abrir-web")
}

fn boton_descargar(s: &State, l: &Lienzo, r: &Resultado) -> El {
    if descargable_aqui(s, r)
        && let Some(libre) = crate::sitio::no_cabe_aqui(s, r)
    {
        return boton_hacer_sitio(l, r, libre);
    }
    if let Some(d) = s.descarga_de(r) {
        return ya_en_descargas(s, l, &d);
    }
    if let Some(url) = r.web().filter(|_| !r.descargable()) {
        return a_su_web(l, url, true).w_full();
    }
    let alta = s.altas.get(&r.clave()).filter(|a| a.fallo.is_none());
    let en_marcha = alta.is_some();
    let destino = r.clone();
    let boton = Button::new(crate::idioma::dicho(if alta.is_some_and(|a| a.de_la_web) {
        t!("Preguntando al servidor…")
    } else if en_marcha {
        t!("Buscando quién lo comparte…")
    } else if r.descargable() {
        t!("Descargar")
    } else {
        t!("Sin enlace de descarga")
    }))
    .icon(if en_marcha || !r.descargable() {
        &icons::vacio::DESCARGA
    } else {
        &icons::DESCARGA
    })
    .control_size(rune_kit::ControlSize::Large)
    .skin(principal(&l.k, &l.tk))
    .disabled(en_marcha || !r.descargable())
    .on_press(move |s: &mut State| runtime::descargar(s, &destino))
    .build(&l.k)
    .key("descargar")
    .w_full();
    // Que se busque por Tor no quiere decir que se baje por él, y se dice antes de que lo pida.
    if s.preferencias.privada && r.entre_todos() {
        let dicho = t!(
            "Esto no puede ir por Tor: sale con tu conexión, y quienes lo comparten ven tu dirección"
        );
        return col()
            .w_full()
            .gap(8.0)
            .child(boton)
            .child(dato(l, dicho).max_lines(0).key("no-va-por-tor"));
    }
    // El botón de instalar sale aquí mismo cuando ya está: hasta entonces no se sabía.
    if !crate::aqui::se_instala_aqui(r) {
        return boton;
    }
    let dicho = t!("Al acabar se analiza y, si trae la app, la instalas desde aquí");
    col()
        .w_full()
        .gap(8.0)
        .child(boton)
        .child(dato(l, dicho).max_lines(0).key("como-se-instala"))
}

/// Ya se tiene: qué tal está, a lo ancho, y debajo lo que toca hacer con ella.
fn ya_en_descargas(s: &State, l: &Lienzo, d: &Fila) -> El {
    use crate::descarga::{self, Que};
    let (icono, tinte, texto) = descarga::en_breve(s, d);
    // Lo que está parado ya lo dice entero su situación, y lo terminado, su análisis.
    let en_breve = descarga::situacion(s, d) == descarga::Situacion::Bajando;
    let opciones = descarga::opciones(s, d);
    let toca = descarga::lo_que_toca(s, d, &opciones)
        // Pausar o continuar lo que baja se hace en Descargas: aquí se ha venido a por la obra.
        .filter(|que| !matches!(que, Que::Marcha | Que::Finder))
        .and_then(|que| descarga::ofrece(&opciones, que));
    let en_descargas = {
        let id = d.id.clone();
        Button::new(t!("Ver en Descargas"))
            .control_size(rune_kit::ControlSize::Large)
            .on_press(move |s: &mut State| {
                s.ir_a(Pantalla::Descargas);
                runtime::mirar(s, Some(id.clone()));
            })
            .build(&l.k)
            .key("ver-descargas")
            .w_full()
    };
    col()
        .key("ya-en-descargas")
        .w_full()
        .gap(12.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .children(en_breve.then(|| estado(l, icono, texto, descargas::color(l, tinte))))
                // Lo mismo, y con las mismas palabras, que su fila de Descargas. En columna: esta ficha es estrecha
                // aunque la ventana no lo sea.
                .child(descargas::situacion_en_columna(s, l, d)),
        )
        .children(toca.map(|o| {
            let (id, que) = (d.id.clone(), o.que);
            super::piezas::ver(o.nombre.trim_end_matches('…').to_owned())
                .control_size(rune_kit::ControlSize::Large)
                .skin(principal(&l.k, &l.tk))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::entregar::hacer(s, &id, que, tx);
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("{} «{}»", o.nombre, d.titulo())))
                .key("lo-que-toca")
                .w_full()
        }))
        .child(en_descargas)
}

/// Las otras copias de la misma obra, con esta la primera: se comparan por columnas y se cambia de una a otra
/// sin volver a la lista.
fn versiones(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    const VISIBLES: usize = 8;
    let otras = resultados::otras_copias(s, r);
    if otras.is_empty() {
        return None;
    }
    let cuantas = otras.len();
    // De unas fotos no hay nada que comparar: se elige por el nombre.
    let fotos = crate::agrupar::clave_de(r).starts_with(DE_FOTOS);
    let titulo = if fotos {
        t!("Las demás fotos")
    } else {
        t!("Otras versiones")
    };
    let mut filas = Vec::new();
    if !fotos {
        filas.push(cabecera_de_versiones(l));
        filas.push(version(l, r, None, false));
    }
    let otras = otras.iter().take(VISIBLES).enumerate();
    filas.extend(otras.map(|(i, otra)| version(l, otra, Some(i + 1), fotos)));
    if cuantas > VISIBLES {
        let demas = tf!("Y {} más en la lista", cuantas - VISIBLES);
        filas.push(dato(l, demas).py(10.0));
    }
    let motivo = resultados::motivo_de(s, r).map(|motivo| dato(l, motivo).max_lines(0).px(4.0));
    Some(bloque(l, (titulo, cuantas), filas).children(motivo))
}

/// Lo que miden las cifras de una versión.
const DE_TAMANO: f32 = 58.0;
const DE_GENTE: f32 = 56.0;

fn cabecera_de_versiones(l: &Lienzo) -> El {
    let menor = |que: &str| {
        text(que.to_owned())
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[2])
    };
    row()
        .w_full()
        .py(8.0)
        .gap(8.0)
        .a11y_hidden()
        .child(menor(t!("Versión")).grow(1.0).min_w(0.0))
        .child(
            menor(t!("Tamaño"))
                .align(Align::End)
                .w(l.k.text_size(DE_TAMANO)),
        )
        .child(
            menor(t!("Gente"))
                .align(Align::End)
                .w(l.k.text_size(DE_GENTE)),
        )
}

/// Una fila: cómo viene y de dónde; a la derecha, lo que se compara. Sin puesto, la que se está mirando.
fn version(l: &Lienzo, r: &Resultado, puesto: Option<usize>, por_nombre: bool) -> El {
    let nombre = formato::titulo(&r.hit.title);
    let mut como = obra::como_viene(r);
    como.extend(obra::extras(r));
    // De «Muy buena · 1080p» se compara lo último.
    let cortos: Vec<&str> = como
        .iter()
        .map(|c| c.rsplit(" · ").next().unwrap_or(c))
        .collect();
    let dicho = if por_nombre || cortos.is_empty() {
        nombre.clone()
    } else {
        cortos.join(" · ")
    };
    let mut debajo = r.hit.source.label().to_owned();
    if puesto.is_none() {
        debajo.insert_str(0, t!("Esta · "));
    }
    let tamano = r.hit.size.map_or_else(|| "—".to_owned(), formato::tamano);
    let cifra = |que: El, ancho: f32| {
        que.font(l.k.ty.ui)
            .font_features([(*b"tnum", 1)])
            .align(Align::End)
            .w(l.k.text_size(ancho))
    };
    let gente = r.hit.seeders.map(formato::cantidad);
    let todo = {
        let mut todo = como.clone();
        todo.extend(r.hit.size.map(formato::tamano));
        todo.extend(
            gente
                .as_ref()
                .map(|n| r.y_segun_quien(tf!("{n} lo comparten"))),
        );
        todo.push(r.hit.source.label().to_owned());
        todo.join(", ")
    };
    // Sin ancho propio: la que se pulsa se sale por los lados y sus columnas siguen en su sitio.
    let fila = row()
        .self_stretch()
        .min_h(l.fila(46.0))
        .py(4.0)
        .gap(8.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(dicho)
                        .font(if puesto.is_none() {
                            l.k.ty.ui_medium
                        } else {
                            l.k.ty.ui
                        })
                        .color(l.tk.tinta[0])
                        .truncate()
                        .help_when_truncated(nombre.clone()),
                )
                .child(dato(l, debajo)),
        )
        .child(cifra(text(tamano).color(l.tk.tinta[1]), DE_TAMANO))
        .child(
            row()
                .w(l.k.text_size(DE_GENTE))
                .gap(5.0)
                .items_center()
                .justify_end()
                .children(resultados::salud(l, r))
                .child(
                    text(gente.unwrap_or_else(|| "—".to_owned()))
                        .font(l.k.ty.ui)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[1]),
                ),
        );
    let Some(puesto) = puesto else {
        return fila
            .key("esta-version")
            .role("group")
            .label(crate::idioma::dicho(tf!(
                "La que estás mirando: {nombre}, {todo}"
            )));
    };
    let destino = r.clone();
    fila.key(format!("version-{}", r.clave()))
        .role("button")
        .label(crate::idioma::dicho(tf!(
            "Versión {puesto}: {nombre}, {todo}"
        )))
        .mx(-8.0)
        .px(8.0)
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State| s.abrir_ficha(&destino))
}

/// Los primeros archivos: basta para saber si es lo que se busca.
fn archivos(l: &Lienzo, r: &Resultado) -> El {
    const VISIBLES: usize = 12;
    let mut lista = col()
        .w_full()
        .py(l.aire(10.0))
        .gap(8.0)
        .child(Titulo::from((t!("Archivos"), r.archivos.len())).pieza(l));
    for archivo in r.archivos.iter().take(VISIBLES) {
        lista = lista.child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(
                    text(al_derecho(&archivo.nombre))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .min_w(0.0)
                        .grow(1.0),
                )
                .child(dato(
                    l,
                    archivo.tamano.map(formato::tamano).unwrap_or_default(),
                )),
        );
    }
    if r.archivos.len() > VISIBLES {
        lista = lista.child(dato(l, tf!("y {} más", r.archivos.len() - VISIBLES)));
    }
    lista
}

/// Los archivos del torrent, pedidos solo al pulsar en la ficha.
fn archivos_torrent(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    if r.hit.magnet.is_none() && r.hit.torrent_url.is_none() && r.hit.infohash.is_none() {
        return None;
    }
    let clave = r.clave();
    let previa = s
        .previa_torrent
        .as_ref()
        .filter(|(de, _)| de == &clave)
        .map(|(_, previa)| previa);
    let abrir = r.clone();
    let ver_archivos = move |s: &mut State| crate::nombrar::pedir_previa(s, &abrir);
    let cuerpo = match previa {
        Some(PreviaTorrent::Pidiendo) => row()
            .key("archivos-torrent-pidiendo")
            .role("status")
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Pidiendo la lista de archivos"))),
        Some(PreviaTorrent::Lista(torrent)) => {
            let archivos = if torrent.contenido.is_empty() {
                col().child(dato(l, t!("El torrent no dice qué archivos trae")))
            } else {
                let alto = l.k.text_size(34.0);
                let clave_de_fila = clave.clone();
                let lienzo = l.clone();
                col()
                    .key("lista-de-archivos-del-torrent")
                    .role("list")
                    .label(t!("Archivos que trae"))
                    .w_full()
                    .max_h(320.0)
                    .scroll(ScrollSpec::default())
                    .virtual_rows(
                        torrent.contenido.len(),
                        alto,
                        move |_: &State, i| format!("archivo-torrent-{clave_de_fila}-{i}").into(),
                        move |s: &State, i| {
                            let Some((_, PreviaTorrent::Lista(torrent))) =
                                s.previa_torrent.as_ref().filter(|(de, _)| de == &clave)
                            else {
                                return el();
                            };
                            let Some((_, ruta)) = torrent.contenido.get(i) else {
                                return el();
                            };
                            let tamano = torrent.tamanos.get(i).copied().unwrap_or_default();
                            row()
                                .key(format!("archivo-torrent-{i}"))
                                .role("listitem")
                                .w_full()
                                .h(alto)
                                .gap(12.0)
                                .items_center()
                                .child(
                                    text(al_derecho(&ruta.to_string_lossy()))
                                        .font(lienzo.k.ty.text_small)
                                        .color(lienzo.tk.tinta[0])
                                        .truncate_middle()
                                        .min_w(0.0)
                                        .grow(1.0),
                                )
                                .child(dato(&lienzo, formato::tamano(tamano)))
                        },
                    )
            };
            col()
                .key("archivos-del-torrent")
                .w_full()
                .py(l.aire(10.0))
                .gap(4.0)
                .child(Titulo::from((t!("Archivos que trae"), torrent.archivos)).pieza(l))
                .child(archivos)
        }
        Some(PreviaTorrent::NoDisponibleEnTor) => col()
            .key("archivos-torrent-no-disponibles-en-tor")
            .w_full()
            .gap(6.0)
            .child(
                dato(
                    l,
                    t!("La fuente no da el .torrent, y con Tor no se pregunta a quienes lo comparten: no se sabe qué archivos trae."),
                )
                .max_lines(0),
            )
            .child(
                Button::new(t!("Volver a pedirla"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(ver_archivos)
                    .build(&l.k)
                    .key("volver-a-pedir-archivos-torrent-en-tor"),
            ),
        Some(PreviaTorrent::Fallo) => col()
            .key("archivos-torrent-fallo")
            .w_full()
            .gap(6.0)
            .child(
                dato(
                    l,
                    t!("No llegó la lista de archivos. Puedes seguir y descargar el torrent."),
                )
                .max_lines(0),
            )
            .child(
                Button::new(t!("Volver a pedirla"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(ver_archivos)
                    .build(&l.k)
                    .key("volver-a-pedir-archivos-torrent"),
            ),
        // Sin fondo: su texto sigue el margen de las filas.
        None => row()
            .key("archivos-torrent-sin-pedir")
            .mx(-12.0)
            .py(4.0)
            .child(
                Button::new(t!("Ver los archivos que trae"))
                    .icon(&icons::LISTA)
                    .variant(ButtonVariant::Ghost)
                    .on_press(ver_archivos)
                    .build(&l.k)
                    .key("ver-archivos-torrent"),
            ),
    };
    Some(cuerpo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_sources::adaptadores::{bases, cubre};

    #[test]
    fn toda_fuente_se_puede_consultar_desde_algun_filtro() {
        for fuente in crate::consultor::FUENTES {
            if bases(fuente).is_some() {
                assert!(
                    CATEGORIAS.iter().any(|(c, _)| cubre(fuente, *c)),
                    "{fuente:?}"
                );
            }
        }
    }
}
