// WidgetKit solo se puede llamar desde Swift. Se enlaza dentro de la app (`crates/undaload-ui/build.rs`), que lo usa para decirle a
// macOS que su widget y sus controles tienen algo nuevo que contar.

import WidgetKit

@_cdecl("undaload_renovar_panel")
public func renovarPanel() {
    WidgetCenter.shared.reloadTimelines(ofKind: "es.undaload.descargas")
    if #available(macOS 26.0, *) {
        for control in ["pausa", "tranquilo", "privada"] { ControlCenter.shared.reloadControls(ofKind: "es.undaload.\(control)") }
    }
}
