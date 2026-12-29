//! Lo que este Mac decodifica por hardware: eso se guarda como viene, cambiando solo el envase. Volver a
//! codificar tarda, calienta y pierde imagen, así que es lo último.

use std::sync::LazyLock;

/// Los códecs de imagen que dependen del Mac: H.264 lo abren todos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DelMac {
    pub(crate) hevc: bool,
    pub(crate) av1: bool,
}

impl DelMac {
    /// Lo que dice este.
    pub(crate) fn este() -> Self {
        static ESTE: LazyLock<DelMac> = LazyLock::new(|| DelMac {
            hevc: decodifica(*b"hvc1"),
            av1: decodifica(*b"av01"),
        });
        *ESTE
    }
}

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    /// `VTIsHardwareDecodeSupported(CMVideoCodecType)`, de `<VideoToolbox/VTDecompressionSession.h>`.
    fn VTIsHardwareDecodeSupported(codec: u32) -> u8;
}

fn decodifica(codec: [u8; 4]) -> bool {
    // SAFETY: solo recibe un número y contesta sí o no.
    unsafe { VTIsHardwareDecodeSupported(u32::from_be_bytes(codec)) != 0 }
}
