// La mitad nativa de la extensión de Safari: pasa a la app lo que la persona ha elegido en la página, y nada más.

import SafariServices

final class Safari: NSObject, NSExtensionRequestHandling {
    func beginRequest(with contexto: NSExtensionContext) {
        let pedido = (contexto.inputItems.first as? NSExtensionItem)?.userInfo?[SFExtensionMessageKey] as? [String: Any]
        let enlaces = pedido?["enlaces"] as? [String] ?? []
        // El contexto se usa una sola vez, al acabar.
        nonisolated(unsafe) let contexto = contexto
        Task {
            var vuelta: [String: Any]
            do {
                let r = try await Canal.pedir(Orden(hacer: "proponer", enlaces: enlaces))
                if r.ventana == true { try await Canal.abrir(delante: true) }
                vuelta = ["bien": r.bien, "dice": r.dice]
            } catch let fallo as Fallo {
                vuelta = ["bien": false, "dice": String(localized: fallo.localizedStringResource)]
            } catch {
                vuelta = ["bien": false, "dice": String(localized: Fallo.noContesta.localizedStringResource)]
            }
            let item = NSExtensionItem()
            item.userInfo = [SFExtensionMessageKey: vuelta]
            contexto.completeRequest(returningItems: [item])
        }
    }
}
