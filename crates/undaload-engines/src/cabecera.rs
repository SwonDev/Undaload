//! Dónde están la cabecera y los créditos de un episodio, comparando cómo suena con otro de la misma serie: lo
//! que los dos llevan igual es la sintonía.
//!
//! De cada episodio se sacan solo el principio y el final. Cada momento del sonido se resume en 32 respuestas de
//! sí o no (si la fuerza sube o baja entre un tono y el de al lado, y respecto al momento anterior), que apenas
//! cambian con el volumen, el códec o la calidad. Después se busca el trozo más largo en el que las de uno y las
//! del otro coinciden. No sale nada del Mac.

use std::ops::Range;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt as _;

use crate::Result;
use crate::componentes::{Componente, GestorComponentes};
use crate::convertir::encerrado;
use crate::procesos::Testigo;

/// Muestras por segundo: lo que identifica una melodía está por debajo de 2 kHz.
const MUESTREO: usize = 5_512;
/// Muestras de cada momento, unos 0,37 s.
const VENTANA: usize = 2_048;
/// Cada cuántas muestras empieza otro: 64 ms.
const SALTO: usize = 353;
/// Entre qué tonos se mira, en hercios.
const TONOS: (f32, f32) = (300.0, 2_000.0);
const BANDAS: usize = 33;
/// Por debajo no suena nada, y dos silencios no son la misma sintonía.
const SILENCIO: f32 = 1e-3;
/// Bits distintos de 32 que aún cuentan como lo mismo. Dos sonidos cualesquiera difieren en 16.
const PARECIDO: i32 = 11;
/// Lo que dura una sintonía, en segundos. Más es que los dos archivos son el mismo episodio.
const DURA: Range<f64> = 14.0..240.0;
/// Lo que se mira del principio y del final, como mucho.
const PRINCIPIO: (f64, f64) = (0.35, 900.0);
const FINAL: (f64, f64) = (0.25, 480.0);
/// Menos que esto no es un episodio.
const MINIMO: f64 = 240.0;
const PLAZO: Duration = Duration::from_secs(120);

/// Un trozo, en segundos desde el principio.
pub type Trozo = Range<f64>;

/// Lo que se puede saltar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comun {
    pub cabecera: Option<Trozo>,
    pub creditos: Option<Trozo>,
}

/// Cómo suenan el principio y el final de un episodio. Sin nada, en ese momento no suena nada.
#[derive(Clone, Debug, Default)]
pub struct Huella {
    principio: Vec<Option<u32>>,
    fin: Vec<Option<u32>>,
    /// Segundo en el que empieza el final.
    desde: f64,
}

/// Escucha el principio y el final de un episodio. No instala nada: sin el conversor, no se sabe.
///
/// # Errors
/// Si no está el conversor, no se puede leer, es muy corto o tarda demasiado.
pub async fn escuchar(ruta: &Path, componentes: &GestorComponentes) -> Result<Huella> {
    let dura = crate::tecnica::mirar(ruta, componentes)
        .await?
        .segundos
        .filter(|d| *d >= MINIMO)
        .ok_or("es muy corto")?;
    let conversor = componentes
        .detectar(Componente::Conversor)
        .ok_or("falta el conversor")?;
    let largo = |(parte, tope): (f64, f64)| (dura * parte).min(tope);
    let desde = dura - largo(FINAL);
    let principio = trozo(&conversor.ruta, ruta, 0.0, largo(PRINCIPIO)).await?;
    let fin = trozo(&conversor.ruta, ruta, desde, largo(FINAL)).await?;
    Ok(tokio::task::spawn_blocking(move || Huella {
        principio: resumir(&principio),
        fin: resumir(&fin),
        desde,
    })
    .await?)
}

/// Las muestras de un trozo, en un solo canal.
async fn trozo(ffmpeg: &Path, ruta: &Path, desde: f64, largo: f64) -> Result<Vec<f32>> {
    let suelto = ruta.to_owned();
    let archivo =
        tokio::task::spawn_blocking(move || crate::dentro::abrir_suelto(&suelto)).await??;
    // Cuesta menos de un segundo, y hay quien está esperando a que empiece la cabecera: no va de fondo.
    let mut proceso = encerrado(ffmpeg, archivo, None)?
        .args(["-loglevel", "error", "-threads", "1", "-ss"])
        .arg(format!("{desde:.3}"))
        .args(["-t", &format!("{largo:.3}"), "-i", "fd:"])
        .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1"])
        .args(["-ac", "1", "-ar", &MUESTREO.to_string()])
        .args(["-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let _testigo = proceso.id().and_then(|p| Testigo::de(p, false).ok());
    let salida = proceso.stdout.take().ok_or("sin sonido")?;
    // Diga lo que diga el archivo, más de lo pedido no se lee.
    let tope = (largo as u64 + 2) * MUESTREO as u64 * 2;
    let mut bytes = Vec::new();
    tokio::time::timeout(PLAZO, salida.take(tope).read_to_end(&mut bytes))
        .await
        .map_err(|_| "tarda demasiado en leerse")??;
    let (muestras, _) = bytes.as_chunks::<2>();
    Ok(muestras
        .iter()
        .map(|m| f32::from(i16::from_le_bytes(*m)) / 32_768.0)
        .collect())
}

/// Los 32 bits de cada momento.
fn resumir(muestras: &[f32]) -> Vec<Option<u32>> {
    let bordes: Vec<usize> = (0..=BANDAS)
        .map(|i| {
            let tono = TONOS.0 * (TONOS.1 / TONOS.0).powf(i as f32 / BANDAS as f32);
            (tono * VENTANA as f32 / MUESTREO as f32).round() as usize
        })
        .collect();
    let campana: Vec<f32> = (0..VENTANA)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / VENTANA as f32).cos())
        .collect();
    let giros = giros();
    let mut antes: Option<[f32; BANDAS]> = None;
    let momentos = muestras.windows(VENTANA).step_by(SALTO).map(|v| {
        let fuerza = (v.iter().map(|x| x * x).sum::<f32>() / VENTANA as f32).sqrt();
        if fuerza < SILENCIO {
            antes = None;
            return None;
        }
        let mut re: Vec<f32> = v.iter().zip(&campana).map(|(x, w)| x * w).collect();
        let mut im = vec![0.0; VENTANA];
        fourier(&mut re, &mut im, &giros);
        let ahora: [f32; BANDAS] = std::array::from_fn(|b| {
            (bordes[b]..bordes[b + 1].max(bordes[b] + 1))
                .map(|k| re[k] * re[k] + im[k] * im[k])
                .sum()
        });
        let previo = antes.replace(ahora)?;
        Some((0..32).fold(0, |bits, b| {
            let sube = (ahora[b] - ahora[b + 1]) - (previo[b] - previo[b + 1]) > 0.0;
            bits << 1 | u32::from(sube)
        }))
    });
    momentos.collect()
}

fn giros() -> Vec<(f32, f32)> {
    (0..VENTANA / 2)
        .map(|i| {
            let (s, c) = (-std::f32::consts::TAU * i as f32 / VENTANA as f32).sin_cos();
            (c, s)
        })
        .collect()
}

/// La transformada rápida de Fourier de toda la vida, en el sitio. El largo es una potencia de dos.
fn fourier(re: &mut [f32], im: &mut [f32], giros: &[(f32, f32)]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut largo = 2;
    while largo <= n {
        let (medio, paso) = (largo / 2, n / largo);
        for inicio in (0..n).step_by(largo) {
            for k in 0..medio {
                let (c, s) = giros[k * paso];
                let (a, b) = (inicio + k, inicio + k + medio);
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                re[a] += x;
                im[a] += y;
            }
        }
        largo *= 2;
    }
}

/// El mismo trozo, en uno y en otro: de qué momento a cuál.
type Pareja = (Range<usize>, Range<usize>);

/// Lo que dos episodios llevan igual: lo del primero y lo del segundo.
pub fn comparar(a: &Huella, b: &Huella) -> (Comun, Comun) {
    let cabecera = mejor(&a.principio, &b.principio);
    let creditos = mejor(&a.fin, &b.fin);
    let en = |desde: f64, trozo: Option<Range<usize>>| {
        trozo.map(|t| desde + segundos(t.start)..desde + segundos(t.end))
    };
    let de = |cual: fn(Pareja) -> Range<usize>, h: &Huella| Comun {
        cabecera: en(0.0, cabecera.clone().map(cual)),
        creditos: en(h.desde, creditos.clone().map(cual)),
    };
    (de(|(x, _)| x, a), de(|(_, y)| y, b))
}

fn segundos(momentos: usize) -> f64 {
    momentos as f64 * SALTO as f64 / MUESTREO as f64
}

/// El trozo en el que más se parecen, moviendo uno sobre otro. Cada momento suma si coincide y resta si no: así un
/// ruido suelto no lo parte, y lo que solo se parece un poco no llega.
fn mejor(a: &[Option<u32>], b: &[Option<u32>]) -> Option<Pareja> {
    let mut mejor = (0, 0, 0, 0);
    let (largo_a, largo_b) = (a.len() as isize, b.len() as isize);
    for corre in 1 - largo_a..largo_b {
        let desde = (-corre).max(0);
        let hasta = largo_a.min(largo_b - corre);
        let (mut suma, mut empieza) = (0, desde);
        let suyos = &a[desde as usize..hasta as usize];
        let otros = &b[(desde + corre) as usize..(hasta + corre) as usize];
        for (i, par) in (desde..).zip(suyos.iter().zip(otros)) {
            let (Some(x), Some(y)) = par else { continue };
            if suma <= 0 {
                (suma, empieza) = (0, i);
            }
            suma += PARECIDO - (x ^ y).count_ones() as i32;
            if suma > mejor.0 {
                mejor = (suma, empieza, i + 1, corre);
            }
        }
    }
    let (_, empieza, acaba, corre) = mejor;
    let trozo = empieza as usize..acaba as usize;
    let otro = (empieza + corre) as usize..(acaba + corre) as usize;
    DURA.contains(&segundos(trozo.len()))
        .then_some((trozo, otro))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Números que parecen al azar y salen siempre iguales.
    struct Azar(u64);

    impl Azar {
        fn uno(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % 20_001) as f32 / 10_000.0 - 1.0
        }

        /// Notas de un cuarto de segundo, de varios tonos a la vez.
        fn musica(&mut self, segundos: f32) -> Vec<f32> {
            let nota = MUESTREO / 4;
            let notas = (segundos * 4.0) as usize;
            let mut salida = Vec::with_capacity(notas * nota);
            for _ in 0..notas {
                let tonos: [f32; 4] = std::array::from_fn(|_| 1_100.0 + 750.0 * self.uno());
                salida.extend((0..nota).map(|i| {
                    let t = i as f32 / MUESTREO as f32 * std::f32::consts::TAU;
                    tonos.iter().map(|h| (t * h).sin()).sum::<f32>() * 0.15
                }));
            }
            salida
        }
    }

    fn cerca(trozo: Option<Trozo>, desde: f64, hasta: f64) {
        let t = trozo.expect("la encuentra");
        assert!((t.start - desde).abs() < 1.0, "{t:?} y era {desde}");
        assert!((t.end - hasta).abs() < 1.0, "{t:?} y era {hasta}");
    }

    #[test]
    fn encuentra_la_sintonia_aunque_empiece_en_otro_sitio_y_suene_mas_bajo() {
        let mut azar = Azar(77);
        let (sintonia, cierre) = (azar.musica(30.0), azar.musica(20.0));
        let mut episodio = |antes: f32, fuerza: f32, ruido: f32| {
            let principio = [azar.musica(antes), sintonia.clone(), azar.musica(25.0)].concat();
            let fin = [azar.musica(antes / 2.0), cierre.clone()].concat();
            let mut con = |v: Vec<f32>| -> Vec<Option<u32>> {
                let v: Vec<f32> = v.iter().map(|x| x * fuerza + azar.uno() * ruido).collect();
                resumir(&v)
            };
            Huella {
                principio: con(principio),
                fin: con(fin),
                desde: 1_000.0,
            }
        };
        let (uno, dos) = (episodio(12.0, 1.0, 0.0), episodio(40.0, 0.4, 0.01));
        let (a, b) = comparar(&uno, &dos);
        cerca(a.cabecera, 12.0, 42.0);
        cerca(b.cabecera, 40.0, 70.0);
        cerca(a.creditos, 1_006.0, 1_026.0);
        cerca(b.creditos, 1_020.0, 1_040.0);
    }

    /// `UNDALOAD_FFMPEG_DATOS=carpeta UNDALOAD_MUESTRAS=/tmp/m cargo test -p undaload-engines dos_episodios -- --ignored`
    #[tokio::test]
    #[ignore = "necesita el conversor instalado en UNDALOAD_FFMPEG_DATOS y las muestras de scripts/muestras-de-video.sh"]
    async fn dos_episodios_de_verdad() {
        let carpeta = |que| std::path::PathBuf::from(std::env::var_os(que).expect("carpeta"));
        let g = GestorComponentes::nuevo(carpeta("UNDALOAD_FFMPEG_DATOS")).solo_en_carpeta(true);
        let muestras = carpeta("UNDALOAD_MUESTRAS");
        let oir = async |n| {
            let ruta = muestras.join(format!("Serie.S01E0{n}.mkv"));
            escuchar(&ruta, &g).await.expect("se oye")
        };
        let (a, b) = comparar(&oir(1).await, &oir(2).await);
        cerca(a.cabecera, 20.0, 50.0);
        cerca(b.cabecera, 45.0, 75.0);
        cerca(a.creditos, 260.0, 300.0);
        cerca(b.creditos, 260.0, 300.0);
    }

    #[test]
    fn ni_el_silencio_ni_lo_distinto_ni_el_mismo_episodio_son_una_cabecera() {
        let mut azar = Azar(5);
        let mut suyo = |segundos| Huella {
            principio: resumir(&azar.musica(segundos)),
            ..Huella::default()
        };
        let (uno, dos) = (suyo(60.0), suyo(60.0));
        assert_eq!(comparar(&uno, &dos).0, Comun::default());
        let mudo = Huella {
            principio: resumir(&vec![0.0; MUESTREO * 60]),
            ..Huella::default()
        };
        assert_eq!(comparar(&mudo, &mudo).0, Comun::default());
        let largo = suyo(260.0);
        assert_eq!(comparar(&largo, &largo).0, Comun::default());
    }
}
