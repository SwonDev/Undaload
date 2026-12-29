//! Lo que la persona ha pedido a macOS en Accesibilidad para lo que se ve: cómo quiere los subtítulos, si los quiere
//! siempre y si prefiere que le cuenten la imagen. Así no tiene que volver a decirlo en cada app.

/// Cómo ha pedido los subtítulos.
#[derive(Clone, Debug, PartialEq)]
pub struct Subtitulos {
    /// Familia de letra; vacía es la de siempre.
    pub letra: String,
    pub color: [u8; 3],
    /// De qué color va lo que llevan detrás, y cuánto tapa, de 0 a 1.
    pub fondo: [u8; 3],
    pub opacidad: f32,
    /// Llevan sombra en lugar de contorno.
    pub sombra: bool,
    /// Uno es el tamaño normal.
    pub tamano: f32,
}

/// Lo que consta en Accesibilidad.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pedido {
    /// Nada si no los ha cambiado.
    pub subtitulos: Option<Subtitulos>,
    /// Los quiere también cuando entiende lo que se dice.
    pub siempre_subtitulos: bool,
    /// Prefiere el sonido que además cuenta lo que se ve.
    pub descrito: bool,
}

/// Lo que ha pedido. En las pruebas y las capturas, nada: no pueden depender de este Mac.
#[must_use]
pub fn pedido() -> Pedido {
    if crate::desarrollo::solo_en_este_mac() {
        return Pedido::default();
    }
    leer()
}

#[cfg(not(target_os = "macos"))]
fn leer() -> Pedido {
    Pedido::default()
}

#[cfg(target_os = "macos")]
fn leer() -> Pedido {
    mac::leer().unwrap_or_default()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CStr, c_char, c_void};

    use super::{Pedido, Subtitulos};

    type Ref = *const c_void;
    /// Lo de esta persona, y no lo de fábrica.
    const SUYO: isize = 1;
    /// `kMACaptionAppearanceDisplayTypeAlwaysOn`.
    const SIEMPRE: isize = 2;
    /// `kCFStringEncodingUTF8`.
    const UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(que: Ref);
        fn CFEqual(uno: Ref, otro: Ref) -> u8;
        fn CFArrayGetCount(lista: Ref) -> isize;
        fn CFArrayGetValueAtIndex(lista: Ref, i: isize) -> Ref;
        fn CFStringGetCString(texto: Ref, donde: *mut c_char, cabe: isize, letras: u32) -> u8;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGColorGetNumberOfComponents(color: Ref) -> usize;
        fn CGColorGetComponents(color: Ref) -> *const f64;
    }

    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        static kCTFontFamilyNameAttribute: Ref;
        fn CTFontDescriptorCopyAttribute(letra: Ref, cual: Ref) -> Ref;
    }

    /// Algo que hay que soltar al acabar.
    struct Suelto(Ref);

    impl Suelto {
        fn de(que: Ref) -> Option<Self> {
            (!que.is_null()).then_some(Self(que))
        }
    }

    impl Drop for Suelto {
        fn drop(&mut self) {
            // SAFETY: no es nulo, y es de quien lo ha pedido: lo devuelven funciones «Copy».
            unsafe { CFRelease(self.0) }
        }
    }

    /// Las funciones de MediaAccessibility. Se piden por su nombre: alguna es de macOS 15, y enlazada no dejaría abrir
    /// la app en uno anterior.
    struct Marco(*mut c_void);

    impl Marco {
        fn abrir() -> Option<Self> {
            const DONDE: &CStr =
                c"/System/Library/Frameworks/MediaAccessibility.framework/MediaAccessibility";
            // SAFETY: es una ruta fija de macOS, acabada en cero. No se cierra: lo suyo vale mientras dure la app.
            let suyo = unsafe { libc::dlopen(DONDE.as_ptr(), libc::RTLD_LAZY) };
            (!suyo.is_null()).then_some(Self(suyo))
        }

        fn sitio(&self, nombre: &CStr) -> Option<*mut c_void> {
            // SAFETY: el marco está abierto y el nombre acaba en cero.
            let suyo = unsafe { libc::dlsym(self.0, nombre.as_ptr()) };
            (!suyo.is_null()).then_some(suyo)
        }

        fn numero(&self, nombre: &CStr) -> Option<f64> {
            type Suya = unsafe extern "C" fn(isize, *mut isize) -> f64;
            // SAFETY: así la declara `MACaptionAppearance.h`; su segundo dato puede ser nulo.
            unsafe {
                let suya: Suya = std::mem::transmute(self.sitio(nombre)?);
                Some(suya(SUYO, std::ptr::null_mut()))
            }
        }

        /// El color, en rojo, verde y azul.
        fn color(&self, nombre: &CStr) -> Option<[u8; 3]> {
            type Suya = unsafe extern "C" fn(isize, *mut isize) -> Ref;
            // SAFETY: así la declara `MACaptionAppearance.h`. De los números del color no se lee más de lo que hay.
            unsafe {
                let suya: Suya = std::mem::transmute(self.sitio(nombre)?);
                let color = Suelto::de(suya(SUYO, std::ptr::null_mut()))?;
                let (cuantos, donde) = (
                    CGColorGetNumberOfComponents(color.0),
                    CGColorGetComponents(color.0),
                );
                if donde.is_null() {
                    return None;
                }
                let byte = |i: usize| ((*donde.add(i)).clamp(0.0, 1.0) * 255.0).round() as u8;
                match cuantos {
                    // Gris y lo que tapa.
                    2 => Some([byte(0); 3]),
                    4 => Some([byte(0), byte(1), byte(2)]),
                    _ => None,
                }
            }
        }

        fn letra(&self) -> Option<String> {
            type Suya = unsafe extern "C" fn(isize, *mut isize, isize) -> Ref;
            // SAFETY: así la declara `MACaptionAppearance.h`; el estilo cero es el de siempre. El texto se copia en un
            // hueco propio, que macOS no llena de más.
            unsafe {
                let nombre = c"MACaptionAppearanceCopyFontDescriptorForStyle";
                let suya: Suya = std::mem::transmute(self.sitio(nombre)?);
                let letra = Suelto::de(suya(SUYO, std::ptr::null_mut(), 0))?;
                let familia = Suelto::de(CTFontDescriptorCopyAttribute(
                    letra.0,
                    kCTFontFamilyNameAttribute,
                ))?;
                let mut hueco: [c_char; 256] = [0; 256];
                let cabe = hueco.len() as isize;
                (CFStringGetCString(familia.0, hueco.as_mut_ptr(), cabe, UTF8) != 0).then(|| {
                    CStr::from_ptr(hueco.as_ptr())
                        .to_string_lossy()
                        .into_owned()
                })
            }
        }

        /// Qué lleva la letra alrededor.
        fn canto(&self) -> Option<isize> {
            type Suya = unsafe extern "C" fn(isize, *mut isize) -> isize;
            // SAFETY: así la declara `MACaptionAppearance.h`; su segundo dato puede ser nulo.
            unsafe {
                let nombre = c"MACaptionAppearanceGetTextEdgeStyle";
                let suya: Suya = std::mem::transmute(self.sitio(nombre)?);
                Some(suya(SUYO, std::ptr::null_mut()))
            }
        }

        /// Cuándo los quiere.
        fn cuando(&self) -> Option<isize> {
            type Suya = unsafe extern "C" fn(isize) -> isize;
            // SAFETY: así la declara `MACaptionAppearance.h`.
            unsafe {
                let nombre = c"MACaptionAppearanceGetDisplayType";
                let suya: Suya = std::mem::transmute(self.sitio(nombre)?);
                Some(suya(SUYO))
            }
        }

        fn los_ha_cambiado(&self) -> bool {
            type Suya = unsafe extern "C" fn(isize) -> bool;
            self.sitio(c"MACaptionAppearanceIsCustomized")
                .is_some_and(|suya| {
                    // SAFETY: así la declara `MACaptionAppearance.h` desde macOS 15; antes no está.
                    unsafe { std::mem::transmute::<*mut c_void, Suya>(suya)(SUYO) }
                })
        }

        /// ¿Está pedido, en «Audiodescripciones»?
        fn descrito(&self) -> Option<bool> {
            type Suya = unsafe extern "C" fn() -> Ref;
            // SAFETY: así las declara `MAAudibleMedia.h`: la lista es de textos, y la constante, un puntero a uno.
            unsafe {
                let cual = self.sitio(c"MAMediaCharacteristicDescribesVideoForAccessibility")?;
                let cual = *cual.cast::<Ref>();
                let suya: Suya =
                    std::mem::transmute(self.sitio(c"MAAudibleMediaCopyPreferredCharacteristics")?);
                let lista = Suelto::de(suya())?;
                let hay = CFArrayGetCount(lista.0);
                Some((0..hay).any(|i| CFEqual(CFArrayGetValueAtIndex(lista.0, i), cual) != 0))
            }
        }
    }

    pub(super) fn leer() -> Option<Pedido> {
        let marco = Marco::abrir()?;
        Some(Pedido {
            subtitulos: marco
                .los_ha_cambiado()
                .then(|| subtitulos(&marco))
                .flatten(),
            siempre_subtitulos: marco.cuando() == Some(SIEMPRE),
            descrito: marco.descrito().unwrap_or(false),
        })
    }

    fn subtitulos(marco: &Marco) -> Option<Subtitulos> {
        let parte = |nombre: &CStr| marco.numero(nombre).unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        // Detrás puede ir un color pegado a la letra, una ventana o los dos: se ve el que más tapa.
        let pegado = parte(c"MACaptionAppearanceGetBackgroundOpacity");
        let ventana = parte(c"MACaptionAppearanceGetWindowOpacity");
        let (opacidad, detras) = if pegado >= ventana {
            (pegado, c"MACaptionAppearanceCopyBackgroundColor")
        } else {
            (ventana, c"MACaptionAppearanceCopyWindowColor")
        };
        let tamano = marco
            .numero(c"MACaptionAppearanceGetRelativeCharacterSize")
            .filter(|t| t.is_finite() && *t > 0.0)
            .unwrap_or(1.0);
        Some(Subtitulos {
            // Las que empiezan por un punto son las de macOS por dentro.
            letra: marco
                .letra()
                .filter(|l| !l.starts_with('.'))
                .unwrap_or_default(),
            color: marco.color(c"MACaptionAppearanceCopyForegroundColor")?,
            fondo: marco.color(detras).unwrap_or_default(),
            opacidad,
            // En relieve, hundida o con sombra; las demás se quedan con su contorno, que hace falta para leerlas.
            sombra: matches!(marco.canto(), Some(2 | 3 | 5)),
            tamano: tamano as f32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_le_puede_preguntar_a_este_mac() {
        // No se sabe qué contestará: que lo haga, y con números que valgan.
        let p = leer();
        if let Some(s) = p.subtitulos {
            assert!((0.0..=1.0).contains(&s.opacidad) && s.tamano > 0.0);
            assert!(!s.letra.starts_with('.'));
        }
    }
}
