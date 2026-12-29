// El canal con la app: una línea de JSON de ida y otra de vuelta, por 127.0.0.1.
//
// La caja de arena no deja abrir el socket de otro programa, aunque se le dé permiso sobre su archivo, y un
// grupo de apps pide un equipo de Apple que la versión pública no tiene. Lo que sí deja es leer la carpeta que
// se le nombra en sus permisos: ahí está el puerto y la clave, que cambian cada vez que se abre la app. La app
// comprueba además que quien llama es una pieza suya (`undaload-ui/src/fuera/quien.rs`).

import AppKit
import Foundation

enum Fallo: Error, CustomLocalizedStringResourceConvertible {
    case cerrada
    case noContesta
    case dice(String)

    var localizedStringResource: LocalizedStringResource {
        switch self {
        case .cerrada: "Undaload no se ha podido abrir."
        case .noContesta: "Undaload no contesta. Prueba otra vez en un momento."
        case .dice(let frase): "\(frase)"
        }
    }
}

/// Lo que se le puede pedir a la app. Qué puede pedir cada pieza lo decide ella.
struct Orden: Encodable, Sendable {
    var hacer: String
    var texto: String?
    var enlaces: [String]?
    var ids: [Int64]?
    /// La persona ya ha dicho que sí a lo que la app preguntó.
    var confirmado: Bool?
    /// Cómo ha de quedar lo que se enciende y se apaga.
    var puesto: Bool?
}

struct Respuesta: Decodable, Sendable {
    struct Elemento: Decodable, Sendable {
        var id: Int64
        var titulo: String
        var detalle: String
        /// El archivo de su portada, dentro de la carpeta compartida.
        var portada: String?
    }

    var bien: Bool
    /// Qué ha pasado, dicho para la persona.
    var dice: String
    /// Antes de hacerlo hay que preguntar esto.
    var pregunta: String?
    /// Lo que queda por hacer se ve en la ventana de la app.
    var ventana: Bool?
    var elementos: [Elemento]?
}

enum Canal {
    private struct Direccion: Decodable {
        var puerto: UInt16
        var clave: String
    }

    private struct Peticion: Encodable {
        var clave: String
        var orden: Orden
    }

    private static let espera: Int = 20
    private static let maximo = 1 << 20

    /// La carpeta de la persona, no la de la caja de arena.
    static var carpeta: URL {
        let casa = getpwuid(getuid()).flatMap { String(validatingCString: $0.pointee.pw_dir) } ?? NSHomeDirectory()
        return URL(filePath: casa).appending(path: "Library/Application Support/Undaload/fuera", directoryHint: .isDirectory)
    }

    /// Lo pide y, si hace falta y se puede, abre antes la app sin ponerla delante.
    static func pedir(_ orden: Orden, abriendo: Bool = true) async throws -> Respuesta {
        do {
            return try await una(orden)
        } catch Fallo.cerrada where abriendo {
            try await abrir(delante: false)
            let limite = ContinuousClock.now + .seconds(espera)
            while ContinuousClock.now < limite {
                try await Task.sleep(for: .milliseconds(300))
                do { return try await una(orden) } catch Fallo.cerrada { continue }
            }
            throw Fallo.cerrada
        }
    }

    /// Abre la app que contiene esta pieza.
    static func abrir(delante: Bool) async throws {
        var paquete = Bundle.main.bundleURL
        while paquete.pathExtension != "app" {
            let encima = paquete.deletingLastPathComponent()
            guard encima.path != paquete.path else { throw Fallo.cerrada }
            paquete = encima
        }
        let como = NSWorkspace.OpenConfiguration()
        como.activates = delante
        como.addsToRecentItems = false
        do {
            _ = try await NSWorkspace.shared.openApplication(at: paquete, configuration: como)
        } catch {
            throw Fallo.cerrada
        }
    }

    private static func una(_ orden: Orden) async throws -> Respuesta {
        try await withCheckedThrowingContinuation { luego in
            // Bloquea: fuera de los hilos de Swift, que son pocos.
            DispatchQueue.global(qos: .userInitiated).async {
                luego.resume(with: Result { try hablar(orden) })
            }
        }
    }

    private static func hablar(_ orden: Orden) throws -> Respuesta {
        guard let datos = try? Data(contentsOf: carpeta.appending(path: "canal.json")),
            let donde = try? JSONDecoder().decode(Direccion.self, from: datos)
        else { throw Fallo.cerrada }
        let s = socket(AF_INET, SOCK_STREAM, 0)
        guard s >= 0 else { throw Fallo.noContesta }
        defer { close(s) }
        var plazo = timeval(tv_sec: espera, tv_usec: 0)
        let mide = socklen_t(MemoryLayout<timeval>.size)
        setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &plazo, mide)
        setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &plazo, mide)
        var si: Int32 = 1
        setsockopt(s, SOL_SOCKET, SO_NOSIGPIPE, &si, socklen_t(MemoryLayout<Int32>.size))
        var a = sockaddr_in()
        a.sin_family = sa_family_t(AF_INET)
        a.sin_port = donde.puerto.bigEndian
        a.sin_addr.s_addr = inet_addr("127.0.0.1")
        let unido = withUnsafePointer(to: &a) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                connect(s, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard unido == 0 else { throw Fallo.cerrada }
        var linea = try JSONEncoder().encode(Peticion(clave: donde.clave, orden: orden))
        linea.append(0x0A)
        var enviado = 0
        while enviado < linea.count {
            let n = linea.withUnsafeBytes { send(s, $0.baseAddress! + enviado, linea.count - enviado, 0) }
            guard n > 0 else { throw Fallo.noContesta }
            enviado += n
        }
        var vuelta = Data()
        var trozo = [UInt8](repeating: 0, count: 16_384)
        while vuelta.last != 0x0A {
            let n = recv(s, &trozo, trozo.count, 0)
            guard n > 0, vuelta.count + n <= maximo else { throw Fallo.noContesta }
            vuelta.append(contentsOf: trozo[..<n])
        }
        guard let respuesta = try? JSONDecoder().decode(Respuesta.self, from: vuelta) else { throw Fallo.noContesta }
        return respuesta
    }
}
