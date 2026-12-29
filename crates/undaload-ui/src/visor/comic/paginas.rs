//! Cómo se reparten las páginas de un cómic: cuáles van juntas, a qué tamaño y dónde cae cada viñeta. Solo
//! cuentas.

use super::super::gustos::{Ajuste, Gustos};
#[cfg(test)]
use super::super::mesa::en_el_tablero;
use super::super::mesa::{Mesa, Puesto, Tablero};

/// Veces que es más ancha que alta una página que ya son dos.
const DOBLE: f32 = 1.2;
/// Ancho cómodo de una tira, en puntos.
const TIRA: f32 = 860.0;

/// Se hizo para verse de una vez en las dos páginas.
pub(super) fn es_doble(mide: Option<[f32; 2]>) -> bool {
    mide.is_some_and(|[w, h]| w > h * DOBLE)
}

/// Qué páginas se ven juntas, por orden de lectura. La portada va sola, y una que ya es doble, también.
pub(super) fn parejas(
    cuantas: usize,
    doble: impl Fn(usize) -> bool,
    portada_en_pareja: bool,
) -> Vec<Vec<usize>> {
    let mut hay = Vec::new();
    let mut i = 0;
    while i < cuantas {
        let sola = (i == 0 && !portada_en_pareja) || i + 1 == cuantas || doble(i) || doble(i + 1);
        hay.push(if sola { vec![i] } else { vec![i, i + 1] });
        i += if sola { 1 } else { 2 };
    }
    hay
}

/// Al píxel: un borde a medias se ve borroso.
fn al_pixel(n: f32, densidad: f32) -> f32 {
    (n * densidad).round() / densidad
}

/// Coloca unas páginas juntas, a la misma altura, para verlas en `ventana`.
pub(super) fn tablero(
    m: &Mesa,
    juntas: &[usize],
    gustos: &Gustos,
    zona: impl Fn(usize) -> [f32; 4],
    al_reves: bool,
) -> Tablero {
    let [vw, vh] = m.ventana();
    let d = m.densidad();
    let giro = gustos.giro % 4;
    let miden: Vec<(usize, [f32; 4], f32)> = juntas
        .iter()
        .filter_map(|p| {
            let zona = zona(*p);
            let [w, h] = m.mide(*p, zona, giro)?;
            Some((*p, zona, w / h))
        })
        .collect();
    // Hasta saber lo que mide cada una no se coloca ninguna: bailarían.
    if miden.is_empty() || miden.len() < juntas.len() || vw < 1.0 || vh < 1.0 {
        return Tablero::default();
    }
    // Ancho de todas a un punto de alto.
    let ancho: f32 = miden.iter().map(|(_, _, forma)| forma).sum();
    let alto = match gustos.ajuste {
        Ajuste::Entera => vh.min(vw / ancho),
        Ajuste::Ancho => vw / ancho,
        Ajuste::Alto => vh,
    };
    let alto = al_pixel(alto, d);
    let mut x = 0.0;
    let mut puestos = Vec::new();
    let mut orden = miden;
    if al_reves {
        orden.reverse();
    }
    for (hoja, zona, forma) in orden {
        let w = al_pixel(forma * alto, d);
        puestos.push(Puesto {
            hoja,
            donde: [x, 0.0, w, alto],
            zona,
            giro,
            espejo: false,
        });
        x += w;
    }
    Tablero {
        puestos,
        mide: [x, alto],
    }
}

/// Todas, una debajo de otra y sin huecos. De la que aún no se sabe lo que mide se supone que es como las
/// demás.
pub(super) fn tira(
    m: &Mesa,
    cuantas: usize,
    gustos: &Gustos,
    zona: impl Fn(usize) -> [f32; 4],
) -> Tablero {
    let d = m.densidad();
    let giro = gustos.giro % 4;
    let ancho = al_pixel(m.ventana()[0].min(TIRA), d);
    let conocidas = (0..cuantas).find_map(|p| m.mide(p, zona(p), giro));
    let supuesta = conocidas.map_or(1.5, |[w, h]| h / w);
    let mut y = 0.0;
    let puestos = (0..cuantas)
        .map(|hoja| {
            let zona = zona(hoja);
            let forma = m.mide(hoja, zona, giro).map_or(supuesta, |[w, h]| h / w);
            let alto = al_pixel(ancho * forma, d).max(1.0);
            let donde = [0.0, y, ancho, alto];
            y += alto;
            Puesto {
                hoja,
                donde,
                zona,
                giro,
                espejo: false,
            }
        })
        .collect();
    Tablero {
        puestos,
        mide: [ancho, y],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_portada_y_las_dobles_van_solas() {
        let doble = |i| i == 4;
        assert_eq!(
            parejas(9, doble, false),
            [
                vec![0],
                vec![1, 2],
                vec![3],
                vec![4],
                vec![5, 6],
                vec![7, 8]
            ]
        );
        assert_eq!(parejas(4, |_| false, true), [vec![0, 1], vec![2, 3]]);
        assert_eq!(parejas(1, |_| false, false), [vec![0]]);
        assert!(parejas(0, |_| false, false).is_empty());
        assert!(es_doble(Some([2000.0, 1500.0])) && !es_doble(Some([1000.0, 1000.0])));
    }

    #[test]
    fn una_vineta_cae_donde_se_ve_aunque_este_girada() {
        let puesto = |giro| Puesto {
            hoja: 0,
            donde: [100.0, 0.0, 200.0, 400.0],
            zona: [0.0, 0.0, 1.0, 1.0],
            giro,
            espejo: false,
        };
        // Arriba a la izquierda, un cuarto de ancho y la mitad de alto.
        let vineta = [0.0, 0.0, 0.25, 0.5];
        assert_eq!(en_el_tablero(&puesto(0), vineta), [100.0, 0.0, 50.0, 200.0]);
        // Con un cuarto de vuelta queda arriba a la derecha.
        assert_eq!(
            en_el_tablero(&puesto(1), vineta),
            [200.0, 0.0, 100.0, 100.0]
        );
        assert_eq!(
            en_el_tablero(&puesto(2), vineta),
            [250.0, 200.0, 50.0, 200.0]
        );
    }
}
