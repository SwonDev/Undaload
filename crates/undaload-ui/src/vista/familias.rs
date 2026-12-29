//! Las fuentes por familias: qué clase de cosas da cada una, cuántas han contestado y con cuánto. Lo que
//! pide algo va aparte, en `fuentes.rs`: aquí está lo que va bien, junto y en poco sitio.

use crate::idioma::text;
use rune::{Color, El, FocusGroupAxis, TextStyle, Tx, col, el, row};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Switch};
use undaload_sources::SourceKind;

use super::Lienzo;
use super::piezas::dato;
use super::trama::{Agua, tramado};
use crate::consultor::FUENTES;
use crate::formato;
use crate::icons::{self, grande};
use crate::menus::{self, Sobre};
use crate::state::{Respuesta, State};

/// Clase de sitio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Familia {
    DeTodo,
    Cine,
    Anime,
    Juegos,
    Modelos,
    Libros,
    Programas,
    Ciencia,
    Web,
    Material,
    Android,
    Adultos,
}

impl Familia {
    const TODAS: [Self; 12] = [
        Self::DeTodo,
        Self::Cine,
        Self::Juegos,
        Self::Web,
        Self::Libros,
        Self::Programas,
        Self::Modelos,
        Self::Anime,
        Self::Ciencia,
        Self::Material,
        Self::Android,
        Self::Adultos,
    ];

    pub(super) fn de(kind: SourceKind) -> Self {
        use SourceKind as F;
        match kind {
            F::Torznab | F::Propio | F::Ed2k => Self::DeTodo,

            F::ItchIo
            | F::HomebrewHub
            | F::MsxDev
            | F::Mame
            | F::Aventuras
            | F::Tiendas
            | F::Modrinth => Self::Juegos,

            F::Openface | F::HuggingFace | F::Civitai => Self::Modelos,

            F::Gutenberg
            | F::OpenLibrary
            | F::Wikisource
            | F::PepperCarrot
            | F::LibriVox
            | F::Gallica
            | F::Kiwix
            | F::FreeProgrammingBooks
            | F::FreeTechBooks
            | F::MitOcw
            | F::OpenStax => Self::Libros,

            F::GitHub
            | F::GitLab
            | F::Homebrew
            | F::HomebrewCasks
            | F::LinuxTracker
            | F::FossTorrents
            | F::Sistemas => Self::Programas,

            F::InternetArchive
            | F::DatosGob
            | F::WorldBank
            | F::Nasa
            | F::AcademicTorrents
            | F::Zenodo
            | F::OpenAlex
            | F::OpenAire
            | F::EuropePmc => Self::Ciencia,
            F::PeerTube | F::WikimediaCommons | F::Incompetech => Self::Web,

            F::AmbientCg
            | F::PolyHaven
            | F::Smithsonian
            | F::Mutopia
            | F::Met
            | F::OpenGameArt
            | F::LoopLoop
            | F::Kenney
            | F::Imslp
            | F::GoogleFonts
            | F::Openclipart
            | F::Geofabrik => Self::Material,

            F::Fdroid | F::IzzyOnDroid => Self::Android,
        }
    }

    fn nombre(self) -> &'static str {
        match self {
            Self::DeTodo => t!("De todo"),
            Self::Cine => t!("Cine y series"),
            Self::Anime => t!("Anime"),
            Self::Juegos => t!("Juegos"),
            Self::Modelos => t!("Modelos de IA"),
            Self::Libros => t!("Libros"),
            Self::Programas => t!("Programas"),
            Self::Ciencia => t!("Archivos y ciencia"),
            Self::Web => t!("Vídeo y música en la web"),
            Self::Material => t!("Material para crear"),
            Self::Android => t!("Android"),
            Self::Adultos => t!("Adultos"),
        }
    }

    fn icono(self) -> &'static rune::Icon {
        match self {
            Self::DeTodo => &grande::IMAN,
            Self::Cine => &grande::PELICULA,
            Self::Anime => &grande::ANIME,
            Self::Juegos => &grande::JUEGO,
            Self::Modelos => &grande::MODELO,
            Self::Libros => &grande::LIBRO,
            Self::Programas => &grande::PROGRAMA,
            Self::Ciencia => &grande::BIRRETE,
            Self::Web => &grande::VIDEO,
            Self::Material => &grande::RECURSO,
            Self::Android => &grande::MOVIL,
            Self::Adultos => &grande::ADULTOS,
        }
    }
}

/// Las de siempre, en el orden en que se enseñan.
pub(super) fn en_orden() -> impl Iterator<Item = (Familia, SourceKind)> {
    Familia::TODAS.into_iter().flat_map(|familia| {
        FUENTES
            .into_iter()
            .filter(move |k| Familia::de(*k) == familia)
            .map(move |k| (familia, k))
    })
}

/// Una fuente en la malla o en su familia.
pub(super) struct Una {
    pub kind: SourceKind,
    pub respuesta: Option<Respuesta>,
    /// Pide algo: sale arriba con su frase, y aquí solo cuenta.
    pub aparte: bool,
    /// La ha apagado la persona: no se le pregunta.
    pub apagada: bool,
    /// Lo que se explica al dejar el puntero encima.
    pub ayuda: String,
    /// Si está rota, qué le pasa.
    pub rota: Option<String>,
}

impl Una {
    fn contesta_rota(&self) -> bool {
        self.rota.is_some() && matches!(self.respuesta, Some(Respuesta::Lista(_)))
    }

    /// Cuál es y, si no va, qué le pasa: un punto hueco no dice de quién es.
    fn quien(&self) -> String {
        let nombre = self.kind.label();
        if self.apagada {
            return tf!("{nombre}: apagada");
        }
        match (&self.rota, &self.respuesta) {
            (Some(rota), _) => format!("{nombre}. {rota}"),
            (None, Some(Respuesta::Fallo(_))) => tf!("{nombre}: no ha respondido"),
            _ => nombre.to_owned(),
        }
    }
}

/// La cifra grande y, a su lado, un punto por fuente: de un vistazo se ve cuántas faltan.
pub(super) fn resumen(s: &State, l: &Lienzo, todas: &[(Familia, Una)]) -> El {
    let (cifra, nombre, pie) = match &s.busqueda {
        Some(b) => (
            // Una rota contesta, pero no lo que se le pide: contarla sería decir que funciona.
            b.contestadas()
                .saturating_sub(todas.iter().filter(|(_, una)| una.contesta_rota()).count()),
            tf!("de {} han respondido", b.preguntadas()),
            tf!("a «{}»", b.texto),
        ),
        None => (
            todas
                .iter()
                .filter(|(_, una)| !una.aparte && !una.apagada)
                .count(),
            t!("fuentes preparadas").to_owned(),
            t!("Al buscar se pregunta a todas a la vez").to_owned(),
        ),
    };
    let cifras = row()
        .gap(12.0)
        .items_center()
        .min_w(0.0)
        .child(
            text(cifra.to_string())
                .font(TextStyle::new(l.k.text_size(34.0), 350.0))
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[0]),
        )
        .child(
            col()
                .min_w(0.0)
                .grow(1.0)
                .child(
                    text(nombre)
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap(),
                )
                .child(dato(l, pie).max_lines(0)),
        );
    let caja = el()
        .key("resumen-de-fuentes")
        .w_full()
        .radius(l.tk.r_card)
        .gradient(l.tk.fill[2], l.tk.fill[0])
        .border_gradient(1.0, l.tk.filo()[0], l.tk.filo()[1])
        .px(20.0)
        .py(18.0);
    // Con el lateral puesto y la ventana justa, los puntos se montarían en la frase.
    let sitio = super::piezas::ancho_panel(s, l) - 2.0 * (super::piezas::margen(l) + 20.0);
    let junto = l.k.text_size(250.0) + 24.0 + ancho_de_la_malla(todas.len());
    caja.child(if sitio < junto {
        // En su propio renglón, las columnas que quepan: las demás fuentes hacen más filas.
        let caben = ((sitio + ENTRE_PUNTOS) / (PUNTO + ENTRE_PUNTOS)).floor();
        let filas = todas.len().div_ceil((caben as usize).max(1)).max(FILAS);
        col()
            .w_full()
            .gap(14.0)
            .child(cifras.w_full())
            .child(malla(l, todas, filas))
    } else {
        row()
            .w_full()
            .gap(24.0)
            .items_center()
            .child(cifras.grow(1.0))
            .child(malla(l, todas, FILAS))
    })
}

const PUNTO: f32 = 9.0;
const ENTRE_PUNTOS: f32 = 5.0;
/// Las que hay mientras caben a lo ancho.
const FILAS: usize = 4;

fn ancho_de_la_malla(fuentes: usize) -> f32 {
    fuentes.div_ceil(FILAS) as f32 * (PUNTO + ENTRE_PUNTOS) - ENTRE_PUNTOS
}

/// Un punto por fuente, en columnas: lleno con su tinta si trae algo, tenue si no traía nada y hueco si falla.
fn malla(l: &Lienzo, todas: &[(Familia, Una)], filas: usize) -> El {
    let columnas = todas.len().div_ceil(filas).max(1);
    let tinta = |i: usize| {
        let sitio = (i / filas) as f32 / (columnas.max(2) - 1) as f32 * 3.0;
        let base = (sitio as usize).min(2);
        l.tk.puntos[base].mix(l.tk.puntos[base + 1], sitio - base as f32)
    };
    let punto = |(i, (_, una)): (usize, &(Familia, Una))| {
        let punto = el()
            .size(PUNTO, PUNTO)
            .radius(PUNTO / 2.0)
            .help(crate::idioma::dicho(una.quien()));
        match &una.respuesta {
            // Hueco y sin color: no es un fallo.
            None if una.apagada => punto.border(1.0, l.tk.tinta[2]),
            _ if una.contesta_rota() => punto.border(1.5, l.tk.bad),
            // Hueco: entre los llenos, un rojo más no se distinguiría del coral.
            Some(Respuesta::Fallo(_)) => punto.border(1.5, l.tk.bad),
            // La que contesta está entre las que se cuentan al lado, aunque además pida algo.
            Some(Respuesta::Lista(0)) => punto.fill(tinta(i).alpha(0.35)),
            Some(Respuesta::Lista(_)) => punto.fill(tinta(i)),
            _ if una.aparte => punto.border(1.5, l.tk.warn),
            Some(Respuesta::Esperando) => punto.fill(l.tk.fill[3]),
            // Aún no se ha buscado nada: están todas listas.
            None if una.ayuda.is_empty() => punto.fill(tinta(i)),
            None => punto.fill(l.tk.fill[2]),
        }
    };
    let puntos: Vec<El> = todas.iter().enumerate().map(punto).collect();
    let mut puntos = puntos.into_iter().peekable();
    let mut malla = row()
        .key("malla-de-fuentes")
        .gap(ENTRE_PUNTOS)
        .a11y_hidden();
    while puntos.peek().is_some() {
        malla = malla.child(
            col()
                .gap(ENTRE_PUNTOS)
                .children(puntos.by_ref().take(filas)),
        );
    }
    malla
}

/// Las familias, repartidas en las columnas que quepan. Cada una va a la que esté más corta.
pub(super) fn repartidas(s: &State, l: &Lienzo, ancho: f32, todas: &[(Familia, Una)]) -> El {
    const HUECO: f32 = 36.0;
    let columnas = ((ancho + HUECO) / l.k.text_size(268.0))
        .floor()
        .clamp(1.0, 4.0) as usize;
    let mut repartidas: Vec<(f32, Vec<El>)> = (0..columnas).map(|_| (0.0, Vec::new())).collect();
    for familia in Familia::TODAS {
        let suyas: Vec<&Una> = todas
            .iter()
            .filter(|(f, _)| *f == familia)
            .map(|(_, una)| una)
            .collect();
        if suyas.is_empty() {
            continue;
        }
        let alto = 78.0 + suyas.iter().filter(|u| !u.aparte).count() as f32 * l.fila(28.0);
        let corta = repartidas
            .iter_mut()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .expect("hay al menos una columna");
        corta.0 += alto;
        corta.1.push(una_familia(s, l, familia, &suyas));
    }
    row()
        .key("familias")
        .w_full()
        .gap(HUECO)
        .items_start()
        .children(
            repartidas
                .into_iter()
                .enumerate()
                .map(|(i, (_, familias))| {
                    col()
                        .key(format!("columna-{i}"))
                        .grow(1.0)
                        .flex_basis(0.0)
                        .min_w(0.0)
                        .gap(l.aire(26.0))
                        .children(familias)
                }),
        )
}

fn una_familia(s: &State, l: &Lienzo, familia: Familia, suyas: &[&Una]) -> El {
    let preguntadas = suyas.iter().filter(|u| u.respuesta.is_some()).count();
    let contestadas = suyas
        .iter()
        .filter(|u| matches!(u.respuesta, Some(Respuesta::Lista(_))))
        .count();
    let hallados: usize = suyas
        .iter()
        .filter_map(|u| match u.respuesta {
            Some(Respuesta::Lista(n)) => Some(n),
            _ => None,
        })
        .sum();
    let encendidas = suyas.iter().filter(|u| !u.apagada).count();
    let (dicho, nivel) = match (&s.busqueda, preguntadas) {
        (_, 0) if encendidas == 0 => (
            if suyas.len() == 1 {
                t!("Apagada").to_owned()
            } else {
                t!("Todas apagadas").to_owned()
            },
            0.0,
        ),
        (None, _) if encendidas < suyas.len() => {
            (tf!("{encendidas} de {} preparadas", suyas.len()), 1.0)
        }
        (None, _) if suyas.len() == 1 => (t!("Preparada").to_owned(), 1.0),
        (None, _) => (tf!("{} preparadas", suyas.len()), 1.0),
        (Some(_), 0) => (t!("No trata esta categoría").to_owned(), 0.0),
        (Some(_), n) => (
            if contestadas < n {
                tf!("{contestadas} de {n} · {}", resultados(hallados))
            } else {
                resultados(hallados)
            },
            contestadas as f32 / n as f32,
        ),
    };
    let cabecera = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .pb(6.0)
        .child(tramado(
            s,
            l,
            familia.icono(),
            32.0,
            l.tk.tinta[usize::from(nivel == 0.0)],
            (nivel, Agua::Marea),
            familia.nombre(),
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(familia.nombre())
                        .role("heading")
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(dato(l, dicho).font_features([(*b"tnum", 1)])),
        )
        .key(format!("cabecera-{}", familia.nombre()))
        .hover_group()
        .child(de_la_familia(l, familia, suyas, encendidas));
    col()
        .key(format!("familia-{}", familia.nombre()))
        .w_full()
        .child(cabecera)
        .child(
            // Una sola parada del tabulador: son decenas, y dentro se va con las flechas.
            col()
                .key("webs-de-la-familia")
                .w_full()
                .focus_group()
                .focus_group_axis(FocusGroupAxis::Vertical)
                .focus_group_memory(true)
                .focus_group_wrap(false)
                .children(suyas.iter().filter(|u| !u.aparte).map(|u| una(l, u))),
        )
}

/// Se busca o no se busca. Con todo encendido, que es lo de siempre, solo sale al señalar la línea o al llegar con el teclado.
fn interruptor(
    l: &Lienzo,
    clave: String,
    linea: String,
    nombre: &str,
    encendida: bool,
    al_cambiar: impl Fn(&mut State) + 'static,
) -> El {
    let suyo = Switch::new(encendida)
        .flat()
        .track_on_color(l.tk.accent_fill)
        .on_toggle(al_cambiar)
        .build(&l.k)
        // Se pulsa en los 24 puntos de los demás, y ocupa y se ve como antes.
        .min_h(super::piezas::DIANA)
        .label(crate::idioma::dicho(tf!("Buscar en {nombre}")))
        .my(super::piezas::SOBRA)
        .key(clave);
    if encendida {
        suyo.group_opacity(0.0, 1.0).group_focus_within(linea)
    } else {
        suyo
    }
}

/// Toda la familia de una vez.
fn de_la_familia(l: &Lienzo, familia: Familia, suyas: &[&Una], encendidas: usize) -> El {
    let cuales: Vec<SourceKind> = suyas.iter().map(|u| u.kind).collect();
    let todas = encendidas == suyas.len();
    interruptor(
        l,
        format!("encender-familia-{}", familia.nombre()),
        format!("cabecera-{}", familia.nombre()),
        undaload_idioma::texto(familia.nombre()),
        todas,
        move |s: &mut State| crate::fuentes_de_serie::encender(s, &cuales, !todas),
    )
}

fn resultados(n: usize) -> String {
    match n {
        0 => t!("Sin resultados").to_owned(),
        1 => t!("1 resultado").to_owned(),
        n => tf!("{} resultados", formato::cantidad(n as u64)),
    }
}

/// Cómo se llama, dicho en el idioma de la app.
fn entero_de(kind: SourceKind) -> String {
    undaload_idioma::frase(kind.label()).to_string()
}

/// Nombre y, si se le ha preguntado, con cuántos ha contestado.
fn una(l: &Lienzo, u: &Una) -> El {
    let nombre = u.kind.label();
    let (dicho, valor, tinta): (String, Option<String>, Color) = match &u.respuesta {
        Some(Respuesta::Lista(n)) => (
            resultados(*n),
            Some(formato::cantidad(*n as u64)),
            l.tk.tinta[if *n == 0 { 2 } else { 0 }],
        ),
        Some(Respuesta::Esperando) => (
            t!("Preguntando").to_owned(),
            Some("…".to_owned()),
            l.tk.tinta[2],
        ),
        Some(Respuesta::Fallo(motivo)) => (motivo.clone(), None, l.tk.tinta[2]),
        None => (u.ayuda.clone(), None, l.tk.tinta[2]),
    };
    let apagada = u.apagada;
    let kind = u.kind;
    let entero = undaload_idioma::frase(nombre);
    let (corto, detalle) = match entero.split_once(" · ") {
        Some((corto, detalle)) => (corto.to_owned(), Some(detalle.to_owned())),
        None => (entero.to_string(), None),
    };
    let letrero = |dicho: String| {
        text(crate::idioma::dicho(dicho))
            .font(l.k.ty.ui)
            .color(l.tk.tinta[if apagada { 2 } else { 1 }])
            .truncate()
    };
    let fila = row()
        .key(format!("fuente-{nombre}"))
        .on_secondary_press(menus::al_pulsar(Sobre::Fuente(u.kind)))
        .role("img")
        .label(crate::idioma::dicho(if dicho.is_empty() {
            nombre.to_owned()
        } else {
            // Cada cosa por su cuenta: el nombre lleva dentro su propio punto.
            let (nombre, dicho) = (
                undaload_idioma::frase(nombre),
                undaload_idioma::frase(&dicho),
            );
            format!("{nombre}: {dicho}")
        }))
        .w_full()
        .h(l.fila(28.0))
        .gap(12.0)
        .items_center()
        .hover_group()
        .child(
            // Lo que hay en ella, si cabe entero; si no, pasa al renglón de debajo, que no se ve, y se lee al señalarla.
            row()
                .key("como-se-llama")
                .grow(1.0)
                .min_w(0.0)
                .h(l.k.ty.ui.line_height)
                .flex_wrap()
                .clip_rounded(0.0)
                .help(crate::idioma::dicho(nombre))
                .child(letrero(corto).max_w_full())
                .children(detalle.map(|que| letrero(format!(" · {que}")))),
        )
        .children(crate::consultor::web_de_fuente(u.kind).map(|web| {
            IconButton::new(&icons::MUNDO)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label(crate::idioma::dicho(tf!("Abrir la web de {nombre}")))
                .help(t!("Abrir su web"))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::navegador::puente::abrir_web(s, &web, tx);
                })
                .build(&l.k)
                .mx(super::piezas::SOBRA)
                .my(super::piezas::SOBRA)
                .key("abrir-su-web")
                .group_opacity(0.0, 1.0)
                .group_focus_within(format!("fuente-{nombre}"))
        }))
        .child(interruptor(
            l,
            format!("encender-{}", kind.id()),
            format!("fuente-{nombre}"),
            &entero_de(kind),
            !apagada,
            move |s: &mut State| crate::fuentes_de_serie::alternar(s, kind),
        ))
        .children(valor.map(|v| {
            text(v)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(tinta)
        }));
    if u.ayuda.is_empty() {
        fila
    } else {
        fila.help(crate::idioma::dicho(u.ayuda.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_fuente_sale_una_vez() {
        let todas: Vec<SourceKind> = en_orden().map(|(_, k)| k).collect();
        assert_eq!(todas.len(), FUENTES.len());
        for k in FUENTES {
            assert_eq!(todas.iter().filter(|t| **t == k).count(), 1, "{k:?}");
        }
    }
}
