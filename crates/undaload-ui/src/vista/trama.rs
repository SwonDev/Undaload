//! Los iconos de 32 a 48 puntos: silueta de línea y, dentro, el agua en puntos. Lo que sube puede decir
//! algo: en una descarga es lo que lleva.
//!
//! La silueta es un SVG y el hueco del agua sale de los mismos trazos (`design/icons/fuente`), así que los
//! dos casan a cualquier tamaño. Quietos no piden ni un fotograma; al señalarlos, una ola los recorre.

use std::sync::LazyLock;

use rune::{Color, El, Icon, Live, Pixels, ShaderSpec, Tx, el, icon};

use super::Lienzo;
use super::portadas::semilla;
use super::tinta::{Ajustes, con_tinta};
use crate::icons::{grande, por_venir};
use crate::state::State;

pub(crate) static TRAMA: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("trama.wgsl")));

/// El hueco de cada uno, y a qué altura queda cada punto. Lo dibuja `scripts/icono.py`.
static AGUA: LazyLock<Pixels> = LazyLock::new(|| {
    let lamina = rune::image::png_rgba8(include_bytes!("../../../../assets/iconos-agua.png"))
        .expect("la lámina es un PNG");
    let (ancho, alto) = lamina.dimensions();
    Pixels::from_rgba(ancho, alto, lamina.into_raw())
});

const COLUMNAS: usize = 5;

/// Lado de una celda, en puntos: enteros también sin Retina.
const CELDA: f32 = 2.0;

/// Los que hay, en el orden de la lámina.
const LAMINA: [&Icon; 34] = [
    &grande::LUPA,
    &por_venir::ASISTENTE_GRANDE,
    &grande::DESCARGA,
    &por_venir::FUENTE_GRANDE,
    &grande::CARPETA,
    &por_venir::BIBLIOTECA_GRANDE,
    &grande::PELICULA,
    &grande::ANIME,
    &grande::MUSICA,
    &grande::JUEGO,
    &grande::LIBRO,
    &grande::COMIC,
    &grande::IMAGEN,
    &grande::PROGRAMA,
    &grande::MODELO,
    &grande::DOCUMENTO,
    &grande::OTROS,
    &grande::ADULTOS,
    &por_venir::FAVORITO_GRANDE,
    &por_venir::COLECCION_GRANDE,
    &por_venir::PAPELERA_GRANDE,
    &grande::SALUD,
    &grande::ALERTA,
    &grande::GOTA,
    &grande::PORTATIL,
    &grande::RED,
    &grande::PRIVADA,
    &grande::AJUSTES,
    &grande::IMAN,
    &grande::BIRRETE,
    &grande::VIDEO,
    &grande::TELE,
    &grande::RECURSO,
    &grande::MOVIL,
];

/// La flecha de Descargas al empezar una: baja a su cubeta y rebota un poco. Lo cuenta el motor, no una
/// pulsación, y lo que no viene de una pulsación Rune lo pone de golpe: por eso lleva su propio reloj.
pub struct Caida {
    pub(crate) sitio: Live<[f32; 2]>,
    pub(crate) tinta: Live<f32>,
    /// Las que había en marcha la última vez; al abrir la app no se sabe.
    activas: Option<usize>,
    lleva: f32,
    antes: Option<f64>,
}

impl Default for Caida {
    fn default() -> Self {
        Self {
            sitio: Live::new([0.0; 2]),
            tinta: Live::new(1.0),
            activas: None,
            lleva: Self::DURA,
            antes: None,
        }
    }
}

impl Caida {
    /// Segundos que tarda, y desde cuántos puntos más arriba.
    const DURA: f32 = 0.6;
    const DESDE: f32 = 9.0;

    /// Avanza hasta `ahora`; con `calma` no cae. Devuelve si hace falta otro fotograma.
    #[must_use]
    pub fn avanzar(&mut self, ahora: f64, activas: usize, visible: bool, calma: bool) -> bool {
        if self
            .activas
            .replace(activas)
            .is_some_and(|antes| activas > antes)
        {
            self.lleva = 0.0;
            self.antes = None;
        }
        if self.lleva >= Self::DURA {
            return false;
        }
        let dt = self
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        self.lleva += dt;
        if calma || !visible || self.lleva >= Self::DURA {
            self.lleva = Self::DURA;
            self.sitio.set([0.0; 2]);
            self.tinta.set(1.0);
            return false;
        }
        let t = self.lleva;
        self.sitio
            .set([0.0, -Self::DESDE * (-8.0 * t).exp() * (7.0 * t).cos()]);
        self.tinta.set((t / 0.12).min(1.0));
        true
    }
}

/// De qué color es el agua.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Agua {
    /// Las tintas de la marea: lo que va bien.
    Marea,
    /// De uno solo: parada, o con algo que decir.
    De(Color),
}

/// El icono, con agua hasta `nivel` (de 0 a 1). `de` lo distingue de los demás que haya a la vista.
pub(crate) fn tramado(
    s: &State,
    l: &Lienzo,
    icono: &'static Icon,
    lado: f32,
    tinta: Color,
    (nivel, agua): (f32, Agua),
    de: &str,
) -> El {
    let semilla = semilla(de);
    let ola = s.tramas.va_por(semilla).then(|| s.tramas.avance());
    dibujo(l, icono, lado, tinta, (nivel, agua), ola).on_hover_change(
        move |s: &mut State, dentro: bool, _: &mut Tx| {
            if dentro {
                s.tramas.empezar(semilla);
            }
        },
    )
}

/// El mismo sin ola que lo recorra, para el navegador, que no tiene el estado de la app.
pub(crate) fn tramado_quieto(
    l: &Lienzo,
    icono: &'static Icon,
    lado: f32,
    tinta: Color,
    agua: (f32, Agua),
) -> El {
    dibujo(l, icono, lado, tinta, agua, None)
}

fn dibujo(
    l: &Lienzo,
    icono: &'static Icon,
    lado: f32,
    tinta: Color,
    (nivel, agua): (f32, Agua),
    ola: Option<&Live<f32>>,
) -> El {
    let puesto = LAMINA.iter().position(|i| std::ptr::eq(*i, icono));
    let ajustes = Ajustes::new()
        .f32(CELDA)
        .f32(puesto.unwrap_or_default() as f32)
        .f32(nivel.clamp(0.0, 1.0));
    let ajustes = match ola {
        Some(avance) => ajustes.live_f32(avance),
        None => ajustes.f32(1.0),
    };
    let tintas = match agua {
        Agua::Marea => l.tk.marea,
        Agua::De(color) => [color; 4],
    };
    let ajustes = tintas
        .iter()
        .fold(ajustes, |a, tinta: &Color| a.color(*tinta))
        .vec2([COLUMNAS as f32, LAMINA.len().div_ceil(COLUMNAS) as f32])
        .f32(if l.tk.dark { 0.30 } else { 0.0 });
    el().key("tramado")
        .size(lado, lado)
        .a11y_hidden()
        .child(con_tinta(
            el().key("agua").absolute(0.0, 0.0).size(lado, lado),
            &TRAMA,
            ajustes,
            Some(&AGUA),
        ))
        .child(icon(icono, lado).color(tinta))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_lamina_va_en_el_mismo_orden() {
        let dibujada = include_str!("../../../../design/icons/fuente/agua.svg");
        let en_ella: Vec<String> = dibujada
            .split("<path id=\"")
            .skip(1)
            .filter_map(|resto| Some(format!("{}-grande", resto.split('"').next()?)))
            .collect();
        let aqui: Vec<&str> = LAMINA.iter().map(|i| i.name).collect();
        assert_eq!(en_ella, aqui);
    }

    #[test]
    fn la_ola_recorre_solo_el_que_se_senala_y_con_calma_no_sale() {
        let mut s = State::default();
        s.tramas.empezar(semilla("una"));
        assert!(s.tramas.va_por(semilla("una")) && !s.tramas.va_por(semilla("otra")));
        assert!(s.tramas.avanzar(1.0, true, false));
        assert!(
            !s.tramas.avanzar(1.1, true, true),
            "se pide calma a medio pasar"
        );
        assert_eq!(s.tramas.avance().get(), 1.0);
    }

    #[test]
    fn la_flecha_cae_al_empezar_una_y_no_al_abrir_ni_al_acabar() {
        let mut c = Caida::default();
        let mut ahora = 0.0;
        let mut pasar = |c: &mut Caida, activas, calma| {
            ahora += 1.0 / 60.0;
            c.avanzar(ahora, activas, true, calma)
        };
        assert!(!pasar(&mut c, 3, false), "al abrir ya estaban");
        assert!(pasar(&mut c, 4, false));
        assert!(c.sitio.get()[1] < -8.0 && c.tinta.get() < 0.1);
        let fotogramas = (0..100).take_while(|_| pasar(&mut c, 4, false)).count();
        assert!((30..40).contains(&fotogramas), "{fotogramas}");
        assert_eq!((c.sitio.get(), c.tinta.get()), ([0.0; 2], 1.0));
        assert!(!pasar(&mut c, 2, false), "acabar no es caer");
        assert!(!pasar(&mut c, 3, true), "con «Reducir movimiento», nada");
        assert_eq!((c.sitio.get(), c.tinta.get()), ([0.0; 2], 1.0));
    }
}
