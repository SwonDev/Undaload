//! Undaload: buscar y descargar por P2P, nativa para Apple Silicon.

#![forbid(unsafe_code)]

use undaload_ui::al_dia::Arranque;

fn main() {
    // Cualquier programa puede abrir la app con la orden de uno de sus oficios, y se haría con lo que la persona le ha permitido a
    // Undaload. Solo valen si los pide ella.
    let de_oficio = undaload_taller::le_toca()
        || undaload_ui::navegador::le_toca()
        || std::env::args_os()
            .nth(1)
            .is_some_and(|a| a == undaload_cuenta::ARGUMENTO);
    if de_oficio && !lo_lanza_ella() {
        std::process::exit(2);
    }
    // Quien carga la libmpv es otro programa (`src/bin/undaload-reproductor.rs`): la app no carga bibliotecas de fuera.
    // Si este arranque es el del proceso que lee archivos, ni ventana ni datos: solo eso.
    if let Some(codigo) = undaload_taller::atender() {
        std::process::exit(codigo);
    }
    if let Some(codigo) = undaload_cuenta::atender() {
        std::process::exit(codigo);
    }
    if let Some(codigo) = undaload_ui::navegador::atender() {
        std::process::exit(codigo);
    }
    // La llaman desde la Terminal o desde otro asistente: habla con la que esté abierta, y acaba.
    if let Some(codigo) = undaload_ui::puerta::atender() {
        std::process::exit(codigo);
    }
    // Antes de mirar nada más de los datos: pueden ser de otra copia de la app.
    if let Some(app) = undaload_ui::de_otra::app() {
        app.run();
        return;
    }
    // Lo mismo si lo han lanzado para cambiar el paquete, vigilar un estreno o calentar una versión nueva.
    undaload_actualizar::atender(
        undaload_ui::runtime::carpeta_de_datos().as_deref(),
        undaload_actualizar::Reabrir::Sistema,
    );
    rune::handoff::stage_warm_macos_if_asked(None);
    if let Some(carpeta) = undaload_actualizar::ensayo_pedido() {
        std::process::exit(i32::from(!undaload_ui::al_dia::ensayar(&carpeta)));
    }
    // La han abierto mientras se cambia por la nueva: se dice, y al acabar se abre esa.
    if undaload_ui::poniendose::toca() {
        undaload_ui::poniendose::app().run();
        return;
    }
    // Antes que nada: si la app ya estaba con el nombre de antes, sus datos son estos.
    if undaload_ui::herencia::traer() {
        match undaload_ui::al_dia::preparar() {
            Arranque::Sigue => {}
            Arranque::Termina => return,
            Arranque::Espera => {
                undaload_ui::poniendose::app().run();
                return;
            }
        }
    }
    undaload_sistema::desarrollo::admitir_vista_rapida();
    undaload_taller::en_otro_proceso();
    undaload_ui::pulsaciones::al_momento();
    undaload_ui::app().run();
}

fn lo_lanza_ella() -> bool {
    std::env::current_exe().is_ok_and(|este| undaload_sistema::ajeno::me_lanza(&este))
}
