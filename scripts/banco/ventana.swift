// Una ventana como las de Ajustes del Sistema (barra lateral y formulario de SwiftUI) para probar el manejo de otras apps con el
// programa de verdad. Es transparente del todo, no recibe el ratón y nunca se pone delante. Apunta en un archivo lo que le pasa.
//   ventana <apuntes> [clave]     con «clave» lleva además un campo de contraseña
// La usa undaload-ui/src/agente/cua.rs. Se cierra sola a los cuatro minutos.
import SwiftUI
import AppKit
let salida = CommandLine.arguments[1]
FileManager.default.createFile(atPath: salida, contents: nil)
let f = FileHandle(forWritingAtPath: salida)!
func di(_ s: String) { f.write((String(format: "%.4f ", Date().timeIntervalSince1970) + s + "\n").data(using: .utf8)!) }
struct Vista: View {
  @State var panel: String? = "Sonido"; @State var a = true; @State var b = false; @State var vol = 0.5; @State var sal = "Altavoces"; @State var nombre = "Mac"
  let clave = CommandLine.arguments.contains("clave"); @State var c = "abc"
  var body: some View {
    NavigationSplitView {
      List(["Wi-Fi", "Bluetooth", "Sonido", "Pantallas", "Teclado"], id: \.self, selection: $panel) { Label($0, systemImage: "gear") }.listStyle(.sidebar)
    } detail: {
      Form {
        Section("Efectos de sonido") {
          Toggle("Reproducir efectos de sonido", isOn: $a).onChange(of: a) { _, v in di("efectos \(v)") }
          Toggle(isOn: $b) { Text("Sonido al arrancar"); Text("Suena al encender el Mac") }.onChange(of: b) { _, v in di("arranque \(v)") }
          LabeledContent("Volumen") { Slider(value: $vol).labelsHidden() }.onChange(of: vol) { _, v in di("volumen \(v)") }
          Picker("Salida", selection: $sal) { ForEach(["Altavoces", "Auriculares"], id: \.self) { Text($0) } }.onChange(of: sal) { _, v in di("salida \(v)") }
          TextField("Nombre", text: $nombre).onChange(of: nombre) { _, v in di("nombre \(v.count)") }
          if clave { SecureField("Contraseña", text: $c) }
        }
        Section("Dispositivos") {
          LabeledContent("Teclado de Ana") { Button("Conectar") { di("conectar teclado") } }
          LabeledContent("Ratón de Ana") { Button("Conectar") { di("conectar ratón") } }
        }
        Section("Muchos") { ForEach(1..<40) { i in Toggle("Opción \(i)", isOn: .constant(i % 2 == 0)) } }
      }.formStyle(.grouped).navigationTitle(panel ?? "")
    }.onChange(of: panel) { _, v in di("panel \(v ?? "")") }
  }
}
class D: NSObject, NSApplicationDelegate {
  var v: NSWindow!
  func applicationDidBecomeActive(_ n: Notification) { di("ACTIVA") }
  func applicationDidFinishLaunching(_ n: Notification) {
    v = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 720, height: 620), styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
    v.isReleasedWhenClosed = false; v.alphaValue = 0; v.ignoresMouseEvents = true
    v.contentViewController = NSHostingController(rootView: Vista()); v.title = "Sonido"; v.setContentSize(NSSize(width: 720, height: 620)); v.orderBack(nil)
    di("lista \(getpid()) \(v.windowNumber)")
  }
}
let d = D(); NSApplication.shared.setActivationPolicy(.accessory); NSApp.delegate = d
DispatchQueue.main.asyncAfter(deadline: .now() + 240) { exit(0) }
NSApp.run()
