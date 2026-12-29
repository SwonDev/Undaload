//! Cómo se ven los subtítulos: lo que se elige en la app, dicho como lo entiende mpv.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::mensajes::{Aspecto, Borde};
use crate::mpv::Mpv;
use crate::rotulos::Rotulos;

/// Las familias de letra que se admiten son nombres, no trozos de otra cosa.
const LETRA_MAXIMA: usize = 80;

/// Las opciones de mpv con su valor.
fn opciones(a: &Aspecto) -> Vec<(&'static str, String)> {
    let [rojo, verde, azul] = a.color;
    // Contorno, sombra, y de qué color va lo que haya detrás.
    let (estilo, contorno, sombra, detras) = match a.borde {
        Borde::Contorno => ("outline-and-shadow", 1.65, 0.0, "#AF000000".to_owned()),
        Borde::Sombra => ("outline-and-shadow", 0.35, 1.6, "#C8000000".to_owned()),
        Borde::Franja | Borde::Caja => {
            let suya = a.borde.tapa().unwrap_or(100.0);
            let tapa = a.opacidad.filter(|o| o.is_finite()).unwrap_or(suya);
            let tapa = (tapa.clamp(0.0, 100.0) * 2.55).round() as u8;
            let [rojo, verde, azul] = a.fondo;
            let color = format!("#{tapa:02X}{rojo:02X}{verde:02X}{azul:02X}");
            ("background-box", 0.0, 4.0, color)
        }
    };
    let letra: String = a
        .letra
        .chars()
        .filter(|c| !c.is_control())
        .take(LETRA_MAXIMA)
        .collect();
    let si_o_no = |v: bool| if v { "yes" } else { "no" }.to_owned();
    let altura = if a.altura.is_finite() {
        a.altura.clamp(0.0, 100.0)
    } else {
        100.0
    };
    vec![
        (
            "sub-ass-override",
            if a.respetar { "scale" } else { "force" }.to_owned(),
        ),
        (
            "sub-font",
            if letra.trim().is_empty() {
                "sans-serif".to_owned()
            } else {
                letra
            },
        ),
        ("sub-color", format!("#FF{rojo:02X}{verde:02X}{azul:02X}")),
        ("sub-border-style", estilo.to_owned()),
        ("sub-outline-size", format!("{contorno:.2}")),
        ("sub-shadow-offset", format!("{sombra:.2}")),
        ("sub-back-color", detras),
        ("sub-bold", si_o_no(a.negrita)),
        ("sub-pos", format!("{altura:.0}")),
    ]
}

/// Con qué se dibuja la muestra, aparte de los subtítulos de verdad.
const MUESTRA: &str = "7";
const DICE: &str = "Así se leen los subtítulos";
/// La muestra se coloca en un cuadro de este alto, que es el que usa mpv para los suyos.
const ALTO: f64 = 720.0;
/// Lo que separa mpv los subtítulos del borde.
const MARGEN: f64 = 34.0;
/// El tamaño de letra de serie de los subtítulos.
const LETRA: f64 = 38.0;

/// Más arriba que esto no se apartan, por mucho que tapen los controles.
const TOPE: f32 = 35.0;

/// La altura a la que van, en las unidades de mpv, si los controles tapan `parte` de abajo. mpv los separa además
/// un margen, así que no hay que subirlos entero lo que se tapa. Los que ya van más arriba se quedan.
fn altura(suya: f32, parte: f32) -> f32 {
    let suya = if suya.is_finite() {
        suya.clamp(0.0, 100.0)
    } else {
        100.0
    };
    if !parte.is_finite() || parte <= 0.0 {
        return suya;
    }
    let libre = 100.0 * (1.0 - parte) + (100.0 * MARGEN / ALTO) as f32;
    suya.min(libre.max(TOPE))
}

/// Por dónde van y adónde.
#[derive(Default)]
struct Subida {
    va: f32,
    hasta: f32,
    /// Hay un hilo llevándolos.
    en_marcha: bool,
}

/// Un paso de camino: rápido al salir y suave al llegar. Se puede cambiar de idea en cualquier momento.
fn paso(va: f32, hasta: f32) -> f32 {
    let falta = hasta - va;
    if falta.abs() < 0.15 {
        hasta
    } else {
        va + falta * 0.26
    }
}

/// Cada cuánto se da uno.
const CADA: Duration = Duration::from_millis(16);

/// Los subtítulos de un reproductor.
pub(crate) struct Letras {
    mpv: &'static Mpv,
    aspecto: Aspecto,
    /// Lo que tapan de abajo los controles, de 0 a 1.
    tapado: f32,
    subida: Arc<Mutex<Subida>>,
    escala: f64,
    muestra: bool,
    rotulos: &'static Rotulos,
}

impl Letras {
    pub fn nuevas(mpv: &'static Mpv, rotulos: &'static Rotulos) -> Self {
        Self {
            mpv,
            aspecto: Aspecto::default(),
            tapado: 0.0,
            subida: Arc::new(Mutex::new(Subida {
                va: 100.0,
                hasta: 100.0,
                en_marcha: false,
            })),
            escala: 1.0,
            muestra: false,
            rotulos,
        }
    }

    /// Cómo se ven. Vale para los que se vean ahora y para los que se elijan después.
    pub fn aplicar(&mut self, aspecto: Aspecto) -> Result<(), String> {
        // Su altura se pone aparte: depende también de lo que tapen los controles.
        for (nombre, valor) in opciones(&aspecto) {
            if nombre != "sub-pos" {
                self.mpv.ordenar(&["set", nombre, &valor])?;
            }
        }
        self.aspecto = aspecto;
        self.colocar(true)?;
        self.ensenar()
    }

    /// Los pone por encima de lo que tapan los controles, o los devuelve a su sitio.
    pub fn apartar(&mut self, parte: f32, de_golpe: bool) -> Result<(), String> {
        self.tapado = parte;
        self.colocar(de_golpe)?;
        self.ensenar()
    }

    fn colocar(&self, de_golpe: bool) -> Result<(), String> {
        fn poner(mpv: &Mpv, va: f32) -> Result<(), String> {
            mpv.ordenar(&["set", "sub-pos", &format!("{va:.2}")])
        }
        let mpv = self.mpv;
        let mut subida = self.subida.lock().unwrap_or_else(PoisonError::into_inner);
        subida.hasta = altura(self.aspecto.altura, self.tapado);
        if de_golpe {
            subida.va = subida.hasta;
            return poner(mpv, subida.va);
        }
        if subida.en_marcha || subida.va == subida.hasta {
            return Ok(());
        }
        subida.en_marcha = true;
        let suya = Arc::clone(&self.subida);
        std::thread::spawn(move || {
            loop {
                let mut subida = suya.lock().unwrap_or_else(PoisonError::into_inner);
                subida.va = paso(subida.va, subida.hasta);
                // Que falle uno no es para dejarlos a medio camino: el siguiente lo corrige.
                let _ = poner(mpv, subida.va);
                if subida.va == subida.hasta {
                    subida.en_marcha = false;
                    return;
                }
                drop(subida);
                std::thread::sleep(CADA);
            }
        });
        Ok(())
    }

    /// Su tamaño: 1 es el suyo.
    pub fn escalar(&mut self, escala: f64) -> Result<(), String> {
        if !escala.is_finite() {
            return Ok(());
        }
        self.escala = escala.clamp(0.25, 4.0);
        self.mpv
            .ordenar(&["set", "sub-scale", &format!("{:.2}", self.escala)])?;
        self.ensenar()
    }

    /// Enseña una frase con el aspecto que tienen, en lugar de los de verdad, o vuelve a ellos.
    pub fn probar(&mut self, si: bool) -> Result<(), String> {
        self.muestra = si;
        self.rotulos.con_muestra(si)?;
        if si {
            return self.ensenar();
        }
        self.mpv.ordenar(&["osd-overlay", MUESTRA, "none", ""])
    }

    fn ensenar(&self) -> Result<(), String> {
        if !self.muestra {
            return Ok(());
        }
        // La muestra se dibuja con el aspecto de los letreros de mpv, que aquí no se usan para nada más.
        for (nombre, valor) in opciones(&self.aspecto) {
            let suya = nombre
                .strip_prefix("sub-")
                .filter(|n| !matches!(*n, "ass-override" | "pos"));
            if let Some(suya) = suya {
                self.mpv.ordenar(&["set", &format!("osd-{suya}"), &valor])?;
            }
        }
        let letra = format!("{:.1}", LETRA * self.escala);
        self.mpv.ordenar(&["set", "osd-font-size", &letra])?;
        let va = f64::from(altura(self.aspecto.altura, self.tapado));
        let y = (ALTO * va / 100.0 - MARGEN).max(LETRA * self.escala);
        let que = format!("{{\\an2\\pos(640,{y:.0})}}{DICE}");
        self.mpv.ordenar(&[
            "osd-overlay",
            MUESTRA,
            "ass-events",
            &que,
            "1280",
            &format!("{ALTO:.0}"),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn de(a: &Aspecto, cual: &str) -> String {
        let todas = opciones(a);
        let (_, valor) = todas.iter().find(|(n, _)| *n == cual).expect("está");
        valor.clone()
    }

    /// Con unos controles de 116 puntos en una ventana de 740, acaban justo encima; los que ya van más arriba no se
    /// mueven, y al irse los controles vuelven a donde estaban.
    #[test]
    fn se_apartan_lo_justo_y_vuelven() {
        let parte = 116.0 / 740.0;
        let sube = altura(100.0, parte);
        let acaba = f64::from(sube) / 100.0 - MARGEN / ALTO;
        assert!((acaba - (1.0 - f64::from(parte))).abs() < 1e-3, "{acaba}");
        assert_eq!(altura(70.0, parte), 70.0);
        assert_eq!(altura(100.0, 0.0), 100.0);
        assert_eq!(altura(f32::NAN, f32::NAN), 100.0);
        assert_eq!(altura(100.0, 0.95), TOPE, "sin salirse por arriba");
        let (mut va, mut pasos) = (100.0, 0);
        while va != sube {
            let antes = va;
            va = paso(va, sube);
            assert!(va < antes && va >= sube, "sin pasarse");
            pasos += 1;
        }
        assert!((8..24).contains(&pasos), "un cuarto de segundo: {pasos}");
    }

    #[test]
    fn solo_salen_valores_acotados() {
        let a = Aspecto {
            respetar: false,
            letra: format!("Avenir\n{}", "x".repeat(200)),
            color: [255, 214, 10],
            borde: Borde::Caja,
            fondo: [0, 0, 128],
            opacidad: None,
            negrita: true,
            altura: f32::NAN,
        };
        assert_eq!(de(&a, "sub-back-color"), "#FF000080");
        let con = |opacidad| Aspecto {
            borde: Borde::Franja,
            opacidad,
            ..Aspecto::default()
        };
        assert_eq!(de(&con(None), "sub-back-color"), "#8C000000");
        assert_eq!(de(&con(Some(20.0)), "sub-back-color"), "#33000000");
        assert_eq!(de(&con(Some(900.0)), "sub-back-color"), "#FF000000");
        assert_eq!(de(&con(Some(f32::NAN)), "sub-back-color"), "#8C000000");
        assert_eq!(de(&a, "sub-color"), "#FFFFD60A");
        assert_eq!(de(&a, "sub-pos"), "100");
        assert_eq!(de(&a, "sub-ass-override"), "force");
        let letra = de(&a, "sub-font");
        assert!(letra.starts_with("Avenir") && !letra.contains('\n'));
        assert_eq!(letra.chars().count(), LETRA_MAXIMA);
        // De serie no se toca lo que traigan ellos.
        assert_eq!(de(&Aspecto::default(), "sub-ass-override"), "scale");
        assert_eq!(de(&Aspecto::default(), "sub-font"), "sans-serif");
    }
}
