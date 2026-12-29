//! Cómo cabe un vídeo HDR en la pantalla que hay: lo que llega hasta el blanco de la interfaz queda igual
//! mientras se pueda, y lo de encima se recoge con suavidad en el margen que deja la pantalla.
//!
//! Es la curva de la recomendación UIT-R BT.2390 (§5.4.1). Las luces van en veces el blanco de la
//! interfaz, que en un vídeo son 203 nits (BT.2408). La tarjeta gráfica hace la misma cuenta en `luz.metal`.

/// Nits del blanco de un documento, de unos subtítulos o de la interfaz.
pub(crate) const BLANCO: f32 = 203.0;

/// Lo que brilla como mucho un vídeo que no lo dice.
const PICO_SUPUESTO: f32 = 1000.0;
/// Entre qué valores se cree a lo que dice un archivo. PQ no llega a más.
const PICOS: std::ops::RangeInclusive<f32> = 250.0..=10_000.0;

/// Nits de lo más brillante, con lo que dice el archivo: su contenido y, si no, la pantalla en la que se hizo.
pub(crate) fn pico(contenido: Option<f64>, pantalla: Option<f64>) -> f32 {
    [contenido, pantalla]
        .into_iter()
        .flatten()
        .map(|n| n as f32)
        .find(|n| PICOS.contains(n))
        .unwrap_or(PICO_SUPUESTO)
}

/// Lo que se acepta de un pico que llega de fuera.
pub(crate) fn creible(pico: f32) -> f32 {
    if pico.is_finite() {
        pico.clamp(*PICOS.start(), *PICOS.end())
    } else {
        PICO_SUPUESTO
    }
}

const M1: f32 = 0.159_301_76;
const M2: f32 = 78.843_75;
const C1: f32 = 0.835_937_5;
const C2: f32 = 18.851_563;
const C3: f32 = 18.687_5;

fn a_pq(luz: f32) -> f32 {
    let y = (luz * BLANCO / 10_000.0).clamp(0.0, 1.0).powf(M1);
    ((C1 + C2 * y) / (1.0 + C3 * y)).powf(M2)
}

fn de_pq(senal: f32) -> f32 {
    let p = senal.clamp(0.0, 1.0).powf(1.0 / M2);
    ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1) * 10_000.0 / BLANCO
}

/// A cuánto se enseña una luz. `pico` es la mayor del vídeo y `margen`, la mayor que da la pantalla.
pub(crate) fn recoger(luz: f32, pico: f32, margen: f32) -> f32 {
    let luz = luz.max(0.0);
    if pico <= margen {
        return luz.min(margen);
    }
    let (origen, destino) = (a_pq(pico), a_pq(margen));
    let (e, tope) = ((a_pq(luz) / origen).min(1.0), destino / origen);
    let codo = (1.5 * tope - 0.5).max(0.0);
    let sale = if e <= codo {
        e
    } else {
        let t = (e - codo) / (1.0 - codo);
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * codo
            + (t3 - 2.0 * t2 + t) * (1.0 - codo)
            + (3.0 * t2 - 2.0 * t3) * tope
    };
    de_pq(sale * origen).min(margen)
}

/// De los colores de un vídeo HDR (BT.2020) a los de la interfaz (sRGB), en luz. Lo que en sRGB no existe sale
/// por debajo de cero.
pub(crate) fn a_la_interfaz([r, g, b]: [f32; 3]) -> [f32; 3] {
    [
        1.660_491 * r - 0.587_641_1 * g - 0.072_849_86 * b,
        -0.124_550_48 * r + 1.132_899_9 * g - 0.008_349_422 * b,
        -0.018_150_764 * r - 0.100_578_9 * g + 1.118_729_7 * b,
    ]
}

/// Un color de un vídeo HDR como se ve en una pantalla sin margen, de 0 a 255.
pub(crate) fn sin_margen(color: [f32; 3], pico: f32) -> [u8; 3] {
    let mayor = color[0].max(color[1]).max(color[2]);
    if mayor <= 0.0 {
        return [0; 3];
    }
    let parte = recoger(mayor, pico, 1.0) / mayor;
    a_la_interfaz(color.map(|c| c.max(0.0) * parte)).map(|v| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_cabe_no_se_toca_y_lo_que_no_se_recoge_sin_quemarse() {
        let pico = 1000.0 / BLANCO;
        // Con margen de sobra, cada luz es la suya.
        for luz in [0.0, 0.05, 1.0, 3.0, pico] {
            assert_eq!(recoger(luz, pico, 16.0), luz);
        }
        for margen in [1.0, 1.5, 2.0, 4.0] {
            let sale: Vec<f32> = (0..=100)
                .map(|n| recoger(pico * n as f32 / 100.0, pico, margen))
                .collect();
            assert!(sale.windows(2).all(|p| p[1] >= p[0]), "{margen}: {sale:?}");
            assert!(
                sale.windows(11).all(|p| p[10] > p[0]),
                "en lo más claro se sigue distinguiendo: {margen}: {sale:?}"
            );
            assert!((sale[100] - margen).abs() < 0.01, "el pico, al tope");
            assert!(recoger(pico * 3.0, pico, margen) <= margen);
            // Las sombras y la piel no se mueven.
            assert!((recoger(0.2, pico, margen) - 0.2).abs() < 0.002);
        }
        // Con el doble de margen, el blanco de los subtítulos ya es el de la interfaz.
        assert!((recoger(1.0, pico, 2.0) - 1.0).abs() < 0.002);
    }

    #[test]
    fn el_pico_es_el_del_contenido_y_si_no_el_de_su_pantalla() {
        assert_eq!(pico(Some(400.0), Some(4000.0)), 400.0);
        assert_eq!(pico(Some(0.0), Some(4000.0)), 4000.0);
        assert_eq!(pico(None, None), 1000.0);
        assert_eq!(pico(Some(f64::NAN), Some(1.0)), 1000.0);
        assert_eq!((creible(f32::NAN), creible(1e9)), (1000.0, 10_000.0));
    }

    #[test]
    fn el_blanco_sigue_blanco_al_cambiar_de_colores() {
        for c in a_la_interfaz([1.0; 3]) {
            assert!((c - 1.0).abs() < 1e-4);
        }
        assert_eq!(sin_margen([100.0; 3], 4.93), [255; 3]);
        assert_eq!(sin_margen([0.0; 3], 4.93), [0; 3]);
    }
}
