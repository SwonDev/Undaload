//! Lo que se le hace al sonido antes de que salga: fundirlo, igualarlo y ecualizarlo. Todo son números
//! acotados; de fuera no llega nunca el texto de un filtro.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::mensajes::{BANDAS, Nivelado, TOPE_BANDA, VOLUMEN_MAXIMO, Voces};
use crate::mpv::Mpv;

/// Cada cuánto se da un paso en un fundido: más despacio se oiría a escalones.
const PASO: Duration = Duration::from_millis(25);
/// Lo que ya no se oye, en decibelios.
const NADA: f64 = -60.0;
/// Con qué se reconoce el ecualizador entre los filtros.
const ETIQUETA: &str = "@bandas";

/// Los mandos del sonido de una libmpv.
pub(crate) struct Mesa {
    mpv: &'static Mpv,
    /// Sube con cada fundido: el que estuviera a medias lo deja.
    turno: Arc<AtomicU64>,
    /// Por dónde va el fundido: los bits de un `f64` de 0 a 1.
    nivel: Arc<AtomicU64>,
    /// Hay un ecualizador puesto.
    con_bandas: bool,
    /// Hay un refuerzo puesto.
    reforzado: bool,
    voces: Voces,
    /// El sonido sale sin abrir: nada de aquí se le puede hacer.
    sin_tocar: bool,
    bandas: [f32; BANDAS.len()],
    volumen: f64,
}

/// Lo que hay que bajar o subir para que se oiga esa parte.
fn decibelios(parte: f64) -> f64 {
    if parte <= 0.001 {
        NADA
    } else {
        (20.0 * parte.log10()).max(NADA)
    }
}

/// Por dónde va un fundido. Con la curva del seno, lo que se va y lo que llega suman siempre lo mismo.
fn curva(de: f64, a: f64, avance: f64) -> f64 {
    let angulo = |parte: f64| parte.clamp(0.0, 1.0).asin();
    let (de, a) = (angulo(de), angulo(a));
    (de + (a - de) * avance.clamp(0.0, 1.0)).sin()
}

/// El filtro con todas las bandas. Baja antes lo que se vaya a subir, para que no sature.
fn filtro(bandas: &[f32; BANDAS.len()]) -> String {
    let mut partes = vec![format!("volume@pre=volume={:.2}dB", previo(bandas))];
    for (hercios, db) in BANDAS.iter().zip(bandas) {
        partes.push(format!(
            "equalizer@b{hercios}=frequency={hercios}:width_type=o:width=1:gain={db:.2}"
        ));
    }
    format!("{ETIQUETA}:lavfi=[{}]", partes.join(","))
}

/// Con qué se reconocen los de las voces.
const CLARAS: &str = "@voces";
const DE_NOCHE: &str = "@noche";
/// Lo que un receptor sabe abrir él mismo.
const SIN_ABRIR: &str = "ac3,eac3,dts-hd,truehd";

/// Las voces por delante. En lo que trae un canal para ellas se sube ese; en lo demás se sacan del centro.
/// Después se quita retumbe y se levanta la zona en la que se entienden las palabras.
fn filtro_de_voces(canales: &str) -> String {
    let resto = match canales {
        "5.1" => Some("5.1|FL=0.7*FL|FR=0.7*FR|FC=1.5*FC|LFE=0.5*LFE|BL=0.6*BL|BR=0.6*BR"),
        "5.1(side)" => {
            Some("5.1(side)|FL=0.7*FL|FR=0.7*FR|FC=1.5*FC|LFE=0.5*LFE|SL=0.6*SL|SR=0.6*SR")
        }
        "7.1" => Some(
            "7.1|FL=0.7*FL|FR=0.7*FR|FC=1.5*FC|LFE=0.5*LFE|BL=0.6*BL|BR=0.6*BR|SL=0.6*SL|SR=0.6*SR",
        ),
        _ => None,
    };
    let centro = resto.map_or_else(
        || {
            // El realce deja las voces en un canal propio: se juntan otra vez en dos.
            "aformat=channel_layouts=stereo,dialoguenhance=original=0.8:enhance=1.4:voice=4,\
             pan=stereo|FL=FL+0.8*FC|FR=FR+0.8*FC"
                .to_owned()
        },
        |pan| format!("pan={pan}"),
    );
    format!(
        "{CLARAS}:lavfi=[{centro},highpass=f=90,equalizer=f=2600:width_type=o:width=1.6:gain=3.5,\
         alimiter=limit=0.95:level=disabled]"
    )
}

/// Lo flojo sube y lo fuerte baja, despacio para que no se note respirar.
fn filtro_de_noche() -> String {
    format!(
        "{DE_NOCHE}:lavfi=[dynaudnorm=framelen=300:gausssize=13:peak=0.6:maxgain=6:compress=9,\
         alimiter=limit=0.7:level=disabled]"
    )
}

/// Con qué se reconoce el refuerzo entre los filtros.
const REFUERZO: &str = "@refuerzo";
/// Decibelios de más con el volumen al máximo: diez es oírlo el doble de fuerte.
const REFUERZO_MAXIMO: f64 = 10.0;

/// Decibelios de más para un volumen por encima de 100.
fn refuerzo(volumen: f64) -> f64 {
    ((volumen - 100.0) / (VOLUMEN_MAXIMO - 100.0)).clamp(0.0, 1.0) * REFUERZO_MAXIMO
}

fn filtro_de_refuerzo(db: f64) -> String {
    format!("{REFUERZO}:lavfi=[volume@sube=volume={db:.2}dB,alimiter=limit=0.97:level=disabled]")
}

fn previo(bandas: &[f32; BANDAS.len()]) -> f32 {
    -bandas.iter().copied().fold(0.0, f32::max)
}

fn acotar(bandas: &[f32; BANDAS.len()]) -> [f32; BANDAS.len()] {
    bandas.map(|db| {
        if db.is_finite() {
            db.clamp(-TOPE_BANDA, TOPE_BANDA)
        } else {
            0.0
        }
    })
}

impl Mesa {
    pub fn nueva(mpv: &'static Mpv) -> Self {
        Self {
            mpv,
            turno: Arc::default(),
            nivel: Arc::new(AtomicU64::new(1.0_f64.to_bits())),
            con_bandas: false,
            reforzado: false,
            voces: Voces::default(),
            sin_tocar: false,
            bandas: [0.0; BANDAS.len()],
            volumen: 100.0,
        }
    }

    /// Deja el sonido en `parte` sin fundir, y corta el fundido que hubiera.
    pub fn de_golpe(&self, parte: f64) {
        self.turno.fetch_add(1, Ordering::AcqRel);
        poner(self.mpv, &self.nivel, parte);
    }

    /// Lo lleva a `hasta` en esos segundos, desde donde esté.
    pub fn fundir(&self, hasta: f64, segundos: f64) {
        let hasta = if hasta.is_finite() {
            hasta.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if !segundos.is_finite() || segundos <= 0.0 {
            self.de_golpe(hasta);
            return;
        }
        let segundos = segundos.min(60.0);
        let suyo = self.turno.fetch_add(1, Ordering::AcqRel) + 1;
        let (mpv, turno, nivel) = (self.mpv, self.turno.clone(), self.nivel.clone());
        let de = f64::from_bits(nivel.load(Ordering::Acquire));
        std::thread::spawn(move || {
            let empieza = Instant::now();
            loop {
                let avance = empieza.elapsed().as_secs_f64() / segundos;
                if turno.load(Ordering::Acquire) != suyo {
                    return;
                }
                poner(mpv, &nivel, curva(de, hasta, avance));
                if avance >= 1.0 {
                    return;
                }
                std::thread::sleep(PASO);
            }
        });
    }

    /// El volumen de la persona. Por encima de 100 se refuerza con un filtro que no deja que sature: el
    /// volumen de mpv va detrás de los filtros, y subirlo cortaría los picos.
    pub fn volumen(&mut self, volumen: f64) -> Result<(), String> {
        let volumen = if volumen.is_finite() {
            volumen.clamp(0.0, VOLUMEN_MAXIMO)
        } else {
            100.0
        };
        self.volumen = volumen;
        if self.sin_tocar {
            return Ok(());
        }
        self.mpv
            .ordenar(&["set", "volume", &format!("{:.1}", volumen.min(100.0))])?;
        let db = refuerzo(volumen);
        if db <= 0.0 {
            if std::mem::take(&mut self.reforzado) {
                return self.mpv.ordenar(&["af", "remove", REFUERZO]);
            }
            return Ok(());
        }
        if std::mem::replace(&mut self.reforzado, true) {
            return self.mpv.ordenar(&[
                "af-command",
                &REFUERZO[1..],
                "volume",
                &format!("{db:.2}dB"),
                "volume@sube",
            ]);
        }
        self.mpv.ordenar(&["af", "add", &filtro_de_refuerzo(db)])
    }

    /// Las voces por delante, y lo de noche. Se pide otra vez con cada pista: sus canales pueden ser otros.
    pub fn voces(&mut self, como: Voces) -> Result<(), String> {
        let antes = std::mem::replace(&mut self.voces, como);
        if self.sin_tocar {
            return Ok(());
        }
        // Lo de noche va siempre detrás: nivela lo que ya se ha puesto por delante.
        if antes.noche {
            self.mpv.ordenar(&["af", "remove", DE_NOCHE])?;
        }
        if antes.claras {
            self.mpv.ordenar(&["af", "remove", CLARAS])?;
        }
        if como.claras {
            let canales = self
                .mpv
                .leer("current-tracks/audio/demux-channels")
                .unwrap_or_default();
            self.mpv
                .ordenar(&["af", "add", &filtro_de_voces(&canales)])?;
        }
        if como.noche {
            self.mpv.ordenar(&["af", "add", &filtro_de_noche()])?;
        }
        Ok(())
    }

    /// El sonido sale como está en el archivo, por una salida que no usa nadie más. Lo que se le hacía se
    /// quita, porque con algo puesto mpv tendría que abrirlo; al volver, se pone otra vez.
    pub fn sin_tocar(&mut self, si: bool) -> Result<(), String> {
        if si == self.sin_tocar {
            return Ok(());
        }
        if si {
            let (voces, bandas, volumen) = (self.voces, self.bandas, self.volumen);
            self.voces(Voces::default())?;
            self.ecualizar(&[0.0; BANDAS.len()])?;
            self.volumen(100.0)?;
            (self.voces, self.bandas, self.volumen) = (voces, bandas, volumen);
        }
        self.sin_tocar = si;
        let (formatos, sola) = if si { (SIN_ABRIR, "yes") } else { ("", "no") };
        self.mpv.ordenar(&["set", "audio-spdif", formatos])?;
        self.mpv.ordenar(&["set", "audio-exclusive", sola])?;
        if !si {
            let (voces, bandas, volumen) = (self.voces, self.bandas, self.volumen);
            self.voces = Voces::default();
            self.voces(voces)?;
            self.ecualizar(&bandas)?;
            self.volumen(volumen)?;
        }
        Ok(())
    }

    pub fn nivelar(&self, como: Nivelado) -> Result<(), String> {
        let valor = match como {
            Nivelado::No => "no",
            Nivelado::Cancion => "track",
            Nivelado::Disco => "album",
        };
        self.mpv.ordenar(&["set", "replaygain", valor])
    }

    /// Pone las bandas. Con el filtro ya puesto se mueven sus mandos, que no corta el sonido.
    pub fn ecualizar(&mut self, bandas: &[f32; BANDAS.len()]) -> Result<(), String> {
        let bandas = acotar(bandas);
        self.bandas = bandas;
        if self.sin_tocar {
            return Ok(());
        }
        if bandas.iter().all(|db| db.abs() < 0.05) {
            if std::mem::take(&mut self.con_bandas) {
                return self.mpv.ordenar(&["af", "remove", ETIQUETA]);
            }
            return Ok(());
        }
        if !self.con_bandas {
            self.con_bandas = true;
            return self.mpv.ordenar(&["af", "add", &filtro(&bandas)]);
        }
        let etiqueta = &ETIQUETA[1..];
        let mandar = |que: &str, valor: String, a: &str| {
            self.mpv.ordenar(&["af-command", etiqueta, que, &valor, a])
        };
        mandar("volume", format!("{:.2}dB", previo(&bandas)), "volume@pre")?;
        for (hercios, db) in BANDAS.iter().zip(bandas) {
            mandar("gain", format!("{db:.2}"), &format!("equalizer@b{hercios}"))?;
        }
        Ok(())
    }
}

fn poner(mpv: &Mpv, nivel: &AtomicU64, parte: f64) {
    nivel.store(parte.to_bits(), Ordering::Release);
    // Si mpv se está cerrando, ya no hay nada que fundir.
    let _ = mpv.ordenar(&["set", "volume-gain", &format!("{:.2}", decibelios(parte))]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_se_va_y_lo_que_llega_suman_siempre_lo_mismo() {
        for paso in 0..=20 {
            let avance = f64::from(paso) / 20.0;
            let (sale, entra) = (curva(1.0, 0.0, avance), curva(0.0, 1.0, avance));
            let suma = sale.powi(2) + entra.powi(2);
            assert!((suma - 1.0).abs() < 1e-9, "en {avance}: {suma}");
        }
        assert_eq!(decibelios(1.0), 0.0);
        assert_eq!(decibelios(0.0), NADA);
        // Un fundido cortado a la mitad vuelve desde donde estaba.
        let mitad = curva(1.0, 0.0, 0.5);
        assert!((curva(mitad, 1.0, 0.0) - mitad).abs() < 1e-9);
    }

    #[test]
    fn el_refuerzo_empieza_pasado_el_cien() {
        assert_eq!(refuerzo(40.0), 0.0);
        assert_eq!(refuerzo(100.0), 0.0);
        assert!((refuerzo(150.0) - 5.0).abs() < 1e-9);
        assert!((refuerzo(900.0) - REFUERZO_MAXIMO).abs() < 1e-9);
        assert!(filtro_de_refuerzo(5.0).contains("volume=5.00dB,alimiter"));
    }

    #[test]
    fn el_ecualizador_solo_lleva_numeros_acotados() {
        let mut bandas = [0.0; BANDAS.len()];
        bandas[0] = f32::NAN;
        bandas[1] = 90.0;
        bandas[2] = -90.0;
        let bandas = acotar(&bandas);
        assert_eq!(bandas[..3], [0.0, TOPE_BANDA, -TOPE_BANDA]);
        let texto = filtro(&bandas);
        assert!(texto.starts_with("@bandas:lavfi=[volume@pre=volume=-12.00dB,"));
        assert_eq!(texto.matches("equalizer@b").count(), BANDAS.len());
        assert!(!texto.contains("NaN"));
    }
}
