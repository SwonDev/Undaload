//! Undine va de un sitio a otro por detrás de lo que se lee. Se mira en los píxeles: es donde lo vio quien lo contó.

use std::path::Path;

use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};

use crate::modelo::Modelo;
use crate::state::{Mensaje, Rol, State};
use crate::theme::Tema;

type Visor = HeadlessStepper<State>;

const DICHO: &str = "Una del Oeste muda, en buena calidad";
const TEMAS: [(Tema, &str); 2] = [(Tema::Claro, "claro"), (Tema::Oscuro, "oscuro")];

/// La portada, con ella ya fuera del agua.
fn portada(medida: (f32, f32), tema: Tema) -> Visor {
    let ajustes = HeadlessStepperConfig::default()
        .size(medida.0, medida.1)
        .scale(1.0)
        .scene("asistente-vacio")
        .gpu_timestamps(false);
    let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
    visor.update(|s, tx| {
        (s.tema, s.modelo) = (tema, Modelo::Listo);
        tx.instant();
    });
    visor.step_frames(2).expect("primeros");
    // El visor no dice cuándo están compilados, y hasta entonces ella no nada.
    for cual in crate::vista::sombreadores() {
        visor
            .runtime_mut()
            .set_shader_status(cual, rune::ShaderStatus::Ready);
    }
    visor.step_frames(90).expect("arranque");
    visor
}

/// El primer mensaje, como lo deja la app mientras piensa.
fn mandar(visor: &mut Visor) {
    visor.update(|s, tx| {
        s.mensajes = vec![Mensaje::nuevo(Rol::Usuario, DICHO)].into();
        s.pensando = true;
        tx.animated();
    });
}

fn nada(visor: &Visor) -> bool {
    let hay = visor.runtime().elements();
    hay.iter()
        .any(|e| e.key.as_deref() == Some("undine-nadando"))
}

/// Un fotograma, para mirarlo punto a punto.
struct Foto {
    ancho: usize,
    puntos: Vec<u8>,
}

impl Foto {
    fn siguiente(visor: &mut Visor) -> Self {
        let (f, _) = visor.step_and_read_rgba().expect("fotograma");
        Self {
            ancho: f.width as usize,
            puntos: f.bytes.to_vec(),
        }
    }

    fn en(&self, [x, y]: [usize; 2]) -> [u8; 3] {
        let i = (y * self.ancho + x) * 4;
        [self.puntos[i], self.puntos[i + 1], self.puntos[i + 2]]
    }
}

/// Pasaba por encima del mensaje y de «Pensando» durante segundo y medio.
#[test]
fn undine_no_se_pinta_encima_de_lo_que_se_lee() {
    /// Lo que puede cambiar la tinta de una letra por lo que tenga detrás, y lo que separa a la más viva de otra entera.
    const APENAS: u8 = 14;
    const ENTERA: i32 = 30;
    let suma = |p: [u8; 3]| p.iter().map(|c| i32::from(*c)).sum::<i32>();
    for (tema, claro) in TEMAS {
        // En la más baja pasa por en medio del mensaje: es la de quien lo contó.
        for medida in [(1120.0, 740.0), (390.0, 780.0), (430.0, 600.0)] {
            let mut visor = portada(medida, tema);
            mandar(&mut visor);
            let mut paso = Vec::new();
            for n in 0..400 {
                let f = Foto::siguiente(&mut visor);
                // Al principio el mensaje aún está saliendo.
                if n >= 30 && nada(&visor) {
                    if n % 3 == 0 {
                        paso.push((n, f));
                    }
                } else if n > 60 && !nada(&visor) {
                    break;
                }
            }
            assert!(paso.len() > 15, "{claro}, {medida:?}: solo {}", paso.len());
            visor.step_frames(30).expect("quieta");
            let quieta = Foto::siguiente(&mut visor);
            let hay = visor.runtime().elements();
            let mut cruza = 0;
            for texto in [DICHO, "Pensando"] {
                let suyo = hay.iter().find(|e| e.text.as_deref() == Some(texto));
                let [x, y, w, h] = suyo.unwrap_or_else(|| panic!("no está «{texto}»")).rect;
                let puntos: Vec<[usize; 2]> = (y as usize..(y + h) as usize)
                    .flat_map(|py| (x as usize..(x + w) as usize).map(move |px| [px, py]))
                    .collect();
                // La tinta entera es la más clara de noche y la más oscura de día. El filo de las letras deja ver lo de detrás.
                let lejos = |p: [u8; 3]| if claro == "oscuro" { -suma(p) } else { suma(p) };
                let viva = puntos.iter().map(|p| lejos(quieta.en(*p))).min();
                let viva = viva.expect("con texto");
                let mut letras = 0;
                for punto in &puntos {
                    let era = quieta.en(*punto);
                    let es_letra = lejos(era) <= viva + ENTERA;
                    letras += usize::from(es_letra);
                    for (n, f) in &paso {
                        let es = f.en(*punto);
                        let cambia = era.iter().zip(es).map(|(a, b)| a.abs_diff(b)).max();
                        let cambia = cambia.unwrap_or(0);
                        if es_letra {
                            assert!(
                                cambia <= APENAS,
                                "{claro}, {medida:?}: {n}, encima de «{texto}» {punto:?}: {es:?}, y era {era:?}"
                            );
                        } else {
                            cruza += usize::from(cambia > 6);
                        }
                    }
                }
                assert!(letras > 40, "{claro}, {medida:?}: «{texto}» no se ve");
            }
            assert!(
                medida.1 > 600.0 || cruza > 200,
                "{claro}: no cruza, {cruza}"
            );
        }
    }
}

/// Ocho fotogramas del paso, para mirarlos.
#[test]
#[ignore = "escribe los fotogramas donde diga UNDALOAD_TIRAS"]
fn tiras_de_undine_al_pasar() {
    let salida = std::env::var("UNDALOAD_TIRAS").expect("UNDALOAD_TIRAS");
    for (tema, claro) in TEMAS {
        for (ancho, alto) in [(1120.0, 740.0), (390.0, 600.0)] {
            let mut visor = portada((ancho, alto), tema);
            mandar(&mut visor);
            for n in 0..128 {
                let (f, _) = visor.step_and_read_rgba().expect("fotograma");
                if n % 16 == 8 {
                    let mut ppm = format!("P6\n{} {}\n255\n", f.width, f.height).into_bytes();
                    for p in f.bytes.chunks(4) {
                        ppm.extend(&p[..3]);
                    }
                    let ruta = Path::new(&salida).join(format!("{claro}-{ancho}-{n:03}.ppm"));
                    std::fs::write(ruta, ppm).expect("guardar");
                }
            }
        }
    }
}
