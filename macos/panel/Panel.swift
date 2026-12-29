// El widget del escritorio y los controles del Centro de control: cuánto falta, pausar, el modo tranquilo y la
// búsqueda privada.
//
// macOS decide cuándo los vuelve a pintar, así que lo que enseñan puede quedarse atrás. Por eso dicen siempre de
// qué hora es lo que se ve, y lo que caduca deja de enseñarse como si fuera de ahora: esa vuelta va ya puesta
// en la línea de tiempo y llega aunque la app se haya caído.

import AppIntents
import SwiftUI
import WidgetKit

@main
struct Panel: WidgetBundle {
    var body: some Widget {
        Descargas()
        if #available(macOS 26.0, *) {
            Pausa()
            Tranquilo()
            Privada()
        }
    }
}

// MARK: - Widget

struct Momento: TimelineEntry {
    enum Que {
        case abierta(Estado)
        /// La app se cerró a esa hora.
        case cerrada(Date?)
        /// Lleva callada desde entonces: solo se sabe cómo iba.
        case callada(Estado)
    }

    let date: Date
    let que: Que
    /// Vale todo el día, siga la app abierta o no.
    let hoy: Estado.Hoy?

    init(_ fecha: Date, _ estado: Estado?) {
        date = fecha
        hoy = estado?.hoy.flatMap { $0.vale(en: fecha) ? $0 : nil }
        que = switch estado {
        case nil: .cerrada(nil)
        case let e? where !e.abierta: .cerrada(e.fecha)
        case let e? where e.vale(en: fecha): .abierta(e)
        case let e?: .callada(e)
        }
    }
}

struct Proveedor: TimelineProvider {
    func placeholder(in _: Context) -> Momento { Momento(.now, .muestra) }

    func getSnapshot(in contexto: Context, completion: @escaping (Momento) -> Void) {
        completion(Momento(.now, contexto.isPreview ? .muestra : Estado.leer()))
    }

    func getTimeline(in _: Context, completion: @escaping (Timeline<Momento>) -> Void) {
        let estado = Estado.leer()
        var momentos = [Momento(.now, estado)]
        if let estado, estado.bajando > 0, estado.vale(en: .now) { momentos.append(Momento(estado.vence, estado)) }
        // Lo de hoy deja de serlo a medianoche, aunque nadie avise.
        if estado?.hoy?.vale(en: .now) == true,
            let manana = Calendar.current.date(byAdding: .day, value: 1, to: Calendar.current.startOfDay(for: .now))
        {
            momentos.append(Momento(manana, estado))
            momentos.sort { $0.date < $1.date }
        }
        completion(Timeline(entries: momentos, policy: .after(.now.addingTimeInterval(Estado.caduca))))
    }
}

struct Descargas: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "es.undaload.descargas", provider: Proveedor()) { Vista(momento: $0) }
            .configurationDisplayName("Descargas")
            .description("Cuánto falta para que acaben las descargas, y pausarlas. El grande dice también qué sale hoy.")
            .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

struct Vista: View {
    let momento: Momento
    @Environment(\.widgetFamily) private var tamano
    @Environment(\.colorScheme) private var tono

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            contenido.frame(maxHeight: .infinity, alignment: .top)
            if tamano == .systemLarge, let hoy = momento.hoy { SaleHoy(hoy: hoy).modifier(Halo()) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .containerBackground(for: .widget) {
            ZStack {
                Tinta.fondo(tono)
                Agua(nivel: nivel).opacity(tono == .dark ? 0.42 : 0.34)
            }
        }
    }

    /// El fondo del mar no se queda seco: sin nada bajando está en calma, y desde ahí sube.
    private var nivel: Double {
        let calma = 0.24
        guard case .abierta(let e) = momento.que, e.bajando > 0 else { return calma }
        return calma + (1 - calma) * (e.avance ?? 0)
    }

    @ViewBuilder private var contenido: some View {
        switch momento.que {
        case .abierta(let e) where e.bajando > 0: bajando(e)
        case .abierta(let e) where e.enPausa > 0:
            Quieto(titulo: dicho("En pausa"), detalle: Palabras.descargas(e.enPausa), fecha: e.fecha) {
                if e.sePuedeSeguir { Boton(accion: SeguirTodo(), dibujo: "play.fill", dice: dicho("Seguir")) }
            }
        // Sin nada en marcha no hay dato que caduque: la hora sobra.
        case .abierta: Quieto(titulo: dicho("Sin descargas en marcha"), detalle: dicho("Púlsalo para buscar algo"), fecha: nil) {}
        case .cerrada(let fecha):
            Quieto(titulo: dicho("Undaload está cerrada"), detalle: dicho("Púlsalo para abrirla"), fecha: fecha, desde: true) {}
        case .callada(let e):
            Quieto(titulo: e.avance.map { dicho("Iba al %@", Palabras.porcentaje($0)) } ?? dicho("Se estaba descargando"), detalle: dicho("Púlsalo para ver cómo va"), fecha: e.fecha) {}
        }
    }

    @ViewBuilder private func bajando(_ e: Estado) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(e.avance.map(Palabras.porcentaje) ?? dicho("Descargando"))
                        .font(.system(size: 30, weight: .light)).monospacedDigit()
                        .contentTransition(.numericText())
                    Text(e.faltan.map { dicho("Faltan %@", Palabras.duracion($0)) } ?? dicho("Sin saber cuánto falta"))
                        .font(.system(size: 12, weight: .medium)).foregroundStyle(.secondary)
                        .lineLimit(1).minimumScaleFactor(0.8)
                }
                .modifier(Halo())
                Spacer(minLength: 4)
                if e.sePuedePausar { Boton(accion: PausarTodo(), dibujo: "pause.fill", dice: dicho("Pausar todas")) }
            }
            .widgetAccentable()
            Spacer(minLength: 4)
            Group {
                switch tamano {
                case .systemLarge: Lista(estado: e, caben: 4)
                case .systemMedium: Lista(estado: e, caben: 2)
                default: resumen(e)
                }
                Hora(fecha: e.fecha, sobreAgua: true)
            }
            .modifier(Halo())
        }
    }

    private func resumen(_ e: Estado) -> some View {
        Text(e.bajando == 1 ? (e.descargas.first?.titulo ?? Palabras.descargas(1)) : Palabras.descargas(e.bajando))
            .font(.system(size: 12)).lineLimit(2)
    }
}

/// Lo que se está descargando, con su nombre si se puede decir.
struct Lista: View {
    let estado: Estado
    let caben: Int

    var body: some View {
        let suyas = estado.descargas.prefix(caben)
        let otras = estado.bajando - suyas.count
        VStack(alignment: .leading, spacing: 3) {
            ForEach(suyas) { d in
                HStack(spacing: 6) {
                    Text(d.titulo).lineLimit(1)
                    Spacer(minLength: 6)
                    Text(Palabras.porcentaje(d.avance)).monospacedDigit()
                }
                .accessibilityElement(children: .combine)
            }
            if otras > 0 {
                Text(suyas.isEmpty ? Palabras.descargas(otras) : dicho("y %d más", otras))
            }
        }
        .font(.system(size: 12))
    }
}

/// Lo que sale hoy de las series que se siguen.
struct SaleHoy: View {
    let hoy: Estado.Hoy
    private static let caben = 3

    var body: some View {
        let suyos = hoy.salen.prefix(Self.caben)
        VStack(alignment: .leading, spacing: 3) {
            if suyos.isEmpty {
                Text(dicho("Hoy no sale nada de lo que sigues"))
            } else {
                Text(dicho("Sale hoy")).font(.system(size: 13, weight: .semibold))
                ForEach(suyos, id: \.self) { e in
                    HStack(spacing: 6) {
                        Text(e.titulo).lineLimit(1)
                        Spacer(minLength: 6)
                        Text(e.cual).monospacedDigit().layoutPriority(1)
                    }
                    .accessibilityElement(children: .combine)
                }
                if hoy.salen.count > suyos.count { Text(dicho("y %d más", hoy.salen.count - suyos.count)) }
            }
        }
        .font(.system(size: 12))
    }
}

struct Quieto<Accion: View>: View {
    let titulo: String
    let detalle: String?
    let fecha: Date?
    var desde = false
    @ViewBuilder let accion: Accion

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .top) {
                Text(titulo).font(.system(size: 17, weight: .semibold)).lineLimit(2)
                Spacer(minLength: 4)
                accion
            }
            if let detalle { Text(detalle).font(.system(size: 12)).foregroundStyle(.secondary) }
            Spacer(minLength: 0)
            if let fecha { Hora(fecha: fecha, desde: desde, sobreAgua: true).modifier(Halo()) }
        }
    }
}

/// De cuándo es lo que se ve: la hora si es de hoy, y el día si no.
struct Hora: View {
    let fecha: Date
    /// Lleva así desde entonces, en vez de haberse visto entonces.
    var desde = false
    var sobreAgua = false

    var body: some View {
        let hoy = Calendar.current.isDateInToday(fecha)
        let como: Date.FormatStyle = hoy ? .dateTime.hour().minute() : .dateTime.day().month().hour().minute()
        let hora = fecha.formatted(como.locale(Idioma.region))
        // «A la 1:05», pero «A las 2:05».
        let una = fecha.formatted(.dateTime.hour(.defaultDigits(amPM: .omitted))) == "1"
        let frase = switch (desde, hoy, una) {
        case (true, true, true): "Desde la %@"
        case (true, true, false): "Desde las %@"
        case (true, false, _): "Desde el %@"
        case (false, true, true): "A la %@"
        case (false, true, false): "A las %@"
        case (false, false, _): "El %@"
        }
        Text(dicho(frase, hora))
            .font(.system(size: 11)).foregroundStyle(sobreAgua ? .primary : .secondary).monospacedDigit()
    }
}

/// Lo que se lee encima del agua lleva detrás el color de la página: los puntos no se meten entre las letras.
struct Halo: ViewModifier {
    @Environment(\.colorScheme) private var tono

    func body(content: Content) -> some View {
        let fondo = Tinta.fondo(tono)
        content.shadow(color: fondo, radius: 1.5).shadow(color: fondo, radius: 2).shadow(color: fondo, radius: 3)
    }
}

struct Boton<Accion: AppIntent>: View {
    let accion: Accion
    let dibujo: String
    let dice: String

    var body: some View {
        Button(intent: accion) {
            Image(systemName: dibujo).font(.system(size: 12, weight: .semibold)).frame(width: 28, height: 28)
        }
        .buttonStyle(.plain)
        .background(.fill.secondary, in: Circle())
        .accessibilityLabel(dice)
    }
}

/// La marea de la app, quieta: puntos en malla exacta (Bayer 8×8) que llenan hasta donde se lleva bajado.
struct Agua: View {
    let nivel: Double
    @Environment(\.colorScheme) private var tono
    private static let celda = 3.5
    private static let bayer: [Double] = (0..<64).map { i in
        var (x, y, v) = (i % 8, i / 8, 0)
        for _ in 0..<3 {
            v = v << 2 | ((x ^ y) & 1) << 1 | (y & 1)
            (x, y) = (x >> 1, y >> 1)
        }
        return (Double(v) + 0.5) / 64
    }

    var body: some View {
        Canvas { lienzo, mide in
            let tintas = Tinta.marea(tono)
            let (columnas, filas) = (Int(mide.width / Self.celda) + 1, Int(mide.height / Self.celda) + 1)
            var puntos = [Path](repeating: Path(), count: tintas.count)
            for f in 0..<filas {
                for c in 0..<columnas {
                    let (x, y) = ((Double(c) + 0.5) * Self.celda, (Double(f) + 0.5) * Self.celda)
                    let hondo = y - mide.height * (1 - nivel)
                    // Tres olas, una detrás de otra: cada cresta se marca y se apaga hacia abajo.
                    var llena = 0.0
                    for ola in 0..<3 {
                        let n = Double(ola)
                        let cresta = sin(x / (38 - n * 7) + n * 2.1) * (9 - n * 1.5) + sin(x / (17 - n * 2) + n) * 3.5
                        let bajo = hondo - cresta - n * mide.height * nivel * 0.3
                        if bajo > 0 { llena = max(llena, 0.2 + n * 0.08 + 0.7 * exp(-bajo / 7)) }
                    }
                    let lleno = llena - Self.bayer[(f % 8) * 8 + c % 8]
                    guard lleno > 0 else { continue }
                    let radio = min(Self.celda * 0.46, 0.5 + lleno * 1.7)
                    // Una tinta pasa a la siguiente punto a punto, sin raya.
                    let paso = Self.bayer[((c + 3) % 8) * 8 + (f + 5) % 8] - 0.5
                    let sitio = x / mide.width * Double(tintas.count) + paso
                    let tinta = max(0, min(tintas.count - 1, Int(sitio.rounded(.down))))
                    puntos[tinta].addEllipse(in: CGRect(x: x - radio, y: y - radio, width: radio * 2, height: radio * 2))
                }
            }
            for (camino, tinta) in zip(puntos, tintas) { lienzo.fill(camino, with: .color(tinta)) }
        }
        .accessibilityHidden(true)
    }
}

enum Tinta {
    /// La página de «Marea» y sus cuatro aguas (`temas.rs`).
    static func fondo(_ tono: ColorScheme) -> Color { tono == .dark ? hex(0x070B0D) : hex(0xFAFCFB) }
    static func marea(_ tono: ColorScheme) -> [Color] {
        (tono == .dark ? [0xFF8F8A, 0xB38CF2, 0x58A6F5, 0x4FE0CF] : [0xE85D5A, 0x8A5CD6, 0x2B7FD9, 0x0B9A92]).map(hex)
    }

    private static func hex(_ v: UInt32) -> Color {
        Color(.sRGB, red: Double(v >> 16 & 255) / 255, green: Double(v >> 8 & 255) / 255, blue: Double(v & 255) / 255)
    }
}

enum Palabras {
    static func descargas(_ n: Int) -> String { n == 1 ? dicho("1 descarga") : dicho("%d descargas", n) }

    static func porcentaje(_ parte: Double) -> String { dicho("%d %%", Int(parte * 100)) }

    /// Como en la app: «40 s», «12 min», «3 h 05 min», «2 d».
    static func duracion(_ segundos: Double) -> String {
        let s = Int(max(0, segundos))
        return switch s {
        case ..<60: dicho("%d s", s)
        case ..<3_600: dicho("%d min", s / 60)
        case ..<86_400: dicho("%d h %02d min", s / 3_600, s % 3_600 / 60)
        default: dicho("%d d", s / 86_400)
        }
    }
}

extension Estado {
    /// Lo que se ve en la galería, antes de ponerlo.
    static var muestra: Estado {
        Estado(
            cuando: Date.now.timeIntervalSince1970, abierta: true, bajando: 2, enPausa: 0,
            descargas: [
                Descarga(id: "1", titulo: "Sintel", avance: 0.81, faltan: 240),
                Descarga(id: "2", titulo: dicho("Viaje a la Luna"), avance: 0.43, faltan: 720),
            ],
            avance: 0.62, faltan: 720, velocidad: 12_400_000, sePuedePausar: true, sePuedeSeguir: false,
            hoy: Hoy(dia: Date.now.formatted(.iso8601.year().month().day()), salen: [Hoy.Estreno(titulo: "Caminandes", cual: "T1 · E3")]))
    }
}

// MARK: - Centro de control

@available(macOS 26.0, *)
struct Pausa: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "es.undaload.pausa", provider: Valor()) { valor in
            ControlWidgetToggle(isOn: valor.bajando, action: Bajar()) {
                Text("Descargas")
            } valueLabel: { _ in
                Label(valor.dice, systemImage: valor.bajando ? "arrow.down.circle.fill" : "pause.circle")
            }
            .disabled(!valor.sePuede)
        }
        .displayName("Descargas de Undaload")
        .description("Cuánto falta, y pausar o seguir.")
    }

    struct Valor: ControlValueProvider {
        struct Dato: Sendable {
            var bajando: Bool
            var sePuede: Bool
            var dice: String
        }

        var previewValue: Dato { Dato(bajando: true, sePuede: true, dice: dicho("Faltan %@", Palabras.duracion(720))) }

        func currentValue() async throws -> Dato {
            guard let e = Estado.leer(), e.abierta else { return Dato(bajando: false, sePuede: false, dice: dicho("Cerrada")) }
            let hora = e.fecha.formatted(.dateTime.hour().minute().locale(Idioma.region))
            guard e.vale(en: .now) else { return Dato(bajando: false, sePuede: false, dice: dicho("Sin noticias desde las %@", hora)) }
            // Un control no se repinta solo: la hora va siempre con el dato.
            if e.bajando > 0 {
                let faltan = e.faltan.map { dicho("Faltan %@", Palabras.duracion($0)) } ?? dicho("%d en marcha", e.bajando)
                return Dato(bajando: true, sePuede: e.sePuedePausar, dice: dicho("%1$@, a las %2$@", faltan, hora))
            }
            if e.enPausa > 0 { return Dato(bajando: false, sePuede: e.sePuedeSeguir, dice: dicho("En pausa, a las %@", hora)) }
            return Dato(bajando: false, sePuede: false, dice: dicho("Sin descargas en marcha"))
        }
    }
}

@available(macOS 26.0, *)
struct Bajar: SetValueIntent {
    static let title: LocalizedStringResource = "Descargar o pausar"
    static let isDiscoverable = false

    @Parameter(title: "Descargando") var value: Bool

    func perform() async throws -> some IntentResult {
        _ = try await hacer(Orden(hacer: value ? "seguir" : "pausar"))
        return .result()
    }
}

/// Algo de la app que se enciende y se apaga desde fuera.
@available(macOS 26.0, *)
struct Puesto: ControlValueProvider {
    struct Dato: Sendable {
        var puesto: Bool
        var sePuede: Bool
        /// Por qué no se puede.
        var pega: String?

        func dice(_ puesto: Bool) -> String { pega ?? (puesto ? dicho("Encendido") : dicho("Apagado")) }
    }

    let cual: @Sendable (Estado) -> Bool?
    var previewValue: Dato { Dato(puesto: true, sePuede: true) }

    func currentValue() async throws -> Dato {
        guard let e = Estado.leer(), e.abierta, let puesto = cual(e) else {
            return Dato(puesto: false, sePuede: false, pega: dicho("Cerrada"))
        }
        return Dato(puesto: puesto, sePuede: true)
    }
}

@available(macOS 26.0, *)
struct Tranquilo: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "es.undaload.tranquilo", provider: Puesto { $0.tranquilo }) { valor in
            ControlWidgetToggle(isOn: valor.puesto, action: PonerTranquilo()) {
                Text("Modo tranquilo")
            } valueLabel: { puesto in
                Label(valor.dice(puesto), systemImage: puesto ? "moon.fill" : "moon")
            }
            .disabled(!valor.sePuede)
        }
        .displayName("Modo tranquilo de Undaload")
        .description("Las descargas ceden el paso a lo demás.")
    }
}

@available(macOS 26.0, *)
struct Privada: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "es.undaload.privada", provider: Puesto { $0.privada }) { valor in
            ControlWidgetToggle(isOn: valor.puesto, action: PonerPrivada()) {
                Text("Búsqueda privada")
            } valueLabel: { puesto in
                Label(valor.dice(puesto), systemImage: puesto ? "eye.slash.fill" : "eye")
            }
            .disabled(!valor.sePuede)
        }
        .displayName("Búsqueda privada de Undaload")
        .description("Busca por Tor y no guarda lo que buscas.")
    }
}

@available(macOS 26.0, *)
struct PonerTranquilo: SetValueIntent {
    static let title: LocalizedStringResource = "Modo tranquilo"
    static let isDiscoverable = false

    @Parameter(title: "Encendido") var value: Bool

    func perform() async throws -> some IntentResult {
        _ = try await hacer(Orden(hacer: "tranquilo", puesto: value))
        return .result()
    }
}

@available(macOS 26.0, *)
struct PonerPrivada: SetValueIntent {
    static let title: LocalizedStringResource = "Búsqueda privada"
    static let isDiscoverable = false

    @Parameter(title: "Encendido") var value: Bool

    func perform() async throws -> some IntentResult {
        _ = try await hacer(Orden(hacer: "privada", puesto: value))
        return .result()
    }
}
