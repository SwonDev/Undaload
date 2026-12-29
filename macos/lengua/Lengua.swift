// Pasar a texto lo que se dice y traducir, con lo que trae macOS y sin salir de este Mac. Las dos cosas solo se
// pueden llamar desde Swift.
//
//   undaload-lengua idiomas              # qué hay puesto, en JSON
//   undaload-lengua escuchar IDIOMA      # sonido por la entrada: 16 kHz, un canal, 16 bits
//   undaload-lengua traducir A           # texto por la entrada, UTF-8; A es el idioma al que se pasa
//
// Nunca pide a macOS que baje nada: usa los idiomas que la persona ya tiene. Contesta un JSON por línea. Es un
// programa aparte para que la app siga valiendo en un macOS sin estas funciones, y para poder pararlo en seco.

import AVFoundation
import Foundation
import NaturalLanguage
import Speech
import Translation

struct Fallo: Error, Encodable { let fallo: String }

struct Idiomas: Encodable {
    let oye: [String]
    let traduce: [String]
}

struct Palabra: Encodable {
    let de: Double
    let a: Double
    let texto: String
}

struct Oido: Encodable {
    let hasta: Double
    let palabras: [Palabra]
}

struct Traducido: Encodable {
    let de: String
    let texto: String
}

func contar(_ que: some Encodable) {
    guard let datos = try? JSONEncoder().encode(que) else { return }
    FileHandle.standardOutput.write(datos + Data([10]))
}

/// El sonido que llega por la entrada, segundo a segundo y solo cuando se pide: así quien lo manda espera y no se
/// junta una película entera en memoria.
struct Entrada: AsyncSequence, AsyncIteratorProtocol, Sendable {
    let formato: AVAudioFormat
    func makeAsyncIterator() -> Entrada { self }
    mutating func next() async -> AnalyzerInput? {
        let quiero = Int(formato.sampleRate) * 2
        var datos = Data()
        while datos.count < quiero {
            guard let mas = try? FileHandle.standardInput.read(upToCount: quiero - datos.count), !mas.isEmpty else { break }
            datos.append(mas)
        }
        let muestras = datos.count / 2
        guard muestras > 0,
            let hoja = AVAudioPCMBuffer(pcmFormat: formato, frameCapacity: AVAudioFrameCount(muestras)),
            let canal = hoja.int16ChannelData
        else { return nil }
        hoja.frameLength = AVAudioFrameCount(muestras)
        datos.withUnsafeBytes { UnsafeMutableRawPointer(canal[0]).copyMemory(from: $0.baseAddress!, byteCount: muestras * 2) }
        return AnalyzerInput(buffer: hoja)
    }
}

func idiomas() async {
    let oye = SpeechTranscriber.isAvailable ? await SpeechTranscriber.installedLocales : []
    let traduce = await LanguageAvailability().supportedLanguages
    contar(Idiomas(oye: oye.map(\.identifier).sorted(), traduce: traduce.map(\.minimalIdentifier).sorted()))
}

func escuchar(_ idioma: String) async throws {
    guard SpeechTranscriber.isAvailable,
        let suyo = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: idioma)),
        await SpeechTranscriber.installedLocales.contains(where: { $0.identifier == suyo.identifier })
    else { throw Fallo(fallo: "idioma") }
    let oye = SpeechTranscriber(locale: suyo, transcriptionOptions: [], reportingOptions: [], attributeOptions: [.audioTimeRange])
    guard let formato = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)
    else { throw Fallo(fallo: "formato") }
    let admite = await oye.availableCompatibleAudioFormats
    guard admite.contains(where: { $0.sampleRate == 16_000 && $0.commonFormat == .pcmFormatInt16 }) else {
        throw Fallo(fallo: "formato")
    }
    let analiza = SpeechAnalyzer(modules: [oye])
    async let cuenta: Void = {
        for try await oido in oye.results where oido.isFinal {
            let palabras = oido.text.runs.compactMap { trozo -> Palabra? in
                guard let cuando = trozo.audioTimeRange else { return nil }
                return Palabra(de: cuando.start.seconds, a: cuando.end.seconds, texto: String(oido.text[trozo.range].characters))
            }
            contar(Oido(hasta: oido.range.end.seconds, palabras: palabras))
        }
    }()
    if let fin = try await analiza.analyzeSequence(Entrada(formato: formato)) {
        try await analiza.finalizeAndFinish(through: fin)
    } else {
        await analiza.cancelAndFinishNow()
    }
    try await cuenta
}

func traducir(a: String) async throws {
    guard let datos = try FileHandle.standardInput.read(upToCount: 64 * 1024), let texto = String(data: datos, encoding: .utf8),
        !texto.isEmpty
    else { throw Fallo(fallo: "texto") }
    let mira = NLLanguageRecognizer()
    mira.processString(texto)
    // Una palabra suelta no dice en qué idioma está: quien pregunta sabe el del libro.
    let dicho = CommandLine.arguments.count > 3 ? CommandLine.arguments[3] : nil
    let visto = mira.languageHypotheses(withMaximum: 1).first
    let seguro = texto.count >= 24 && (visto?.value ?? 0) > 0.7
    guard let de = seguro ? visto?.key.rawValue : dicho ?? visto?.key.rawValue else { throw Fallo(fallo: "idioma") }
    let origen = Locale.Language(identifier: de)
    let destino = Locale.Language(identifier: a)
    if origen.languageCode == destino.languageCode, origen.script == nil || destino.script == nil || origen.script == destino.script {
        throw Fallo(fallo: "igual")
    }
    switch await LanguageAvailability().status(from: origen, to: destino) {
    case .installed: break
    case .supported: throw Fallo(fallo: "falta:\(de)")
    default: throw Fallo(fallo: "no:\(de)")
    }
    let sesion = TranslationSession(installedSource: origen, target: destino)
    let sale = try await sesion.translate(texto)
    contar(Traducido(de: de, texto: sale.targetText))
}

@main struct Lengua {
    static func main() async {
        let dicho = CommandLine.arguments
        do {
            switch dicho.count > 1 ? dicho[1] : "" {
            case "idiomas": await idiomas()
            case "escuchar" where dicho.count > 2: try await escuchar(dicho[2])
            case "traducir" where dicho.count > 2: try await traducir(a: dicho[2])
            default: throw Fallo(fallo: "orden")
            }
        } catch let fallo as Fallo {
            contar(fallo)
            exit(1)
        } catch {
            contar(Fallo(fallo: "sistema: \(error.localizedDescription)"))
            exit(1)
        }
    }
}
