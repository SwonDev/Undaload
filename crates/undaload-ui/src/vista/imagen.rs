//! La imagen de un vídeo en su hueco. La de siempre la pinta Rune; la de un vídeo HDR va en una capa de macOS,
//! debajo de la interfaz, y aquí solo se le abre sitio.

use rune::{El, SurfaceFit};

use super::vidrio;
use crate::reproduccion::Viendo;

/// Pone en `hueco` lo que se ve de `v`, si hay algo.
pub(super) fn poner(hueco: El, v: &Viendo) -> El {
    let hueco = match (v.luz.capa(), &v.reproductor) {
        (Some((capa, video)), Some(_)) => hueco.child(en_su_capa(capa, video)),
        (None, Some(r)) => hueco.native_surface(r.superficie(), SurfaceFit::Fit),
        (_, None) => hueco,
    };
    match &v.muestra {
        Some(cuadro) => hueco.native_surface(cuadro, SurfaceFit::Fit),
        None => hueco,
    }
}

/// El sitio de una capa que va debajo. `video` es lo mismo que se ve en ella, para el vidrio que le caiga encima.
pub(super) fn en_su_capa(capa: &rune::NativeView, video: &rune::NativeSurface) -> El {
    vidrio::con_video(capa, video);
    rune::el()
        .key("luz")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        // El puntero, el teclado y VoiceOver son de la imagen, no de la capa.
        .inert()
        .a11y_hidden()
        .native_view_under(capa)
}
