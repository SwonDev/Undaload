// Lo último que la app ha dejado escrito de sus descargas. Se lee de un archivo, y no por el canal, para que un
// widget no la abra solo por mirar.

import Foundation

struct Estado: Decodable, Sendable {
    struct Descarga: Decodable, Sendable, Identifiable {
        var id: String
        var titulo: String
        /// De 0 a 1.
        var avance: Double
        /// Segundos que le quedan, si se sabe.
        var faltan: Double?
    }

    /// Lo que sale ese día de las series que se siguen.
    struct Hoy: Decodable, Sendable {
        struct Estreno: Decodable, Sendable, Hashable {
            var titulo: String
            /// «T2 · E5».
            var cual: String
        }

        /// «2026-12-31».
        var dia: String
        var salen: [Estreno]

        /// ¿Sigue siendo ese día?
        func vale(en momento: Date) -> Bool {
            let d = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day], from: momento)
            return dia.split(separator: "-").map { Int($0) } == [d.year, d.month, d.day]
        }
    }

    /// Cuándo se escribió, en segundos Unix.
    var cuando: Double
    /// En el que habla la app: lo lee `Idioma.actual`.
    var idioma: String?
    /// La app seguía abierta al escribirlo.
    var abierta: Bool
    var bajando: Int
    var enPausa: Int
    /// Sin nombre: solo cuántas más hay de las que se nombran.
    var descargas: [Descarga]
    var avance: Double?
    var faltan: Double?
    /// Bytes por segundo.
    var velocidad: UInt64
    var sePuedePausar: Bool
    var sePuedeSeguir: Bool
    // Lo último que se ha añadido puede faltar: al actualizar la app se lee lo que dejó la de antes.
    var tranquilo: Bool?
    var privada: Bool?
    /// Nada si no se sigue ninguna serie.
    var hoy: Hoy?

    /// Mientras algo baja, pasado este rato sin noticias lo escrito ya no vale: la app lo renueva mucho antes. Si no
    /// baja nada, sigue siendo verdad.
    static let caduca: TimeInterval = 12 * 60

    var fecha: Date { Date(timeIntervalSince1970: cuando) }
    var vence: Date { bajando > 0 ? fecha.addingTimeInterval(Self.caduca) : .distantFuture }

    func vale(en momento: Date) -> Bool { abierta && momento < vence }

    static func leer() -> Estado? {
        guard let datos = try? Data(contentsOf: Canal.carpeta.appending(path: "estado.json")) else { return nil }
        let lector = JSONDecoder()
        lector.keyDecodingStrategy = .convertFromSnakeCase
        return try? lector.decode(Estado.self, from: datos)
    }
}
