//! Los sitios, el cielo y el tiempo que hace. Todo con menos puntos que quien sale, y de lado a lado: una
//! franja ancha enseña más sitio, no un dibujo cortado.

use std::fmt::Write as _;

use crate::azar::Azar;
use crate::encuadre::Delante;
use crate::escena::{Escena, Hora, Lugar, Tiempo};
use crate::trazo::{Lapiz, Tono};
use Tono::{Leve, Medio, Nada, Suave};

/// De dónde a dónde se dibuja, en las medidas del sujeto, que va de 0 a 100.
pub(crate) const DE: f32 = -150.0;
pub(crate) const A: f32 = 250.0;
/// Donde acaba la tierra y empieza el agua.
const SUELO: f32 = 60.0;

/// Una línea de horizonte ondulada de lado a lado, rellena hasta abajo.
fn relieve(azar: &mut Azar, alto: f32, vaiven: f32, paso: f32) -> String {
    let mut camino = format!("M{DE} 62");
    let mut x = DE;
    let mut y = alto + azar.entre(-vaiven, vaiven);
    let _ = write!(camino, "V{y:.1}");
    while x < A {
        let ancho = paso * azar.entre(0.7, 1.3);
        let otro = alto + azar.entre(-vaiven, vaiven);
        let medio = x + ancho * 0.5;
        x += ancho;
        let _ = write!(
            camino,
            "C{medio:.1} {y:.1} {medio:.1} {otro:.1} {x:.1} {otro:.1}"
        );
        y = otro;
    }
    camino.push_str("V62Z");
    camino
}

/// Picos de lado a lado, y sus cumbres nevadas.
fn sierra(l: &mut Lapiz, azar: &mut Azar, tono: Tono, alto: f32, paso: f32, nieve: Option<Tono>) {
    let mut camino = format!("M{DE} 62");
    let mut x = DE;
    let mut cumbres = String::new();
    while x < A {
        let ancho = paso * azar.entre(0.7, 1.4);
        let y = alto + azar.entre(-7.0, 9.0);
        let valle = (y + azar.entre(12.0, 20.0)).min(SUELO);
        let _ = write!(
            camino,
            "L{:.1} {y:.1}L{:.1} {valle:.1}",
            x + ancho * 0.5,
            x + ancho
        );
        let (cx, baja) = (x + ancho * 0.5, (valle - y) * 0.45);
        let lado = baja * ancho * 0.5 / (valle - y);
        let _ = write!(
            cumbres,
            "M{cx:.1} {y:.1}L{:.1} {:.1}L{:.1} {:.1}L{cx:.1} {:.1}L{:.1} {:.1}L{:.1} {:.1}Z",
            cx - lado,
            y + baja,
            cx - lado * 0.4,
            y + baja * 0.75,
            y + baja * 1.15,
            cx + lado * 0.45,
            y + baja * 0.75,
            cx + lado,
            y + baja,
        );
        x += ancho;
    }
    camino.push_str("V62Z");
    l.relleno(tono, &camino);
    if let Some(nieve) = nieve {
        l.relleno(nieve, &cumbres);
    }
}

fn casitas(l: &mut Lapiz, azar: &mut Azar) {
    let mut x = DE;
    while x < A {
        let (ancho, alto) = (azar.entre(13.0, 20.0), azar.entre(11.0, 18.0));
        let techo = SUELO - alto;
        l.relleno(
            Suave,
            &format!(
                "M{:.1} {techo:.1}L{:.1} {:.1}L{:.1} {techo:.1}V62H{:.1}Z",
                x - 1.5,
                x + ancho * 0.5,
                techo - 9.0,
                x + ancho + 1.5,
                x - 1.5
            ),
        );
        l.caja(
            Nada,
            [x + ancho * 0.36, techo + 4.0, ancho * 0.28, 4.5],
            0.0,
        );
        x += ancho + azar.entre(1.0, 9.0);
    }
}

fn edificios(l: &mut Lapiz, azar: &mut Azar, tono: Tono, alto: [f32; 2], ventanas: bool) {
    let mut x = DE;
    while x < A {
        let ancho = azar.entre(10.0, 19.0);
        let arriba = SUELO - azar.entre(alto[0], alto[1]);
        l.caja(tono, [x, arriba, ancho, 64.0 - arriba], 0.0);
        if azar.toca(3) {
            l.linea(
                tono,
                1.8,
                &format!("M{0:.1} {arriba:.1}V{1:.1}", x + ancho * 0.5, arriba - 6.0),
            );
        }
        if ventanas {
            let mut y = arriba + 4.0;
            while y < SUELO - 4.0 {
                let mut vx = x + 2.6;
                while vx + 2.6 < x + ancho {
                    if !azar.toca(3) {
                        l.caja(Nada, [vx, y, 2.4, 3.2], 0.0);
                    }
                    vx += 4.6;
                }
                y += 6.4;
            }
        }
        x += ancho + azar.entre(0.0, 3.0);
    }
}

fn abeto(l: &mut Lapiz, tono: Tono, x: f32, alto: f32) {
    let (y, a) = (SUELO - alto, alto * 0.30);
    l.relleno(
        tono,
        &format!(
            "M{x:.1} {y:.1}L{:.1} {:.1}H{:.1}L{:.1} {:.1}H{:.1}L{:.1} 62H{:.1}L{:.1} {:.1}H{:.1}L{:.1} {:.1}H{:.1}Z",
            x + a * 0.55, y + alto * 0.38, x + a * 0.3,
            x + a * 0.8, y + alto * 0.68, x + a * 0.4,
            x + a,
            x - a,
            x - a * 0.4, y + alto * 0.68, x - a * 0.8,
            x - a * 0.3, y + alto * 0.38, x - a * 0.55,
        ),
    );
}

fn nube(l: &mut Lapiz, tono: Tono, [x, y]: [f32; 2], k: f32) {
    l.grupo(&format!("translate({x:.1} {y:.1}) scale({k:.2})"), |l| {
        l.relleno(
            tono,
            "M-20 8Q-34 8 -32 -2Q-30 -9 -20 -8Q-16 -20 -2 -19Q10 -18 13 -8Q30 -11 33 1Q33 8 22 8Z",
        );
    });
}

/// Lo que se repite de lado a lado, con su hueco entre uno y otro.
fn a_lo_ancho(azar: &mut Azar, paso: [f32; 2], mut poner: impl FnMut(&mut Azar, f32)) {
    let mut x = DE;
    while x < A {
        poner(azar, x);
        x += azar.entre(paso[0], paso[1]);
    }
}

/// El campo: colinas con árboles, bancales, viñas, molinos o gavillas.
fn campo(l: &mut Lapiz, azar: &mut Azar) {
    match azar.uno_de(&[0_u8, 1, 2, 3, 4]) {
        0 => {
            l.relleno(Leve, &relieve(azar, 42.0, 5.0, 74.0));
            l.relleno(Suave, &relieve(azar, 53.0, 2.5, 60.0));
            for _ in 0..4 {
                let x = 50.0 + azar.uno_de(&[-1.0, 1.0]) * azar.entre(34.0, 140.0);
                l.circulo(Suave, [x, 40.0], azar.entre(5.0, 8.0));
                l.caja(Suave, [x - 1.2, 40.0, 2.4, 14.0], 0.0);
            }
        }
        // Bancales: una ladera en escalones que baja hacia un lado.
        1 => {
            let (alto, huella) = (azar.entre(6.0, 8.0), azar.entre(26.0, 36.0));
            for k in 0..6 {
                let y = 60.0 - alto * (k + 1) as f32;
                let x = A - 60.0 - huella * k as f32;
                l.relleno(
                    if k % 2 == 0 { Suave } else { Leve },
                    &format!(
                        "M{DE} 62V{y:.1}H{:.1}Q{x:.1} {y:.1} {x:.1} {:.1}V62Z",
                        x - 9.0,
                        y + alto
                    ),
                );
            }
        }
        // Una viña: los surcos se juntan en el horizonte.
        2 => {
            l.relleno(Leve, &relieve(azar, 34.0, 5.0, 66.0));
            let fuga = azar.entre(20.0, 80.0);
            l.caja(Nada, [DE, 41.0, A - DE, 21.0], 0.0);
            for k in -9_i32..=9 {
                let (arriba, abajo) = (fuga + 9.0 * k as f32, fuga + 25.0 * k as f32);
                l.relleno(
                    Suave,
                    &format!("M{:.1} 42h2.500L{:.1} 62h-10Z", arriba - 1.2, abajo + 5.0),
                );
            }
        }
        // Molinos, a lo lejos.
        3 => {
            l.relleno(Leve, &relieve(azar, 45.0, 4.0, 80.0));
            let giro = azar.entre(10.0, 80.0);
            a_lo_ancho(azar, [40.0, 62.0], |azar, x| {
                let alto = azar.entre(17.0, 25.0);
                let y = 50.0 - alto;
                l.relleno(
                    Suave,
                    &format!(
                        "M{:.1} 62L{:.1} {y:.1}h7L{:.1} 62Z",
                        x - 6.0,
                        x - 3.5,
                        x + 6.0
                    ),
                );
                l.grupo(
                    &format!("translate({x:.1} {y:.1}) rotate({giro:.0})"),
                    |l| {
                        l.linea(Suave, 3.0, "M-14 0H14M0 -14V14");
                    },
                );
            });
        }
        // Gavillas en un campo segado.
        _ => {
            l.relleno(Leve, &relieve(azar, 47.0, 2.5, 90.0));
            a_lo_ancho(azar, [24.0, 40.0], |azar, x| {
                let (ancho, alto) = (azar.entre(8.0, 12.0), azar.entre(13.0, 20.0));
                l.relleno(
                    Suave,
                    &format!(
                        "M{:.1} 58Q{:.1} {:.1} {x:.1} {:.1}Q{:.1} {:.1} {:.1} 58Z",
                        x - ancho,
                        x - ancho,
                        58.0 - alto * 0.7,
                        58.0 - alto,
                        x + ancho,
                        58.0 - alto * 0.7,
                        x + ancho
                    ),
                );
            });
        }
    }
}

/// Las montañas: una sierra, unos pocos picos enormes, mesetas, un cañón o lomas que se pierden.
fn montanas(l: &mut Lapiz, azar: &mut Azar) {
    match azar.uno_de(&[0_u8, 1, 2, 3, 4]) {
        0 => {
            sierra(l, azar, Leve, 22.0, 44.0, Some(Suave));
            sierra(l, azar, Suave, 42.0, 34.0, None);
        }
        // Picos solos, con la cumbre nevada.
        1 => a_lo_ancho(azar, [62.0, 92.0], |azar, x| {
            let (y, media) = (azar.entre(6.0, 16.0), azar.entre(30.0, 40.0));
            let nieve = azar.entre(0.24, 0.36);
            let (baja, lado) = ((60.0 - y) * nieve, media * nieve);
            l.relleno(
                Suave,
                &format!("M{:.1} 62L{x:.1} {y:.1}L{:.1} 62Z", x - media, x + media),
            );
            l.relleno(
                Medio,
                &format!(
                    "M{x:.1} {y:.1}L{:.1} {:.1}L{:.1} {:.1}L{x:.1} {:.1}L{:.1} {:.1}L{:.1} {:.1}Z",
                    x + lado,
                    y + baja,
                    x + lado * 0.4,
                    y + baja * 0.75,
                    y + baja * 1.2,
                    x - lado * 0.5,
                    y + baja * 0.75,
                    x - lado,
                    y + baja,
                ),
            );
        }),
        // Mesetas, unas detrás de otras.
        2 => {
            for (tono, de, a) in [(Leve, 30.0, 44.0), (Suave, 13.0, 22.0)] {
                a_lo_ancho(azar, [58.0, 84.0], |azar, x| {
                    let (ancho, y) = (azar.entre(34.0, 52.0), 60.0 - azar.entre(de, a));
                    l.relleno(
                        tono,
                        &format!(
                            "M{:.1} 62L{:.1} {:.1}L{x:.1} {y:.1}H{:.1}L{:.1} {:.1}L{:.1} 62Z",
                            x - 12.0,
                            x - 4.0,
                            y + 8.0,
                            x + ancho,
                            x + ancho + 4.0,
                            y + 8.0,
                            x + ancho + 12.0
                        ),
                    );
                });
            }
        }
        // Un cañón: dos paredes con sus vetas, y en medio, quien sale.
        3 => {
            for lado in [-1.0, 1.0] {
                let fin = if lado < 0.0 { DE } else { A };
                let mut x = 50.0 + lado * azar.entre(24.0, 32.0);
                let mut camino = format!("M{x:.1} 62");
                for k in 1..=5 {
                    let y = 62.0 - 11.5 * k as f32;
                    let _ = write!(camino, "L{:.1} {y:.1}", x + lado * 2.0);
                    x += lado * azar.entre(3.0, 9.0);
                    let _ = write!(camino, "H{x:.1}");
                }
                let _ = write!(camino, "H{fin}V62Z");
                l.relleno(Suave, &camino);
                for k in 0..4 {
                    let y = 15.0 + 11.5 * k as f32;
                    l.linea(Nada, 2.2, &format!("M{:.1} {y:.1}H{fin}", x + lado * 4.0));
                }
            }
        }
        // Lomas que se pierden, cada vez más suaves.
        _ => {
            l.relleno(Leve, &relieve(azar, 20.0, 7.0, 58.0));
            l.relleno(Nada, &relieve(azar, 33.0, 5.0, 66.0));
            l.relleno(Leve, &relieve(azar, 37.0, 5.0, 66.0));
            l.relleno(Suave, &relieve(azar, 50.0, 4.0, 52.0));
        }
    }
}

fn estrellas(l: &mut Lapiz, azar: &mut Azar, cuantas: usize) {
    for _ in 0..cuantas {
        let sitio = [azar.entre(DE, A), azar.entre(-2.0, 54.0)];
        l.circulo(
            azar.uno_de(&[Medio, Suave, Suave]),
            sitio,
            azar.entre(0.7, 1.5),
        );
    }
}

/// El espacio: un planeta, otro con anillos, una nebulosa, un cinturón de rocas o un mundo a los pies.
fn espacio(l: &mut Lapiz, azar: &mut Azar) {
    let lado = azar.uno_de(&[-1.0, 1.0]);
    match azar.uno_de(&[0_u8, 1, 2, 3, 4]) {
        0 => {
            estrellas(l, azar, 46);
            let sitio = [50.0 + lado * azar.entre(32.0, 38.0), azar.entre(8.0, 16.0)];
            let radio = azar.entre(6.0, 10.0);
            l.circulo(Suave, sitio, radio);
            l.circulo(
                Leve,
                [sitio[0] + radio * 0.4, sitio[1] + radio * 0.3],
                radio * 0.75,
            );
            l.circulo(Leve, [50.0 - lado * 96.0, 40.0], 26.0);
        }
        1 => {
            estrellas(l, azar, 34);
            // Uno a cada lado: en una franja ancha se ven los dos.
            for (x, k) in [
                (50.0 + lado * azar.entre(28.0, 36.0), 1.0),
                (50.0 - lado * azar.entre(104.0, 130.0), 0.6),
            ] {
                let y = azar.entre(16.0, 26.0);
                l.grupo(
                    &format!(
                        "translate({x:.1} {y:.1}) rotate({:.0}) scale({k})",
                        -22.0 * lado
                    ),
                    |l| {
                        l.circulo(Suave, [0.0, 0.0], 15.0);
                        l.linea(Nada, 7.0, "M-27 0A27 7 0 0 0 27 0");
                        l.linea(Medio, 3.4, "M-15 -2Q-29 0 -26 2Q-20 8 0 8T26 2Q29 0 15 -2");
                    },
                );
            }
        }
        // Una nebulosa que cruza en diagonal.
        2 => {
            for k in 0..26 {
                let en = k as f32 / 25.0;
                let x = DE + (A - DE) * en;
                let y = 28.0 + lado * 16.0 * (en * 9.0).sin() + azar.entre(-7.0, 7.0);
                l.elipse(
                    Leve,
                    [x, y],
                    [azar.entre(11.0, 19.0), azar.entre(6.0, 11.0)],
                );
            }
            for k in 0..20 {
                let en = k as f32 / 19.0;
                let x = DE + (A - DE) * en;
                let y = 28.0 + lado * 16.0 * (en * 9.0).sin() + azar.entre(-3.0, 3.0);
                l.elipse(Suave, [x, y], [azar.entre(5.0, 9.0), azar.entre(2.5, 4.5)]);
            }
            estrellas(l, azar, 30);
        }
        // Un cinturón de rocas.
        3 => {
            estrellas(l, azar, 24);
            a_lo_ancho(azar, [9.0, 19.0], |azar, x| {
                let y = 30.0 + lado * (x - 50.0) * 0.26 + azar.entre(-7.0, 7.0);
                let y = (y + 62.0).rem_euclid(62.0) - 2.0;
                let r = azar.entre(2.2, 6.0);
                let giro = azar.entre(0.0, 90.0);
                l.grupo(
                    &format!("translate({x:.1} {y:.1}) rotate({giro:.0}) scale({r:.1})"),
                    |l| {
                        l.relleno(Suave, "M-1 -.3L-.4 -.9L.5 -.8L1 -.1L.6 .8L-.5 .9Z");
                    },
                );
            });
        }
        // La curva de un mundo, abajo.
        _ => {
            estrellas(l, azar, 40);
            let alto = azar.entre(20.0, 28.0);
            let x = 50.0 + lado * azar.entre(10.0, 50.0);
            l.circulo(Suave, [x, 60.0 - alto + 150.0], 150.0);
            l.circulo(Leve, [x + lado * 5.0, 60.0 - alto + 156.0], 150.0);
        }
    }
}

/// La ciudad: rascacielos, casas bajas, un puente colgante, tejados o torres sueltas.
fn ciudad(l: &mut Lapiz, azar: &mut Azar) {
    match azar.uno_de(&[0_u8, 1, 2, 3, 4]) {
        0 => {
            edificios(l, azar, Leve, [22.0, 46.0], false);
            edificios(l, azar, Suave, [10.0, 28.0], true);
        }
        // Las afueras: casas bajas, depósitos y cables.
        1 => {
            edificios(l, azar, Leve, [12.0, 20.0], false);
            a_lo_ancho(azar, [44.0, 70.0], |azar, x| {
                let y = azar.entre(16.0, 24.0);
                l.caja(Suave, [x - 1.5, y, 3.0, 60.0 - y], 0.0);
                l.caja(Suave, [x - 8.0, y + 3.0, 16.0, 2.6], 0.0);
            });
            for y in [22.0, 28.0] {
                let mut camino = format!("M{DE} {y}");
                for _ in 0..7 {
                    camino.push_str("q29 9 58 0");
                }
                l.linea(Leve, 2.0, &camino);
            }
            edificios(l, azar, Suave, [7.0, 13.0], false);
        }
        // Un puente colgante, con la ciudad al otro lado.
        2 => {
            edificios(l, azar, Leve, [12.0, 26.0], false);
            let (de, luz) = (azar.entre(-30.0, 0.0), azar.entre(88.0, 112.0));
            for k in -2_i32..=2 {
                let x = de + luz * k as f32;
                l.caja(Suave, [x - 2.4, 6.0, 4.8, 56.0], 0.0);
                l.linea(
                    Suave,
                    2.4,
                    &format!("M{x:.1} 8Q{:.1} 72 {:.1} 8", x + luz * 0.5, x + luz),
                );
                for j in 1..8 {
                    let en = j as f32 / 8.0;
                    let y = 8.0 + 128.0 * en * (1.0 - en);
                    l.linea(Leve, 1.8, &format!("M{:.1} {y:.1}V46", x + luz * en));
                }
            }
            l.caja(Suave, [DE, 45.0, A - DE, 4.0], 0.0);
        }
        // Tejados, con sus chimeneas.
        3 => {
            for (tono, alto) in [(Leve, 26.0), (Suave, 11.0)] {
                a_lo_ancho(azar, [27.0, 40.0], |azar, x| {
                    let (media, y) = (azar.entre(17.0, 23.0), 60.0 - alto - azar.entre(0.0, 6.0));
                    l.relleno(
                        tono,
                        &format!(
                            "M{:.1} 62V{y:.1}L{x:.1} {:.1}L{:.1} {y:.1}V62Z",
                            x - media,
                            y - 13.0,
                            x + media
                        ),
                    );
                    let chimenea = x + azar.uno_de(&[-1.0, 1.0]) * media * 0.55;
                    l.caja(tono, [chimenea - 2.0, y - 14.0, 4.0, 12.0], 0.0);
                });
            }
        }
        // Pocas torres, muy altas, y cielo entre ellas.
        _ => {
            l.relleno(Leve, &relieve(azar, 50.0, 2.0, 40.0));
            a_lo_ancho(azar, [30.0, 48.0], |azar, x| {
                let (ancho, y) = (azar.entre(9.0, 14.0), azar.entre(2.0, 26.0));
                l.relleno(
                    Suave,
                    &format!(
                        "M{x:.1} 62V{:.1}L{:.1} {y:.1}L{:.1} {:.1}V62Z",
                        y + 7.0,
                        x + ancho * 0.5,
                        x + ancho,
                        y + 7.0
                    ),
                );
                l.caja(Nada, [x + ancho * 0.5 - 1.0, y + 11.0, 2.0, 44.0], 0.0);
            });
        }
    }
}

/// Los muros: ladrillo, una reja, tapices, sillares o una galería.
fn muros(l: &mut Lapiz, azar: &mut Azar) {
    match azar.uno_de(&[0_u8, 1, 2, 3, 4]) {
        0 => {
            for fila in 0..7 {
                let mut x = DE - if fila % 2 == 0 { 0.0 } else { 9.0 };
                while x < A {
                    let tono = if azar.toca(5) { Suave } else { Leve };
                    l.caja(tono, [x, -1.0 + 9.0 * fila as f32, 17.0, 7.6], 0.5);
                    x += 18.4;
                }
            }
        }
        1 => {
            let paso = azar.entre(13.0, 18.0);
            let mut x = DE;
            while x < A {
                l.caja(Suave, [x, -2.0, 3.0, 64.0], 0.0);
                x += paso;
            }
            for y in [6.0, 44.0] {
                l.caja(Suave, [DE, y, A - DE, 3.0], 0.0);
            }
        }
        // Tapices colgados, acabados en punta.
        2 => {
            l.caja(Leve, [DE, 1.0, A - DE, 3.0], 0.0);
            let punta = azar.entre(6.0, 12.0);
            a_lo_ancho(azar, [36.0, 46.0], |azar, x| {
                let (ancho, fin) = (24.0, azar.entre(34.0, 46.0));
                l.relleno(
                    Suave,
                    &format!(
                        "M{x:.1} 2h{ancho}V{fin:.1}L{:.1} {:.1}L{x:.1} {fin:.1}Z",
                        x + ancho * 0.5,
                        fin + punta
                    ),
                );
                l.caja(Leve, [x + 4.0, 8.0, ancho - 8.0, 4.0], 0.0);
                l.relleno(Leve, &format!("M{:.1} 17l6 8l-6 8l-6 -8Z", x + ancho * 0.5));
            });
        }
        // Sillares: piedras grandes y desiguales.
        3 => {
            for fila in 0..4 {
                let mut x = DE - azar.entre(0.0, 20.0);
                while x < A {
                    let ancho = azar.entre(20.0, 38.0);
                    let tono = if azar.toca(3) { Suave } else { Leve };
                    l.caja(tono, [x, -2.0 + 16.0 * fila as f32, ancho - 2.6, 13.4], 2.0);
                    x += ancho;
                }
            }
        }
        // Una galería de arcos.
        _ => {
            let paso = azar.entre(34.0, 44.0);
            l.caja(Leve, [DE, -2.0, A - DE, 64.0], 0.0);
            let mut x = DE + azar.entre(0.0, 30.0);
            while x < A {
                let r = paso * 0.5 - 4.0;
                l.relleno(
                    Nada,
                    &format!(
                        "M{x:.1} 62V{:.1}a{r:.1} {r:.1} 0 0 1 {:.1} 0V62Z",
                        8.0 + r,
                        r * 2.0
                    ),
                );
                l.caja(Suave, [x + r * 2.0 + 1.5, 8.0 + r, 5.0, 54.0], 0.0);
                x += paso;
            }
        }
    }
}

/// El sitio de la escena.
pub(crate) fn sitio(l: &mut Lapiz, lugar: Lugar, azar: &mut Azar) {
    match lugar {
        Lugar::Nada => {}
        Lugar::Mar => {
            l.relleno(Leve, &relieve(azar, 50.0, 1.2, 34.0));
            for k in 0..3 {
                let (x, y) = (azar.entre(-110.0, 200.0), 53.0 + 2.6 * k as f32);
                l.linea(
                    Suave,
                    1.6,
                    &format!("M{x:.1} {y:.1}h{:.1}", azar.entre(14.0, 34.0)),
                );
            }
        }
        Lugar::Costa => {
            l.relleno(Leve, &relieve(azar, 52.0, 1.0, 40.0));
            for lado in [-1.0, 1.0] {
                let fin = if lado < 0.0 { DE } else { A };
                let (x, y) = (50.0 + lado * azar.entre(34.0, 46.0), azar.entre(30.0, 40.0));
                l.relleno(
                    Suave,
                    &format!(
                        "M{:.1} 62L{:.1} {:.1}L{:.1} {:.1}L{x:.1} {:.1}L{fin} {y:.1}V62Z",
                        x - lado * 13.0,
                        x - lado * 7.0,
                        y + 18.0,
                        x - lado * 9.0,
                        y + 9.0,
                        y + 3.0,
                    ),
                );
            }
        }
        Lugar::Ciudad => ciudad(l, azar),
        Lugar::Pueblo => {
            l.relleno(Leve, &relieve(azar, 36.0, 5.0, 60.0));
            casitas(l, azar);
        }
        Lugar::Bosque => {
            for (tono, paso, de, a) in [(Leve, 11.0, 34.0, 54.0), (Suave, 17.0, 20.0, 40.0)] {
                let mut x = DE;
                while x < A {
                    abeto(l, tono, x, azar.entre(de, a));
                    x += paso * azar.entre(0.7, 1.3);
                }
            }
        }
        Lugar::Jungla => {
            l.relleno(Leve, &relieve(azar, 34.0, 8.0, 18.0));
            for k in 0..16 {
                let x = DE + 25.0 * k as f32 + azar.entre(-6.0, 6.0);
                for giro in [-62.0, -28.0, 8.0, 40.0, 68.0] {
                    let largo = azar.entre(15.0, 27.0);
                    l.grupo(&format!("translate({x:.1} 60) rotate({giro})"), |l| {
                        l.relleno(
                            Suave,
                            &format!(
                                "M0 0Q-6 {:.1} 0 {:.1}Q6 {:.1} 0 0Z",
                                -largo * 0.5,
                                -largo,
                                -largo * 0.5
                            ),
                        );
                    });
                }
            }
            for x in [-60.0, 4.0, 98.0, 160.0] {
                l.linea(
                    Suave,
                    2.2,
                    &format!(
                        "M{:.1} -2Q{:.1} 14 {:.1} {:.1}",
                        x,
                        x + 9.0,
                        x + 2.0,
                        azar.entre(16.0, 30.0)
                    ),
                );
            }
        }
        Lugar::Desierto => {
            // Mesetas: el oeste, no las dunas.
            let mut x = DE;
            while x < A {
                let (ancho, alto) = (azar.entre(24.0, 44.0), azar.entre(14.0, 30.0));
                let y = SUELO - alto;
                l.relleno(
                    Suave,
                    &format!(
                        "M{:.1} 62L{x:.1} {:.1}L{:.1} {y:.1}H{:.1}L{:.1} {:.1}L{:.1} 62Z",
                        x - 7.0,
                        y + alto * 0.5,
                        x + 3.0,
                        x + ancho - 3.0,
                        x + ancho,
                        y + alto * 0.5,
                        x + ancho + 7.0
                    ),
                );
                x += ancho + azar.entre(20.0, 46.0);
            }
            l.relleno(Leve, &relieve(azar, 53.0, 1.5, 40.0));
        }
        Lugar::Dunas => {
            l.relleno(Leve, &relieve(azar, 40.0, 6.0, 70.0));
            l.relleno(Suave, &relieve(azar, 51.0, 4.0, 58.0));
        }
        Lugar::Montanas => montanas(l, azar),
        Lugar::Nieve => {
            sierra(l, azar, Leve, 24.0, 42.0, Some(Medio));
            l.relleno(Suave, &relieve(azar, 52.0, 2.5, 46.0));
        }
        Lugar::Campo => campo(l, azar),
        Lugar::Espacio => espacio(l, azar),
        Lugar::Cielo => {
            for k in 0..8 {
                let x = DE + 50.0 * k as f32 + azar.entre(-14.0, 14.0);
                nube(l, Leve, [x, azar.entre(6.0, 26.0)], azar.entre(0.5, 0.9));
            }
            for k in 0..7 {
                let x = DE + 62.0 * k as f32 + azar.entre(-10.0, 10.0);
                nube(l, Suave, [x, azar.entre(48.0, 55.0)], azar.entre(0.9, 1.3));
            }
        }
        Lugar::Cueva => {
            let mut arriba = format!("M{DE} -2");
            let mut x = DE;
            while x < A {
                let ancho = azar.entre(8.0, 16.0);
                // En medio el techo sube: ahí va quien sale.
                let baja = azar.entre(6.0, 15.0) + ((x - 50.0).abs() * 0.22).min(16.0);
                let _ = write!(
                    arriba,
                    "L{:.1} {baja:.1}L{:.1} 3",
                    x + ancho * 0.5,
                    x + ancho
                );
                x += ancho;
            }
            arriba.push_str("V-2Z");
            l.relleno(Suave, &arriba);
            l.relleno(Suave, &relieve(azar, 54.0, 3.0, 20.0));
        }
        Lugar::Muros => muros(l, azar),
        Lugar::Teatro => {
            for lado in [-1.0, 1.0] {
                for k in 0..9 {
                    let x = 50.0 + lado * (39.0 + 11.0 * k as f32) - 5.5;
                    let tono = if k % 2 == 0 { Suave } else { Leve };
                    l.relleno(tono, &format!("M{x:.1} -2H{:.1}V62H{x:.1}Z", x + 11.0));
                }
            }
            for k in 0..34 {
                let x = DE + 12.0 * k as f32;
                l.relleno(Suave, &format!("M{x:.1} -2h12v5q-6 7 -12 0Z"));
            }
        }
        Lugar::Habitacion => {
            l.caja(Leve, [DE, 52.0, A - DE, 10.0], 0.0);
            let lado = azar.uno_de(&[-1.0, 1.0]);
            let x = 50.0 + lado * 36.0 - 11.0;
            l.caja(Suave, [x, 2.0, 22.0, 25.0], 1.0);
            for (dx, dy) in [(2.2, 4.2), (12.2, 4.2), (2.2, 15.2), (12.2, 15.2)] {
                l.caja(Nada, [x + dx, dy, 7.6, 9.0], 0.0);
            }
            for x in [50.0 - lado * 78.0, 50.0 + lado * 104.0] {
                l.caja(Suave, [x - 9.0, 12.0, 18.0, 14.0], 1.0);
                l.caja(Nada, [x - 6.5, 14.5, 13.0, 9.0], 0.0);
            }
        }
        Lugar::Calle => {
            edificios(l, azar, Leve, [30.0, 52.0], true);
            for x in [-110.0, -52.0, 7.0, 93.0, 152.0, 210.0] {
                l.caja(Suave, [x - 1.4, 18.0, 2.8, 44.0], 0.0);
                l.relleno(Medio, &format!("M{:.1} 18l2 -8h6l2 8Z", x - 5.0));
            }
        }
        Lugar::Cementerio => {
            l.relleno(Leve, &relieve(azar, 48.0, 4.0, 50.0));
            let mut x = DE;
            while x < A {
                let alto = azar.entre(12.0, 19.0);
                let y = SUELO - alto;
                if azar.toca(3) {
                    l.caja(Suave, [x + 3.6, y - 4.0, 3.4, alto + 6.0], 0.0);
                    l.caja(Suave, [x, y + 1.0, 10.6, 3.4], 0.0);
                } else {
                    l.relleno(
                        Suave,
                        &format!("M{x:.1} 62V{:.1}q0 -6 5.5 -6t5.5 6V62Z", y + 6.0),
                    );
                }
                x += azar.entre(16.0, 28.0);
            }
            for x in [2.0, 100.0, -70.0, 180.0] {
                l.linea(
                    Suave,
                    2.6,
                    &format!("M{x} 60V26M{x} 44l-9 -10v-8M{x} 36l10 -11M{x} 28l-5 -11"),
                );
            }
        }
        Lugar::Ruinas => {
            l.relleno(Leve, &relieve(azar, 46.0, 5.0, 46.0));
            let mut x = DE;
            while x < A {
                let y = SUELO - azar.entre(16.0, 42.0);
                l.relleno(
                    Suave,
                    &format!("M{x:.1} 62V{:.1}l3 -3l3 2l3 -2V62Z", y + 3.0),
                );
                if y < 26.0 {
                    l.caja(Suave, [x - 2.0, y - 3.0, 13.0, 3.6], 0.0);
                }
                x += azar.entre(18.0, 30.0);
            }
        }
        Lugar::Fondo => {
            for x in [-120.0, -60.0, -4.0, 52.0, 108.0, 170.0] {
                l.relleno(Leve, &format!("M{x:.1} -2h13L{:.1} 62h-26Z", x - 14.0));
            }
            let mut x = DE;
            while x < A {
                let alto = azar.entre(12.0, 30.0);
                l.linea(
                    Suave,
                    3.0,
                    &format!(
                        "M{x:.1} 62q-6 {:.1} 0 {:.1}t0 {:.1}",
                        -alto * 0.25,
                        -alto * 0.5,
                        -alto * 0.5
                    ),
                );
                x += azar.entre(12.0, 26.0);
            }
            l.relleno(Suave, &relieve(azar, 56.0, 2.0, 24.0));
        }
        Lugar::Estadio => {
            for fila in 0..4 {
                let mut x = DE + if fila % 2 == 0 { 0.0 } else { 3.0 };
                while x < A {
                    l.circulo(
                        if azar.toca(4) { Medio } else { Suave },
                        [x, 27.0 + 6.5 * fila as f32],
                        2.0,
                    );
                    x += 6.0;
                }
            }
            for x in [-92.0, 6.0, 94.0, 192.0] {
                l.caja(Suave, [x - 1.2, 4.0, 2.4, 24.0], 0.0);
                l.caja(Medio, [x - 9.0, -1.0, 18.0, 7.0], 1.0);
            }
        }
        Lugar::Llamas => {
            for (tono, alto) in [(Leve, 34.0), (Suave, 20.0)] {
                let mut camino = format!("M{DE} 62");
                let mut x = DE;
                while x < A {
                    let ancho = azar.entre(9.0, 17.0);
                    let y = SUELO - alto * azar.entre(0.6, 1.4);
                    let _ = write!(
                        camino,
                        "Q{:.1} {:.1} {:.1} {y:.1}Q{:.1} {:.1} {:.1} 54",
                        x,
                        y + 16.0,
                        x + ancho * 0.55,
                        x + ancho * 0.6,
                        y + 18.0,
                        x + ancho
                    );
                    x += ancho;
                }
                camino.push_str("V62Z");
                l.relleno(tono, &camino);
            }
        }
        Lugar::Japon => {
            // Un monte de falda larga y ramas de cerezo.
            l.relleno(
                Leve,
                "M-150 62Q-30 56 20 22Q24 18 28 18H40Q44 18 48 22Q98 56 250 62Z",
            );
            l.relleno(
                Suave,
                "M18 24Q24 17 28 17H40Q44 17 50 24L43 28L38 24L33 29L28 24L24 28Z",
            );
            for lado in [-1.0, 1.0] {
                let x = 50.0 + lado * 48.0;
                l.linea(
                    Suave,
                    2.4,
                    &format!(
                        "M{:.1} -2Q{:.1} 8 {x:.1} 14",
                        x + lado * 30.0,
                        x + lado * 14.0
                    ),
                );
                for _ in 0..9 {
                    let sitio = [x + lado * azar.entre(-4.0, 28.0), azar.entre(-2.0, 19.0)];
                    l.circulo(azar.uno_de(&[Medio, Suave]), sitio, azar.entre(1.8, 3.4));
                }
            }
        }
        Lugar::Carretera => {
            l.relleno(Leve, &relieve(azar, 40.0, 4.0, 60.0));
            l.relleno(Suave, "M46 40H54L120 62H-20Z");
            l.relleno(
                Nada,
                "M49.200 41H50.800L52 46H48ZM47.500 49H52.500L54.500 56H45.500Z",
            );
        }
    }
}

/// Lo que hay en primer término: más vivo que el sitio, y donde no va quien sale.
pub(crate) fn delante(l: &mut Lapiz, que: Delante, hueco: f32, azar: &mut Azar) {
    match que {
        Delante::Hierba => {
            let mut x = DE;
            while x < A {
                let alto = azar.entre(7.0, 19.0);
                let cae = azar.entre(-7.0, 7.0);
                l.linea(
                    Medio,
                    2.6,
                    &format!(
                        "M{x:.1} 62Q{x:.1} {:.1} {:.1} {:.1}",
                        60.0 - alto * 0.6,
                        x + cae,
                        60.0 - alto
                    ),
                );
                x += azar.entre(4.0, 9.0);
            }
        }
        Delante::Valla => {
            let (paso, alto) = (azar.entre(11.0, 16.0), azar.entre(16.0, 24.0));
            l.caja(Medio, [DE, 60.0 - alto * 0.72, A - DE, 2.8], 0.0);
            let mut x = DE;
            while x < A {
                l.relleno(
                    Medio,
                    &format!("M{x:.1} 62V{:.1}l2.500 -4l2.500 4V62Z", 60.0 - alto),
                );
                x += paso;
            }
        }
        Delante::Escalones => {
            let (huella, alto) = (azar.entre(7.0, 10.0), azar.entre(5.0, 7.0));
            let de = 50.0 + hueco * azar.entre(16.0, 24.0);
            for k in 0..5 {
                let x = de + hueco * huella * k as f32;
                let fin = if hueco < 0.0 { DE } else { A };
                let y = 60.0 - alto * (k + 1) as f32;
                l.caja(Medio, [x.min(fin), y, (fin - x).abs(), alto - 1.6], 0.0);
            }
        }
        Delante::Rocas => {
            let (x, alto) = (
                50.0 + hueco * azar.entre(20.0, 30.0),
                azar.entre(15.0, 27.0),
            );
            let fin = if hueco < 0.0 { DE } else { A };
            l.relleno(
                Medio,
                &format!(
                    "M{:.1} 62L{x:.1} {:.1}L{:.1} {:.1}L{:.1} {:.1}L{fin} {:.1}V62Z",
                    x - hueco * 7.0,
                    60.0 - alto * 0.5,
                    x + hueco * 9.0,
                    60.0 - alto * 0.62,
                    x + hueco * 17.0,
                    60.0 - alto,
                    60.0 - alto * 0.8,
                ),
            );
        }
    }
}

/// El astro que toque, tan grande como diga `k` y donde menos moleste. `libre` dice cuánto ocupa ya el sujeto
/// alrededor de un sitio.
pub(crate) fn cielo(
    l: &mut Lapiz,
    e: &Escena,
    k: f32,
    azar: &mut Azar,
    libre: impl Fn([f32; 2], f32) -> f32,
) {
    if e.lugar.cerrado() {
        return;
    }
    let mut hueco = |radio: f32| {
        let vuelta = azar.entre(-3.0, 3.0);
        [
            [21.0, 9.0],
            [79.0, 9.0],
            [30.0, 6.0],
            [70.0, 6.0],
            [14.0, 20.0],
            [86.0, 20.0],
        ]
        .map(|[x, y]| [x + vuelta, y + vuelta * 0.5])
        .into_iter()
        .min_by(|a, b| libre(*a, radio).total_cmp(&libre(*b, radio)))
        .expect("hay sitios que mirar")
    };
    match e.hora {
        Hora::Cualquiera => {}
        Hora::Noche => {
            let [x, y] = hueco(9.0 * k);
            l.grupo(
                &format!("translate({x:.1} {y:.1}) scale({k}) rotate(-20)"),
                |l| {
                    l.relleno(Medio, "M3 -10A10 10 0 1 0 8 6A8.500 8.500 0 0 1 3 -10Z");
                },
            );
        }
        Hora::Luna => {
            let [x, y] = hueco(12.0 * k);
            l.circulo(Medio, [x, y], 11.0 * k);
            l.circulo(Suave, [x - 3.5 * k, y - 3.0 * k], 2.8 * k);
            l.circulo(Suave, [x + 4.0 * k, y + 2.5 * k], 3.4 * k);
        }
        Hora::Dia => {
            let [x, y] = hueco(12.0 * k);
            l.circulo(Medio, [x, y], 7.0 * k);
            for rayo in 0..8 {
                let (s, c) = (rayo as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                l.linea(
                    Suave,
                    2.0,
                    &format!(
                        "M{:.1} {:.1}L{:.1} {:.1}",
                        x + s * 10.0 * k,
                        y + c * 10.0 * k,
                        x + s * 13.5 * k,
                        y + c * 13.5 * k
                    ),
                );
            }
        }
        Hora::Amanecer => {
            let x = 50.0 + azar.entre(-34.0, 34.0);
            l.circulo(Suave, [x, 46.0], 23.0 * k.min(1.2));
            for (y, alto) in [(35.0, 1.6), (40.0, 2.2), (45.5, 2.8), (51.5, 3.4)] {
                l.caja(Nada, [x - 30.0, y, 60.0, alto], 0.0);
            }
        }
        Hora::Disco => {
            l.circulo(
                Leve,
                [50.0 + azar.entre(-30.0, 30.0), 28.0],
                azar.entre(20.0, 24.0) * k.max(1.0),
            );
        }
        Hora::Eclipse => {
            let sitio = [50.0, 28.0];
            l.circulo(Leve, sitio, 33.0);
            l.circulo(Medio, sitio, 28.0);
            l.circulo(Nada, sitio, 25.0);
        }
    }
}

/// El tiempo que hace, por encima del sitio.
pub(crate) fn tiempo(l: &mut Lapiz, tiempo: Tiempo, azar: &mut Azar) {
    match tiempo {
        Tiempo::Calma => {}
        Tiempo::Lluvia => {
            for k in 0..9 {
                nube(l, Suave, [DE + 48.0 * k as f32, azar.entre(-2.0, 3.0)], 0.9);
            }
            for _ in 0..90 {
                let (x, y) = (azar.entre(DE, A), azar.entre(8.0, 54.0));
                l.linea(Suave, 1.5, &format!("M{x:.1} {y:.1}l-2.600 7"));
            }
        }
        Tiempo::Nieve => {
            for _ in 0..110 {
                let sitio = [azar.entre(DE, A), azar.entre(-2.0, 56.0)];
                l.circulo(azar.uno_de(&[Medio, Suave]), sitio, azar.entre(1.0, 1.8));
            }
        }
        Tiempo::Niebla => {
            for k in 0..5 {
                let (y, x) = (24.0 + 7.5 * k as f32, azar.entre(-40.0, 0.0));
                for vez in -1..3 {
                    l.linea(
                        Suave,
                        2.6,
                        &format!(
                            "M{:.1} {y:.1}h{:.1}",
                            x + 100.0 * vez as f32,
                            azar.entre(44.0, 78.0)
                        ),
                    );
                }
            }
        }
        Tiempo::Tormenta => {
            for k in 0..9 {
                nube(
                    l,
                    Suave,
                    [DE + 46.0 * k as f32, azar.entre(-1.0, 5.0)],
                    1.05,
                );
            }
            for x in [
                azar.entre(8.0, 18.0),
                azar.entre(82.0, 92.0),
                azar.entre(-90.0, -40.0),
                azar.entre(140.0, 190.0),
            ] {
                l.relleno(Medio, &format!("M{x:.1} 8l-8 18h6l-4 18l13 -23h-7l6 -13Z"));
            }
        }
        Tiempo::Viento => {
            for k in 0..9 {
                let (x, y) = (
                    DE + 44.0 * k as f32 + azar.entre(-8.0, 8.0),
                    azar.entre(4.0, 40.0),
                );
                l.linea(
                    Suave,
                    2.2,
                    &format!("M{x:.1} {y:.1}h24q8 0 7 -6q-2 -5 -7 -2"),
                );
                l.linea(Leve, 2.2, &format!("M{:.1} {:.1}h26", x + 6.0, y + 6.0));
            }
        }
    }
}
