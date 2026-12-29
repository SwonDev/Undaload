//! Lo que se saca de una página mirándola: márgenes, viñetas y cuánta luz tiene.

use super::mapa::Mapa;
use crate::mensajes::Sentido;

/// Lado mayor con el que se mira una página: con menos se pierden las calles finas.
pub(super) const LADO: f64 = 900.0;
/// Lo que puede cambiar un canal y seguir siendo el mismo papel: un escaneado nunca es liso.
const PARECIDO: i32 = 36;

/// Una caja en puntos: `[x0, y0, x1, y1]`, sin contar los últimos.
type Caja = [usize; 4];

fn se_parecen(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter()
        .zip(b)
        .all(|(a, b)| (i32::from(*a) - i32::from(b)).abs() <= PARECIDO)
}

/// Los puntos del canto de la página.
fn canto(m: &Mapa) -> impl Iterator<Item = [u8; 3]> {
    let (w, h) = (m.ancho, m.alto);
    let lados = (0..h).flat_map(move |y| [(0, y), (w - 1, y)]);
    (0..w)
        .flat_map(move |x| [(x, 0), (x, h - 1)])
        .chain(lados)
        .map(|(x, y)| m.color(x, y))
}

/// El color del papel, y qué parte del canto lo tiene.
fn papel(m: &Mapa) -> ([u8; 3], f64) {
    let mut canales: [Vec<u8>; 3] = Default::default();
    for color in canto(m) {
        for (canal, valor) in canales.iter_mut().zip(color) {
            canal.push(valor);
        }
    }
    let color = canales.map(|mut c| {
        let medio = c.len() / 2;
        *c.select_nth_unstable(medio).1
    });
    let total = 2 * (m.ancho + m.alto);
    let suyos = canto(m).filter(|c| se_parecen(*c, color)).count();
    (color, suyos as f64 / total as f64)
}

fn de_cero_a_uno(m: &Mapa, [x0, y0, x1, y1]: Caja) -> [f32; 4] {
    let (w, h) = (m.ancho as f32, m.alto as f32);
    [
        x0 as f32 / w,
        y0 as f32 / h,
        (x1 - x0) as f32 / w,
        (y1 - y0) as f32 / h,
    ]
}

/// Lo que queda al quitar los márgenes. La página entera si no los tiene claros.
pub(super) fn contenido(m: &Mapa) -> [f32; 4] {
    const ENTERA: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    /// Lo sucio que puede estar un margen.
    const LIMPIO: f64 = 0.995;
    /// Lo más que se quita de cada lado.
    const TOPE: f64 = 0.35;
    if m.ancho < 16 || m.alto < 16 {
        return ENTERA;
    }
    let (color, _) = papel(m);
    let vacio = |total: usize, punto: &dyn Fn(usize) -> [u8; 3]| {
        let suyos = (0..total).filter(|i| se_parecen(punto(*i), color)).count();
        suyos as f64 >= total as f64 * LIMPIO
    };
    let fila = |y: usize| vacio(m.ancho, &|x| m.color(x, y));
    let columna = |x: usize| vacio(m.alto, &|y| m.color(x, y));
    let (tope_x, tope_y) = (
        (m.ancho as f64 * TOPE) as usize,
        (m.alto as f64 * TOPE) as usize,
    );
    let arriba = (0..tope_y).take_while(|y| fila(*y)).count();
    let abajo = (0..tope_y).take_while(|y| fila(m.alto - 1 - y)).count();
    let izquierda = (0..tope_x).take_while(|x| columna(*x)).count();
    let derecha = (0..tope_x).take_while(|x| columna(m.ancho - 1 - x)).count();
    // Al llegar al tope no es un margen: es una página casi vacía.
    if arriba == tope_y || abajo == tope_y || izquierda == tope_x || derecha == tope_x {
        return ENTERA;
    }
    // Un poco de aire, para no cortar un trazo.
    let aire = |n: usize| n.saturating_sub(m.alto / 200 + 1);
    de_cero_a_uno(
        m,
        [
            aire(izquierda),
            aire(arriba),
            m.ancho - aire(derecha),
            m.alto - aire(abajo),
        ],
    )
}

/// Dónde hay calle: papel, y con sitio alrededor para que no sea el blanco de un ojo.
struct Calles {
    ancho: usize,
    alto: usize,
    /// Papel al que se llega desde el canto.
    son: Vec<bool>,
}

impl Calles {
    fn de(m: &Mapa, color: [u8; 3]) -> Self {
        /// Media anchura de la calle más fina que cuenta.
        const FINA: usize = 2;
        let (ancho, alto) = (m.ancho, m.alto);
        let papel: Vec<bool> = (0..ancho * alto)
            .map(|i| se_parecen(m.color(i % ancho, i / ancho), color))
            .collect();
        // Papel con papel a los lados y arriba y abajo. Fuera de la página también lo es.
        let hondo: Vec<bool> = {
            let a_lo_largo = |i: usize| {
                let (x, y) = (i % ancho, i / ancho);
                (x.saturating_sub(FINA)..=(x + FINA).min(ancho - 1)).all(|x| papel[y * ancho + x])
            };
            let filas: Vec<bool> = (0..papel.len()).map(a_lo_largo).collect();
            (0..papel.len())
                .map(|i| {
                    let (x, y) = (i % ancho, i / ancho);
                    (y.saturating_sub(FINA)..=(y + FINA).min(alto - 1))
                        .all(|y| filas[y * ancho + x])
                })
                .collect()
        };
        let mut llega = vec![false; papel.len()];
        let mut pendientes: Vec<usize> = (0..papel.len())
            .filter(|i| {
                let (x, y) = (i % ancho, i / ancho);
                x == 0 || y == 0 || x == ancho - 1 || y == alto - 1
            })
            .filter(|i| hondo[*i])
            .collect();
        while let Some(i) = pendientes.pop() {
            if std::mem::replace(&mut llega[i], true) {
                continue;
            }
            vecinos(i, ancho, alto, |j| {
                if hondo[j] && !llega[j] {
                    pendientes.push(j);
                }
            });
        }
        // Se devuelve a la calle lo que se le quitó al estrecharla.
        let mut son = llega.clone();
        for (i, _) in llega.iter().enumerate().filter(|(_, l)| **l) {
            let (x, y) = (i % ancho, i / ancho);
            for y in y.saturating_sub(FINA)..=(y + FINA).min(alto - 1) {
                for x in x.saturating_sub(FINA)..=(x + FINA).min(ancho - 1) {
                    let j = y * ancho + x;
                    son[j] |= papel[j];
                }
            }
        }
        Self { ancho, alto, son }
    }

    /// Las cajas de lo que rodean las calles.
    fn manchas(&self) -> Vec<Caja> {
        let mut vista = self.son.clone();
        let mut cajas = Vec::new();
        let mut pendientes = Vec::new();
        for i in 0..vista.len() {
            if vista[i] {
                continue;
            }
            vista[i] = true;
            pendientes.push(i);
            let mut caja = [usize::MAX, usize::MAX, 0, 0];
            while let Some(j) = pendientes.pop() {
                let (x, y) = (j % self.ancho, j / self.ancho);
                caja = [
                    caja[0].min(x),
                    caja[1].min(y),
                    caja[2].max(x + 1),
                    caja[3].max(y + 1),
                ];
                vecinos(j, self.ancho, self.alto, |k| {
                    if !std::mem::replace(&mut vista[k], true) {
                        pendientes.push(k);
                    }
                });
            }
            cajas.push(caja);
        }
        cajas
    }

    /// Parte una caja por las calles que la cruzan casi enteras: un bocadillo que se sale de su viñeta une
    /// dos que son distintas.
    fn partir(&self, caja: Caja, hondo: usize, salen: &mut Vec<Caja>) {
        const CASI: f64 = 0.86;
        let [x0, y0, x1, y1] = caja;
        let (ancho, alto) = (x1 - x0, y1 - y0);
        let calle_en = |tumbada: bool, i: usize| {
            let (suyos, total) = if tumbada {
                let hay = (x0..x1).filter(|x| self.son[(y0 + i) * self.ancho + x]);
                (hay.count(), ancho)
            } else {
                let hay = (y0..y1).filter(|y| self.son[y * self.ancho + x0 + i]);
                (hay.count(), alto)
            };
            suyos as f64 >= total as f64 * CASI
        };
        if hondo > 0 {
            for tumbada in [true, false] {
                let largo = if tumbada { alto } else { ancho };
                let margen = largo / 8;
                let Some(corte) =
                    (margen..largo.saturating_sub(margen)).find(|i| calle_en(tumbada, *i))
                else {
                    continue;
                };
                let (a, b) = if tumbada {
                    ([x0, y0, x1, y0 + corte], [x0, y0 + corte, x1, y1])
                } else {
                    ([x0, y0, x0 + corte, y1], [x0 + corte, y0, x1, y1])
                };
                for mitad in [a, b] {
                    if let Some(mitad) = self.cenir(mitad) {
                        self.partir(mitad, hondo - 1, salen);
                    }
                }
                return;
            }
        }
        salen.push(caja);
    }

    /// Aprieta una caja hasta lo que no es calle.
    fn cenir(&self, [x0, y0, x1, y1]: Caja) -> Option<Caja> {
        let mut suya: Option<Caja> = None;
        for y in y0..y1 {
            for x in (x0..x1).filter(|x| !self.son[y * self.ancho + x]) {
                let c = suya.get_or_insert([x, y, x + 1, y + 1]);
                *c = [c[0].min(x), c[1].min(y), c[2].max(x + 1), c[3].max(y + 1)];
            }
        }
        suya
    }
}

fn vecinos(i: usize, ancho: usize, alto: usize, mut con: impl FnMut(usize)) {
    let (x, y) = (i % ancho, i / ancho);
    if x > 0 {
        con(i - 1);
    }
    if x + 1 < ancho {
        con(i + 1);
    }
    if y > 0 {
        con(i - ancho);
    }
    if y + 1 < alto {
        con(i + ancho);
    }
}

fn area([x0, y0, x1, y1]: Caja) -> usize {
    (x1 - x0) * (y1 - y0)
}

fn comun(a: Caja, b: Caja) -> usize {
    let ancho = a[2].min(b[2]).saturating_sub(a[0].max(b[0]));
    let alto = a[3].min(b[3]).saturating_sub(a[1].max(b[1]));
    ancho * alto
}

/// Junta las cajas que se pisan: el dibujo que se sale de una viñeta es de ella.
fn juntar(mut cajas: Vec<Caja>) -> Vec<Caja> {
    const SE_PISAN: f64 = 0.35;
    let mut i = 0;
    while i < cajas.len() {
        let otra = (0..cajas.len()).find(|j| {
            let menor = area(cajas[i]).min(area(cajas[*j]));
            *j != i && comun(cajas[i], cajas[*j]) as f64 > menor as f64 * SE_PISAN
        });
        let Some(j) = otra else {
            i += 1;
            continue;
        };
        let (a, b) = (cajas[i], cajas[j]);
        cajas[i.min(j)] = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ];
        cajas.remove(i.max(j));
        i = 0;
    }
    cajas
}

/// Las pone en el orden en que se leen: por tiras y, dentro de cada una, hacia donde se lea.
fn ordenar(cajas: Vec<Caja>, sentido: Sentido, holgura: usize) -> Vec<Caja> {
    if cajas.len() < 2 {
        return cajas;
    }
    for eje in [1, 0] {
        let mut puestas = cajas.clone();
        puestas.sort_by_key(|c| c[eje]);
        let mut llega = 0;
        // El primer sitio por el que pasa una calle de lado a lado.
        let corte = (1..puestas.len()).find(|i| {
            llega = llega.max(puestas[i - 1][eje + 2]);
            puestas[*i][eje] + holgura >= llega
        });
        if let Some(corte) = corte {
            let despues = puestas.split_off(corte);
            let (mut a, mut b) = (
                ordenar(puestas, sentido, holgura),
                ordenar(despues, sentido, holgura),
            );
            if eje == 0 && sentido == Sentido::Manga {
                std::mem::swap(&mut a, &mut b);
            }
            a.append(&mut b);
            return a;
        }
    }
    // Se pisan en diagonal y no hay calle que las separe: por filas, y son de la misma las que comparten media
    // altura con la de más arriba.
    let mut quedan = cajas;
    let mut puestas = Vec::new();
    while let Some(primera) = quedan.iter().copied().min_by_key(|c| c[1]) {
        let de_su_fila = |c: &Caja| {
            let juntas = c[3].min(primera[3]).saturating_sub(c[1].max(primera[1]));
            juntas * 2 >= (c[3] - c[1]).min(primera[3] - primera[1])
        };
        let (mut fila, resto): (Vec<Caja>, Vec<Caja>) = quedan.into_iter().partition(de_su_fila);
        fila.sort_by_key(|c| c[0] + c[2]);
        if sentido == Sentido::Manga {
            fila.reverse();
        }
        puestas.append(&mut fila);
        quedan = resto;
    }
    puestas
}

/// Las viñetas de una página, en orden. Vacío si no se reconocen con seguridad: es mejor enseñar la página
/// entera que un trozo que no es.
pub(super) fn vinetas(m: &Mapa, sentido: Sentido) -> Vec<[f32; 4]> {
    if m.ancho < 64 || m.alto < 64 {
        return Vec::new();
    }
    let (color, _) = papel(m);
    let mut probados: Vec<[u8; 3]> = Vec::new();
    for color in [color, [255; 3], [0; 3]] {
        if probados.iter().any(|p| se_parecen(*p, color)) {
            continue;
        }
        probados.push(color);
        let cajas = con_papel(m, color);
        if !cajas.is_empty() {
            let holgura = m.alto / 50;
            return ordenar(cajas, sentido, holgura)
                .into_iter()
                .map(|c| de_cero_a_uno(m, c))
                .collect();
        }
    }
    Vec::new()
}

fn con_papel(m: &Mapa, color: [u8; 3]) -> Vec<Caja> {
    /// Más no caben en una página que se lea.
    const MUCHAS: usize = 24;
    /// Lo que tienen que ocupar entre todas.
    const OCUPAN: f64 = 0.45;
    let (w, h) = (m.ancho, m.alto);
    let calles = Calles::de(m, color);
    let grande = |c: &Caja| c[2] - c[0] > w / 12 && c[3] - c[1] > h / 18 && area(*c) * 80 > w * h;
    let mut partidas = Vec::new();
    for mancha in calles.manchas().into_iter().filter(grande) {
        calles.partir(mancha, 4, &mut partidas);
    }
    partidas.retain(grande);
    let cajas = juntar(partidas);
    let ocupan: usize = cajas.iter().map(|c| area(*c)).sum();
    let se_ve = (2..=MUCHAS).contains(&cajas.len()) && ocupan as f64 >= (w * h) as f64 * OCUPAN;
    if se_ve { cajas } else { Vec::new() }
}

/// Cuánto hay de cada luz en rojo, verde y azul, con el tramo más lleno en uno.
pub(super) fn histograma(m: &Mapa) -> [Vec<f32>; 3] {
    let mut cuentas = [[0_u32; 64]; 3];
    for p in m.puntos.as_chunks::<4>().0.iter().filter(|p| p[3] > 0) {
        for (cuenta, valor) in cuentas.iter_mut().zip([p[2], p[1], p[0]]) {
            cuenta[usize::from(valor / 4)] += 1;
        }
    }
    // Un cielo quemado o un fondo negro aplastaría todo lo demás: los extremos no mandan.
    let mayor = cuentas.iter().flat_map(|c| &c[1..63]).max().copied();
    let mayor = mayor.unwrap_or(0).max(1) as f32;
    cuentas.map(|c| c.iter().map(|n| (*n as f32 / mayor).min(1.0)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLANCO: [u8; 3] = [250, 248, 244];

    fn pagina(ancho: usize, alto: usize, papel: [u8; 3]) -> Mapa {
        let puntos = [papel[2], papel[1], papel[0], 255].repeat(ancho * alto);
        Mapa {
            ancho,
            alto,
            puntos,
            transparente: false,
        }
    }

    /// Una viñeta con su marco y algo dentro que también tiene blanco.
    fn vineta(m: &mut Mapa, [x0, y0, x1, y1]: Caja) {
        for y in y0..y1 {
            for x in x0..x1 {
                let marco = x < x0 + 3 || y < y0 + 3 || x + 3 >= x1 || y + 3 >= y1;
                let gris = if marco {
                    0
                } else if (x / 20 + y / 20) % 3 == 0 {
                    250
                } else {
                    120
                };
                let i = (y * m.ancho + x) * 4;
                m.puntos[i..i + 3].fill(gris);
            }
        }
    }

    fn redondas(v: &[[f32; 4]]) -> Vec<[i32; 4]> {
        v.iter()
            .map(|c| c.map(|n| (n * 100.0).round() as i32))
            .collect()
    }

    #[test]
    fn las_vinetas_salen_en_el_orden_en_que_se_leen() {
        let mut m = pagina(600, 900, BLANCO);
        // Una tira de dos, una entera, y una alta con dos apiladas al lado.
        vineta(&mut m, [30, 30, 290, 290]);
        vineta(&mut m, [310, 30, 570, 290]);
        vineta(&mut m, [30, 310, 570, 560]);
        vineta(&mut m, [30, 580, 290, 870]);
        vineta(&mut m, [310, 580, 570, 715]);
        vineta(&mut m, [310, 735, 570, 870]);
        let occidental = redondas(&vinetas(&m, Sentido::Occidental));
        let manga = redondas(&vinetas(&m, Sentido::Manga));
        let sitios = |v: &[[i32; 4]]| v.iter().map(|c| (c[0], c[1])).collect::<Vec<_>>();
        assert_eq!(
            sitios(&occidental),
            [(5, 3), (52, 3), (5, 34), (5, 64), (52, 64), (52, 82)]
        );
        assert_eq!(
            sitios(&manga),
            [(52, 3), (5, 3), (5, 34), (52, 64), (52, 82), (5, 64)]
        );
    }

    #[test]
    fn unas_en_diagonal_tambien_van_por_filas() {
        // Cuatro que se pisan de lado, cada una a una altura, y otra debajo que también las toca.
        let cajas = vec![
            [40, 12, 130, 200],
            [100, 0, 200, 205],
            [250, 10, 340, 200],
            [180, 4, 270, 210],
            [40, 190, 340, 400],
        ];
        let x = |sentido| -> Vec<usize> {
            let puestas = ordenar(cajas.clone(), sentido, 2);
            puestas.iter().map(|c| c[0]).collect()
        };
        assert_eq!(x(Sentido::Occidental), [40, 100, 180, 250, 40]);
        assert_eq!(x(Sentido::Manga), [250, 180, 100, 40, 40]);
    }

    #[test]
    fn un_bocadillo_que_cruza_la_calle_no_une_dos_vinetas() {
        let mut m = pagina(600, 900, BLANCO);
        vineta(&mut m, [30, 30, 570, 430]);
        vineta(&mut m, [30, 460, 570, 870]);
        // El bocadillo, negro por fuera, a caballo de las dos.
        for y in 400..500 {
            for x in 100..160 {
                let i = (y * m.ancho + x) * 4;
                m.puntos[i..i + 3].fill(60);
            }
        }
        assert_eq!(vinetas(&m, Sentido::Occidental).len(), 2);
    }

    #[test]
    fn con_calles_negras_tambien_y_sin_calles_no_se_inventan() {
        let mut m = pagina(600, 900, [0; 3]);
        vineta(&mut m, [20, 20, 580, 440]);
        vineta(&mut m, [20, 460, 580, 880]);
        assert_eq!(vinetas(&m, Sentido::Occidental).len(), 2);

        let mut entera = pagina(600, 900, BLANCO);
        vineta(&mut entera, [0, 0, 600, 900]);
        assert!(vinetas(&entera, Sentido::Occidental).is_empty());
        assert!(vinetas(&pagina(600, 900, BLANCO), Sentido::Occidental).is_empty());
    }

    #[test]
    fn los_margenes_se_quitan_y_una_pagina_vacia_se_deja() {
        let mut m = pagina(500, 800, BLANCO);
        vineta(&mut m, [50, 80, 450, 760]);
        // Una mota de polvo en el margen no lo estropea.
        m.puntos[(20 * 500 + 250) * 4] = 0;
        let [x, y, w, h] = contenido(&m);
        assert!(
            (0.08..=0.1).contains(&x) && (0.08..=0.1).contains(&y),
            "{x} {y}"
        );
        assert!(
            (0.8..0.83).contains(&w) && (0.85..0.88).contains(&h),
            "{w} {h}"
        );
        assert_eq!(contenido(&pagina(500, 800, BLANCO)), [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn el_histograma_dice_donde_esta_la_luz() {
        let [r, g, b] = histograma(&pagina(10, 10, [200, 100, 20]));
        assert_eq!((r[50], g[25], b[5]), (1.0, 1.0, 1.0));
        assert_eq!(r.iter().sum::<f32>(), 1.0);
    }
}
