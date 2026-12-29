//! El puente con WidgetKit, que solo se puede llamar desde Swift (`macos/puente`). Va dentro de la app y no en una biblioteca
//! aparte: para cargarla tendría que admitir también las de cualquiera. Lo prepara `scripts/bundle.sh` y lo enlaza `build.rs`;
//! al desarrollar no está, y la app hace todo lo demás.

#[cfg(con_puente)]
unsafe extern "C" {
    /// La de `Puente.swift`: no recibe nada y se puede llamar desde cualquier hilo.
    safe fn undaload_renovar_panel();
}

/// Dice a macOS que el widget y el control tienen algo nuevo. La primera vez tarda: va en otro hilo.
pub fn renovar() {
    #[cfg(con_puente)]
    if super::quien::paquete().is_some() {
        std::thread::spawn(|| undaload_renovar_panel());
    }
}
