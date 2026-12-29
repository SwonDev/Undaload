// Pausar y seguir, que se piden desde Atajos, desde el widget y desde el Centro de control.

import AppIntents

/// Hace lo que se pide; si la app quiere confirmarlo antes, lo pregunta macOS. Sin un sí no se hace nada.
extension AppIntent {
    func hacer(_ orden: Orden) async throws -> Respuesta {
        var orden = orden
        var vuelta = try await Canal.pedir(orden)
        if let pregunta = vuelta.pregunta {
            if #available(macOS 15.0, *) {
                try await requestConfirmation(actionName: .continue, dialog: "\(pregunta)")
            } else {
                try await requestConfirmation(result: .result(dialog: "\(pregunta)"), confirmationActionName: .continue)
            }
            orden.confirmado = true
            vuelta = try await Canal.pedir(orden)
        }
        guard vuelta.bien else { throw Fallo.dice(vuelta.dice) }
        if vuelta.ventana == true { try await Canal.abrir(delante: true) }
        return vuelta
    }
}

struct PausarTodo: AppIntent {
    static let title: LocalizedStringResource = "Pausar las descargas"
    static let description: IntentDescription? = IntentDescription("Pausa todas las descargas de Undaload.")
    #if PANEL
    // Las de Atajos ya son las suyas: aquí saldrían dos veces.
    static let isDiscoverable = false
    #endif

    func perform() async throws -> some IntentResult & ProvidesDialog {
        .result(dialog: "\(try await hacer(Orden(hacer: "pausar")).dice)")
    }
}

struct SeguirTodo: AppIntent {
    static let title: LocalizedStringResource = "Seguir con las descargas"
    static let description: IntentDescription? = IntentDescription("Continúa lo que se dejó en pausa en Undaload.")
    #if PANEL
    // Las de Atajos ya son las suyas: aquí saldrían dos veces.
    static let isDiscoverable = false
    #endif

    func perform() async throws -> some IntentResult & ProvidesDialog {
        .result(dialog: "\(try await hacer(Orden(hacer: "seguir")).dice)")
    }
}
