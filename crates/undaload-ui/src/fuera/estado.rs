//! Lo que se cuenta fuera de lo que está bajando. Se deja escrito en un archivo que leen el widget y el control
//! sin despertar a la app, y se avisa a macOS cuando merece la pena volver a pintarlos: los que se piden de más,
//! los deja para luego.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use undaload_engines::EstadoDescarga;

use super::{se_calla, se_puede_decir};
use crate::biblioteca::averiguar;
use crate::state::State;
use crate::{descarga, proximos};

/// De cuántas se dice el nombre.
const NOMBRADAS: usize = 4;
/// Los estrenos que se cuentan: en el widget caben menos y dice cuántos quedan.
const ESTRENOS: usize = 20;
/// Mientras algo baja, cada cuánto se renueva aunque no haya cambiado nada. En `Estado.swift` caduca bastante
/// después.
const RENOVAR: Duration = Duration::from_secs(5 * 60);
/// Cuánto tiene que avanzar para volver a pintarlo antes.
const SALTO: i64 = 5;
/// Cada cuánto se mira.
const RONDA: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Descarga {
    /// Solo sirve para distinguirlas en la lista: no es el identificador del torrent.
    pub id: String,
    pub titulo: String,
    pub avance: f64,
    pub faltan: Option<u64>,
}

/// Un episodio que sale hoy de algo que se sigue.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Estreno {
    pub titulo: String,
    /// «T2 · E5».
    pub cual: String,
}

/// Lo que sale ese día. Fuera se puede leer al siguiente, y entonces ya no vale.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Hoy {
    /// «2026-12-31».
    pub dia: String,
    pub salen: Vec<Estreno>,
}

impl Hoy {
    /// Nada si no se sigue ninguna serie que se pueda nombrar.
    fn de(s: &State) -> Option<Self> {
        let dia = averiguar::hoy();
        let seguidas = proximos::seguidas(s);
        let mut suyas = seguidas
            .iter()
            .filter(|x| {
                !se_calla(s, || {
                    crate::continuar::identificar(Path::new(&x.nombre)).insinua()
                })
            })
            .peekable();
        suyas.peek()?;
        let salen = suyas
            .filter_map(|x| {
                let y = x.sale.as_ref().filter(|y| y.fecha == dia)?;
                Some(Estreno {
                    titulo: x.nombre.clone(),
                    // El widget lo enseña tal como le llega.
                    cual: crate::idioma::dicho(format!("T{} · E{}", y.temporada, y.episodio)),
                })
            })
            .take(ESTRENOS)
            .collect();
        Some(Self { dia, salen })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Estado {
    pub cuando: f64,
    /// En el que se dice todo fuera de la app.
    pub idioma: String,
    pub abierta: bool,
    pub bajando: usize,
    pub en_pausa: usize,
    pub descargas: Vec<Descarga>,
    pub avance: Option<f64>,
    pub faltan: Option<u64>,
    pub velocidad: u64,
    pub se_puede_pausar: bool,
    pub se_puede_seguir: bool,
    /// El modo tranquilo.
    pub tranquilo: bool,
    /// La búsqueda privada.
    pub privada: bool,
    pub hoy: Option<Hoy>,
}

impl Estado {
    /// Cómo van las descargas ahora. Lo privado y lo de adultos no cuenta en ninguna cifra: con decir que hay
    /// algo, o cuánto le falta, ya se nota.
    pub fn de(s: &State) -> Self {
        let mut filas = s.filas();
        filas.retain(|f| se_puede_decir(s, f));
        let vivas: Vec<_> = filas
            .iter()
            .filter(|f| {
                f.viva
                    && !f.comprobando
                    && matches!(
                        f.estado,
                        EstadoDescarga::Descargando | EstadoDescarga::EnCola
                    )
            })
            .collect();
        let velocidad: u64 = filas.iter().filter_map(|f| f.velocidad).sum();
        let (mut hecho, mut total) = (0.0, 0.0);
        for f in &vivas {
            if let Some(t) = f.tamano.filter(|t| *t > 0) {
                hecho += t as f64 * f.progreso.clamp(0.0, 100.0) / 100.0;
                total += t as f64;
            }
        }
        // Con alguna de la que no se sabe cuánto ocupa, lo que falta en total tampoco se sabe.
        let medidas = vivas.iter().all(|f| f.tamano.is_some());
        Self {
            cuando: ahora(),
            idioma: undaload_idioma::actual().id().to_owned(),
            abierta: true,
            bajando: vivas.len(),
            en_pausa: filas
                .iter()
                .filter(|f| f.viva && descarga::se_puede_seguir(s, f))
                .count(),
            descargas: vivas
                .iter()
                .take(NOMBRADAS)
                .enumerate()
                .map(|(i, f)| Descarga {
                    id: i.to_string(),
                    titulo: f.titulo(),
                    avance: (f.progreso / 100.0).clamp(0.0, 1.0),
                    faltan: f.restante,
                })
                .collect(),
            avance: (total > 0.0).then_some(hecho / total),
            faltan: (medidas && velocidad > 0 && total > 0.0)
                .then(|| ((total - hecho) / velocidad as f64).ceil() as u64),
            velocidad,
            se_puede_pausar: filas
                .iter()
                .any(|f| f.viva && descarga::se_puede_pausar(s, f)),
            se_puede_seguir: filas
                .iter()
                .any(|f| f.viva && descarga::se_puede_seguir(s, f)),
            tranquilo: s.tranquilo,
            privada: s.preferencias.privada,
            hoy: Hoy::de(s),
        }
    }

    /// Dicho en una frase, para Siri.
    pub fn frase(&self) -> String {
        if self.bajando == 0 {
            return match self.en_pausa {
                0 => t!("No se está descargando nada").to_owned(),
                1 => t!("Nada en marcha y una descarga en pausa").to_owned(),
                n => tf!("Nada en marcha y {n} descargas en pausa"),
            };
        }
        let mut dichas: Vec<String> = self
            .descargas
            .iter()
            .map(|d| {
                let va = tf!("{}, al {:.0} %", d.titulo, d.avance * 100.0);
                match d.faltan {
                    Some(s) => tf!("{va}, le faltan {}", crate::formato::duracion(s)),
                    None => va,
                }
            })
            .collect();
        if dichas.is_empty() {
            return match self.bajando {
                1 => t!("Una descarga en marcha").to_owned(),
                n => tf!("{n} descargas en marcha"),
            };
        }
        let otras = self.bajando - dichas.len();
        if otras > 0 {
            dichas.push(match otras {
                1 => t!("otra más").to_owned(),
                n => tf!("otras {n}"),
            });
        }
        let ultima = dichas.pop().unwrap_or_default();
        let lista = if dichas.is_empty() {
            ultima
        } else {
            tf!("{} y {ultima}", dichas.join("; "))
        };
        tf!("Se está descargando {lista}")
    }

    /// Lo que, al cambiar, merece volver a pintarlo: ni la hora ni la velocidad.
    fn a_grandes_rasgos(&self) -> Rasgos {
        Rasgos {
            idioma: self.idioma.clone(),
            abierta: self.abierta,
            cuantas: (self.bajando, self.en_pausa),
            titulos: self.descargas.iter().map(|d| d.titulo.clone()).collect(),
            puede: (self.se_puede_pausar, self.se_puede_seguir),
            puestos: (self.tranquilo, self.privada),
            hoy: self.hoy.clone(),
        }
    }

    fn por_ciento(&self) -> i64 {
        self.avance.map_or(-1, |a| (a * 100.0) as i64)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Rasgos {
    idioma: String,
    abierta: bool,
    cuantas: (usize, usize),
    titulos: Vec<String>,
    puede: (bool, bool),
    puestos: (bool, bool),
    hoy: Option<Hoy>,
}

fn ahora() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Lo último que se dejó escrito.
#[derive(Debug, Default)]
pub struct Escrito {
    rasgos: Option<Rasgos>,
    por_ciento: i64,
    cuando: Option<Instant>,
    mirado: Option<Instant>,
}

impl Escrito {
    /// ¿Toca mirarlo? La interfaz da muchas vueltas por segundo.
    pub fn toca(&mut self) -> bool {
        if self.mirado.is_some_and(|m| m.elapsed() < RONDA) {
            return false;
        }
        self.mirado = Some(Instant::now());
        true
    }

    /// ¿Es distinto, o viejo, lo que se está enseñando?
    pub fn hay_que_contarlo(&self, e: &Estado) -> bool {
        self.rasgos.as_ref() != Some(&e.a_grandes_rasgos())
            || (e.bajando > 0
                && ((e.por_ciento() - self.por_ciento).abs() >= SALTO
                    || self.cuando.is_none_or(|c| c.elapsed() >= RENOVAR)))
    }

    /// Lo deja en `carpeta` y pide a macOS que lo vuelva a pintar.
    pub fn escribir(&mut self, carpeta: &Path, e: &Estado) {
        self.rasgos = Some(e.a_grandes_rasgos());
        self.por_ciento = e.por_ciento();
        self.cuando = Some(Instant::now());
        let hecho = serde_json::to_vec(e)
            .map_err(std::io::Error::from)
            .and_then(|bytes| {
                // Sin esperar al disco: en un corte de luz solo se pierde de qué hora era.
                let aparte = carpeta.join("estado.json.tmp");
                std::fs::write(&aparte, bytes)?;
                std::fs::rename(&aparte, carpeta.join("estado.json"))
            });
        match hecho {
            Ok(()) => super::puente::renovar(),
            Err(e) => undaload_sistema::diario::anotar("widget", e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bajando(por_ciento: f64) -> Estado {
        Estado {
            abierta: true,
            bajando: 1,
            avance: Some(por_ciento / 100.0),
            ..Estado::default()
        }
    }

    #[test]
    fn se_cuenta_lo_que_se_nota_y_no_cada_decima() {
        let mut antes = Escrito::default();
        let carpeta = std::env::temp_dir().join(format!("undaload-estado-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        assert!(antes.hay_que_contarlo(&bajando(10.0)));
        antes.escribir(&carpeta, &bajando(10.0));
        assert!(!antes.hay_que_contarlo(&bajando(12.0)));
        assert!(antes.hay_que_contarlo(&bajando(15.0)));
        let parada = Estado {
            bajando: 0,
            en_pausa: 1,
            ..bajando(10.0)
        };
        assert!(antes.hay_que_contarlo(&parada));
        antes.escribir(&carpeta, &parada);
        antes.cuando = antes.cuando.and_then(|c| c.checked_sub(RENOVAR));
        // Parado sigue siendo verdad dentro de una hora; bajando, no.
        assert!(!antes.hay_que_contarlo(&parada));
        antes.escribir(&carpeta, &bajando(10.0));
        antes.cuando = antes.cuando.and_then(|c| c.checked_sub(RENOVAR));
        assert!(antes.hay_que_contarlo(&bajando(10.0)));
        let escrito = std::fs::read_to_string(carpeta.join("estado.json")).unwrap();
        assert!(escrito.contains("\"se_puede_pausar\":false"), "{escrito}");
        std::fs::remove_dir_all(carpeta).unwrap();
    }

    #[test]
    fn la_frase_dice_cuantas_sin_nombrar_las_que_no_se_pueden_decir() {
        let mut e = bajando(40.0);
        assert_eq!(e.frase(), "Una descarga en marcha");
        e.bajando = 3;
        e.descargas = vec![Descarga {
            titulo: "Sintel".into(),
            avance: 0.4,
            faltan: Some(240),
            ..Descarga::default()
        }];
        assert_eq!(
            e.frase(),
            "Se está descargando Sintel, al 40 %, le faltan 4 min y otras 2"
        );
        assert_eq!(Estado::default().frase(), "No se está descargando nada");
    }
}
