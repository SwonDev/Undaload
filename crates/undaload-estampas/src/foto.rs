//! De una imagen de verdad a un mapa: se encuadra lo que importa, se separa de lo de detrás y se deja en los
//! mismos pocos tonos con los que se dibuja lo demás. Tiene que parecer nuestra, no una foto con filtro.

use crate::fondo;
use crate::mapa::{ALTO, ANCHO, Detalle, Mapa, en_mitades};

/// Un rectángulo de la imagen, de 0 a 1: dónde empieza y cuánto mide.
pub type Zona = [f32; 4];

/// Lo que se ha visto en una imagen. Todo es opcional: sin nada, manda lo que más contrasta.
#[derive(Clone, Debug, Default)]
pub struct Mirada {
    pub caras: Vec<Zona>,
    /// Lo escrito: el título de una carátula, que no se dibuja.
    pub letras: Vec<Zona>,
    /// Dónde se va la vista.
    pub llama: Vec<Zona>,
    /// La figura separada del fondo: ancho, alto y un byte por punto.
    pub figura: Option<(usize, usize, Vec<u8>)>,
}

/// La imagen en gris, de 0 a 1, ya sin color.
struct Gris {
    ancho: usize,
    alto: usize,
    luz: Vec<f32>,
}

impl Gris {
    fn de(ancho: usize, alto: usize, rgba: &[u8]) -> Self {
        let luz = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[r, g, b, a]| {
                let l = 0.299 * f32::from(*r) + 0.587 * f32::from(*g) + 0.114 * f32::from(*b);
                l * f32::from(*a) / (255.0 * 255.0)
            })
            .collect();
        Self { ancho, alto, luz }
    }

    /// Lo que hay de media en ese trozo de la imagen, de 0 a 1. Fuera, nada.
    fn media(&self, [x, y, w, h]: Zona) -> Option<f32> {
        media(&self.luz, self.ancho, self.alto, [x, y, w, h], |v| *v)
    }
}

fn media<T>(
    de: &[T],
    ancho: usize,
    alto: usize,
    [x, y, w, h]: Zona,
    valor: impl Fn(&T) -> f32,
) -> Option<f32> {
    if x + w <= 0.0 || y + h <= 0.0 || x >= 1.0 || y >= 1.0 {
        return None;
    }
    let en = |v: f32, tope: usize| (v * tope as f32).clamp(0.0, tope as f32);
    let (x0, y0) = (en(x, ancho) as usize, en(y, alto) as usize);
    let x1 = (en(x + w, ancho).ceil() as usize).clamp(x0 + 1, ancho.max(x0 + 1));
    let y1 = (en(y + h, alto).ceil() as usize).clamp(y0 + 1, alto.max(y0 + 1));
    let (mut suma, mut n) = (0.0, 0.0);
    for fila in y0..y1.min(alto) {
        for v in &de[fila * ancho + x0.min(ancho - 1)..fila * ancho + x1.min(ancho)] {
            suma += valor(v);
            n += 1.0;
        }
    }
    (n > 0.0).then_some(suma / n)
}

/// Cuánto de la zona `a` queda dentro de `b`.
fn dentro(a: Zona, b: Zona) -> f32 {
    let largo = |i: usize| (a[i] + a[i + 2]).min(b[i] + b[i + 2]) - a[i].max(b[i]);
    let (x, y) = (largo(0).max(0.0), largo(1).max(0.0));
    x * y / (a[2] * a[3]).max(1e-6)
}

fn juntas(zonas: &[Zona]) -> Option<Zona> {
    zonas.iter().copied().reduce(|a, b| {
        let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
        [
            x,
            y,
            (a[0] + a[2]).max(b[0] + b[2]) - x,
            (a[1] + a[3]).max(b[1] + b[3]) - y,
        ]
    })
}

/// El rectángulo que ocupa la figura.
fn de_la_figura((ancho, alto, tapa): &(usize, usize, Vec<u8>)) -> Option<Zona> {
    let puntos = tapa.iter().enumerate().filter(|(_, v)| **v > 127);
    let [mut x0, mut y0, mut x1, mut y1] = [*ancho, *alto, 0, 0];
    let mut n = 0;
    for (i, _) in puntos {
        let (x, y) = (i % ancho, i / ancho);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        n += 1;
    }
    // Una mota no es una figura, y casi toda la imagen, tampoco.
    let parte = n as f32 / (ancho * alto) as f32;
    (0.02..0.92).contains(&parte).then(|| {
        let (w, h) = (*ancho as f32, *alto as f32);
        [
            x0 as f32 / w,
            y0 as f32 / h,
            (x1 - x0) as f32 / w,
            (y1 - y0) as f32 / h,
        ]
    })
}

/// Qué trozo de la imagen se enseña, con la forma de una miniatura.
fn encuadre(g: &Gris, m: &Mirada) -> Zona {
    let forma = (ANCHO / ALTO) * g.alto as f32 / g.ancho as f32;
    // El mayor trozo con esa forma que cabe, en partes de la imagen.
    let cabe = if forma >= 1.0 {
        [1.0, 1.0 / forma]
    } else {
        [forma, 1.0]
    };
    let figura = m.figura.as_ref().and_then(de_la_figura);
    // Una cara con su cuerpo dice más que la cara sola: se deja aire alrededor.
    let caras: Vec<Zona> = m
        .caras
        .iter()
        .map(|[x, y, w, h]| [x - w * 0.9, y - h * 0.55, w * 2.8, h * 2.5])
        .collect();
    let importa = juntas(&caras).or(figura).or_else(|| juntas(&m.llama));
    let Some(importa) = importa else {
        return [
            (1.0 - cabe[0]) * 0.5,
            (1.0 - cabe[1]) * 0.4,
            cabe[0],
            cabe[1],
        ];
    };
    let k = (1.08 * (importa[2] / cabe[0]).max(importa[3] / cabe[1])).clamp(0.42, 1.0);
    let [w, h] = cabe.map(|c| c * k);
    // Con la figura separada se puede salir de la imagen para ponerla en medio: fuera no hay nada.
    let fuera = if figura.is_some() { 0.45 } else { 0.0 };
    // Entre los que cogen lo que importa, el que menos letras lleva.
    let mut mejor = ([0.0, 0.0, w, h], f32::MIN);
    for fila in 0..=20 {
        for columna in 0..=20 {
            let por_ancho = (1.0 - w + 2.0 * fuera * w) * columna as f32 / 20.0 - fuera * w;
            let z = [por_ancho, (1.0 - h) * fila as f32 / 20.0, w, h];
            let centro =
                |i: usize| (importa[i] + importa[i + 2] * 0.5 - z[i] - z[i + 2] * 0.5).abs();
            let letras: f32 = m
                .letras
                .iter()
                .map(|l| dentro(*l, z) * (l[2] * l[3]).sqrt())
                .sum();
            // De alguien se corta antes por los pies que por la cabeza.
            let cabeza = (z[1] - importa[1]).max(0.0);
            let vale = 3.0 * dentro(importa, z)
                - 1.6 * letras
                - 1.4 * centro(0)
                - 0.3 * centro(1)
                - 2.0 * cabeza;
            if vale > mejor.1 {
                mejor = (z, vale);
            }
        }
    }
    mejor.0
}

/// Suaviza sin perder los bordes: el valor de en medio de los nueve de alrededor.
fn limpiar(de: &[f32], ancho: usize) -> Vec<f32> {
    let alto = de.len() / ancho;
    let mut hay = de.to_vec();
    for y in 1..alto - 1 {
        for x in 1..ancho - 1 {
            let mut nueve: [f32; 9] =
                std::array::from_fn(|k| de[(y + k / 3 - 1) * ancho + x + k % 3 - 1]);
            nueve.sort_by(f32::total_cmp);
            hay[y * ancho + x] = nueve[4];
        }
    }
    hay
}

/// La media de un cuadrado alrededor de cada punto.
fn borrosa(de: &[f32], ancho: usize, radio: usize) -> Vec<f32> {
    let alto = de.len() / ancho;
    let pasada = |de: &[f32], largo: usize, otros: usize, salto: usize, entre: usize| {
        let mut hay = vec![0.0; de.len()];
        for o in 0..otros {
            let en = |i: usize| de[o * entre + i.min(largo - 1) * salto];
            let mut suma: f32 = (0..=radio).map(en).sum::<f32>() + en(0) * radio as f32;
            for i in 0..largo {
                hay[o * entre + i * salto] = suma / (2 * radio + 1) as f32;
                suma += en(i + radio + 1) - en(i.saturating_sub(radio));
            }
        }
        hay
    };
    let a_lo_ancho = pasada(de, ancho, alto, 1, ancho);
    pasada(&a_lo_ancho, alto, ancho, ancho, 1)
}

/// El valor por debajo del que queda esa parte de los puntos.
fn corte(valores: &mut [f32], parte: f32) -> f32 {
    if valores.is_empty() {
        return 0.0;
    }
    let i = ((valores.len() - 1) as f32 * parte) as usize;
    *valores.select_nth_unstable_by(i, f32::total_cmp).1
}

fn escalon(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// En pocos tonos, como un dibujo: los saltos quedan limpios y entre medias no hay degradados.
fn en_tonos(v: f32, tonos: &[f32]) -> f32 {
    let x = v.clamp(0.0, 1.0) * (tonos.len() - 1) as f32;
    let i = (x as usize).min(tonos.len() - 2);
    tonos[i] + (tonos[i + 1] - tonos[i]) * escalon(0.38, 0.62, x - i as f32)
}

impl Mapa {
    /// El de una imagen, con lo que se ha visto en ella. Nada si a este tamaño no se iba a leer: un rótulo, una
    /// textura, una imagen toda del mismo tono.
    #[must_use]
    pub fn de_foto(
        ancho: usize,
        alto: usize,
        rgba: &[u8],
        mirada: &Mirada,
        detalle: Detalle,
    ) -> Option<Self> {
        if ancho < 8 || alto < 8 || rgba.len() != ancho * alto * 4 {
            return None;
        }
        let g = Gris::de(ancho, alto, rgba);
        // Sin nadie ni nada que se separe del fondo no queda silueta: dice más la escena de su título.
        if mirada.caras.is_empty() && mirada.figura.as_ref().and_then(de_la_figura).is_none() {
            return None;
        }
        let z = encuadre(&g, mirada);
        // Y un rótulo no es un dibujo.
        let escrito: f32 = mirada.letras.iter().map(|l| dentro(z, *l)).sum();
        let mucho = if mirada.letras.len() > 1 { 0.12 } else { 0.40 };
        if escrito > mucho && mirada.caras.is_empty() {
            return None;
        }
        let puntos: usize = if detalle == Detalle::Todo { 200 } else { 100 };
        let filas = (puntos as f32 * ALTO / ANCHO).round() as usize;
        let paso = [z[2] / puntos as f32, z[3] / filas as f32];
        let en = |x: f32, y: f32| [z[0] + x * paso[0], z[1] + y * paso[1], paso[0], paso[1]];

        let sitios = || (0..filas).flat_map(|y| (0..puntos).map(move |x| (x as f32, y as f32)));
        let luz: Vec<f32> = sitios()
            .map(|(x, y)| g.media(en(x, y)).unwrap_or(0.0))
            .collect();
        let tapa: Option<Vec<f32>> = mirada
            .figura
            .as_ref()
            .filter(|f| de_la_figura(f).is_some())
            .map(|(w, h, v)| {
                sitios()
                    .map(|(x, y)| {
                        media(v, *w, *h, en(x, y), |v| f32::from(*v) / 255.0).unwrap_or(0.0)
                    })
                    .collect()
            });
        let letras: Vec<f32> = sitios()
            .map(|(x, y)| {
                let aqui = en(x, y);
                let en_letra = mirada
                    .letras
                    .iter()
                    .map(|l| dentro(aqui, *l))
                    .fold(0.0, f32::max);
                let en_cara = mirada
                    .caras
                    .iter()
                    .map(|c| dentro(aqui, *c))
                    .fold(0.0, f32::max);
                1.0 - en_letra * (1.0 - en_cara)
            })
            .collect();

        // El contraste, por zonas: una cara en sombra se lee igual que una al sol.
        let radio = puntos / 9;
        let medias = borrosa(&luz, puntos, radio);
        let cuadrados: Vec<f32> = luz.iter().map(|v| v * v).collect();
        let cuadradas = borrosa(&cuadrados, puntos, radio);
        let (bajo, alta) = (corte(&mut luz.clone(), 0.04), corte(&mut luz.clone(), 0.96));
        if alta - bajo < 0.04 {
            return None;
        }
        let tono: Vec<f32> = (0..luz.len())
            .map(|i| {
                let desvio = (cuadradas[i] - medias[i] * medias[i]).max(0.0).sqrt();
                let de_zona = 0.5 + (luz[i] - medias[i]) / (3.2 * desvio + 0.10);
                let de_todo = (luz[i] - bajo) / (alta - bajo);
                0.62 * de_zona + 0.38 * de_todo
            })
            .collect();
        let tono = limpiar(&tono, puntos);

        // Quien sale lleva la luz. Si es lo oscuro de la imagen, se le da la vuelta: un personaje negro
        // sobre blanco sería un agujero.
        let media_de = |dentro: bool| {
            let (mut suma, mut n) = (0.0, 0.001);
            for (i, v) in luz.iter().enumerate() {
                let t = tapa.as_ref().map_or(1.0, |t| t[i]);
                let peso = if dentro { t } else { 1.0 - t };
                suma += v * peso;
                n += peso;
            }
            suma / n
        };
        let de_fondo = media_de(false);
        let al_reves = if tapa.is_some() {
            media_de(true) + 0.08 < media_de(false)
        } else {
            media_de(true) > 0.66
        };
        const FIGURA: &[f32] = &[0.0, 0.36, 0.70, 1.0];
        const DETRAS: &[f32] = &[0.0, 0.0, 0.13, 0.24];
        let mut sujeto = vec![0; luz.len()];
        for (i, v) in sujeto.iter_mut().enumerate() {
            let t = if al_reves { 1.0 - tono[i] } else { tono[i] };
            let figura = tapa.as_ref().map_or(1.0, |t| escalon(0.3, 0.7, t[i]));
            // Sin figura separada, los lados se funden con el cielo.
            let x = (i % puntos) as f32 / puntos as f32;
            let borde = if tapa.is_some() {
                1.0
            } else {
                escalon(0.0, 0.16, x.min(1.0 - x))
            };
            // Lo más oscuro de la figura también es figura: que no se le vean huecos.
            let suelo = if tapa.is_some() { 0.20 } else { 0.0 };
            let d = (suelo + (1.0 - suelo) * en_tonos(t, FIGURA)) * figura * borde * letras[i];
            *v = (d * 255.0).round() as u8;
        }

        // Lo de detrás sigue por los lados con lo que quede de imagen, y se va apagando.
        let (a, h) = (puntos * 2, filas / 2);
        let mide = [
            z[2] * (fondo::A - fondo::DE) / ANCHO / a as f32,
            z[3] / h as f32,
        ];
        let desde = z[0] + z[2] * fondo::DE / ANCHO;
        let detras: Vec<u8> = (0..h)
            .flat_map(|y| (0..a).map(move |x| (x, y)))
            .map(|(x, y)| {
                if tapa.is_none() {
                    return 0;
                }
                let zona = [
                    desde + x as f32 * mide[0],
                    z[1] + y as f32 * mide[1],
                    mide[0],
                    mide[1],
                ];
                let Some(v) = g.media(zona) else { return 0 };
                let fuera = zona[0].min(1.0 - zona[0]).max(0.0);
                // Lo corriente del fondo se deja en nada: solo asoma lo que destaca de él.
                let v = (if al_reves { de_fondo - v } else { v - de_fondo }) / (alta - bajo) + 0.42;
                (en_tonos(v, DETRAS) * escalon(0.0, 0.10, fuera) * 255.0) as u8
            })
            .collect();
        let tapa: Vec<u8> = sujeto
            .iter()
            .map(|v| if *v > 30 { 255 } else { 0 })
            .collect();
        let ocupa = crate::mapa::bordes(&tapa, puntos).map_or(1.0, |[de, a]| {
            // Lo que se sale de en medio también tiene que caber.
            (2.0 * (50.0 - de).max(a - 50.0) / ANCHO).clamp(0.3, 1.0)
        });
        Some(Self {
            ancho: puntos as u32,
            alto: filas as u32,
            detras: en_mitades(&detras, puntos, &tapa, detalle),
            sujeto,
            ocupa,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LADO: usize = 120;

    /// Una imagen gris con un círculo de otro gris, y la figura que Vision separaría.
    fn con_circulo(fondo: u8, circulo: u8) -> (Vec<u8>, Mirada) {
        let dentro = |i: usize| {
            let (x, y) = ((i % LADO) as f32 - 60.0, (i / LADO) as f32 - 60.0);
            x.hypot(y) < 34.0
        };
        let rgba = (0..LADO * LADO)
            .flat_map(|i| {
                let v = if dentro(i) { circulo } else { fondo };
                [v, v, v, 255]
            })
            .collect();
        let figura = (0..LADO * LADO)
            .map(|i| if dentro(i) { 255 } else { 0 })
            .collect();
        let mirada = Mirada {
            figura: Some((LADO, LADO, figura)),
            ..Mirada::default()
        };
        (rgba, mirada)
    }

    #[test]
    fn la_figura_lleva_la_luz_aunque_sea_lo_oscuro() {
        for (fondo, circulo) in [(20, 220), (235, 30)] {
            let (rgba, mirada) = con_circulo(fondo, circulo);
            let mapa = Mapa::de_foto(LADO, LADO, &rgba, &mirada, Detalle::Todo).unwrap();
            let en = |x: usize, y: usize| mapa.sujeto[y * 200 + x];
            assert!(en(100, 62) > 90, "{fondo}/{circulo}: {}", en(100, 62));
            assert_eq!(
                en(4, 62),
                0,
                "{fondo}/{circulo}: fuera de la figura no hay nada"
            );
            assert!(mapa.ocupa < 0.9);
        }
    }

    #[test]
    fn sin_silueta_no_hay_dibujo() {
        let (rgba, _) = con_circulo(20, 220);
        let ver = |m: &Mirada| Mapa::de_foto(LADO, LADO, &rgba, m, Detalle::Poco);
        assert!(
            ver(&Mirada::default()).is_none(),
            "nadie se separa del fondo"
        );
        let (_, con_figura) = con_circulo(20, 220);
        let rotulo = Mirada {
            letras: vec![[0.2, 0.3, 0.6, 0.2], [0.2, 0.55, 0.6, 0.2]],
            ..con_figura.clone()
        };
        assert!(ver(&rotulo).is_none(), "es un rótulo");
        let (lisa, _) = con_circulo(90, 90);
        assert!(Mapa::de_foto(LADO, LADO, &lisa, &con_figura, Detalle::Poco).is_none());
        assert!(Mapa::de_foto(LADO, 7, &rgba, &con_figura, Detalle::Poco).is_none());
    }

    #[test]
    fn una_cara_se_encuadra_y_las_letras_se_quedan_fuera() {
        let (rgba, mut mirada) = con_circulo(20, 220);
        let g = Gris::de(LADO, LADO, &rgba);
        mirada.figura = None;
        mirada.caras = vec![[0.6, 0.1, 0.15, 0.2]];
        mirada.letras = vec![[0.0, 0.7, 1.0, 0.25]];
        let z = encuadre(&g, &mirada);
        assert!(dentro(mirada.caras[0], z) > 0.99, "{z:?}");
        assert!(dentro(mirada.letras[0], z) < 0.1, "{z:?}");
    }
}
