//! Lo que llega del taller, listo para que la ventana lo pinte sin copiarlo.

use rune::native_surface::macos::PixelBuffer;
use rune::{ColorGamut, ColorInfo, NativeSurface, Pixels};
use undaload_engines::taller::Lamina;

/// Una página, un trozo o un cuadro, en memoria gráfica.
#[derive(Clone)]
pub(crate) struct Cuadro {
    superficie: NativeSurface,
    /// Ancho y alto, en píxeles.
    pub mide: [u32; 2],
    pub transparente: bool,
}

impl std::fmt::Debug for Cuadro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cuadro({}×{})", self.mide[0], self.mide[1])
    }
}

impl Cuadro {
    /// Con el color de una pantalla de Mac, que es como la da el taller.
    ///
    /// # Errors
    /// Si la memoria gráfica no la admite.
    pub fn de(lamina: &Lamina) -> Result<Self, String> {
        let color = ColorInfo {
            gamut: ColorGamut::DisplayP3,
            ..ColorInfo::default()
        };
        let superficie = NativeSurface::new();
        superficie.push(PixelBuffer::from_io_surface(lamina.superficie(), color)?, 1)?;
        let (ancho, alto) = lamina.mide();
        Ok(Self {
            superficie,
            mide: [ancho, alto],
            transparente: lamina.transparente(),
        })
    }

    pub fn superficie(&self) -> &NativeSurface {
        &self.superficie
    }

    /// Uno inventado, para las escenas y las pruebas: azul, verde, rojo y opacidad por punto.
    pub fn inventado(ancho: u32, alto: u32, bgra: Vec<u8>) -> Self {
        use rune::native_surface::{ByteFrame, Format};
        let superficie = NativeSurface::new();
        let puesto = superficie.push_bytes(
            ByteFrame {
                width: ancho,
                height: alto,
                format: Format::Bgra,
                color: ColorInfo::default(),
                planes: [bgra, Vec::new()],
            },
            1,
        );
        debug_assert_eq!(puesto, Ok(()));
        Self {
            superficie,
            mide: [ancho, alto],
            transparente: false,
        }
    }
}

/// Una miniatura: pequeña y de las que hay muchas a la vez.
pub(crate) fn mini(lamina: &Lamina) -> Option<Pixels> {
    let (ancho, alto) = lamina.mide();
    Some(Pixels::from_rgba(ancho, alto, lamina.rgba()?))
}
