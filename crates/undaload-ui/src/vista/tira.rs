//! Elegir una de unas pocas, todas a la vista. Van en una tira y, si con esa letra y en ese idioma no caben enteras en
//! su sitio, sueltas, con las que no quepan en el renglón de abajo: cortadas serían «Si… 1… 2…» y no se sabría cuál es
//! cuál. Todas las de la app se hacen aquí; una prueba lo mira en todas las escenas.

use crate::idioma::text;
use rune::{El, TextStyle, Tx, row};
use rune_kit::SegmentedControl;
use rune_kit::headless::{Segmented, SegmentedItem};

use super::Lienzo;
use super::biblioteca::ficha_pulsable;
use crate::state::State;

/// Lo que cabe para la tira, en puntos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Cabida {
    /// Lo ocupa entero.
    Todo(f32),
    /// Mide lo que necesita, sin pasar de ahí.
    Hasta(f32),
}

impl Cabida {
    pub(crate) fn ancho(self) -> f32 {
        let (Self::Todo(ancho) | Self::Hasta(ancho)) = self;
        ancho
    }
}

/// `entera` dice cómo se lee en alto una que en otro sitio se llama igual, o que se escribe corta.
pub(crate) fn elegir(
    l: &Lienzo,
    nombre: &str,
    opciones: &[&str],
    entera: Option<(usize, &str)>,
    puesta: Option<usize>,
    sitio: Cabida,
    elegir: impl Fn(&mut State, usize, &mut Tx) + Clone + 'static,
) -> El {
    let ancho = sitio.ancho();
    let caben = SegmentedControl::new(opciones, puesta).width(Some(ancho));
    if !caben.labels_fit(&l.k) {
        let fichas = sueltas(l, nombre, opciones, entera, puesta, elegir);
        return match sitio {
            Cabida::Todo(_) => fichas.w_full(),
            Cabida::Hasta(_) => fichas.max_w(ancho),
        };
    }
    let mando = mando(l, opciones, entera, puesta);
    let mando = match sitio {
        Cabida::Hasta(_) if caben_iguales(l, opciones, ancho) => mando.fit(),
        // Todas iguales no caben, pero cada una con lo suyo sí.
        Cabida::Todo(_) | Cabida::Hasta(_) => mando.width(Some(ancho)),
    };
    mando
        .label(crate::idioma::dicho(nombre))
        .on_pick(elegir)
        .build(&l.k)
}

/// La tira, sin ancho todavía. La de `entera` se queda sin letrero para llamarse como dice su ayuda, igual que suelta. Lo que
/// se lee en ella va de icono y con su medida: detrás del letrero, el mando no la cuenta, las hace todas iguales y corta la
/// más larga.
pub(super) fn mando(
    l: &Lienzo,
    opciones: &[&str],
    entera: Option<(usize, &str)>,
    puesta: Option<usize>,
) -> SegmentedControl {
    let Some((suya, dicha)) = entera else {
        return SegmentedControl::new(opciones, puesta);
    };
    let mut letreros = opciones.to_vec();
    let corta = std::mem::take(&mut letreros[suya]);
    let letra = TextStyle {
        line_height: l.k.text_size(13.0),
        ..l.k.ty.ui
    };
    let [viva, quieta] = [l.tk.tinta[0], l.tk.tinta[1]];
    let se_lee = text(corta.to_owned()).font(letra);
    let se_lee = if puesta == Some(suya) {
        se_lee.color(viva)
    } else {
        se_lee.color(quieta).group_color(viva)
    };
    SegmentedControl::new(&letreros, puesta)
        .help(suya, dicha)
        .icon_el(suya, se_lee)
        .icon_size(rune::text::measure(corta, &[], letra, None).0)
}

/// ¿Caben todas midiendo lo que la más larga?
pub(crate) fn caben_iguales(l: &Lienzo, opciones: &[&str], ancho: f32) -> bool {
    let mut kit = (*l.k).clone();
    kit.segments_fit_labels = false;
    SegmentedControl::new(opciones, None)
        .width(Some(ancho))
        .labels_fit(&kit)
}

/// Las mismas, sueltas y enteras.
fn sueltas(
    l: &Lienzo,
    nombre: &str,
    opciones: &[&str],
    entera: Option<(usize, &str)>,
    puesta: Option<usize>,
    elegir: impl Fn(&mut State, usize, &mut Tx) + Clone + 'static,
) -> El {
    // Con las claves de la tira y sus flechas: al crecer la letra se pasa de una a otra sin perder el foco.
    let fichas = opciones.iter().enumerate().map(|(i, que)| {
        let dicha = match entera {
            Some((cual, dicha)) if cual == i => dicha,
            _ => *que,
        };
        let clave = format!("segment{i}");
        let ficha = ficha_pulsable(l, que, puesta == Some(i)).key(clave.clone());
        let elegir = elegir.clone();
        SegmentedItem::new(clave, crate::idioma::dicho(dicha.to_owned()))
            .visual(ficha)
            // En cada una, y no en el grupo: él busca la siguiente por su clave, que se repite en otros ajustes.
            .on_select_tx(move |s: &mut State, tx: &mut Tx| elegir(s, i, tx))
    });
    Segmented::new("")
        .label(crate::idioma::dicho(nombre))
        .selected_opt(puesta)
        .container(row().gap(6.0).flex_wrap())
        .items(fichas)
        .build()
}
