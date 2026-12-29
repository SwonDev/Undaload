//! Cómo suena un audio de principio a fin: su forma de onda y lo que hacen sus graves, sus medios y sus
//! agudos en cada momento. Con la primera se dibuja la barra; con lo segundo se mueve el mar.
//!
//! Se mira una sola vez, antes de que haga falta, y se guarda: mientras suena no hay nada que calcular. Lo
//! decodifica el conversor, encerrado y con el archivo ya abierto; aquí solo llegan muestras sueltas.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _};

use crate::Result;
use crate::convertir::encerrado_con;
use crate::procesos::Testigo;

/// Tramos en los que se parte la barra.
pub const TRAMOS: usize = 800;
/// Muestras por segundo: bastan para verlo, y un libro de veinte horas se mira en un momento.
const MUESTREO: u32 = 8_000;
/// Muestras de cada momento: 80 ms.
const MOMENTO: usize = 640;
/// Momentos que se guardan. En lo más largo se juntan de dos en dos.
const MAX_MOMENTOS: usize = 24_000;
/// Nada dura más que esto.
const MAX_MUESTRAS: u64 = MUESTREO as u64 * 3_600 * 60;
const PLAZO: Duration = Duration::from_secs(600);
/// Hasta dónde llegan los graves y desde dónde empiezan los agudos, en hercios.
const GRAVES: f32 = 160.0;
const AGUDOS: f32 = 1_400.0;
const VERSION: u8 = 1;

/// Lo que hace el sonido en un momento, de 0 a 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Golpe {
    /// Todo junto.
    pub fuerza: f32,
    /// Bombo y bajo.
    pub graves: f32,
    /// Voces.
    pub medios: f32,
    /// Platos y eses.
    pub agudos: f32,
}

/// Un audio visto entero.
#[derive(Clone, Debug, PartialEq)]
pub struct Onda {
    /// Lo alto que llega cada tramo, de 0 a 255.
    pub picos: Vec<u8>,
    /// Segundos de cada momento.
    paso: f32,
    momentos: Vec<[u8; 4]>,
}

impl Onda {
    /// Lo que suena en ese segundo.
    #[must_use]
    pub fn en(&self, segundo: f64) -> Golpe {
        if self.momentos.is_empty() || !segundo.is_finite() || segundo < 0.0 {
            return Golpe::default();
        }
        let sitio = segundo / f64::from(self.paso);
        let i = sitio as usize;
        let Some(a) = self.momentos.get(i) else {
            return Golpe::default();
        };
        let b = self.momentos.get(i + 1).unwrap_or(a);
        let parte = sitio.fract() as f32;
        let [fuerza, graves, medios, agudos] = std::array::from_fn(|n| {
            let (a, b) = (f32::from(a[n]), f32::from(b[n]));
            (a + (b - a) * parte) / 255.0
        });
        Golpe {
            fuerza,
            graves,
            medios,
            agudos,
        }
    }

    /// Para guardarla.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        let mut b = vec![VERSION];
        b.extend(self.paso.to_le_bytes());
        b.extend((self.picos.len() as u32).to_le_bytes());
        b.extend(&self.picos);
        b.extend(self.momentos.iter().flatten());
        b
    }

    /// La que se guardó. Nada si no se entiende.
    #[must_use]
    pub fn de_bytes(bytes: &[u8]) -> Option<Self> {
        let (cabeza, resto) = bytes.split_at_checked(9)?;
        let paso = f32::from_le_bytes(cabeza[1..5].try_into().ok()?);
        let cuantos = u32::from_le_bytes(cabeza[5..9].try_into().ok()?) as usize;
        let vale = cabeza[0] == VERSION && paso.is_finite() && paso > 0.0 && cuantos <= TRAMOS;
        let (picos, momentos) = resto.split_at_checked(cuantos).filter(|_| vale)?;
        let (momentos, sobra) = momentos.as_chunks::<4>();
        (sobra.is_empty() && momentos.len() <= MAX_MOMENTOS).then(|| Self {
            picos: picos.to_vec(),
            paso,
            momentos: momentos.to_vec(),
        })
    }

    /// Una inventada, para las escenas.
    #[must_use]
    pub fn de_muestra() -> Self {
        let mut c = Cuenta::default();
        for i in 0..MUESTREO as usize * 60 {
            let t = i as f32 / MUESTREO as f32;
            let frase = 0.35 + 0.65 * (t * 0.21).sin().abs() * (0.6 + 0.4 * (t * 1.3).cos());
            let golpe = (1.0 - (t * 2.0).fract()).powi(6);
            let nota = (t * 220.0 * std::f32::consts::TAU).sin() * 0.4
                + (t * 70.0 * std::f32::consts::TAU).sin() * golpe * 0.6;
            c.muestra(nota * frase);
        }
        c.acabar().expect("suena")
    }
}

/// Un filtro de un polo: lo que queda por debajo de una frecuencia.
#[derive(Default)]
struct Paso {
    queda: [f32; 2],
}

impl Paso {
    fn bajo(&mut self, x: f32, hercios: f32) -> f32 {
        let k = 1.0 - (-std::f32::consts::TAU * hercios / MUESTREO as f32).exp();
        self.queda[0] += k * (x - self.queda[0]);
        self.queda[1] += k * (self.queda[0] - self.queda[1]);
        self.queda[1]
    }
}

/// Va contando según llegan las muestras, sin quedarse con ellas.
struct Cuenta {
    grave: Paso,
    medio: Paso,
    /// Suma de cuadrados del momento: todo, graves, medios y agudos.
    suma: [f32; 4],
    pico: f32,
    van: usize,
    /// Muestras por momento: se dobla cuando hay demasiados.
    por_momento: usize,
    momentos: Vec<[f32; 4]>,
    picos: Vec<f32>,
}

impl Default for Cuenta {
    fn default() -> Self {
        Self {
            grave: Paso::default(),
            medio: Paso::default(),
            suma: [0.0; 4],
            pico: 0.0,
            van: 0,
            por_momento: MOMENTO,
            momentos: Vec::new(),
            picos: Vec::new(),
        }
    }
}

impl Cuenta {
    fn muestra(&mut self, x: f32) {
        let graves = self.grave.bajo(x, GRAVES);
        let hasta_medios = self.medio.bajo(x, AGUDOS);
        let partes = [x, graves, hasta_medios - graves, x - hasta_medios];
        for (suma, parte) in self.suma.iter_mut().zip(partes) {
            *suma += parte * parte;
        }
        self.pico = self.pico.max(x.abs());
        self.van += 1;
        if self.van == self.por_momento {
            self.cerrar();
        }
    }

    fn cerrar(&mut self) {
        let n = self.van.max(1) as f32;
        self.momentos.push(self.suma.map(|s| (s / n).sqrt()));
        self.picos.push(self.pico);
        (self.suma, self.pico, self.van) = ([0.0; 4], 0.0, 0);
        if self.momentos.len() >= MAX_MOMENTOS {
            self.por_momento *= 2;
            self.momentos = self
                .momentos
                .chunks(2)
                .map(|p| {
                    let n = p.len() as f32;
                    std::array::from_fn(|i| p.iter().map(|m| m[i]).sum::<f32>() / n)
                })
                .collect();
            self.picos = self
                .picos
                .chunks(2)
                .map(|p| p.iter().copied().fold(0.0, f32::max))
                .collect();
        }
    }

    fn acabar(mut self) -> Option<Onda> {
        // Un resto muy corto no es un momento.
        if self.van * 4 > self.por_momento || self.momentos.is_empty() && self.van > 0 {
            self.cerrar();
        }
        if self.momentos.is_empty() {
            return None;
        }
        let topes: [f32; 4] = std::array::from_fn(|i| {
            let mut v: Vec<f32> = self.momentos.iter().map(|m| m[i]).collect();
            let alto = (v.len() * 97 / 100).min(v.len() - 1);
            let (_, tope, _) = v.select_nth_unstable_by(alto, f32::total_cmp);
            // En algo casi mudo, el ruido no se convierte en oleaje.
            tope.max(0.004)
        });
        let momentos = self
            .momentos
            .iter()
            .map(|m| std::array::from_fn(|i| en_byte((m[i] / topes[i]).powf(0.8))))
            .collect();
        let mayor = self.picos.iter().copied().fold(0.0, f32::max).max(0.01);
        // Si hay menos momentos que tramos, cada tramo mira el suyo; si hay más, el más alto y la media de los
        // suyos: con solo el más alto, una canción fuerte sería una caja.
        let n = self.picos.len();
        let picos = (0..TRAMOS)
            .map(|t| {
                let de = t * n / TRAMOS;
                let a = ((t + 1) * n / TRAMOS).clamp(de + 1, n.max(de + 1));
                let picos = &self.picos[de..a];
                let alto = picos.iter().copied().fold(0.0, f32::max);
                let media =
                    self.momentos[de..a].iter().map(|m| m[0]).sum::<f32>() / picos.len() as f32;
                en_byte((0.45 * alto + 0.55 * (media * 2.4).min(alto)) / mayor)
            })
            .collect();
        Some(Onda {
            picos,
            paso: self.por_momento as f32 / MUESTREO as f32,
            momentos,
        })
    }
}

fn en_byte(parte: f32) -> u8 {
    (parte.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Mira un audio entero. Con `prisa` es el que está sonando; sin ella cede el procesador.
///
/// # Errors
/// Si no se puede leer, no suena nada o tarda demasiado.
pub async fn mirar(ffmpeg: &Path, ruta: &Path, prisa: bool) -> Result<Onda> {
    let archivo = {
        let ruta = ruta.to_owned();
        tokio::task::spawn_blocking(move || crate::dentro::abrir_suelto(&ruta)).await??
    };
    let mut proceso = encerrado_con(ffmpeg, archivo, None, !prisa)?
        .args(["-loglevel", "error", "-threads", "2", "-i", "fd:"])
        .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1"])
        .args(["-ac", "1", "-ar"])
        .arg(MUESTREO.to_string())
        .args(["-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            format!(
                "no se pudo arrancar el conversor: {}",
                crate::fallos::causa(&e)
            )
        })?;
    let _testigo = proceso.id().and_then(|p| Testigo::de(p, false).ok());
    let salida = proceso.stdout.take().ok_or("sin sonido")?;
    // Al soltarlo, si no ha acabado, se corta.
    let onda = tokio::time::timeout(PLAZO, contar(salida))
        .await
        .map_err(|_| "tarda demasiado en leerse")??;
    onda.ok_or_else(|| "no suena nada".into())
}

async fn contar(mut salida: impl AsyncRead + Unpin) -> Result<Option<Onda>> {
    let mut cuenta = Cuenta::default();
    let mut bytes = vec![0_u8; 64 << 10];
    let (mut quedan, mut van) = (0, 0_u64);
    loop {
        let leidos = salida.read(&mut bytes[quedan..]).await?;
        if leidos == 0 {
            break;
        }
        let hay = quedan + leidos;
        let (muestras, _) = bytes[..hay].as_chunks::<2>();
        for m in muestras {
            cuenta.muestra(f32::from(i16::from_le_bytes(*m)) / 32_768.0);
        }
        van += muestras.len() as u64;
        if van > MAX_MUESTRAS {
            return Err("es demasiado largo".into());
        }
        // Una muestra partida entre dos lecturas.
        quedan = hay % 2;
        if quedan == 1 {
            bytes[0] = bytes[hay - 1];
        }
    }
    Ok(cuenta.acabar())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tono(hercios: f32, fuerza: f32, segundos: f32) -> Vec<u8> {
        (0..(segundos * MUESTREO as f32) as usize)
            .map(|i| {
                let t = i as f32 / MUESTREO as f32;
                (t * hercios * std::f32::consts::TAU).sin() * fuerza
            })
            .flat_map(|x| ((x * 32_767.0) as i16).to_le_bytes())
            .collect()
    }

    #[tokio::test]
    async fn dice_donde_suena_y_si_es_grave_o_agudo() {
        let mut audio = tono(60.0, 0.8, 2.0);
        audio.extend(tono(0.0, 0.0, 2.0));
        audio.extend(tono(3_000.0, 0.8, 2.0));
        let onda = contar(audio.as_slice())
            .await
            .expect("se lee")
            .expect("suena");
        assert_eq!(onda.picos.len(), TRAMOS);
        let (bombo, silencio, platos) = (onda.en(1.0), onda.en(3.0), onda.en(5.0));
        assert!(bombo.graves > 0.9 && bombo.agudos < 0.2, "{bombo:?}");
        assert!(platos.agudos > 0.9 && platos.graves < 0.2, "{platos:?}");
        assert!(silencio.fuerza < 0.02, "{silencio:?}");
        assert!(onda.picos[TRAMOS / 6] > 200 && onda.picos[TRAMOS / 2] < 5);
        assert_eq!(onda.en(99.0), Golpe::default());
        assert_eq!(onda.en(f64::NAN), Golpe::default());
        assert_eq!(Onda::de_bytes(&onda.bytes()), Some(onda));
    }

    #[tokio::test]
    async fn lo_muy_largo_cabe_y_lo_vacio_no_es_nada() {
        assert_eq!(contar(&b""[..]).await.expect("se lee"), None);
        let mut c = Cuenta::default();
        for i in 0..MOMENTO * (MAX_MOMENTOS * 2 + 10) {
            c.muestra(if i % 2 == 0 { 0.5 } else { -0.5 });
        }
        let larga = c.acabar().expect("suena");
        assert!(larga.momentos.len() <= MAX_MOMENTOS);
        let dura = larga.paso * larga.momentos.len() as f32;
        assert!((dura - 3_840.8).abs() < 1.0, "{dura}");
        assert!(larga.picos.iter().all(|p| *p > 200));
    }

    #[test]
    fn lo_guardado_roto_no_vale() {
        let buena = Onda::de_muestra().bytes();
        assert!(Onda::de_bytes(&buena).is_some());
        for mala in [
            &buena[..0],
            &buena[..8],
            &buena[..500],
            &buena[..buena.len() - 1],
        ] {
            assert_eq!(Onda::de_bytes(mala), None);
        }
        let mut otra = buena.clone();
        otra[1..5].copy_from_slice(&0.0_f32.to_le_bytes());
        assert_eq!(Onda::de_bytes(&otra), None);
    }

    /// `UNDALOAD_FFMPEG=/ruta/a/ffmpeg UNDALOAD_AUDIO=/ruta/a/x.flac cargo test -p undaload-engines
    /// en_vivo_onda -- --ignored`.
    #[tokio::test]
    #[ignore = "necesita un ffmpeg y un audio"]
    async fn en_vivo_onda_de_un_audio() {
        let var =
            |v: &str| std::path::PathBuf::from(std::env::var_os(v).expect("falta la variable"));
        let antes = std::time::Instant::now();
        let onda = mirar(&var("UNDALOAD_FFMPEG"), &var("UNDALOAD_AUDIO"), true)
            .await
            .expect("se mira");
        println!(
            "{:?}: {} momentos de {:.2} s",
            antes.elapsed(),
            onda.momentos.len(),
            onda.paso
        );
        assert!(onda.picos.iter().any(|p| *p > 100));
    }
}
