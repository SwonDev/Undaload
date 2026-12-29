// Las acciones de Undaload en la app Atajos, en Siri y en Spotlight. Ninguna decide nada: se lo piden a la app.

import AppIntents
import ExtensionFoundation

@main
struct Atajos: AppIntentsExtension {}

struct Buscar: AppIntent {
    static let title: LocalizedStringResource = "Buscar en Undaload"
    static let description: IntentDescription? = IntentDescription("Abre Undaload y busca lo que digas en todas sus fuentes.")

    @Parameter(title: "Qué", description: "Un título, una persona o un programa.", requestValueDialog: "¿Qué busco?")
    var que: String

    static var parameterSummary: some ParameterSummary { Summary("Buscar \(\.$que) en Undaload") }

    func perform() async throws -> some IntentResult {
        _ = try await hacer(Orden(hacer: "buscar", texto: que))
        return .result()
    }
}

struct AnadirEnlace: AppIntent {
    static let title: LocalizedStringResource = "Añadir un enlace"
    static let description: IntentDescription? = IntentDescription(
        "Descarga con Undaload un magnet, un eD2k, un .torrent o la dirección de un vídeo o de un archivo.")

    @Parameter(title: "Enlace", requestValueDialog: "¿Qué enlace?")
    var enlace: String

    static var parameterSummary: some ParameterSummary { Summary("Descargar \(\.$enlace) con Undaload") }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        .result(dialog: "\(try await hacer(Orden(hacer: "anadir", enlaces: [enlace])).dice)")
    }
}

struct QueSeBaja: AppIntent {
    static let title: LocalizedStringResource = "Qué se está descargando"
    static let description: IntentDescription? = IntentDescription("Dice qué está descargando Undaload y cuánto le queda.")

    func perform() async throws -> some IntentResult & ReturnsValue<String> & ProvidesDialog {
        let dice = try await hacer(Orden(hacer: "que_se_baja")).dice
        return .result(value: dice, dialog: "\(dice)")
    }
}

struct AbrirDeLaBiblioteca: AppIntent {
    static let title: LocalizedStringResource = "Abrir de la Biblioteca"
    static let description: IntentDescription? = IntentDescription("Abre en Undaload algo que ya tienes, por donde lo dejaste.")

    @Parameter(title: "Qué", requestValueDialog: "¿Qué abro?")
    var que: DeLaBiblioteca

    static var parameterSummary: some ParameterSummary { Summary("Abrir \(\.$que)") }

    func perform() async throws -> some IntentResult {
        _ = try await hacer(Orden(hacer: "abrir", ids: [que.id].compactMap(Int64.init)))
        return .result()
    }
}

struct EstaNoche: AppIntent {
    static let title: LocalizedStringResource = "Dejarlo para esta noche"
    static let description: IntentDescription? = IntentDescription("Elige la mejor copia que llegue a tiempo y empieza a descargarla.")

    @Parameter(title: "Qué", requestValueDialog: "¿Qué quieres ver esta noche?")
    var que: String

    static var parameterSummary: some ParameterSummary { Summary("Dejar \(\.$que) para esta noche") }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        .result(dialog: "\(try await hacer(Orden(hacer: "esta_noche", texto: que)).dice)")
    }
}

/// Algo que ya se tiene. Lo de adultos y lo de la búsqueda privada no llega: la app no lo da.
struct DeLaBiblioteca: AppEntity {
    static let defaultQuery = EnLaBiblioteca()
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "De la Biblioteca"

    var id: String
    @Property(title: "Título") var titulo: String
    var detalle: String
    var portada: String?

    init(_ e: Respuesta.Elemento) {
        id = String(e.id)
        detalle = e.detalle
        portada = e.portada
        titulo = e.titulo
    }

    var displayRepresentation: DisplayRepresentation {
        let imagen = portada
            .flatMap { try? Data(contentsOf: Canal.carpeta.appending(path: "portadas/\($0)")) }
            .map { DisplayRepresentation.Image(data: $0) }
        return DisplayRepresentation(title: "\(titulo)", subtitle: "\(detalle)", image: imagen)
    }
}

struct EnLaBiblioteca: EntityStringQuery {
    func entities(for ids: [String]) async throws -> [DeLaBiblioteca] { try await pedir(Orden(hacer: "elementos", ids: ids.compactMap(Int64.init))) }
    func entities(matching texto: String) async throws -> [DeLaBiblioteca] { try await pedir(Orden(hacer: "elementos", texto: texto)) }
    func suggestedEntities() async throws -> [DeLaBiblioteca] { try await pedir(Orden(hacer: "elementos")) }

    private func pedir(_ orden: Orden) async throws -> [DeLaBiblioteca] {
        (try await Canal.pedir(orden).elementos ?? []).map(DeLaBiblioteca.init)
    }
}
