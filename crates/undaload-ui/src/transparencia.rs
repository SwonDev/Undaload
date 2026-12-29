//! Cuánto se ve a través de la ventana y cómo se sigue leyendo encima.
//!
//! La ventana son tres capas: el escritorio, que macOS desenfoca y al que se le frena la luz
//! ([`Reparto::material`]); el tinte de la ventana, con algo de luz propia, y el del panel. macOS y Rune mezclan en sRGB,
//! así que aquí también se cuenta en sRGB.
//!
//! El margen de luz del escritorio está acotado, y por eso se sabe de antemano el peor fondo
//! posible bajo cada texto. Con él, [`legible`] mueve cada tinta lo justo para que se lea.

use rune::{Color, MaterialParams};

/// Contraste mínimo del texto (WCAG AA), con algo de holgura para el redondeo a 8 bits.
pub const MINIMO: f32 = 4.6;
/// Nivel de serie.
pub const DE_SERIE: f32 = 0.7;

/// Los nombres de los niveles, de menos a más.
pub fn nombre(nivel: f32) -> &'static str {
    match nivel {
        n if n < 0.125 => t!("Sutil"),
        n if n < 0.375 => t!("Suave"),
        n if n < 0.625 => t!("Media"),
        n if n < 0.875 => t!("Alta"),
        _ => t!("Muy transparente"),
    }
}

/// Cuánto pone cada capa, para un nivel de 0 (sutil) a 1 (muy transparente).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reparto {
    /// Opacidad del tinte de la ventana y del panel.
    pub ventana: f32,
    pub panel: f32,
    /// Luz propia de la ventana, arriba del todo: con un fondo negro sigue pareciendo vidrio.
    pub brillo: f32,
    /// Desenfoque del escritorio, en puntos.
    pub desenfoque: f32,
    pub saturacion: f32,
    pub ganancia: f32,
    pub alzado: f32,
    /// Hasta dónde puede llegar el blanco, en oscuro.
    pub tope: Option<f32>,
}

impl Reparto {
    /// El reparto de un nivel. Con la ventana inactiva todo se esmerila y se aparta.
    pub fn de(oscuro: bool, nivel: f32, activa: bool) -> Self {
        let n = nivel.clamp(0.0, 1.0);
        let entre = |a: f32, b: f32| a + (b - a) * n;
        // De no ver más que el tono a reconocer las formas: cada paso se nota lo mismo.
        let desenfoque = 60.0 * (7.0_f32 / 60.0).powf(n);
        let r = if oscuro {
            Self {
                ventana: entre(0.50, 0.05),
                panel: entre(0.56, 0.18),
                brillo: 0.05,
                desenfoque,
                saturacion: entre(1.4, 0.9),
                ganancia: entre(1.0, 1.5),
                alzado: entre(0.05, 0.07),
                tope: Some(entre(0.33, 0.345)),
            }
        } else {
            // En claro basta con subir el suelo: así las diferencias entre sombras no se aplastan y
            // un fondo oscuro da un vidrio limpio y no un gris sucio.
            let suelo = entre(0.84, 0.68);
            Self {
                ventana: entre(0.50, 0.05),
                panel: entre(0.56, 0.18),
                brillo: 0.35,
                desenfoque,
                saturacion: entre(1.8, 2.6),
                ganancia: 1.0 - suelo,
                alzado: suelo,
                tope: None,
            }
        };
        if activa {
            return r;
        }
        Self {
            ventana: r.ventana + (1.0 - r.ventana) * 0.22,
            panel: r.panel + (1.0 - r.panel) * 0.12,
            desenfoque: (r.desenfoque * 2.0).clamp(36.0, 72.0),
            saturacion: 1.0 + (r.saturacion - 1.0) * 0.4,
            ..r
        }
    }

    /// El tratamiento que macOS da al escritorio. En oscuro se frenan las luces y se respetan las
    /// sombras; en claro se sube todo sin perder las diferencias. Así un terminal se ve como un terminal y una hoja en blanco no
    /// se come el texto.
    pub fn material(&self) -> MaterialParams {
        MaterialParams {
            blur: Some(self.desenfoque),
            saturation: Some(self.saturacion),
            brightness: Some(self.ganancia),
            lift: Some(self.alzado),
            // Rune pasa a macOS el complementario de lo que se le da.
            highlights: self.tope.map(|t| 1.0 - t),
            ..MaterialParams::default()
        }
    }

    /// Cómo llega un color del escritorio, en sRGB: la misma cuenta que hacen los filtros de macOS,
    /// comprobada contra ellos (`scripts/filtros_macos.swift`).
    pub fn escritorio(&self, color: [f32; 3]) -> [f32; 3] {
        let y = brillo(color);
        let c = color.map(|c| self.ganancia * (y + self.saturacion * (c - y)) + self.alzado);
        self.tope
            .map_or(c, |t| comprimir(c, t))
            .map(|c| c.clamp(0.0, 1.0))
    }

    /// Lo más claro y lo más oscuro que puede asomar, como grises.
    pub fn margen(&self) -> [f32; 2] {
        let gris = |v: f32| self.escritorio([v; 3])[0];
        [gris(1.0), gris(0.0)]
    }
}

fn brillo([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// El filtro `compressLuminance` de macOS: lo oscuro queda casi igual y el blanco baja a `tope`.
fn comprimir(c: [f32; 3], tope: f32) -> [f32; 3] {
    let freno = 1.0 + (1.0 / tope - 1.0) * brillo(c);
    c.map(|v| v / freno)
}

/// Las esquinas del cubo de color: entre ellas está cualquier escritorio.
pub const ESQUINAS: [[f32; 3]; 8] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [1.0, 1.0, 0.0],
    [1.0, 0.0, 1.0],
    [0.0, 1.0, 1.0],
    [1.0, 1.0, 1.0],
];

/// Un color en sRGB; `Color` guarda la luz lineal.
pub fn en_srgb(c: Color) -> [f32; 3] {
    [c.r, c.g, c.b].map(|v| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    })
}

fn en_lineal(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Luminancia relativa de un color en sRGB.
pub fn luz(c: [f32; 3]) -> f32 {
    let [r, g, b] = c.map(en_lineal);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// `arriba`, con su opacidad, sobre un fondo opaco; todo en sRGB, como mezclan Rune y macOS.
pub fn sobre(arriba: Color, abajo: [f32; 3]) -> [f32; 3] {
    let c = en_srgb(arriba);
    std::array::from_fn(|i| c[i] * arriba.a + abajo[i] * (1.0 - arriba.a))
}

/// Contraste WCAG de una tinta opaca con un fondo.
pub fn contraste(tinta: Color, fondo: [f32; 3]) -> f32 {
    let (a, b) = (luz(en_srgb(tinta)), luz(fondo));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Lo peor que puede haber bajo un texto: el fondo más claro y el más oscuro.
#[derive(Clone, Copy, Debug)]
pub struct Peor {
    claro: [f32; 3],
    oscuro: [f32; 3],
}

impl Peor {
    /// De entre varios fondos.
    pub fn de(fondos: impl IntoIterator<Item = [f32; 3]>) -> Self {
        let mut peor = Self {
            claro: [0.0; 3],
            oscuro: [1.0; 3],
        };
        for f in fondos {
            if luz(f) > luz(peor.claro) {
                peor.claro = f;
            }
            if luz(f) < luz(peor.oscuro) {
                peor.oscuro = f;
            }
        }
        peor
    }

    /// El peor contraste de una tinta.
    pub fn contraste(&self, tinta: Color) -> f32 {
        contraste(tinta, self.claro).min(contraste(tinta, self.oscuro))
    }
}

/// `tinta`, acercada al blanco o al negro lo justo para llegar a `minimo` sobre lo peor que puede
/// tener debajo. La que ya se lee no cambia.
pub fn legible(tinta: Color, peor: &Peor, minimo: f32, oscuro: bool) -> Color {
    if peor.contraste(tinta) >= minimo {
        return tinta;
    }
    let extremo = if oscuro { Color::WHITE } else { Color::BLACK };
    let [de, a] = [tinta, extremo].map(en_srgb);
    let en = |t: f32| {
        let c: [f32; 3] = std::array::from_fn(|i| en_lineal(de[i] + (a[i] - de[i]) * t));
        Color {
            r: c[0],
            g: c[1],
            b: c[2],
            a: tinta.a,
        }
    };
    let (mut corto, mut llega) = (0.0_f32, 1.0_f32);
    for _ in 0..12 {
        let t = (corto + llega) * 0.5;
        if peor.contraste(en(t)) >= minimo {
            llega = t;
        } else {
            corto = t;
        }
    }
    en(llega)
}

/// Luminancia máxima que puede haber bajo `tinta`, si es clara, o mínima, si es oscura.
pub fn limite(tinta: Color, minimo: f32, oscuro: bool) -> f32 {
    let l = luz(en_srgb(tinta)) + 0.05;
    if oscuro {
        (l / minimo - 0.05).max(0.0)
    } else {
        (l * minimo - 0.05).min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que asoma de un gris del escritorio en la ventana y en el panel, sin contar los tintes.
    fn asoma(r: Reparto, gris: f32) -> [f32; 2] {
        let v = r.escritorio([gris; 3])[0] * (1.0 - r.ventana);
        [v, v * (1.0 - r.panel)]
    }

    #[test]
    fn mas_nivel_es_mas_escritorio_y_menos_desenfoque() {
        for oscuro in [true, false] {
            let margen = |r: Reparto| asoma(r, 1.0)[1] - asoma(r, 0.0)[1];
            let niveles = [0.0, 0.25, 0.5, 0.75, 1.0].map(|n| Reparto::de(oscuro, n, true));
            for par in niveles.windows(2) {
                assert!(margen(par[1]) > margen(par[0]), "oscuro {oscuro}");
                assert!(par[1].desenfoque < par[0].desenfoque);
            }
            for r in niveles {
                assert!(
                    r.desenfoque >= 7.0,
                    "un texto normal de detrás no se puede leer"
                );
            }
            let quieta = Reparto::de(oscuro, DE_SERIE, false);
            let activa = Reparto::de(oscuro, DE_SERIE, true);
            assert!(quieta.desenfoque > activa.desenfoque && margen(quieta) < margen(activa));
        }
    }

    #[test]
    fn al_maximo_se_reconocen_las_formas_del_fondo() {
        // El negro y el marrón de un fondo de escritorio oscuro de verdad.
        let formas = |r: Reparto| asoma(r, 0.42)[1] - asoma(r, 0.065)[1];
        for (oscuro, minimo) in [(true, 0.12), (false, 0.08)] {
            let [poco, mucho] = [0.0, 1.0].map(|n| formas(Reparto::de(oscuro, n, true)));
            assert!(mucho > minimo, "oscuro {oscuro}: {mucho:.3}");
            assert!(
                mucho > poco * 3.0,
                "oscuro {oscuro}: {poco:.3} a {mucho:.3}"
            );
        }
    }

    #[test]
    fn un_fondo_oscuro_normal_se_ve_y_no_acaba_en_negro() {
        // Un terminal (#1e1e1e) y un escritorio gris. Antes: brillo 0,50 bajo un tinte al 0,62.
        let r = Reparto::de(true, DE_SERIE, true);
        for gris in [0.12, 0.35] {
            let antes = gris * 0.50 * 0.38;
            let [ventana, panel] = asoma(r, gris);
            assert!(
                ventana > antes * 2.5,
                "{gris}: {ventana:.3} y antes {antes:.3}"
            );
            assert!(panel > antes * 0.5 * 2.5, "{gris}: panel {panel:.3}");
        }
    }

    /// Medido con los filtros de verdad, sin ventana, por `scripts/filtros_macos.swift`.
    #[test]
    fn la_cuenta_es_la_de_macos() {
        let r = Reparto {
            saturacion: 1.6,
            ganancia: 1.15,
            alzado: 0.04,
            tope: Some(0.42),
            ..Reparto::de(true, 0.5, true)
        };
        let claro = Reparto {
            saturacion: 2.3,
            ganancia: 0.3,
            alzado: 0.7,
            ..Reparto::de(false, 0.5, true)
        };
        for (r, entra, sale) in [
            (r, [0, 0, 0], [10, 10, 10]),
            (r, [255, 255, 255], [115, 115, 115]),
            (r, [0, 255, 0], [0, 161, 0]),
            (r, [200, 60, 40], [198, 37, 14]),
            (r, [20, 60, 120], [6, 59, 137]),
            (claro, [0, 0, 0], [179, 179, 179]),
            (claro, [30, 30, 30], [188, 188, 188]),
            (claro, [0, 0, 255], [171, 171, 255]),
            (claro, [200, 60, 40], [255, 186, 172]),
            (claro, [20, 60, 120], [171, 198, 240]),
        ] {
            let c = r.escritorio(entra.map(|v| v as f32 / 255.0));
            for (a, b) in c.map(|v| v * 255.0).into_iter().zip(sale) {
                assert!(
                    (a - b as f32).abs() <= 1.0,
                    "{entra:?}: {c:?} y mide {sale:?}"
                );
            }
        }
    }

    #[test]
    fn una_tinta_que_ya_se_lee_no_se_toca() {
        let peor = Peor::de([[0.05; 3], [0.1; 3]]);
        let clara = Color::srgb_u8(0xe9, 0xf0, 0xef);
        assert_eq!(legible(clara, &peor, MINIMO, true), clara);
        let floja = Color::srgb_u8(0x50, 0x5c, 0x5e);
        let c = peor.contraste(legible(floja, &peor, MINIMO, true));
        assert!((MINIMO..MINIMO + 0.1).contains(&c), "{c}");
    }
}
