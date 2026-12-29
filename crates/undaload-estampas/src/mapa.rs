//! La escena dibujada: cuántos puntos van en cada sitio, de 0 a 255, para quien sale y para lo de detrás.
//!
//! Quien sale ocupa 100 por 62 medidas y lo de detrás, 400 por 62 alrededor. Al mapa le caben los dos: el
//! rojo es quien sale y el verde, lo de detrás en dos mitades, una sobre otra.

use rune_svg::{SvgOptions, render_svg_rgba};

use crate::azar::Azar;
use crate::encuadre::{Eco, Encuadre, Marco, Sitio};
use crate::escena::{Escena, Gesto};
use crate::fondo;
use crate::sujetos::{Medida, dibujo, medida, vuela};
use crate::trazo::{Lapiz, Tono};
use Tono::{Lleno, Medio, Nada, Suave};

/// A qué tamaño se va a ver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Detalle {
    /// En una fila: menos cosas y más grandes.
    Poco,
    Todo,
}

/// La escena, lista para el sombreador.
#[derive(Clone, Debug, PartialEq)]
pub struct Mapa {
    pub ancho: u32,
    pub alto: u32,
    /// Un byte por punto.
    pub sujeto: Vec<u8>,
    /// Las dos mitades de lo de detrás, la izquierda encima.
    pub detras: Vec<u8>,
    /// Lo que ocupa a lo ancho quien sale, de 0 a 1: para que quepa entero en un sitio estrecho.
    pub ocupa: f32,
}

/// El lienzo de quien sale.
pub(crate) const ANCHO: f32 = 100.0;
pub(crate) const ALTO: f32 = 62.0;
const ARRIBA: f32 = -2.0;

/// Lo dibujado en ese trozo, con tantos puntos de ancho: cuántos puntos pide y cuánto tapa.
fn pintar(svg: &str, [x, ancho]: [f32; 2], puntos: u32) -> (Vec<u8>, Vec<u8>) {
    let documento = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{ancho}" height="{ALTO}" viewBox="{x} {ARRIBA} {ancho} {ALTO}">{svg}</svg>"#
    );
    // Lo que se dibuja lo escribe este crate: si no se puede pintar, queda en blanco y las pruebas lo dicen.
    let Ok((_, _, _, rgba)) = render_svg_rgba(documento.as_bytes(), puntos, &SvgOptions::default())
    else {
        debug_assert!(false, "no se ha podido pintar: {documento}");
        let n = (puntos as f32 * puntos as f32 * ALTO / ancho).round() as usize;
        return (vec![0; n], vec![0; n]);
    };
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|[r, _, _, a]| ((u16::from(*r) * u16::from(*a) / 255) as u8, *a))
        .unzip()
}

/// Dónde empieza y acaba lo dibujado, en medidas del lienzo.
pub(crate) fn bordes(tapa: &[u8], ancho: usize) -> Option<[f32; 2]> {
    let hay = |x: &usize| tapa.iter().skip(*x).step_by(ancho).any(|a| *a > 40);
    let de = (0..ancho).find(hay)?;
    let a = (0..ancho).rev().find(hay)?;
    let medida = ANCHO / ancho as f32;
    Some([de as f32 * medida, (a + 1) as f32 * medida])
}

/// Lo que ocupa un dibujo.
pub(crate) fn medir(svg: &str) -> Medida {
    const PUNTOS: usize = 50;
    let (luz, tapa) = pintar(svg, [0.0, ANCHO], PUNTOS as u32);
    let [de, a] = bordes(&tapa, PUNTOS).unwrap_or([0.0, ANCHO]);
    let paso = ANCHO / PUNTOS as f32;
    let fila = tapa.iter().position(|v| *v > 40).unwrap_or(0) / PUNTOS;
    let arriba = fila as f32 * paso + ARRIBA;
    let llena = luz.iter().map(|v| f32::from(*v) / 255.0).sum::<f32>() * paso * paso;
    Medida {
        de,
        a,
        arriba,
        masa: llena / ((a - de) * (60.0 - arriba)).max(1.0),
    }
}

/// Un dibujo en su sitio, centrado por lo que ocupa y no por su lienzo.
fn colocar(l: &mut Lapiz, nombre: &str, svg: &str, s: Sitio) {
    let medio = medida(nombre).map_or(50.0, |m| (m.de + m.a) * 0.5);
    let sx = if s.espejo { -s.k } else { s.k };
    l.grupo(
        &format!(
            "translate({:.2} {:.2}) rotate({:.1} 0 {:.1}) scale({sx:.3} {:.3}) translate({:.2} -60)",
            s.x,
            60.0 - s.sube,
            s.giro,
            -30.0 * s.k,
            s.k,
            -medio
        ),
        |l| l.poner(svg),
    );
}

/// El mismo dibujo con menos puntos, para ponerlo detrás: lo más vivo, en ese tono.
fn tenue(svg: &str, vivo: Tono) -> String {
    let otro = |tono| match (tono, vivo) {
        (Lleno, _) => vivo,
        (Medio, Medio) => Suave,
        _ => Tono::Leve,
    };
    // Del más suave al más vivo: así ninguno se cambia dos veces.
    [Suave, Medio, Lleno]
        .into_iter()
        .fold(svg.to_owned(), |svg, tono| {
            let entre = |t: Tono| format!("\"{}\"", t.color());
            svg.replace(&entre(tono), &entre(otro(tono)))
        })
}

/// Quien sale, con los que le acompañan.
fn protagonista(e: &Escena, c: &Encuadre, azar: &mut Azar) -> Lapiz {
    let mut l = Lapiz::default();
    let Some(suyo) = dibujo(&e.sujeto) else {
        oleaje(&mut l, e, c, azar);
        return l;
    };
    if let (Some(otro), Some(sitio)) = (e.companero.as_deref(), c.companero) {
        if !c.companero_detras
            && let Some(svg) = dibujo(otro)
        {
            colocar(&mut l, otro, svg, sitio);
        }
        colocar(&mut l, &e.sujeto, suyo, c.suyo);
        return l;
    }
    match e.cuantos {
        0 | 1 => colocar(&mut l, &e.sujeto, suyo, c.suyo),
        n => varios(&mut l, e, c, suyo, n),
    }
    l
}

/// Varios iguales. Sin pisarse, si así se ven bien; los anchos, uno delante y los demás detrás.
fn varios(l: &mut Lapiz, e: &Escena, c: &Encuadre, suyo: &str, n: u8) {
    let mide = medida(&e.sujeto).map_or(ANCHO, |m| m.a - m.de);
    if n > 2 && 96.0 / (f32::from(n) * mide * 1.06) < DE_SOBRA {
        return en_grupo(l, e, c, suyo, n);
    }
    let n = n.clamp(2, 8);
    // Todos a la par, el de delante más grande o alejándose hacia un lado.
    // Con muchos o muy anchos no hay sitio para que unos sean aún más pequeños.
    let holgados = f32::from(n) * mide < 170.0;
    let forma = if holgados { (e.semilla >> 13) % 3 } else { 0 };
    let pesa = |i: u8| {
        let del_medio = (f32::from(i) - f32::from(n - 1) * 0.5).abs() / f32::from(n - 1) * 2.0;
        match forma {
            0 => 1.0 - 0.10 * del_medio,
            1 => 1.0 - 0.45 * del_medio,
            _ => 1.0 - 0.55 * f32::from(i) / f32::from(n - 1),
        }
    };
    let suma: f32 = (0..n).map(pesa).sum();
    let k = (96.0 / (suma * mide * 1.06)).min(0.80);
    // Lo que vuela no se queda a ras de agua.
    let alza = if vuela(&e.sujeto) {
        26.0 * (1.0 - k)
    } else {
        0.0
    };
    let mut x = 50.0 - suma * k * mide * 0.53;
    for i in 0..n {
        let suya = k * pesa(i);
        let ancho = suya * mide * 1.06;
        let sube = alza * if i % 2 == 0 { 0.7 } else { 1.3 };
        let lejos = if forma == 0 {
            0.0
        } else {
            14.0 * (1.0 - pesa(i))
        };
        let en = x + ancho * 0.5;
        let sitio = Sitio {
            x: if c.hueco < 0.0 { 100.0 - en } else { en },
            k: suya,
            sube: sube + lejos,
            ..c.suyo
        };
        colocar(l, &e.sujeto, suyo, sitio);
        x += ancho;
    }
}

/// A menos de este tamaño, puestos en fila, no se reconocen.
const DE_SOBRA: f32 = 0.46;

/// Uno delante y los demás detrás, asomando a los lados. Cuando no caben todos los que dice el título, los que
/// quepan: que son muchos ya se ve.
fn en_grupo(l: &mut Lapiz, e: &Escena, c: &Encuadre, suyo: &str, n: u8) {
    let Some(m) = medida(&e.sujeto) else {
        return;
    };
    let (mide, alto) = (m.a - m.de, 60.0 - m.arriba);
    let detras = usize::from(n - 1).min(3);
    // Con tres, uno en medio y dos a los lados, o en cabeza; con más, siempre en cabeza de los que le siguen.
    let en_cabeza = detras > 2 || (e.semilla >> 13).is_multiple_of(2);
    let k = (54.0 / mide).min(0.74).min(58.0 / alto);
    let delante = if en_cabeza {
        50.0 - c.hueco * (48.5 - mide * k * 0.5)
    } else {
        50.0
    };
    // Casi tan vivos como el de delante: con menos se confunden con el fondo.
    let de_mas_atras = suyo.replace(Lleno.color(), "#c4c4c4");
    // De atrás adelante, y alrededor de cada uno un hueco: si se tocan, no se sabe cuántos son.
    for fila in (0..detras).rev() {
        let lejos = if en_cabeza { fila + 1 } else { 1 } as f32;
        let k = k * (1.0 - 0.17 * lejos);
        let borde = 48.5 - mide * k * 0.5;
        let x = if en_cabeza {
            let fin = 50.0 + c.hueco * borde;
            delante + (fin - delante) * lejos / detras as f32
        } else {
            50.0 + if fila == 0 { borde } else { -borde }
        };
        let aire = if vuela(&e.sujeto) { 6.0 } else { 0.0 };
        let sitio = Sitio {
            x,
            k,
            sube: (8.0 * lejos + aire).min((60.0 - alto * k).max(0.0)),
            ..c.suyo
        };
        separado(l, &e.sujeto, &de_mas_atras, sitio);
    }
    let sitio = Sitio {
        x: delante,
        k,
        sube: 0.0,
        ..c.suyo
    };
    separado(l, &e.sujeto, suyo, sitio);
}

/// Un dibujo con un hueco alrededor, que tapa lo que tenga detrás.
fn separado(l: &mut Lapiz, nombre: &str, svg: &str, s: Sitio) {
    let hueco = [Lleno, Medio, Suave, Tono::Leve]
        .into_iter()
        .fold(svg.to_owned(), |svg, t| {
            svg.replace(t.color(), Nada.color())
        });
    // Un relleno no lleva borde propio: toma el del grupo.
    let hueco = format!(
        r#"<g stroke="{}" stroke-width="{:.1}" stroke-linejoin="round">{hueco}</g>"#,
        Nada.color(),
        5.0 / s.k
    );
    colocar(l, nombre, &hueco, s);
    colocar(l, nombre, svg, s);
}

/// Lo que va detrás de quien va solo.
fn eco(l: &mut Lapiz, e: &Escena, c: &Encuadre) {
    if let (true, Some(otro), Some(sitio)) = (c.companero_detras, &e.companero, c.companero)
        && let Some(svg) = dibujo(otro)
    {
        // Puede ser parte del título: tiene que leerse.
        colocar(l, otro, &tenue(svg, Medio), sitio);
    }
    let (Some(eco), Some(svg)) = (c.eco, dibujo(&e.sujeto)) else {
        return;
    };
    let ancho = medida(&e.sujeto).map_or(ANCHO, |m| m.a - m.de);
    let s = c.suyo;
    let mut poner = |x: f32, k: f32, sube: f32, espejo: bool| {
        let sitio = Sitio {
            x,
            k: s.k * k,
            sube,
            espejo,
            ..s
        };
        colocar(l, &e.sujeto, &tenue(svg, Suave), sitio);
    };
    match eco {
        Eco::Suyos => {
            let lejos = ancho * s.k * 0.5 + 9.0;
            poner(s.x + lejos, 0.62, 3.0, s.espejo);
            poner(s.x - lejos, 0.54, 5.0, !s.espejo);
        }
        Eco::Lejania => {
            let mut x = s.x + c.hueco * ancho * s.k * 0.5;
            for (k, sube) in [(0.60, 7.0), (0.36, 14.0), (0.22, 19.0)] {
                x += c.hueco * (ancho * s.k * k * 0.5 + 3.0);
                poner(x, k, sube, s.espejo);
                x += c.hueco * ancho * s.k * k * 0.5;
            }
        }
        Eco::Sombra => poner(s.x + c.hueco * 32.0, 1.9, -4.0, !s.espejo),
        Eco::Alto => {
            let (media, y) = (ancho * s.k * 0.5 + 3.0, 60.0 - s.sube);
            // Una ladera larga hacia el hueco y un corte por el otro lado.
            l.relleno(
                Medio,
                &format!(
                    "M{:.1} 62L{:.1} {y:.1}H{:.1}Q{:.1} {y:.1} {:.1} 62Z",
                    s.x - c.hueco * (media + 7.0),
                    s.x - c.hueco * media,
                    s.x + c.hueco * media,
                    s.x + c.hueco * (media + 16.0),
                    s.x + c.hueco * (media + 62.0),
                ),
            );
        }
    }
}

/// La forma que se lleva la luz detrás de quien sale.
fn marco(m: Marco, x: f32, k: f32) -> Lapiz {
    let mut l = Lapiz::default();
    match m {
        Marco::Disco => l.circulo(Lleno, [x, 60.0 - 31.0 * k], 29.0 * k),
        Marco::Arco => {
            let r = 24.0 * k;
            let y = 60.0 - 36.0 * k;
            l.relleno(
                Lleno,
                &format!(
                    "M{:.1} 62V{y:.1}a{r:.1} {r:.1} 0 0 1 {:.1} 0V62Z",
                    x - r,
                    r * 2.0
                ),
            );
        }
        Marco::Cuadro => {
            let (ancho, alto) = (66.0 * k, 44.0 / k);
            l.caja(Lleno, [x - ancho * 0.5, 53.0 - alto, ancho, alto], 4.0);
        }
        Marco::Medio => l.circulo(Lleno, [x, 60.0], 41.0 * k),
        Marco::Rombo => {
            let (dx, dy) = (39.0 * k, 32.0 * k);
            let y = 60.0 - dy;
            l.relleno(
                Lleno,
                &format!(
                    "M{x:.1} {:.1}L{:.1} {y:.1}L{x:.1} {:.1}L{:.1} {y:.1}Z",
                    y - dy,
                    x + dx,
                    y + dy,
                    x - dx
                ),
            );
        }
        Marco::Franja => l.relleno(
            Lleno,
            &format!("M{:.1} -3h38L{:.1} 62h-38Z", x - 3.0, x + 3.0),
        ),
        Marco::Torre => l.caja(Lleno, [x - 18.0 * k, -3.0, 36.0 * k, 66.0], 0.0),
    }
    l
}

/// Pone el marco debajo de quien sale. Donde se cruzan se cambian los papeles: él queda en hueco.
fn recortar(sujeto: &mut [u8], tapa: &mut [u8], m: &Lapiz, puntos: u32) {
    let (luz, _) = pintar(m.svg(), [0.0, ANCHO], puntos);
    for ((s, t), m) in sujeto.iter_mut().zip(tapa).zip(luz) {
        let (v, m16) = (u16::from(*s), u16::from(m));
        *s = ((v * (255 - m16) + (255 - v) * m16) / 255) as u8;
        *t = (*t).max(m);
    }
}

/// Lo que va por el mar de un título que no se entiende: no dice de qué va, solo que es mar.
const NAVEGAN: &[&str] = &[
    "barco",
    "isla_palmera",
    "ballena",
    "botella",
    "ancla",
    "iceberg",
    "crucero",
    "paloma",
];

/// Lo que no se entiende es mar: una cresta por palabra, tan alta como larga es. Cada obra tiene su manera de
/// levantarse.
fn oleaje(l: &mut Lapiz, e: &Escena, c: &Encuadre, azar: &mut Azar) {
    let crestas: Vec<f32> = e.oleaje.iter().map(|n| f32::from(*n).max(2.0)).collect();
    let suma: f32 = crestas.iter().map(|n| n + 3.0).sum::<f32>().max(1.0);
    let forma = azar.uno_de(&[0_u8, 1, 2, 3, 4]);
    let [lejos, corre] = c.paso;
    let alza = azar.entre(0.72, 1.12) * lejos;
    let quien = azar.toca(2).then(|| azar.uno_de(NAVEGAN));
    let largo = if quien.is_some() {
        azar.entre(52.0, 66.0)
    } else {
        azar.entre(78.0, 96.0)
    } * lejos;
    let como = if c.hueco < 0.0 {
        "translate(100 0) scale(-1 1)"
    } else {
        "translate(0 0)"
    };
    let desde = if quien.is_some() {
        1.0
    } else {
        50.0 - largo * 0.5
    };
    l.grupo(como, |l| {
        let mut x = desde;
        for (k, letras) in crestas.iter().enumerate() {
            let ancho = largo * (letras + 3.0) / suma;
            let alto = ((12.0 + letras * 4.0 + azar.entre(-3.0, 3.0)) * alza).min(54.0);
            let tono = if k % 2 == 0 { Lleno } else { Medio };
            cresta(l, forma, tono, [x, ancho, alto]);
            x += ancho;
        }
    });
    if let Some((quien, svg)) = quien.and_then(|q| Some((q, dibujo(q)?))) {
        let k = azar.entre(0.40, 0.54);
        let mide = medida(quien).map_or(ANCHO, |m| m.a - m.de) * k;
        let sitio = Sitio {
            x: 50.0 + c.hueco * ((47.0 - mide * 0.5).min(33.0) - corre.abs()),
            k,
            sube: if vuela(quien) { 27.0 } else { 1.0 },
            giro: 0.0,
            espejo: c.suyo.espejo,
        };
        colocar(l, quien, svg, sitio);
    }
}

/// Una cresta, de cinco maneras.
fn cresta(l: &mut Lapiz, forma: u8, tono: Tono, [x, ancho, alto]: [f32; 3]) {
    let (y, fin) = (60.0 - alto, x + ancho);
    match forma {
        // Se vuelca hacia un lado, como la del icono.
        0 => {
            let camino = format!(
                "M{:.1} 62Q{:.1} {:.1} {:.1} {y:.1}Q{:.1} {:.1} {:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}Q{:.1} {:.1} {:.1} 62Z",
                x - 3.0,
                x + ancho * 0.12,
                y + 4.0,
                x + ancho * 0.62,
                fin + 1.0,
                y,
                fin,
                y + alto * 0.34,
                x + ancho * 0.82,
                y + alto * 0.18,
                x + ancho * 0.72,
                y + alto * 0.42,
                x + ancho * 0.70,
                y + alto * 0.80,
                fin + 5.0,
            );
            l.relleno(tono, &camino);
            l.linea(
                Nada,
                1.8,
                &format!(
                    "M{:.1} 60Q{:.1} {:.1} {:.1} {:.1}",
                    x + ancho * 0.22,
                    x + ancho * 0.26,
                    y + alto * 0.4,
                    x + ancho * 0.58,
                    y + alto * 0.16
                ),
            );
        }
        // Escamas: arcos dentro de arcos.
        1 => {
            let (cx, rx) = (x + ancho * 0.5, ancho * 0.56);
            for (k, tono) in [(1.0, tono), (0.74, Nada), (0.58, tono), (0.30, Nada)] {
                l.elipse(tono, [cx, 62.0], [rx * k, alto * k]);
            }
        }
        // Picos, con la espuma aparte.
        2 => {
            let cx = x + ancho * 0.6;
            l.relleno(
                tono,
                &format!(
                    "M{:.1} 62Q{:.1} 56 {cx:.1} {y:.1}Q{:.1} 50 {:.1} 62Z",
                    x - 4.0,
                    x + ancho * 0.36,
                    x + ancho * 0.7,
                    fin + 4.0
                ),
            );
            l.circulo(Medio, [cx + ancho * 0.16, y - 1.0], 2.2);
        }
        // Un tubo: la ola que se cierra.
        3 => {
            let r = (alto * 0.5).min(ancho * 0.52);
            let [cx, cy] = [x + ancho * 0.5, 60.0 - alto + r];
            l.relleno(
                tono,
                &format!(
                    "M{:.1} 62Q{:.1} {cy:.1} {:.1} {cy:.1}H{:.1}V62Z",
                    x - 5.0,
                    x - 1.0,
                    cx - r,
                    cx
                ),
            );
            l.circulo(tono, [cx, cy], r);
            l.circulo(Nada, [cx + r * 0.22, cy + r * 0.12], r * 0.62);
            l.circulo(tono, [cx + r * 0.16, cy + r * 0.34], r * 0.24);
        }
        // Mar de fondo: cintas una encima de otra.
        _ => {
            let n = (alto / 11.0).round().max(1.0) as usize;
            for k in 0..n {
                let (cy, a) = (56.0 - 10.5 * k as f32, ancho * 0.5);
                let tono = if k == n - 1 { Lleno } else { tono };
                l.linea(
                    tono,
                    4.6,
                    &format!(
                        "M{x:.1} {cy:.1}q{:.1} -9 {a:.1} -2t{:.1} 0",
                        a * 0.5,
                        a - 2.0
                    ),
                );
            }
        }
    }
}

/// Lo que le pasa a quien sale. Va detrás de él, menos lo que flota alrededor.
fn gesto(l: &mut Lapiz, e: &Escena, azar: &mut Azar) {
    use std::f32::consts::TAU;
    const CENTRO: [f32; 2] = [50.0, 30.0];
    let rayos = |l: &mut Lapiz, n: usize, [de, a]: [f32; 2], grosor: f32, tono| {
        for k in 0..n {
            let (s, c) = (k as f32 * TAU / n as f32 + 0.13).sin_cos();
            l.linea(
                tono,
                grosor,
                &format!(
                    "M{:.1} {:.1}L{:.1} {:.1}",
                    50.0 + s * de,
                    30.0 - c * de,
                    50.0 + s * a,
                    30.0 - c * a
                ),
            );
        }
    };
    let mut alrededor = |n: usize| -> Vec<[f32; 3]> {
        (0..n)
            .map(|k| {
                let lado = if k % 2 == 0 { -1.0 } else { 1.0 };
                [
                    50.0 + lado * azar.entre(30.0, 47.0),
                    azar.entre(-1.0, 40.0),
                    azar.entre(0.75, 1.3),
                ]
            })
            .collect()
    };
    match e.gesto {
        Gesto::Ninguno => {}
        Gesto::Onda => {
            for (r, g) in [
                (35.0, 4.2),
                (46.0, 3.2),
                (58.0, 2.4),
                (72.0, 2.0),
                (90.0, 2.0),
            ] {
                l.aro(if r < 40.0 { Medio } else { Suave }, CENTRO, r, g);
            }
            rayos(l, 14, [38.0, 56.0], 2.4, Medio);
        }
        Gesto::Rayos => rayos(l, 18, [35.0, 74.0], 3.0, Suave),
        Gesto::Explosion => {
            l.estrella(Tono::Leve, CENTRO, [58.0, 36.0], 13);
            l.estrella(Suave, CENTRO, [46.0, 30.0], 13);
        }
        Gesto::Velocidad => {
            for [x, y, k] in alrededor(12) {
                l.linea(
                    Suave,
                    2.4,
                    &format!("M{:.1} {:.1}h{:.1}", x - 26.0, y + 8.0, 34.0 * k),
                );
            }
        }
        Gesto::Destellos => {
            for [x, y, k] in alrededor(7) {
                l.estrella(Medio, [x, y], [6.0 * k, 1.9 * k], 4);
            }
        }
        Gesto::Corazones => {
            for [x, y, k] in alrededor(6) {
                l.grupo(&format!("translate({x:.1} {y:.1}) scale({k:.2})"), |l| {
                    l.relleno(Medio, "M0 6Q-9 0 -6 -4Q-3 -7 0 -3Q3 -7 6 -4Q9 0 0 6Z");
                });
            }
        }
        Gesto::Humo => {
            for (k, r) in [5.0, 6.5, 8.0, 9.5, 11.0].into_iter().enumerate() {
                let k = k as f32;
                l.circulo(
                    Suave,
                    [66.0 + 9.5 * k, 12.0 - 3.2 * k + azar.entre(-1.5, 1.5)],
                    r,
                );
            }
        }
        Gesto::Notas => {
            for (i, [x, y, k]) in alrededor(4).into_iter().enumerate() {
                l.grupo(&format!("translate({x:.1} {y:.1}) scale({k:.2})"), |l| {
                    l.elipse(Medio, [-3.0, 6.0], [3.6, 2.7]);
                    l.linea(
                        Medio,
                        2.0,
                        if i % 2 == 0 {
                            "M0 6V-7Q5 -5 6 1"
                        } else {
                            "M0 6V-7L9 -9V3"
                        },
                    );
                    if i % 2 == 1 {
                        l.elipse(Medio, [6.0, 3.6], [3.6, 2.7]);
                    }
                });
            }
        }
        Gesto::Burbujas => {
            for [x, y, k] in alrededor(9) {
                l.aro(Medio, [x, y + 6.0], 3.0 * k, 1.7);
            }
        }
        Gesto::Foco => {
            l.relleno(Tono::Leve, "M42 -2H58L90 62H10Z");
            l.elipse(Suave, [50.0, 60.0], [40.0, 5.0]);
        }
        Gesto::Reflejo => {
            for k in 0..6 {
                let ancho = 34.0 - 3.6 * k as f32 + azar.entre(-5.0, 5.0);
                l.linea(
                    Medio,
                    2.0,
                    &format!(
                        "M{:.1} {:.1}h{ancho:.1}",
                        50.0 - ancho * 0.5,
                        47.0 + 2.6 * k as f32
                    ),
                );
            }
        }
    }
}

/// Cuánto tapa quien sale contando un hueco alrededor: separado de lo de detrás se lee la silueta.
fn con_hueco(tapa: &[u8], ancho: usize, hueco: usize) -> Vec<u8> {
    let alto = tapa.len() / ancho;
    let mayor = |de: &[u8], largo: usize, salto: usize, desde: usize, i: usize| {
        (i.saturating_sub(hueco)..=(i + hueco).min(largo - 1))
            .map(|j| de[desde + j * salto])
            .max()
            .unwrap_or(0)
    };
    let mut a_lo_ancho = vec![0; tapa.len()];
    for y in 0..alto {
        for x in 0..ancho {
            a_lo_ancho[y * ancho + x] = mayor(tapa, ancho, 1, y * ancho, x);
        }
    }
    let mut hay = vec![0; tapa.len()];
    for x in 0..ancho {
        for y in 0..alto {
            hay[y * ancho + x] = mayor(&a_lo_ancho, alto, ancho, x, y);
        }
    }
    hay
}

/// Lo de detrás, sin lo que tapa quien sale, en dos mitades una sobre otra.
pub(crate) fn en_mitades(detras: &[u8], ancho: usize, tapa: &[u8], detalle: Detalle) -> Vec<u8> {
    let tapa = con_hueco(tapa, ancho, if detalle == Detalle::Todo { 5 } else { 3 });
    // Un punto de lo de detrás son dos de los de quien sale; el lienzo de este empieza en su sitio.
    let desde = (-fondo::DE * ancho as f32 / ANCHO / 2.0) as usize;
    let filas = detras.len() / (ancho * 2);
    let mut hay = vec![0; ancho * filas * 2];
    for y in 0..filas {
        for x in 0..ancho * 2 {
            // Más vivo que un detalle de quien sale: aquí un tono suave es una montaña entera y tiene que verse.
            let mut v = (u16::from(detras[y * ancho * 2 + x]) * 3 / 2).min(190);
            if let Some(sx) = x.checked_sub(desde).map(|x| x * 2).filter(|x| *x < ancho) {
                v = v * (255 - u16::from(tapa[y * 2 * ancho + sx])) / 255;
            }
            let (x, y) = if x < ancho {
                (x, y)
            } else {
                (x - ancho, y + filas)
            };
            hay[y * ancho + x] = v as u8;
        }
    }
    hay
}

impl Mapa {
    /// Dibuja la escena. Tarda del orden de un milisegundo: se hace fuera del hilo de la ventana.
    #[must_use]
    pub fn de(e: &Escena, detalle: Detalle) -> Self {
        let mut azar = Azar::nuevo(e.semilla);
        let c = Encuadre::de(e);
        let puntos: u32 = if detalle == Detalle::Todo { 200 } else { 100 };
        let ancho = puntos as usize;
        let suyo = protagonista(e, &c, &mut azar);
        let (mut sujeto, mut tapa) = pintar(suyo.svg(), [0.0, ANCHO], puntos);
        if let Some((m, k)) = c.marco {
            recortar(&mut sujeto, &mut tapa, &marco(m, c.suyo.x, k), puntos);
        }
        let [de, a] = bordes(&tapa, ancho).unwrap_or([0.0, ANCHO]);

        let ocupado = |[x, y]: [f32; 2], radio: f32| -> f32 {
            let k = puntos as f32 / ANCHO;
            let alto = tapa.len() / ancho;
            let limite = |v: f32, tope: usize| (v * k).clamp(0.0, tope as f32) as usize;
            let (x0, x1) = (limite(x - radio, ancho), limite(x + radio, ancho));
            let (y0, y1) = (
                limite(y - radio - ARRIBA, alto),
                limite(y + radio - ARRIBA, alto),
            );
            (y0..y1)
                .flat_map(|y| &tapa[y * ancho + x0..y * ancho + x1])
                .map(|a| f32::from(*a))
                .sum()
        };
        let mut detras = Lapiz::default();
        fondo::cielo(&mut detras, e, c.astro, &mut azar, ocupado);
        // Las cuevas y los muros van de arriba abajo; lo demás crece desde el suelo.
        let alto = if e.lugar.cerrado() { 1.0 } else { c.relieve };
        let lado = if c.sitio_en_espejo { -1.0 } else { 1.0 };
        let como = format!("translate(50 60) scale({lado} {alto:.2}) translate(-50 -60)");
        detras.grupo(&como, |l| fondo::sitio(l, e.lugar, &mut azar));
        fondo::tiempo(&mut detras, e.tiempo, &mut azar);
        eco(&mut detras, e, &c);
        if let Some(que) = c.delante {
            fondo::delante(&mut detras, que, c.hueco, &mut azar);
        }
        // Lo que le pasa, le pasa a él, esté donde esté.
        detras.grupo(&format!("translate({:.1} 0)", c.suyo.x - 50.0), |l| {
            gesto(l, e, &mut azar);
        });
        let (de_detras, _) = pintar(detras.svg(), [fondo::DE, fondo::A - fondo::DE], puntos * 2);

        let mitades = en_mitades(&de_detras, ancho, &tapa, detalle);
        Self {
            ancho: puntos,
            alto: (sujeto.len() / ancho) as u32,
            sujeto,
            detras: mitades,
            // Desde el medio, que es por donde se encoge en un sitio estrecho.
            ocupa: ((50.0 - de).max(a - 50.0) * 2.0 / ANCHO).clamp(0.2, 1.0),
        }
    }

    /// El que se guardó con [`Self::rgba`].
    #[must_use]
    pub fn de_rgba(ancho: u32, alto: u32, rgba: &[u8], ocupa: f32) -> Option<Self> {
        let puntos = rgba.as_chunks::<4>().0;
        if ancho == 0 || alto < 2 || puntos.len() != ancho as usize * alto as usize {
            return None;
        }
        let (sujeto, detras) = puntos.iter().map(|[s, d, ..]| (*s, *d)).unzip();
        Some(Self {
            ancho,
            alto,
            sujeto,
            detras,
            ocupa: ocupa.clamp(0.2, 1.0),
        })
    }

    /// Los puntos tal como los lee el sombreador.
    #[must_use]
    pub fn rgba(&self) -> Vec<u8> {
        self.sujeto
            .iter()
            .zip(&self.detras)
            .flat_map(|(s, d)| [*s, *d, 0, 255])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acabado::densidades;
    use crate::{Clase, Obra, entender, semilla};

    fn escena(titulo: &str, variacion: u16) -> Escena {
        let obra = Obra {
            titulo,
            clase: Clase::Pelicula,
            genero: None,
            autor: None,
            variacion,
            ambiente: false,
        };
        entender(&obra).escena
    }

    /// Lo distintas que son dos, de 0 a 1.
    fn distancia(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>() / a.len() as f32
    }

    #[test]
    fn un_mapa_se_guarda_y_se_vuelve_a_leer_igual() {
        let mapa = Mapa::de(&escena("Metropolis", 0), Detalle::Poco);
        let otra = Mapa::de_rgba(mapa.ancho, mapa.alto, &mapa.rgba(), mapa.ocupa);
        assert_eq!(otra.as_ref(), Some(&mapa));
        assert_eq!(Mapa::de_rgba(100, 62, &[0; 8], 1.0), None);
    }

    #[test]
    fn todos_los_dibujos_se_pintan_y_se_ven_en_pequeno() {
        for sujeto in crate::sujetos() {
            let e = Escena {
                sujeto: sujeto.to_owned(),
                ..escena("Zzyzx", 0)
            };
            let mapa = Mapa::de(&e, Detalle::Poco);
            assert_eq!((mapa.ancho, mapa.alto), (100, 62), "{sujeto}");
            assert_eq!(mapa.detras.len(), mapa.sujeto.len());
            let vivos = mapa.sujeto.iter().filter(|v| **v > 60).count();
            assert!(vivos > 300, "{sujeto}: solo {vivos} puntos");
        }
    }

    /// Tres de algo ancho no salen diminutos: el de delante se ve casi como si fuera solo, y se nota que hay más.
    #[test]
    fn varios_de_algo_ancho_llevan_uno_delante() {
        let vivos = |sujeto: &str, cuantos| {
            let e = Escena {
                sujeto: sujeto.to_owned(),
                companero: None,
                cuantos,
                ..escena("Zzyzx", 0)
            };
            let mapa = Mapa::de(&e, Detalle::Poco);
            let mas_de = |v: u8| mapa.sujeto.iter().filter(|p| **p > v).count();
            [mas_de(225), mas_de(150)]
        };
        for sujeto in ["dragon", "tren", "coche", "ballena", "lobo", "corona"] {
            // Los puntos que lleva a tamaño natural: uno por medida del lienzo.
            let m = medida(sujeto).unwrap();
            let entero = (m.masa * (m.a - m.de) * (60.0 - m.arriba)) as usize;
            for cuantos in [3, 4, 7] {
                let [delante, todos] = vivos(sujeto, cuantos);
                // En fila se quedaban en la décima parte.
                assert!(
                    delante * 6 > entero,
                    "{cuantos} de {sujeto}: {delante} de {entero}"
                );
                assert!(
                    todos * 10 > delante * 13,
                    "{cuantos} de {sujeto}: solo se ve uno"
                );
            }
        }
    }

    /// Cada sitio tiene varias formas, y ninguna se queda en nada en lo que se ve de una fila.
    #[test]
    fn todas_las_formas_de_un_sitio_se_ven() {
        for lugar in crate::Lugar::TODOS.iter().skip(1) {
            for semilla in 0..40 {
                let mut l = Lapiz::default();
                fondo::sitio(&mut l, *lugar, &mut Azar::nuevo(semilla));
                let (luz, _) = pintar(l.svg(), [-5.0, 110.0], 110);
                let hay = luz.iter().filter(|v| **v > 30).count();
                assert!(hay > 60, "{lugar:?}, {semilla}: {hay} puntos");
            }
        }
    }

    #[test]
    fn la_misma_escena_da_el_mismo_mapa_y_otra_temporada_no() {
        let mapa = |v| Mapa::de(&escena("Dune", v), Detalle::Todo);
        assert_eq!(mapa(1), mapa(1));
        assert_ne!(mapa(1), mapa(2));
        assert_eq!(mapa(1).rgba().len(), 200 * 124 * 4);
    }

    #[test]
    fn quien_sale_se_separa_de_lo_de_detras() {
        let mapa = Mapa::de(&escena("Metrópolis", 0), Detalle::Todo);
        // En el centro de los dos lienzos no hay nada detrás de lo que tapa quien sale.
        let (ancho, filas) = (200, 62);
        for y in 0..filas {
            for x in 0..50 {
                let suyo = mapa.sujeto[y * 2 * ancho + x * 2];
                let detras = mapa.detras[y * ancho + 150 + x];
                assert!(suyo < 200 || detras < 60, "{x}, {y}: {suyo} sobre {detras}");
            }
        }
    }

    /// Mil obras muy conocidas, tal como se verían en una búsqueda: ninguna puede confundirse con otra.
    #[test]
    fn mil_obras_no_se_parecen() {
        const LISTON: f32 = 0.035;
        let titulos = include_str!("../datos/famosos.tsv").lines().take(1_000);
        let todas: Vec<(&str, Vec<f32>)> = titulos
            .filter_map(|l| l.split('\t').next())
            .map(|t| {
                let mapa = Mapa::de(&escena(t, 0), Detalle::Poco);
                (t, densidades(&mapa, semilla(t), [56.0, 40.0]))
            })
            .collect();
        let (mut iguales, mut vecinas) = (Vec::new(), 0);
        let mut suma = 0.0;
        for (i, (t, d)) in todas.iter().enumerate() {
            for (j, (otro, suyo)) in todas.iter().enumerate().skip(i + 1) {
                let lejos = distancia(d, suyo);
                if t != otro && lejos < LISTON {
                    iguales.push((*t, *otro, lejos));
                }
                if j <= i + 10 {
                    suma += lejos;
                    vecinas += 1;
                }
            }
        }
        let media = suma / vecinas as f32;
        println!(
            "{} por debajo del listón; las vecinas, a {media:.3} de media",
            iguales.len()
        );
        assert!(media > 0.10, "las vecinas se parecen: {media}");
        assert!(iguales.len() <= 5, "{iguales:?}");
    }
}
