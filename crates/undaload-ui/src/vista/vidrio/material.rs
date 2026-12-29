//! De qué está hecho el vidrio: cuánto fondo deja pasar, cuánto se tiñe y cuánta luz lleva el
//! filo, según lo esmerilado que se pida y el tamaño de la pieza.
//!
//! Adaptado de `lib/gfx/src/glass.rs` de Tern, © 2026 Stencil Labs, Inc., licencia MIT
//! (`licencias/tern.txt`), que a su vez ajusta sus curvas a medidas de iOS 27. Son nuestros los
//! límites de lectura y la cobertura.

/// Desviación del desenfoque ancho, en puntos.
pub(super) const SIGMA: f32 = 15.5;
/// Lo que se lee más allá de la pieza para desenfocar sin costura en el borde, en puntos.
pub(super) const ALREDEDOR: f32 = 40.0;
/// Presencia con la que una pieza ya tapa del todo lo que tiene detrás. Va casi al final de la salida:
/// mientras se lee lo que lleva la pieza, no se lee lo de debajo.
pub const CUBRE: f32 = 0.1;
/// Presencia con la que entra: el primer fotograma ya está esmerilado.
pub const ENTRA: f32 = 0.32;

/// Mezcla con el tinte, en claro y en oscuro, a esmerilado 0, ½ y 1.
const MEZCLA_CLARO: [f32; 3] = [0.325, 0.5, 0.733];
const MEZCLA_OSCURO: [f32; 3] = [0.2875, 0.3985, 0.737];
/// Detalle nítido que conserva la cara, a esmerilado 0, ½ y 1.
const DETALLE: [f32; 3] = [0.78, 0.275, 0.0];
/// Detalle de un solo lado: bajo vidrio claro se pierde lo oscuro, y al revés.
const DE_LADO: f32 = 0.22;
const MEDIOS_OSCURO: f32 = 0.396;
const COLOR_OSCURO: [f32; 2] = [2.161, -0.665];
const COLOR_CLARO: f32 = 1.94;
/// Luz del filo en oscuro; en claro es 1. Con más, parece una raya dibujada.
const FILO_OSCURO: f32 = 0.85;
/// Pasado el esmerilado entero, cuánto fondo sigue pasando por cada unidad más.
const HONDO: f32 = 0.125;

/// Lo que se le pide a una pieza.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vidrio {
    /// De 0, casi transparente, a 1, esmerilado entero.
    pub escarcha: f32,
    /// Cuánto tapa el tinte respecto a lo normal, de 0 a 1.
    pub cuerpo: f32,
    pub oscuro: bool,
    /// Color hacia el que se tiñe, en sRGB.
    pub tinte: [f32; 3],
    /// Luminancia máxima y mínima bajo el texto.
    pub lectura: [f32; 2],
    /// Lo más claro y lo más oscuro que puede asomar del escritorio, en sRGB.
    pub escritorio: [f32; 2],
}

/// Las constantes del sombreador para una pieza concreta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cara {
    pub tono: [f32; 4],
    pub tinte: [f32; 4],
    pub filo: [f32; 4],
    pub cobertura: f32,
}

impl Vidrio {
    /// La cara de una pieza cuyo lado corto mide `corto` puntos, con esquinas de `radio` puntos y
    /// presente en `presencia`, de 0 a 1.
    pub(super) fn cara(&self, corto: f32, radio: f32, presencia: f32) -> Cara {
        // Primero tapa y después toma cuerpo: la lente y la luz llegan cuando ya no se lee nada.
        let cobertura = suave(0.0, CUBRE, presencia);
        let formado = suave(ENTRA * 0.8, 1.0, presencia);
        let grueso = suave(64.0, 160.0, corto);
        let hondura = self.escarcha.clamp(0.0, 1.0) * (1.0 + grueso);
        let t = hondura.min(1.0);
        // Peso del ajuste a medio esmerilado, que tiene términos que los extremos no llevan.
        let medio = 1.0 - (t - 0.5).abs() * 2.0;
        let tramo = |[a, b, c]: [f32; 3]| {
            if t <= 0.5 {
                entre(a, b, t * 2.0)
            } else {
                entre(b, c, t * 2.0 - 1.0)
            }
        };
        let (mezcla, lado, medios, g0, g1) = if self.oscuro {
            let [g0, g1] = COLOR_OSCURO;
            (tramo(MEZCLA_OSCURO), -DE_LADO, MEDIOS_OSCURO, g0, g1)
        } else {
            (tramo(MEZCLA_CLARO), DE_LADO, 0.0, COLOR_CLARO, 0.0)
        };
        let mezcla = (1.0 - (1.0 - mezcla) * HONDO.powf(hondura - t)) * self.cuerpo;
        let [r, g, b] = self.tinte;
        Cara {
            tono: [
                tramo(DETALLE) * formado,
                lado * medio * formado,
                mezcla,
                medios * medio,
            ],
            tinte: [r, g, b, entre(1.0, g0, medio)],
            filo: [
                g1 * medio,
                (0.6 * radio).max(0.0),
                formado * if self.oscuro { FILO_OSCURO } else { 1.0 },
                formado,
            ],
            cobertura,
        }
    }
}

fn entre(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Escalón suave de `a` a `b`.
fn suave(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vidrio(escarcha: f32, oscuro: bool) -> Vidrio {
        Vidrio {
            escarcha,
            cuerpo: 1.0,
            oscuro,
            tinte: [0.2; 3],
            lectura: [1.0, 0.0],
            escritorio: [1.0, 0.0],
        }
    }

    #[test]
    fn cuanto_mayor_la_pieza_mas_esmerilada() {
        for oscuro in [true, false] {
            let v = vidrio(0.5, oscuro);
            let [chica, mediana, grande] = [48.0, 112.0, 200.0].map(|c| v.cara(c, 12.0, 1.0));
            assert!(chica.tono[0] > mediana.tono[0] && mediana.tono[0] > grande.tono[0]);
            assert!(chica.tono[2] < mediana.tono[2] && mediana.tono[2] < grande.tono[2]);
            assert_eq!(
                grande,
                vidrio(1.0, oscuro).cara(48.0, 12.0, 1.0),
                "una pieza grande a medias equivale a una pequeña entera"
            );
            let pasa = |v: Vidrio| 1.0 - v.cara(200.0, 12.0, 1.0).tono[2];
            let mas = pasa(vidrio(1.0, oscuro)) / pasa(v);
            assert!((mas - HONDO).abs() < 1e-3, "pasado el límite sigue: {mas}");
        }
    }

    #[test]
    fn tapa_antes_de_formarse_y_al_irse_se_deshace() {
        let v = vidrio(0.5, true);
        let principio = v.cara(300.0, 22.0, CUBRE);
        assert_eq!(principio.cobertura, 1.0, "nada nítido por debajo");
        assert!(principio.filo[3] < 0.1, "la lente aún no ha llegado");
        assert!(principio.tono[0] < 0.05, "sin detalle que se lea");
        let final_ = v.cara(300.0, 22.0, 1.0);
        assert_eq!((final_.cobertura, final_.filo[3]), (1.0, 1.0));
        assert_eq!(v.cara(300.0, 22.0, 0.0).cobertura, 0.0);
    }
}
