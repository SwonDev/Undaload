//! Cuánto se confunden dos miniaturas tal como se ven, para medirlo y para las pruebas.
//!
//! Se comparan los puntos ya puestos en su malla, sin color y un poco desenfocados: lo que queda al mirar de
//! pasada. El mismo dibujo en espejo, algo movido o a otro tamaño sigue siendo el mismo para quien mira, así que
//! se prueba de todas esas maneras y cuenta la que más coincide.

use crate::acabado::{densidades, lado};
use crate::{Detalle, Escena, Mapa};

/// Desde aquí, una persona las toma por la misma. Elegido mirando pares.
pub const SE_CONFUNDEN: f32 = 0.70;

/// Las celdas a lo ancho con las que se compara, sea cual sea su tamaño.
const COLUMNAS: usize = 38;
/// Lo que se desenfoca, en celdas: lo justo para no contar puntos sueltos. Lo que solo se nota de lejos (que hay
/// un bulto en medio) lo tienen casi todas y se descuenta.
const FINO: f32 = 1.0;
const GRUESO: f32 = 4.0;
const TAMANOS: [f32; 5] = [1.0, 0.72, 0.85, 1.18, 1.4];

/// Una miniatura lista para compararla con otras.
#[derive(Clone, Debug)]
pub struct Vista {
    ancho: usize,
    alto: usize,
    /// Como es y, después, a otros tamaños: cada una, con lo que mide.
    luces: Vec<(Vec<f32>, f32)>,
}

impl Vista {
    /// La de una escena, con esas medidas en puntos de pantalla.
    #[must_use]
    pub fn de(escena: &Escena, semilla: u64, medidas: [f32; 2]) -> Self {
        let detalle = if medidas[1] < 64.0 {
            Detalle::Poco
        } else {
            Detalle::Todo
        };
        Self::de_mapa(&Mapa::de(escena, detalle), semilla, medidas)
    }

    #[must_use]
    pub fn de_mapa(mapa: &Mapa, semilla: u64, medidas: [f32; 2]) -> Self {
        let puntos = densidades(mapa, semilla, medidas);
        let suyas = (medidas[0] / lado(medidas[1])).ceil() as usize;
        let filas = puntos.len() / suyas;
        let k = suyas as f32 / COLUMNAS as f32;
        // El agua va por delante de todas y no distingue a ninguna.
        let alto = (filas as f32 * 0.80 / k) as usize;
        let toda: Vec<f32> = (0..alto * COLUMNAS)
            .map(|i| {
                let [x, y] = [i % COLUMNAS, i / COLUMNAS].map(|v| (v as f32 + 0.5) * k);
                media(&puntos, [suyas, filas], [x, y], (FINO * k).max(FINO))
                    - media(&puntos, [suyas, filas], [x, y], GRUESO * k)
            })
            .collect();
        let luces = TAMANOS
            .map(|t| centrada(&a_otro_tamano(&toda, COLUMNAS, alto, t)))
            .into();
        Self {
            ancho: COLUMNAS,
            alto,
            luces,
        }
    }

    /// Cuánto se confunden, de -1 a 1.
    #[must_use]
    pub fn parecido(&self, otra: &Self) -> f32 {
        let (w, h) = (self.ancho as i32, self.alto.min(otra.alto) as i32);
        let (suya, mide) = &self.luces[0];
        let mut mejor = -1.0_f32;
        for (luz, medida) in &otra.luces {
            for espejo in [false, true] {
                for dy in [-2, 0, 2] {
                    for dx in [-8, -6, -4, -2, 0, 2, 4, 6, 8] {
                        let mut suma = 0.0;
                        for y in 0.max(-dy)..h.min(h - dy) {
                            for x in 0.max(-dx)..w.min(w - dx) {
                                let de_otra = if espejo { w - 1 - x - dx } else { x + dx };
                                suma += suya[(y * w + x) as usize]
                                    * luz[((y + dy) * w + de_otra) as usize];
                            }
                        }
                        mejor = mejor.max(suma / (mide * medida).max(1e-6));
                    }
                }
            }
        }
        mejor
    }
}

/// Lo que hay de media alrededor de un sitio.
fn media(de: &[f32], [w, h]: [usize; 2], [x, y]: [f32; 2], radio: f32) -> f32 {
    let tramo = |v: f32, tope: usize| {
        let de = (v - radio).max(0.0) as usize;
        de..((v + radio).ceil() as usize).clamp(de + 1, tope)
    };
    let (mut suma, mut n) = (0.0, 0.0);
    for fila in tramo(y, h) {
        for v in &de[fila * w..][tramo(x, w)] {
            suma += v;
            n += 1.0;
        }
    }
    suma / f32::max(n, 1.0)
}

/// Más cerca o más lejos, con los pies en el mismo sitio.
fn a_otro_tamano(de: &[f32], w: usize, h: usize, k: f32) -> Vec<f32> {
    (0..w * h)
        .map(|i| {
            let x = ((i % w) as f32 + 0.5 - w as f32 * 0.5) / k + w as f32 * 0.5;
            let y = h as f32 - (h as f32 - (i / w) as f32 - 0.5) / k;
            let cabe = x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h;
            if cabe {
                de[y as usize * w + x as usize]
            } else {
                0.0
            }
        })
        .collect()
}

fn centrada(de: &[f32]) -> (Vec<f32>, f32) {
    let media = de.iter().sum::<f32>() / de.len().max(1) as f32;
    let suya: Vec<f32> = de.iter().map(|v| v - media).collect();
    let mide = suya.iter().map(|v| v * v).sum::<f32>().sqrt();
    (suya, mide)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clase, Obra, entender, familia};

    const EN_FILA: [f32; 2] = [56.0, 40.0];
    const EN_FICHA: [f32; 2] = [320.0, 180.0];

    fn clase(nombre: &str) -> Clase {
        match nombre {
            "pelicula" => Clase::Pelicula,
            "serie" => Clase::Serie,
            "musica" => Clase::Musica,
            "libro" => Clase::Libro,
            "comic" => Clase::Comic,
            "juego" => Clase::Juego,
            "programa" => Clase::Programa,
            "movil" => Clase::Movil,
            "modelo" => Clase::Modelo,
            "recurso" => Clase::Recurso,
            "documento" => Clase::Documento,
            "imagen" => Clase::Imagen,
            "adultos" => Clase::Adultos,
            otra => panic!("no hay «{otra}»"),
        }
    }

    fn vista(titulo: &str, clase: Clase, genero: Option<&str>, medidas: [f32; 2]) -> Vista {
        let obra = Obra {
            titulo,
            clase,
            genero,
            autor: None,
            // La temporada la da quien llama, ya leída.
            variacion: if titulo.contains(" · T3") { 3 } else { 0 },
            ambiente: true,
        };
        Vista::de(&entender(&obra).escena, familia(&obra).0, medidas)
    }

    /// Trescientas obras inventadas, tal como se verían: casi ninguna se confunde con otra, y ninguna es la misma.
    #[test]
    fn trescientas_inventadas_no_se_confunden() {
        let filas: Vec<Vec<&str>> = include_str!("../pruebas/inventados.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split('\t').collect())
            .collect();
        assert_eq!(filas.len(), 300);
        for medidas in [EN_FILA, EN_FICHA] {
            let todas: Vec<Vista> = filas
                .iter()
                .map(|f| vista(f[0], clase(f[1]), f.get(2).copied(), medidas))
                .collect();
            let mut con_doble = vec![false; todas.len()];
            let mut peor = (0.0_f32, "", "");
            for (i, una) in todas.iter().enumerate() {
                for (j, otra) in todas.iter().enumerate().skip(i + 1) {
                    let p = una.parecido(otra);
                    if p > peor.0 {
                        peor = (p, filas[i][0], filas[j][0]);
                    }
                    if p >= SE_CONFUNDEN {
                        (con_doble[i], con_doble[j]) = (true, true);
                    }
                }
            }
            let dobles = con_doble.iter().filter(|c| **c).count();
            println!("{medidas:?}: {dobles} con doble; las más cercanas, {peor:?}");
            // Antes de los encuadres eran más de doscientas, y las más cercanas, casi idénticas.
            assert!(dobles <= 45, "{medidas:?}: {dobles} con doble");
            assert!(peor.0 < 0.93, "{medidas:?}: {peor:?}");
        }
    }

    /// Lo contrario: lo que es de una familia se reconoce como suyo.
    #[test]
    fn la_familia_se_sigue_pareciendo() {
        let de = |titulo: &str| vista(titulo, Clase::Pelicula, None, EN_FILA);
        let raices = [
            "El faro de Lugo",
            "Tren perdido",
            "Mi vecino el gato",
            "La corona rota",
            "Zzyxa Qwerfen",
            "Aquel robot",
            "Los lobos del norte",
            "La puerta de Marta",
            "Un violín",
            "El último castillo",
        ];
        let (mut suyas, mut ajenas, mut n) = (0.0, 0.0, 0.0);
        for (i, raiz) in raices.iter().enumerate() {
            let base = de(raiz);
            // El año no la hace otra.
            assert!(
                base.parecido(&de(&format!("{raiz} (1987)"))) > 0.98,
                "{raiz}"
            );
            let ajena = base.parecido(&de(raices[(i + 1) % raices.len()]));
            let subtitulada = de(&format!("{raiz} 2: la de siempre"));
            for otra in [
                "2 - La de siempre",
                "2 La de siempre",
                "II la de siempre",
                "2",
            ] {
                let p = subtitulada.parecido(&de(&format!("{raiz} {otra}")));
                assert!(p > 0.98, "{raiz} {otra}: {p}");
            }
            for otra in [
                format!("{raiz} 2"),
                format!("{raiz} III"),
                format!("{raiz} 2: el regreso"),
                format!("{raiz} · T3 · E3"),
            ] {
                let p = base.parecido(&de(&otra));
                assert!(p > ajena, "«{otra}» se parece más a otra");
                suyas += p;
                ajenas += ajena;
                n += 1.0;
            }
        }
        // Se reconocen, pero cada entrega es otra: no llegan a confundirse del todo.
        let (suyas, ajenas) = (suyas / n, ajenas / n);
        println!("la familia, a {suyas:.2} de media; las de otras, a {ajenas:.2}");
        assert!(suyas > 0.62 && suyas > ajenas * 1.8, "{suyas} y {ajenas}");
    }
}
