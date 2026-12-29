//! El vídeo HDR que hay debajo de la interfaz, para el vidrio. Va en una capa de macOS y donde está la interfaz
//! solo tiene un hueco: sin esto, el vidrio desenfocaría la nada y dejaría ver el vídeo nítido.

use std::cell::RefCell;

use rune::compose::PaintFrame;
use rune::{NativeSurface, NativeView, NativeViewId, wgpu};

thread_local! {
    /// Qué se ve en cada capa. Hay una por vídeo abierto.
    static VIDEOS: RefCell<Vec<(NativeViewId, NativeSurface)>> = const { RefCell::new(Vec::new()) };
}

/// En `capa` se ve lo que hay en `video`, en luz lineal con los colores de BT.2020.
pub(crate) fn con_video(capa: &NativeView, video: &NativeSurface) {
    VIDEOS.with_borrow_mut(|v| {
        // Las de los que ya se cerraron están vacías.
        v.retain(|(id, s)| *id != capa.id() && s.latest().is_some());
        v.push((capa.id(), video.clone()));
    });
}

/// Lo que se ve por el hueco de esta ventana.
pub(super) struct Debajo {
    pub vista: wgpu::TextureView,
    /// Dónde está el hueco, en píxeles de la ventana: x, y, ancho y alto.
    pub hueco: [f32; 4],
}

impl Debajo {
    pub fn de(f: &mut PaintFrame<'_>) -> Option<Self> {
        let (video, hueco) = f.core.native_views().iter().find_map(|d| {
            VIDEOS.with_borrow(|v| {
                let (_, video) = v.iter().find(|(id, _)| *id == d.view_id)?;
                Some((video.clone(), d.rect))
            })
        })?;
        let imagen = f.surface_texture(&video).ok().flatten()?;
        Some(Self {
            vista: imagen
                .texture()
                .create_view(&wgpu::TextureViewDescriptor::default()),
            hueco,
        })
    }
}
