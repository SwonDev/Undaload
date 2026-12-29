//! Un fotograma suelto, para guardarlo como imagen de lo que se dejó a medias.

use rune_objc::cf::CfRef;
use rune_objc::io_surface::{IOSurface, IOSurfaceLockOptions};

use crate::luz::{AMPLIA, curva};

/// Lo más grande que se admite, igual que al pintar.
const LADO_MAXIMO: usize = 8192;
/// Muestras por lado de cada punto que sale: reducir de una pantalla entera sin esto deja dientes.
const FINURA: usize = 4;

/// Cómo está escrito cada punto.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Punto {
    /// Azul, verde, rojo y opacidad, en ocho bits.
    DeSiempre,
    /// Luz lineal de un vídeo HDR en media precisión: rojo, verde, azul y opacidad. Lleva lo más brillante del
    /// fotograma, para recogerlo sin quemarlo.
    Amplio(f32),
}

impl Punto {
    fn bytes(self) -> usize {
        match self {
            Self::DeSiempre => 4,
            Self::Amplio(_) => 8,
        }
    }

    /// Rojo, verde y azul de un punto, como se ven en la interfaz.
    fn color(self, p: &[u8]) -> [u8; 3] {
        match self {
            Self::DeSiempre => [p[2], p[1], p[0]],
            Self::Amplio(pico) => curva::sin_margen(luz(p), pico),
        }
    }

    /// El de `bytes`, que tiene filas de `paso` y puntos amplios hasta `ancho`.
    fn medir(bytes: &[u8], ancho: usize, paso: usize) -> Self {
        // Uno de cada ocho en cada sentido: lo que brilla ocupa más que eso.
        let pico = bytes
            .chunks(paso)
            .step_by(8)
            .flat_map(|fila| fila[..ancho * 8].as_chunks::<8>().0.iter().step_by(8))
            .flat_map(|p| luz(p))
            .fold(1.0_f32, f32::max);
        Self::Amplio(pico)
    }
}

/// Los tres colores de un punto amplio.
fn luz(p: &[u8]) -> [f32; 3] {
    std::array::from_fn(|i| de_medio(u16::from_ne_bytes([p[i * 2], p[i * 2 + 1]])))
}

/// Un número de media precisión. Lo que no es un número vale cero.
pub(crate) fn de_medio(m: u16) -> f32 {
    let signo = if m & 0x8000 == 0 { 1.0 } else { -1.0 };
    let (exponente, resto) = (i32::from(m >> 10 & 0x1f), f32::from(m & 0x3ff));
    signo
        * match exponente {
            0 => resto * 2.0_f32.powi(-24),
            0x1f => 0.0,
            e => (1.0 + resto / 1024.0) * 2.0_f32.powi(e - 15),
        }
}

/// Un fotograma en memoria gráfica. Mientras se tenga, se puede leer.
pub struct Cuadro(CfRef<IOSurface>);

// SAFETY: una `IOSurface` se puede retener, bloquear, leer y soltar desde cualquier hilo.
unsafe impl Send for Cuadro {}

impl std::fmt::Debug for Cuadro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cuadro").finish_non_exhaustive()
    }
}

/// Una imagen pequeña: tres bytes por punto, rojo, verde y azul.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imagen {
    /// Ancho en puntos.
    pub ancho: u32,
    /// Alto en puntos.
    pub alto: u32,
    /// Los puntos, por filas.
    pub rgb: Vec<u8>,
}

impl Imagen {
    /// Casi todo es negro: un fundido o una cortinilla no recuerdan a nada.
    #[must_use]
    pub fn oscura(&self) -> bool {
        const NEGRO: u32 = 28;
        let puntos = self.rgb.len() / 3;
        let claros = self
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| p.iter().copied().map(u32::from).sum::<u32>() / 3 > NEGRO)
            .count();
        claros * 12 < puntos
    }

    /// Casi todo es del mismo color: un rótulo sobre un fondo liso, o el fondo solo.
    #[must_use]
    pub fn lisa(&self) -> bool {
        const CERCA: u8 = 10;
        let puntos = self.rgb.as_chunks::<3>().0;
        // El color de en medio de cada canal: con más de la mitad del fondo, es el suyo.
        let medio: [u8; 3] = std::array::from_fn(|canal| {
            let mut cuantos = [0_usize; 256];
            for p in puntos {
                cuantos[usize::from(p[canal])] += 1;
            }
            let mut van = 0;
            let mitad = |n: &usize| {
                van += n;
                van * 2 >= puntos.len()
            };
            cuantos.iter().position(mitad).unwrap_or_default() as u8
        });
        let iguales = puntos
            .iter()
            .filter(|p| p.iter().zip(medio).all(|(a, b)| a.abs_diff(b) <= CERCA))
            .count();
        iguales * 4 > puntos.len() * 3
    }
}

/// Suelta la superficie al acabar de leerla, pase lo que pase.
struct Leyendo<'a>(&'a IOSurface);

impl Drop for Leyendo<'_> {
    fn drop(&mut self) {
        // SAFETY: la bloqueó este mismo hilo con estas opciones.
        unsafe {
            self.0
                .unlock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut());
        }
    }
}

impl Cuadro {
    pub(crate) fn de(numero: u32) -> Option<Self> {
        (numero != 0)
            .then(|| IOSurface::lookup(numero))
            .flatten()
            .map(Self)
    }

    /// El de una copia que ha hecho el reproductor.
    #[must_use]
    pub fn de_captura(numero: u32) -> Option<Self> {
        Self::de(numero)
    }

    /// Entero, punto por punto.
    #[must_use]
    pub fn entero(&self) -> Option<Imagen> {
        self.leyendo(|bytes, w, h, paso, punto| {
            let mut rgb = Vec::with_capacity(w * h * 3);
            for fila in bytes.chunks(paso).take(h) {
                rgb.extend(
                    fila[..w * punto.bytes()]
                        .chunks_exact(punto.bytes())
                        .flat_map(|p| punto.color(p)),
                );
            }
            Imagen {
                ancho: w as u32,
                alto: h as u32,
                rgb,
            }
        })
    }

    /// Lo reduce a `ancho` por `alto`, recortando lo que sobre por el centro. `proporcion` es la de la
    /// imagen de verdad: mpv la pinta con bandas negras hasta llenar la superficie.
    #[must_use]
    pub fn reducir(&self, proporcion: Option<f64>, ancho: u32, alto: u32) -> Option<Imagen> {
        self.reducir_sin(proporcion, [0.0; 2], ancho, alto)
    }

    /// Lo mismo, quitando antes las franjas que trae el propio vídeo: ver [`Self::franjas`].
    #[must_use]
    pub fn reducir_sin(
        &self,
        proporcion: Option<f64>,
        franjas: [f64; 2],
        ancho: u32,
        alto: u32,
    ) -> Option<Imagen> {
        if ancho == 0 || alto == 0 {
            return None;
        }
        self.leyendo(|bytes, w, h, paso, punto| {
            let zona = recorte(
                w,
                h,
                proporcion,
                franjas,
                f64::from(ancho) / f64::from(alto),
            );
            muestrear((bytes, paso, punto), zona, ancho, alto)
        })
    }

    /// Lo que ocupan a cada lado las franjas negras que el vídeo lleva dentro, en partes de su imagen: `[a los lados,
    /// arriba y abajo]`. Nada si está demasiado oscuro para saberlo.
    #[must_use]
    pub fn franjas(&self, proporcion: Option<f64>) -> Option<[f64; 2]> {
        self.leyendo(|bytes, w, h, paso, punto| {
            franjas_de((bytes, paso, punto), sin_bandas(w, h, proporcion))
        })
        .flatten()
    }

    /// Lo lee: sus bytes, lo que mide, lo que ocupa cada fila y cómo está escrito cada punto.
    fn leyendo<T>(&self, leer: impl FnOnce(&[u8], usize, usize, usize, Punto) -> T) -> Option<T> {
        let s = &*self.0;
        let (w, h, paso) = (s.width(), s.height(), s.bytes_per_row());
        let cabe = (1..=LADO_MAXIMO).contains(&w) && (1..=LADO_MAXIMO).contains(&h);
        let amplio = s.pixel_format() == AMPLIA;
        let ocupa = w * if amplio { 8 } else { 4 };
        if !cabe || paso < ocupa || s.alloc_size() < paso * h {
            return None;
        }
        // SAFETY: la superficie está viva y se suelta con `Leyendo`.
        if unsafe { s.lock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut()) } != 0 {
            return None;
        }
        let _leyendo = Leyendo(s);
        let base = s.base_address().cast::<u8>();
        if base.is_null() {
            return None;
        }
        // SAFETY: bloqueada para leer, mide `paso * h` bytes desde `base`, como se acaba de comprobar.
        let bytes = unsafe { std::slice::from_raw_parts(base.cast_const(), paso * h) };
        let punto = if amplio {
            Punto::medir(bytes, w, paso)
        } else {
            Punto::DeSiempre
        };
        Some(leer(bytes, w, h, paso, punto))
    }
}

/// Lo que hay que leer, en puntos de la superficie: `[x, y, ancho, alto]`. Primero se quitan las bandas, luego las franjas
/// que traiga el vídeo y después lo que sobra para la forma que se quiere.
fn recorte(
    w: usize,
    h: usize,
    imagen: Option<f64>,
    [lados, arriba]: [f64; 2],
    forma: f64,
) -> [f64; 4] {
    let [x, y, w, h] = sin_bandas(w, h, imagen);
    let suya = [
        x + w * lados,
        y + h * arriba,
        w * (1.0 - 2.0 * lados),
        h * (1.0 - 2.0 * arriba),
    ];
    centrar(suya, forma)
}

/// La imagen dentro de la superficie, sin las bandas que pone mpv para llenarla.
fn sin_bandas(w: usize, h: usize, imagen: Option<f64>) -> [f64; 4] {
    let entera = [0.0, 0.0, w as f64, h as f64];
    match imagen.filter(|p| p.is_finite() && *p > 0.05 && *p < 20.0) {
        Some(p) => centrar(entera, p),
        None => entera,
    }
}

fn centrar([x, y, w, h]: [f64; 4], forma: f64) -> [f64; 4] {
    if w / h > forma {
        let suyo = h * forma;
        [x + (w - suyo) / 2.0, y, suyo, h]
    } else {
        let suyo = w / forma;
        [x, y + (h - suyo) / 2.0, w, suyo]
    }
}

/// Ver [`Cuadro::franjas`]. Solo cuenta lo que hay igual en los dos lados.
fn franjas_de(
    (bytes, paso, punto): (&[u8], usize, Punto),
    [x, y, w, h]: [f64; 4],
) -> Option<[f64; 2]> {
    /// Lo más claro que llega a ser el negro de una franja, con lo que ensucia comprimirlo.
    const NEGRO: u8 = 20;
    // Los puntos del borde pueden estar a medias.
    let (x0, x1) = ((x.ceil() as usize), (x + w).floor() as usize);
    let (y0, y1) = ((y.ceil() as usize), (y + h).floor() as usize);
    if x1 < x0 + 16 || y1 < y0 + 16 {
        return None;
    }
    let claro = |columna: usize, fila: usize| {
        let donde = fila * paso + columna * punto.bytes();
        bytes
            .get(donde..donde + punto.bytes())
            .is_some_and(|p| punto.color(p).iter().any(|c| *c > NEGRO))
    };
    // Se perdona un punto de cada cincuenta.
    let negra = |total: usize, claros: usize| claros * 50 <= total;
    let fila = |f: usize| negra(x1 - x0, (x0..x1).filter(|c| claro(*c, f)).count());
    let columna = |c: usize| negra(y1 - y0, (y0..y1).filter(|f| claro(c, *f)).count());
    let cuantas = |alguna: &dyn Fn(usize) -> bool, de: usize, hasta: usize| {
        let antes = (de..hasta).take_while(|n| alguna(*n)).count();
        let despues = (de..hasta).rev().take_while(|n| alguna(*n)).count();
        let total = hasta - de;
        // Con más de esto no son franjas: está oscuro.
        ((antes + despues) * 10 < total * 7).then(|| match antes.min(despues) {
            0 | 1 => 0.0,
            // Y uno más, que el último puede ir mezclado.
            n => (n + 1) as f64 / total as f64,
        })
    };
    Some([cuantas(&columna, x0, x1)?, cuantas(&fila, y0, y1)?])
}

fn muestrear(
    (bytes, paso, punto): (&[u8], usize, Punto),
    [x0, y0, w, h]: [f64; 4],
    ancho: u32,
    alto: u32,
) -> Imagen {
    let (nx, ny) = (ancho as usize * FINURA, alto as usize * FINURA);
    let columnas: Vec<usize> = (0..nx)
        .map(|i| (x0 + (i as f64 + 0.5) * w / nx as f64) as usize * punto.bytes())
        .collect();
    let mut rgb = Vec::with_capacity(ancho as usize * alto as usize * 3);
    for fila in 0..alto as usize {
        let filas: [usize; FINURA] = std::array::from_fn(|j| {
            (y0 + ((fila * FINURA + j) as f64 + 0.5) * h / ny as f64) as usize * paso
        });
        for tramo in columnas.as_chunks::<FINURA>().0 {
            let mut suma = [0_u32; 3];
            for inicio in filas {
                for columna in tramo {
                    let donde = inicio + columna;
                    if let Some(p) = bytes.get(donde..donde + punto.bytes()) {
                        for (s, c) in suma.iter_mut().zip(punto.color(p)) {
                            *s += u32::from(c);
                        }
                    }
                }
            }
            rgb.extend(suma.map(|s| (s / (FINURA * FINURA) as u32) as u8));
        }
    }
    Imagen { ancho, alto, rgb }
}

/// El contrario de [`de_medio`], para lo que cabe sin afinar.
#[cfg(test)]
pub(crate) fn a_medio(v: f32) -> u16 {
    (0..0x7c00_u16)
        .min_by(|a, b| {
            (de_medio(*a) - v)
                .abs()
                .total_cmp(&(de_medio(*b) - v).abs())
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una imagen gris con franjas negras de `arriba`, `abajo` y a los `lados`.
    fn con_franjas(arriba: usize, abajo: usize, lados: usize) -> Vec<u8> {
        let (w, h) = (160, 90);
        (0..h)
            .flat_map(|f| (0..w).map(move |c| (f, c)))
            .flat_map(|(f, c)| {
                let negro = f < arriba || f >= h - abajo || c < lados || c >= w - lados;
                // Lo negro comprimido no es negro del todo.
                let gris = if negro { 6 + (c % 5) as u8 } else { 120 };
                [gris, gris, gris, 255]
            })
            .collect()
    }

    #[test]
    fn las_franjas_que_trae_el_video_se_miden_y_se_quitan() {
        let medir = |bytes: &[u8]| {
            franjas_de(
                (bytes, 160 * 4, Punto::DeSiempre),
                sin_bandas(160, 90, None),
            )
        };
        assert_eq!(medir(&con_franjas(0, 0, 0)), Some([0.0, 0.0]));
        // Un cielo de noche es de un solo lado.
        assert_eq!(medir(&con_franjas(30, 0, 0)), Some([0.0, 0.0]));
        assert_eq!(medir(&con_franjas(44, 44, 0)), None, "está oscuro");
        let [lados, arriba] = medir(&con_franjas(11, 12, 0)).expect("se ve");
        assert_eq!(lados, 0.0);
        assert!((arriba - 12.0 / 90.0).abs() < 1e-9);
        let bytes = con_franjas(11, 12, 0);
        let zona = recorte(160, 90, None, [lados, arriba], 16.0 / 9.0);
        let sale = muestrear((&bytes, 160 * 4, Punto::DeSiempre), zona, 48, 27);
        assert!(sale.rgb.iter().all(|c| *c > 100), "queda franja");
        // Un vídeo vertical dentro de uno apaisado.
        let [lados, arriba] = medir(&con_franjas(0, 0, 50)).expect("se ve");
        assert!(lados > 0.3 && arriba == 0.0);
    }

    #[test]
    fn un_fotograma_hdr_se_guarda_con_su_color_y_sin_quemarse() {
        let blanco = 1000.0 / curva::BLANCO;
        let f = crate::luz::pruebas::superficie_con(&[
            [0.0; 3],
            [0.2; 3],
            [2.0; 3],
            [3.0; 3],
            [blanco; 3],
            [1.0, 0.0, 0.0],
            [0.2; 3],
            [0.2; 3],
        ]);
        // El primero de cada ocho es el que se mide: aquí, que sea el más claro.
        let i = Cuadro(f.superficie()).entero().expect("se lee");
        assert_eq!((i.ancho, i.alto), (8, 2));
        let p: Vec<_> = i.rgb.as_chunks::<3>().0.iter().take(8).collect();
        assert_eq!(p[0], &[0; 3]);
        assert!((120..=126).contains(&p[1][0]), "{:?}", p[1]);
        assert!(p[5][0] > 200 && p[5][1] < 5 && p[5][2] < 5, "{:?}", p[5]);
        let gris = Punto::Amplio(blanco);
        let luces: Vec<u8> = [1.0, 2.0, 3.0, blanco]
            .map(|v| curva::sin_margen([v; 3], blanco)[0])
            .into();
        assert!(luces.windows(2).all(|l| l[1] > l[0]), "{luces:?}");
        assert_eq!((luces[3], gris.bytes()), (255, 8));
    }

    #[test]
    fn la_media_precision_se_lee_bien() {
        for (m, v) in [
            (0, 0.0),
            (0x3c00, 1.0),
            (0xc000, -2.0),
            (0x0001, 5.960_464_5e-8),
        ] {
            assert_eq!(de_medio(m), v);
        }
        assert_eq!((de_medio(0x7c00), de_medio(0x7e01)), (0.0, 0.0));
        assert_eq!(a_medio(1.0), 0x3c00);
    }

    #[test]
    fn se_quitan_las_bandas_antes_de_dar_forma() {
        // Una película en 2:1 dentro de una ventana cuadrada, para una tarjeta en 1:1.
        assert_eq!(
            recorte(200, 200, Some(2.0), [0.0; 2], 1.0),
            [50.0, 50.0, 100.0, 100.0]
        );
        // Sin saber su forma, lo que haya.
        assert_eq!(
            recorte(200, 100, None, [0.0; 2], 2.0),
            [0.0, 0.0, 200.0, 100.0]
        );
        assert_eq!(
            recorte(200, 100, Some(f64::NAN), [0.0; 2], 1.0),
            [50.0, 0.0, 100.0, 100.0]
        );
    }

    #[test]
    fn los_colores_salen_en_su_orden_y_sin_salirse() {
        // Dos por dos puntos: a la izquierda rojo, a la derecha azul.
        let (rojo, azul) = ([0, 0, 255, 255], [255, 0, 0, 255]);
        let fila = [rojo, azul].concat();
        let bytes = [fila.clone(), fila].concat();
        let i = muestrear((&bytes, 8, Punto::DeSiempre), [0.0, 0.0, 2.0, 2.0], 2, 1);
        assert_eq!(i.rgb, [255, 0, 0, 0, 0, 255]);
        assert!(!i.oscura());
        let negra = muestrear((&[0; 16], 8, Punto::DeSiempre), [0.0, 0.0, 2.0, 2.0], 2, 2);
        assert!(negra.oscura());
    }
}
