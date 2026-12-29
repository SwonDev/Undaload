//! Una imagen ya decodificada: puntos en Display P3, de pie, y cómo se pinta sobre otra memoria.

use std::ffi::c_void;
use std::ptr::null_mut;

use rune_objc::cf::CfRef;
use rune_objc::core_graphics::{
    CGBitmapContextCreate, CGColorRenderingIntent, CGColorSpace, CGContext, CGContextDrawImage,
    CGImage, CGImageAlphaInfo, CGImageCreate, CGImageRef,
};
use rune_objc::runtime::{CGAffineTransform, CGPoint, CGRect, CGSize};

use super::retoque;
use super::sistema::{
    CGContextConcatCTM, CGContextSetInterpolationQuality, CGDataProviderCreateWithData,
    SIN_SUAVIZAR, SUAVE,
};
use crate::mensajes::{Fallo, Retoque};

/// Opacidad delante y en orden de Intel: en memoria queda azul, verde, rojo y opacidad.
pub(super) const BGRA: u32 = 2 | (2 << 12);
/// A partir de cuántas veces su tamaño se ven los puntos cuadrados en lugar de borrosos.
const DE_CERCA: f64 = 4.0;

/// Puntos con la opacidad ya multiplicada.
pub(super) struct Mapa {
    pub ancho: usize,
    pub alto: usize,
    pub puntos: Vec<u8>,
    pub transparente: bool,
}

pub(crate) fn rect(x: f64, y: f64, ancho: f64, alto: f64) -> CGRect {
    CGRect {
        origin: CGPoint { x, y },
        size: CGSize {
            width: ancho,
            height: alto,
        },
    }
}

/// Donde cae la página entera para que `zona` llene `ancho` por `alto`, con el cero abajo.
pub(super) fn sitio([x, y, w, h]: [f64; 4], ancho: usize, alto: usize) -> CGRect {
    let (entera, entero) = (ancho as f64 / w, alto as f64 / h);
    rect(
        -x * entera,
        alto as f64 + y * entero - entero,
        entera,
        entero,
    )
}

/// Color en el que se trabaja: caben los de una pantalla de Mac.
pub(super) fn p3() -> Result<CfRef<CGColorSpace>, Fallo> {
    CGColorSpace::display_p3().ok_or(Fallo::Danado)
}

/// Presta unos puntos como una imagen de macOS, sin copiarlos, mientras dura `hacer`.
pub(crate) fn con_imagen<T>(
    ancho: usize,
    alto: usize,
    puntos: &[u8],
    hacer: impl FnOnce(&CGImage) -> T,
) -> Option<T> {
    if puntos.len() < ancho.checked_mul(alto)?.checked_mul(4)? {
        return None;
    }
    let espacio = p3().ok()?;
    // SAFETY: la imagen lee de `puntos`, que tiene sitio de sobra, y no sale de aquí: quien la usa solo la ve
    // prestada, y se suelta antes de volver.
    let imagen = unsafe {
        let datos = CfRef::from_create_rule(CGDataProviderCreateWithData(
            null_mut(),
            puntos.as_ptr().cast(),
            puntos.len(),
            None,
        ))?;
        let imagen: CGImageRef = CGImageCreate(
            ancho,
            alto,
            8,
            32,
            ancho * 4,
            espacio.as_ptr(),
            rune_objc::core_graphics::CGBitmapInfo(BGRA),
            datos.as_ptr(),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        );
        CfRef::from_create_rule(imagen)?
    };
    Some(hacer(&imagen))
}

/// Un contexto que pinta sobre `puntos`.
pub(super) fn contexto(
    puntos: &mut [u8],
    ancho: usize,
    alto: usize,
    paso: usize,
) -> Result<CfRef<CGContext>, Fallo> {
    if ancho == 0 || alto == 0 || paso < ancho * 4 || puntos.len() < paso * alto {
        return Err(Fallo::Danado);
    }
    let espacio = p3()?;
    // SAFETY: la memoria mide lo que se declara, como se acaba de comprobar, y quien llama la conserva
    // mientras usa el contexto. Lo devuelto trae su propia referencia.
    unsafe {
        CfRef::from_create_rule(CGBitmapContextCreate(
            puntos.as_mut_ptr().cast::<c_void>(),
            ancho,
            alto,
            8,
            paso,
            espacio.as_ptr(),
            BGRA,
        ))
    }
    .ok_or(Fallo::Demasiado)
}

/// Cómo hay que mover una imagen para ponerla de pie, sobre un cuadrado de lado uno con el cero abajo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Postura(CGAffineTransform);

const fn postura(a: f64, b: f64, c: f64, d: f64, tx: f64, ty: f64) -> Postura {
    Postura(CGAffineTransform { a, b, c, d, tx, ty })
}

impl Postura {
    pub const DE_PIE: Self = postura(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    const ESPEJO: Self = postura(-1.0, 0.0, 0.0, 1.0, 1.0, 0.0);
    /// Un cuarto de vuelta en el sentido del reloj.
    const CUARTO: Self = postura(0.0, -1.0, 1.0, 0.0, 0.0, 1.0);

    /// La que dice la cámara, del 1 al 8.
    pub fn de_exif(n: i64) -> Self {
        let (espejo, cuartos) = match n {
            2 => (true, 0),
            3 => (false, 2),
            4 => (true, 2),
            5 => (true, 3),
            6 => (false, 1),
            7 => (true, 1),
            8 => (false, 3),
            _ => (false, 0),
        };
        Self::de(espejo, cuartos)
    }

    /// Espejo, si toca, y después cuartos de vuelta.
    pub fn de(espejo: bool, cuartos: u8) -> Self {
        let primera = if espejo { Self::ESPEJO } else { Self::DE_PIE };
        (0..cuartos % 4).fold(primera, |p, _| p.y_luego(Self::CUARTO))
    }

    pub fn y_luego(self, otra: Self) -> Self {
        let (p, q) = (self.0, otra.0);
        postura(
            p.a * q.a + p.b * q.c,
            p.a * q.b + p.b * q.d,
            p.c * q.a + p.d * q.c,
            p.c * q.b + p.d * q.d,
            p.tx * q.a + p.ty * q.c + q.tx,
            p.tx * q.b + p.ty * q.d + q.ty,
        )
    }

    /// Ancho y alto cambian su sitio.
    pub fn tumba(self) -> bool {
        self.0.a == 0.0
    }

    /// Deja el contexto con un cuadrado de lado uno que, ya en su postura, llena `donde`.
    pub fn aplicar(self, c: &CGContext, donde: CGRect) {
        c.translate_ctm(donde.origin.x, donde.origin.y);
        c.scale_ctm(donde.size.width, donde.size.height);
        // SAFETY: `c` es un contexto vivo.
        unsafe { CGContextConcatCTM(c, self.0) };
    }
}

/// Pinta `imagen`, en su postura, llenando `donde`.
pub(super) fn dibujar(c: &CGContext, imagen: &CGImage, postura: Postura, donde: CGRect) {
    let (w, h) = if postura.tumba() {
        (imagen.height(), imagen.width())
    } else {
        (imagen.width(), imagen.height())
    };
    let escala = (donde.size.width / w.max(1) as f64).max(donde.size.height / h.max(1) as f64);
    c.save_gstate();
    postura.aplicar(c, donde);
    // SAFETY: `c` e `imagen` están vivos.
    unsafe {
        CGContextSetInterpolationQuality(
            c,
            if escala >= DE_CERCA {
                SIN_SUAVIZAR
            } else {
                SUAVE
            },
        );
        CGContextDrawImage(c, rect(0.0, 0.0, 1.0, 1.0), imagen);
    }
    c.restore_gstate();
}

pub(super) fn es_transparente(imagen: &CGImage) -> bool {
    !matches!(
        imagen.alpha_info(),
        CGImageAlphaInfo::None | CGImageAlphaInfo::NoneSkipLast | CGImageAlphaInfo::NoneSkipFirst
    )
}

impl Mapa {
    /// Pinta `imagen` de pie en `ancho` por `alto` puntos.
    pub fn de(
        imagen: &CGImage,
        postura: Postura,
        ancho: usize,
        alto: usize,
    ) -> Result<Self, Fallo> {
        let mut puntos = vec![0; ancho * alto * 4];
        let c = contexto(&mut puntos, ancho, alto, ancho * 4)?;
        dibujar(
            &c,
            imagen,
            postura,
            rect(0.0, 0.0, ancho as f64, alto as f64),
        );
        drop(c);
        Ok(Self {
            ancho,
            alto,
            puntos,
            transparente: es_transparente(imagen),
        })
    }

    /// No hay ni un punto pintado.
    pub fn vacio(&self) -> bool {
        self.puntos.iter().all(|p| *p == 0)
    }

    /// Lo que hay en `zona` una vez retocada, a otro tamaño.
    pub fn trozo(
        &self,
        zona: [f64; 4],
        ancho: usize,
        alto: usize,
        r: &Retoque,
    ) -> Result<Self, Fallo> {
        let mut puntos = vec![0; ancho * alto * 4];
        self.pintar_retocada(
            &mut puntos,
            [ancho, alto],
            ancho * 4,
            sitio(zona, ancho, alto),
            r,
        )?;
        Ok(Self {
            ancho,
            alto,
            puntos,
            transparente: self.transparente,
        })
    }

    /// La pinta entera en `donde`, que puede salirse de lo que mide `puntos`, con lo que se le cambia.
    pub fn pintar_retocada(
        &self,
        puntos: &mut [u8],
        [ancho, alto]: [usize; 2],
        paso: usize,
        donde: CGRect,
        r: &Retoque,
    ) -> Result<(), Fallo> {
        let c = contexto(puntos, ancho, alto, paso)?;
        retoque::enderezar(&c, donde, r.grados);
        self.pintar(&c, donde)?;
        drop(c);
        retoque::colorear(puntos, paso, ancho, r);
        Ok(())
    }

    pub fn pintar(&self, c: &CGContext, donde: CGRect) -> Result<(), Fallo> {
        // El contexto de memoria pinta antes de volver.
        con_imagen(self.ancho, self.alto, &self.puntos, |imagen| {
            dibujar(c, imagen, Postura::DE_PIE, donde);
            c.flush();
        })
        .ok_or(Fallo::Demasiado)
    }

    pub fn bytes(&self) -> usize {
        self.puntos.len()
    }

    /// Rojo, verde y azul de un punto.
    pub fn color(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.ancho + x) * 4;
        [self.puntos[i + 2], self.puntos[i + 1], self.puntos[i]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un mapa de 2×3 con un color por punto, para ver a dónde va cada uno.
    fn cuadros() -> Mapa {
        let mut puntos = Vec::new();
        for i in 0..6_u8 {
            puntos.extend([i * 40, 0, 0, 255]);
        }
        Mapa {
            ancho: 2,
            alto: 3,
            puntos,
            transparente: false,
        }
    }

    fn puesto(m: &Mapa) -> Vec<u8> {
        m.puntos
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0] / 40)
            .collect()
    }

    #[test]
    fn cada_postura_lleva_cada_punto_a_su_sitio() {
        let m = cuadros();
        let mut suya = Vec::new();
        let c = {
            suya.resize(2 * 3 * 4, 0);
            contexto(&mut suya, 2, 3, 8).expect("contexto")
        };
        m.pintar(&c, rect(0.0, 0.0, 2.0, 3.0)).expect("pinta");
        let imagen = c.create_image().expect("imagen");
        let de = |n: i64| {
            let p = Postura::de_exif(n);
            let (w, h) = if p.tumba() { (3, 2) } else { (2, 3) };
            puesto(&Mapa::de(&imagen, p, w, h).expect("mapa"))
        };
        // Guardada como   0 1 / 2 3 / 4 5.
        assert_eq!(de(1), [0, 1, 2, 3, 4, 5]);
        assert_eq!(de(2), [1, 0, 3, 2, 5, 4]);
        assert_eq!(de(3), [5, 4, 3, 2, 1, 0]);
        assert_eq!(de(4), [4, 5, 2, 3, 0, 1]);
        assert_eq!(de(5), [0, 2, 4, 1, 3, 5]);
        assert_eq!(de(6), [4, 2, 0, 5, 3, 1]);
        assert_eq!(de(7), [5, 3, 1, 4, 2, 0]);
        assert_eq!(de(8), [1, 3, 5, 0, 2, 4]);
    }

    #[test]
    fn un_trozo_es_lo_de_su_zona() {
        let m = cuadros();
        let abajo = m
            .trozo([0.0, 1.0 / 3.0, 1.0, 2.0 / 3.0], 2, 2, &Retoque::default())
            .expect("trozo");
        assert_eq!(puesto(&abajo), [2, 3, 4, 5]);
        let derecha = m
            .trozo([0.5, 0.0, 0.5, 1.0], 1, 3, &Retoque::default())
            .expect("trozo");
        assert_eq!(puesto(&derecha), [1, 3, 5]);
        // De cerca, cada punto es un cuadrado entero.
        let cerca = m
            .trozo([0.0, 0.0, 1.0, 1.0], 20, 30, &Retoque::default())
            .expect("trozo");
        assert_eq!(puesto(&cerca)[..20], [[0; 10], [1; 10]].concat());
    }
}
