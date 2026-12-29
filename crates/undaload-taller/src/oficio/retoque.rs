//! Lo que se le cambia a una foto: enderezarla, y su luz y su color. Vale igual para lo que se ve y para la copia que
//! se guarda, así que sale lo mismo. Del archivo no se toca nada.

use rune_objc::core_graphics::CGContext;
use rune_objc::runtime::{CGAffineTransform, CGRect};

use super::sistema::CGContextConcatCTM;
use crate::mensajes::Retoque;

/// Cuánto hay que ampliarla al girarla para que no asomen las esquinas vacías.
fn aumento(grados: f64, ancho: f64, alto: f64) -> f64 {
    let (sen, cos) = grados.to_radians().abs().sin_cos();
    cos + sen * (ancho / alto).max(alto / ancho)
}

/// Gira lo que se pinte después alrededor del centro de `donde`, llenando el mismo sitio. En el sentido del reloj.
pub(super) fn enderezar(c: &CGContext, donde: CGRect, grados: f32) {
    let grados = f64::from(grados);
    if grados == 0.0 || donde.size.width <= 0.0 || donde.size.height <= 0.0 {
        return;
    }
    let (x, y) = (
        donde.origin.x + donde.size.width / 2.0,
        donde.origin.y + donde.size.height / 2.0,
    );
    let k = aumento(grados, donde.size.width, donde.size.height);
    // El cero está abajo: girar como el reloj es un ángulo negativo.
    let (sen, cos) = (-grados.to_radians()).sin_cos();
    let (sen, cos) = (sen * k, cos * k);
    let giro = CGAffineTransform {
        a: cos,
        b: sen,
        c: -sen,
        d: cos,
        // El centro se queda donde está.
        tx: x - (cos * x - sen * y),
        ty: y - (sen * x + cos * y),
    };
    // SAFETY: `c` es un contexto vivo.
    unsafe { CGContextConcatCTM(c, giro) };
}

/// Cambia la luz y el color de unos puntos azul, verde, rojo y opacidad, ya multiplicados por ella.
pub(super) fn colorear(puntos: &mut [u8], paso: usize, ancho: usize, r: &Retoque) {
    if r.sin_color() {
        return;
    }
    let curva = |tono: f32| -> [f32; 256] {
        std::array::from_fn(|i| una(i as f32 / 255.0 * tono, r).clamp(0.0, 1.0))
    };
    // Más cálida es más roja y menos azul.
    let curvas = [
        curva(1.0 - 0.14 * r.calidez),
        curva(1.0),
        curva(1.0 + 0.14 * r.calidez),
    ];
    let vivo = 1.0 + r.color;
    for fila in puntos.chunks_mut(paso.max(1)) {
        let largo = (ancho * 4).min(fila.len());
        for p in fila[..largo].as_chunks_mut::<4>().0 {
            let a = p[3];
            if a == 0 {
                continue;
            }
            let opaco = f32::from(a) / 255.0;
            let de = |v: u8| {
                if a == 255 {
                    v
                } else {
                    (f32::from(v) / opaco).min(255.0) as u8
                }
            };
            let c = [
                curvas[0][usize::from(de(p[0]))],
                curvas[1][usize::from(de(p[1]))],
                curvas[2][usize::from(de(p[2]))],
            ];
            let gris = 0.114 * c[0] + 0.587 * c[1] + 0.299 * c[2];
            for (sale, v) in p.iter_mut().zip(c) {
                let v = (gris + (v - gris) * vivo).clamp(0.0, 1.0);
                *sale = (v * opaco * 255.0).round() as u8;
            }
        }
    }
}

/// La luz y el contraste de un valor, de cero a uno. Ninguna de las dos quema lo claro ni lo oscuro: el cero y el uno
/// se quedan donde están.
fn una(v: f32, r: &Retoque) -> f32 {
    let v = v.min(1.0);
    let con_luz = if r.luz >= 0.0 {
        1.0 - (1.0 - v).powf(1.0 + 1.4 * r.luz)
    } else {
        v.powf(1.0 - 1.4 * r.luz)
    };
    if r.contraste >= 0.0 {
        let en_ese = con_luz * con_luz * (3.0 - 2.0 * con_luz);
        con_luz + (en_ese - con_luz) * r.contraste
    } else {
        0.5 + (con_luz - 0.5) * (1.0 + 0.7 * r.contraste)
    }
}

#[cfg(test)]
mod tests {
    use super::super::mapa::{Mapa, contexto, rect};
    use super::*;

    fn con(cambio: impl Fn(&mut Retoque), punto: [u8; 4]) -> [u8; 4] {
        let mut r = Retoque::default();
        cambio(&mut r);
        let mut suyo = punto;
        colorear(&mut suyo, 4, 1, &r);
        suyo
    }

    #[test]
    fn sin_cambios_no_se_toca_ni_un_punto() {
        let puntos: Vec<u8> = (0..=255).flat_map(|i| [i, 255 - i, i / 2, 255]).collect();
        let mut suyos = puntos.clone();
        colorear(&mut suyos, 256 * 4, 256, &Retoque::default());
        assert_eq!(suyos, puntos);
    }

    #[test]
    fn cada_mando_hace_lo_suyo() {
        let gris = [100, 100, 100, 255];
        assert!(con(|r| r.luz = 0.5, gris)[0] > 120);
        assert!(con(|r| r.luz = -0.5, gris)[0] < 80);
        for luz in [-1.0, 1.0] {
            assert_eq!(con(|r| r.luz = luz, [0, 0, 0, 255])[..3], [0, 0, 0]);
            assert_eq!(con(|r| r.luz = luz, [255; 4])[..3], [255, 255, 255]);
        }
        assert!(con(|r| r.contraste = 1.0, [60, 60, 60, 255])[0] < 50);
        assert!(con(|r| r.contraste = 1.0, [200, 200, 200, 255])[0] > 210);
        let rojo = [40, 60, 200, 255];
        let apagado = con(|r| r.color = -1.0, rojo);
        assert!(
            apagado[0].abs_diff(apagado[2]) <= 1,
            "sin color, gris: {apagado:?}"
        );
        assert!(con(|r| r.color = 0.6, rojo)[2] > 200);
        let calida = con(|r| r.calidez = 1.0, gris);
        assert!(calida[2] > gris[2] && calida[0] < gris[0]);
    }

    #[test]
    fn lo_transparente_no_se_ensucia() {
        assert_eq!(con(|r| r.luz = 1.0, [0, 0, 0, 0]), [0, 0, 0, 0]);
        // Media opacidad: ningún color puede pasar de ella.
        let medio = con(|r| r.luz = 1.0, [60, 60, 60, 128]);
        assert!(medio[3] == 128 && medio[0] > 60 && medio[..3].iter().all(|c| *c <= 128));
    }

    #[test]
    fn enderezada_no_deja_esquinas_vacias_y_gira_como_el_reloj() {
        // Blanca, con el cuadrado de arriba a la derecha en negro.
        let (ancho, alto) = (60, 40);
        let mut puntos = vec![255; ancho * alto * 4];
        for y in 0..alto / 2 {
            for x in ancho / 2..ancho {
                puntos[(y * ancho + x) * 4..][..3].fill(0);
            }
        }
        let mapa = Mapa {
            ancho,
            alto,
            puntos,
            transparente: false,
        };
        let mut sale = vec![0; ancho * alto * 4];
        let donde = rect(0.0, 0.0, ancho as f64, alto as f64);
        {
            let c = contexto(&mut sale, ancho, alto, ancho * 4).expect("contexto");
            enderezar(&c, donde, 20.0);
            mapa.pintar(&c, donde).expect("pinta");
        }
        let punto = |x: usize, y: usize| sale[(y * ancho + x) * 4];
        for (x, y) in [(0, 0), (ancho - 1, 0), (0, alto - 1), (ancho - 1, alto - 1)] {
            assert!(sale[(y * ancho + x) * 4 + 3] > 250, "hueco en {x}, {y}");
        }
        // Justo a la derecha del centro lo negro ha bajado, y encima del centro ha dejado sitio a lo blanco.
        assert!(punto(ancho - 4, alto / 2 + 2) < 60, "lo de la derecha baja");
        assert!(
            punto(ancho / 2 + 2, 2) > 200,
            "lo de arriba se va a la derecha"
        );
    }
}
