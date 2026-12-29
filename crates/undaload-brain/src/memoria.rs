//! Cómo anda de memoria el Mac ahora mismo, según macOS, y qué le falta a un modelo para caber.

use std::process::Command;

/// Lo apurado que está macOS (`kern.memorystatus_vm_pressure_level`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Presion {
    /// Hay de sobra.
    Normal,
    /// macOS ha empezado a pedir memoria a las apps.
    Alta,
    /// macOS puede empezar a cerrar procesos.
    Critica,
}

/// La memoria de este momento.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Memoria {
    /// Lo apurado que está macOS.
    pub presion: Presion,
    /// Lo que se puede usar sin echar a nadie, en GiB.
    pub disponible_gib: f64,
}

impl Memoria {
    /// La de ahora, en un Mac con `ram_gib`. `None` si macOS no la dice.
    pub fn ahora(ram_gib: f64) -> Option<Self> {
        let salida = Command::new("/usr/sbin/sysctl")
            .args([
                "-n",
                "kern.memorystatus_vm_pressure_level",
                "kern.memorystatus_level",
            ])
            .output()
            .ok()?;
        Self::leer(&String::from_utf8_lossy(&salida.stdout), ram_gib)
    }

    /// Dos líneas: el nivel de presión (1, 2 o 4) y el tanto por ciento disponible.
    fn leer(texto: &str, ram_gib: f64) -> Option<Self> {
        let mut numeros = texto.lines().map(|l| l.trim().parse::<u32>().ok());
        let presion = match numeros.next()?? {
            0 | 1 => Presion::Normal,
            2 => Presion::Alta,
            _ => Presion::Critica,
        };
        let porcentaje = numeros.next()??;
        Some(Self {
            presion,
            disponible_gib: ram_gib * f64::from(porcentaje.min(100)) / 100.0,
        })
    }
}

/// La memoria reservada de este momento, en GiB: la que macOS no puede mover, que es donde va un modelo. Es la
/// misma cuenta que hace un gestor de modelos antes de negarse.
#[must_use]
pub fn reservada() -> Option<f64> {
    let salida = Command::new("/usr/bin/vm_stat").output().ok()?;
    leer_reservada(&String::from_utf8_lossy(&salida.stdout))
}

/// «Mach Virtual Memory Statistics: (page size of 16384 bytes)» y, más abajo, «Pages wired down: 310314.».
fn leer_reservada(texto: &str) -> Option<f64> {
    let pagina = numero_tras(texto, "page size of ")?;
    let linea = texto.lines().find(|l| l.starts_with("Pages wired down"))?;
    let paginas = numero_tras(linea.split_once(':')?.1.trim_start(), "")?;
    Some(paginas * pagina / f64::from(1 << 30))
}

/// Por qué no cabe un modelo, según quien se ha negado a cargarlo. Las cifras son las suyas, en GiB, si las dio.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Falta {
    /// Lo que necesita el modelo.
    pub necesita: Option<f64>,
    /// Hasta dónde deja llegar la memoria reservada, con el modelo ya dentro.
    pub techo: Option<f64>,
    /// Lo que había disponible cuando el propio motor dijo que no.
    pub habia: Option<f64>,
    /// No es la memoria: ya hay otro modelo cargado, y es de este proceso.
    pub ajeno: Option<u32>,
}

impl Falta {
    /// Lo que dice un motor o un gestor al negarse, si es por la memoria.
    #[must_use]
    pub fn leer(mensaje: &str) -> Option<Self> {
        const POR_ESO: [&str; 12] = [
            "no cabe en la memoria",
            "no caben dos",
            "no liberó su memoria",
            "por encima del techo",
            "kernel panic",
            "not enough free memory",
            "not enough memory",
            "insufficient memory",
            "out of memory",
            // Metal lo escribe todo junto.
            "erroroutofmemory",
            // Splash, cuando ni con lo mínimo entra en su tope.
            "the memory budget has no room",
            "the floors of the memory plan require",
        ];
        let bajo = mensaje.to_lowercase();
        // Sin poder medirla no es que falte.
        if bajo.contains("no puedo medir") || !POR_ESO.iter().any(|p| bajo.contains(p)) {
            return None;
        }
        // El nombre del modelo también lleva números: solo cuentan los que siguen a su palabra.
        let tras = |marcas: &[&str]| marcas.iter().find_map(|m| numero_tras(&bajo, m));
        Some(Self {
            necesita: tras(&["necesita ~", "necesita "]),
            techo: tras(&["techo de "]),
            habia: None,
            ajeno: tras(&["cargado (pid "]).map(|n| n as u32),
        })
    }

    /// Cómo se le cuenta a la persona.
    #[must_use]
    pub fn frase(&self) -> String {
        if self.ajeno.is_some() {
            return "El modelo está ocupado con otra app. En cuanto quede libre, sigo.".to_owned();
        }
        format!("{} {}", Self::QUE, self.que_hacer())
    }

    /// Lo que pasa.
    pub const QUE: &str = "Ahora no quepo en la memoria del Mac.";

    /// Cuánto necesita y qué se puede hacer.
    #[must_use]
    pub fn que_hacer(&self) -> String {
        // Las dos enteras: cada una se traduce por su cuenta.
        match self.necesita {
            Some(gib) => format!(
                "Necesito unos {:.0} GB: si cierras alguna app grande, como el navegador, me pongo con ello.",
                gib.ceil()
            ),
            None => {
                "Si cierras alguna app grande, como el navegador, me pongo con ello.".to_owned()
            }
        }
    }
}

/// El número que va justo detrás de `marca`.
fn numero_tras(texto: &str, marca: &str) -> Option<f64> {
    let (_, resto) = texto.split_once(marca)?;
    let fin = resto
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(resto.len());
    resto[..fin].trim_end_matches('.').parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_entiende_por_que_no_cabe_y_con_que_cifras() {
        let de_verdad = "«qwen4-35b-a3b-uncensored» necesita ~15.0 GiB (límite de Splash) y el wired está en \
                         5.38 (ahora): quedaría en 20.38 GiB, por encima del techo de 19.5. Cierra el navegador \
                         u otra app que use la GPU y reintenta";
        let falta = Falta::leer(de_verdad).expect("es por la memoria");
        assert_eq!((falta.necesita, falta.techo), (Some(15.0), Some(19.5)));
        assert_eq!(
            falta.frase(),
            "Ahora no quepo en la memoria del Mac. Necesito unos 15 GB: si cierras alguna app grande, como \
             el navegador, me pongo con ello."
        );
        // Con otro intento delante, como lo cuenta el gestor al pasar por varios.
        let varios = format!("splash 1.9.1: {de_verdad}");
        assert_eq!(Falta::leer(&varios), Some(falta));
        let sin_techo = "no se pudo asegurar el backend: qwen4-35b no cabe en la memoria disponible \
                         (necesita 14 GiB wired)";
        let falta = Falta::leer(sin_techo).expect("es por la memoria");
        assert_eq!((falta.necesita, falta.techo), (Some(14.0), None));
        for sin_cifras in [
            "la memoria wired está en 17.3 GiB (ahora) y el techo es 16.0: arrancar «x» ahora podría provocar un kernel panic",
            "hay otro modelo cargado (pid 812) y no caben dos en 24 GB. Ciérralo y reintenta.",
            "el modelo anterior no liberó su memoria a tiempo; no arranco otro para no provocar un pico de wired",
            "not enough free memory to start (3.1 GiB)",
        ] {
            let falta = Falta::leer(sin_cifras).unwrap_or_else(|| panic!("{sin_cifras}"));
            let ajeno = sin_cifras.contains("pid").then_some(812);
            assert_eq!(
                falta,
                Falta {
                    ajeno,
                    ..Falta::default()
                },
                "{sin_cifras}"
            );
            assert!(!falta.frase().contains(char::is_numeric));
        }
        for otra_cosa in [
            "«x» no está en el catálogo",
            "no puedo medir la memoria wired (vm_stat no responde), así que no arranco ningún modelo: arrancar a \
             ciegas es justo lo que provoca los kernel panics",
            "this request exceeds the context window",
            "",
        ] {
            assert_eq!(Falta::leer(otra_cosa), None, "{otra_cosa}");
        }
    }

    #[test]
    fn la_reservada_se_cuenta_como_la_cuenta_el_gestor() {
        let texto = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\n\
                     Pages free:                                9201.\n\
                     Pages wired down:                             310314.\n";
        let gib = leer_reservada(texto).expect("la dice");
        assert!((gib - 4.735).abs() < 0.001, "{gib}");
        assert_eq!(leer_reservada("Pages free: 1."), None);
        assert!(reservada().is_some_and(|g| g > 0.5), "este Mac la dice");
    }

    #[test]
    fn se_entiende_lo_que_dice_macos() {
        let m = Memoria::leer("1\n75\n", 24.0).expect("memoria");
        assert_eq!((m.presion, m.disponible_gib), (Presion::Normal, 18.0));
        assert_eq!(
            Memoria::leer("2\n30\n", 24.0).unwrap().presion,
            Presion::Alta
        );
        assert_eq!(
            Memoria::leer("4\n5\n", 24.0).unwrap().presion,
            Presion::Critica
        );
        assert_eq!(Memoria::leer("", 24.0), None);
        assert_eq!(Memoria::leer("1\n", 24.0), None);
        assert!(Memoria::ahora(24.0).is_some(), "este Mac la dice");
    }
}
