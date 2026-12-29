//! FITS, lo que guardan los telescopios: medidas de luz, no colores. Se aclara como hacen los programas de astronomía,
//! para que se vea a la vez lo débil y lo que brilla.

use super::Mapa;
use crate::{Falla, Res};

const BLOQUE: usize = 2880;
const FICHA: usize = 80;
/// Partes que se miran buscando una imagen.
const MAX_PARTES: usize = 256;
/// Medidas con las que se decide qué es negro y qué es blanco.
const MUESTRA: usize = 100_000;

pub(super) fn lo_es(cabeza: &[u8]) -> bool {
    let valor = cabeza.strip_prefix(b"SIMPLE  =").and_then(|r| r.get(..71));
    // Detrás puede ir un comentario.
    valor.is_some_and(|v| v.split(|c| *c == b'/').next().unwrap_or(v).trim_ascii() == b"T")
}

/// Lo que dice la cabecera de una parte.
#[derive(Default)]
struct Parte {
    bits: i64,
    ejes: Vec<usize>,
    /// Lo que va detrás de los datos, y cuántas veces se repite todo.
    detras: usize,
    veces: usize,
    escala: f64,
    cero: f64,
    /// El número que quiere decir que ahí no hay medida.
    hueco: Option<f64>,
    es_imagen: bool,
}

impl Parte {
    /// La de `b`, y dónde empiezan sus datos.
    fn leer(b: &[u8]) -> Option<(Self, usize)> {
        let mut p = Self {
            veces: 1,
            escala: 1.0,
            ..Self::default()
        };
        for (i, ficha) in b.as_chunks::<FICHA>().0.iter().enumerate().take(1 << 20) {
            let clave = ficha[..8].trim_ascii();
            if clave == b"END" {
                return Some((p, ((i + 1) * FICHA).next_multiple_of(BLOQUE)));
            }
            if &ficha[8..10] != b"= " {
                continue;
            }
            let valor = String::from_utf8_lossy(&ficha[10..]);
            let valor = valor.split('/').next().unwrap_or("").trim();
            // Los de Fortran escriben «1.0D3».
            let n = || {
                let n = valor.replace(['D', 'd'], "E").parse::<f64>().ok();
                n.filter(|n| n.is_finite())
            };
            let entero = || n().filter(|n| (0.0..1e12).contains(n)).map(|n| n as usize);
            match clave {
                b"SIMPLE" => p.es_imagen = valor == "T",
                b"XTENSION" => p.es_imagen = valor.trim_matches(['\'', ' ']) == "IMAGE",
                b"BITPIX" => p.bits = n()? as i64,
                b"NAXIS" => p.ejes = vec![0; entero()?.min(999)],
                b"PCOUNT" => p.detras = entero()?,
                b"GCOUNT" => p.veces = entero()?,
                b"BSCALE" => p.escala = n().unwrap_or(1.0),
                b"BZERO" => p.cero = n().unwrap_or(0.0),
                b"BLANK" => p.hueco = n(),
                _ => {
                    let cual = clave
                        .strip_prefix(b"NAXIS")
                        .and_then(|c| std::str::from_utf8(c).ok()?.parse::<usize>().ok());
                    if let Some(eje) = cual.and_then(|c| p.ejes.get_mut(c.checked_sub(1)?)) {
                        *eje = entero()?;
                    }
                }
            }
        }
        None
    }

    fn cada(&self) -> Option<usize> {
        matches!(self.bits, 8 | 16 | 32 | 64 | -32 | -64)
            .then_some(self.bits.unsigned_abs() as usize / 8)
    }

    /// Lo que ocupan sus datos, sin el relleno.
    fn ocupa(&self) -> Option<usize> {
        if self.ejes.is_empty() {
            return Some(0);
        }
        let puntos = self
            .ejes
            .iter()
            .try_fold(1_usize, |a, n| a.checked_mul(*n))?;
        puntos
            .checked_add(self.detras)?
            .checked_mul(self.veces)?
            .checked_mul(self.cada()?)
    }

    fn medida(&self, b: &[u8]) -> f64 {
        let crudo = match (self.bits, b) {
            (8, [a]) => f64::from(*a),
            (16, [a, c]) => f64::from(i16::from_be_bytes([*a, *c])),
            (32, _) => b
                .try_into()
                .map_or(f64::NAN, |b| f64::from(i32::from_be_bytes(b))),
            (64, _) => b
                .try_into()
                .map_or(f64::NAN, |b| i64::from_be_bytes(b) as f64),
            (-32, _) => b
                .try_into()
                .map_or(f64::NAN, |b| f64::from(f32::from_be_bytes(b))),
            (-64, _) => b.try_into().map_or(f64::NAN, f64::from_be_bytes),
            _ => f64::NAN,
        };
        if self.bits > 0 && self.hueco == Some(crudo) {
            return f64::NAN;
        }
        crudo * self.escala + self.cero
    }
}

pub(super) fn leer(b: &[u8]) -> Res<Mapa> {
    let mut va = 0;
    for _ in 0..MAX_PARTES {
        let resto = b.get(va..).filter(|r| !r.is_empty()).ok_or(Falla::Vacio)?;
        let (p, datos) = Parte::leer(resto).ok_or(Falla::Danado)?;
        let ocupa = p.ocupa().ok_or(Falla::Danado)?;
        if p.es_imagen
            && let [ancho, alto, ..] = p.ejes[..]
            && ancho.min(alto) > 1
            && ocupa > 0
        {
            return pintar(&p, resto.get(datos..).ok_or(Falla::Danado)?, ancho, alto);
        }
        let sigue = ocupa
            .checked_next_multiple_of(BLOQUE)
            .and_then(|o| o.checked_add(datos));
        va = sigue.and_then(|s| va.checked_add(s)).ok_or(Falla::Danado)?;
    }
    Err(Falla::Vacio)
}

fn pintar(p: &Parte, b: &[u8], ancho: usize, alto: usize) -> Res<Mapa> {
    let cada = p.cada().ok_or(Falla::Danado)?;
    let mut m = Mapa::nuevo(ancho, alto)?;
    let plano = ancho * alto;
    // Tres planos son rojo, verde y azul; de los demás, el primero.
    let planos = if p.ejes.get(2) == Some(&3) { 3 } else { 1 };
    let mide = |i: usize| {
        b.get(i * cada..(i + 1) * cada)
            .map_or(f64::NAN, |b| p.medida(b))
    };
    let hay = (b.len() / cada).min(plano * planos);
    if hay == 0 {
        return Err(Falla::Danado);
    }
    let mut muestra: Vec<f64> = (0..hay)
        .step_by(hay.div_ceil(MUESTRA))
        .map(mide)
        .filter(|v| v.is_finite())
        .collect();
    muestra.sort_by(f64::total_cmp);
    let en = |parte: f64| {
        muestra
            .get((muestra.len() as f64 * parte) as usize)
            .copied()
    };
    let negro = en(0.005).ok_or(Falla::Vacio)?;
    let blanco = en(0.997).unwrap_or(negro);
    let entre = if blanco > negro { blanco - negro } else { 1.0 };
    let tono = |v: f64| {
        let t = ((v - negro) / entre).clamp(0.0, 1.0);
        // Un hueco sale negro.
        (if t.is_nan() {
            0.0
        } else {
            (t * 10.0).asinh() / 10_f64.asinh() * 255.0
        }) as u8
    };
    for y in 0..alto {
        for x in 0..ancho {
            // La primera fila es la de abajo.
            let i = (alto - 1 - y) * ancho + x;
            let c = if planos == 3 {
                [
                    tono(mide(i)),
                    tono(mide(i + plano)),
                    tono(mide(i + plano * 2)),
                ]
            } else {
                [tono(mide(i)); 3]
            };
            m.poner(x, y, [c[0], c[1], c[2], 255]);
        }
    }
    Ok(m)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cabecera(fichas: &[&str]) -> Vec<u8> {
        let mut b: Vec<u8> = fichas
            .iter()
            .chain(&["END"])
            .flat_map(|f| format!("{f:<80}").into_bytes())
            .collect();
        b.resize(b.len().next_multiple_of(BLOQUE), b' ');
        b
    }

    #[test]
    fn se_ve_del_derecho_lo_debil_y_lo_que_brilla() {
        // Una estrella de mil veces la luz del cielo, y una galaxia de veinte, abajo a la izquierda.
        let mut b = cabecera(&[
            "SIMPLE  =                    T / es uno",
            "BITPIX  =                  -32",
            "NAXIS   =                    3",
            "NAXIS1  =                   40",
            "NAXIS2  =                   20",
            "NAXIS3  =                    4",
            "BZERO   =              1.0D0",
        ]);
        for i in 0..40 * 20 * 4 {
            let v: f32 = match i {
                0..=4 => 20.0,
                799 => 1000.0,
                5 => f32::NAN,
                i => (i % 7) as f32 / 7.0,
            };
            b.extend(v.to_be_bytes());
        }
        assert!(lo_es(&b));
        let m = leer(&b).expect("se lee");
        let en = |x: usize, y: usize| m.puntos[(y * 40 + x) * 4];
        assert_eq!((m.ancho, m.alto), (40, 20));
        assert!(
            en(39, 0) == 255 && en(0, 19) > 40,
            "{} {}",
            en(39, 0),
            en(0, 19)
        );
        assert!(en(20, 10) < en(0, 19) && en(5, 19) == 0);
    }

    /// Los de telescopios grandes empiezan con una parte sin datos y llevan la imagen detrás.
    #[test]
    fn la_imagen_puede_ir_en_otra_parte() {
        let mut b = cabecera(&[
            "SIMPLE  =                    T",
            "BITPIX  =                    8",
            "NAXIS   =                    0",
        ]);
        let tabla = [
            "XTENSION= 'BINTABLE'",
            "BITPIX  =                    8",
            "NAXIS   =                    2",
            "NAXIS1  =                    8",
            "NAXIS2  =                    2",
            "PCOUNT  =                    5",
            "GCOUNT  =                    1",
        ];
        b.extend(cabecera(&tabla));
        b.extend([7; BLOQUE]);
        b.extend(cabecera(&[
            "XTENSION= 'IMAGE   '",
            "BITPIX  =                   16",
            "NAXIS   =                    2",
            "NAXIS1  =                    2",
            "NAXIS2  =                    2",
            "BLANK   =                   -1",
        ]));
        b.extend([0, 0, 0, 9, 255, 255, 0, 5]);
        let m = leer(&b).expect("se lee");
        assert_eq!(m.puntos[..4], [0, 0, 0, 255], "sin medida");
        assert_eq!(m.puntos[12..16], [255; 4]);
        // Cortado o con números imposibles, ni se cae ni reserva de más.
        for i in 0..b.len() / 40 {
            let _ = leer(&b[..i * 40]);
        }
        for mal in [
            "NAXIS1  = 99999999999",
            "NAXIS1  = -4",
            "BITPIX  = 7",
            "NAXIS   = 1e9",
            "GCOUNT  = 1e11",
        ] {
            let mut c = b.clone();
            let i = c
                .windows(6)
                .rposition(|v| v == &mal.as_bytes()[..6])
                .unwrap_or(0)
                / 80
                * 80;
            c[i..i + 80].copy_from_slice(format!("{mal:<80}").as_bytes());
            let _ = leer(&c);
        }
    }
}
