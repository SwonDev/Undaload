// Ejecuta una orden y vigila que ni ella ni lo que lance molesten a quien usa este Mac.
//
//     swiftc -O scripts/vigilar_pruebas.swift -o vigilar && ./vigilar cargo test --workspace
//     ./vigilar --mirar PID…
//
// Falla (código 3) si algún proceso escucha fuera de este Mac, sale en el Dock, usa el sonido o deja
// algo en la Papelera, en Descargas o en la carpeta temporal, también un disco montado. La orden corre con una carpeta personal de mentira: lo que
// escriba en `~/Downloads` o en `~/Library/Application Support/Undaload` se queda allí y se ve.
//
// Mira los procesos veinte veces por segundo: algo más breve se le puede escapar.

import AppKit
import CoreAudio
import Darwin

// MARK: - Procesos

struct Proceso: Hashable {
  let pid: pid_t
  let nacio: UInt64
}

func datos(_ pid: pid_t) -> proc_bsdinfo? {
  var info = proc_bsdinfo()
  let tamano = Int32(MemoryLayout<proc_bsdinfo>.size)
  return proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, tamano) == tamano ? info : nil
}

func ruta(_ pid: pid_t) -> String {
  var letras = [CChar](repeating: 0, count: 4096)
  return proc_pidpath(pid, &letras, UInt32(letras.count)) > 0 ? String(cString: letras) : "\(pid)"
}

func todos() -> [pid_t] {
  var pids = [pid_t](repeating: 0, count: 16384)
  let bytes = proc_listpids(UInt32(PROC_ALL_PIDS), 0, &pids, Int32(pids.count * MemoryLayout<pid_t>.size))
  return Array(pids.prefix(Int(bytes) / MemoryLayout<pid_t>.size)).filter { $0 > 0 }
}

// MARK: - Lo que no se puede hacer

/// Puertos abiertos a otros equipos: TCP a la escucha y UDP sin destino fijo.
func escuchasDeAhora(_ pid: pid_t) -> [String] {
  let paso = MemoryLayout<proc_fdinfo>.stride
  let bytes = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, nil, 0)
  guard bytes > 0 else { return [] }
  var fds = [proc_fdinfo](repeating: proc_fdinfo(), count: Int(bytes) / paso + 16)
  let leidos = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, &fds, Int32(fds.count * paso))
  guard leidos > 0 else { return [] }
  return fds.prefix(Int(leidos) / paso).compactMap { fd in
    guard fd.proc_fdtype == UInt32(PROX_FDTYPE_SOCKET) else { return nil }
    var s = socket_fdinfo()
    let tamano = Int32(MemoryLayout<socket_fdinfo>.size)
    guard proc_pidfdinfo(pid, fd.proc_fd, PROC_PIDFDSOCKETINFO, &s, tamano) == tamano else { return nil }
    let ini: in_sockinfo
    let clase: String
    switch Int(s.psi.soi_kind) {
    case SOCKINFO_TCP:
      guard s.psi.soi_proto.pri_tcp.tcpsi_state == Int32(TSI_S_LISTEN) else { return nil }
      ini = s.psi.soi_proto.pri_tcp.tcpsi_ini
      clase = "TCP"
    case SOCKINFO_IN:
      ini = s.psi.soi_proto.pri_in
      guard s.psi.soi_protocol == IPPROTO_UDP, ini.insi_lport != 0, ini.insi_fport == 0 else { return nil }
      clase = "UDP"
    default: return nil
    }
    let puerto = UInt16(truncatingIfNeeded: ini.insi_lport).byteSwapped
    var letras = [CChar](repeating: 0, count: Int(INET6_ADDRSTRLEN))
    if ini.insi_vflag & UInt8(INI_IPV6) != 0 {
      var ip = ini.insi_laddr.ina_6
      inet_ntop(AF_INET6, &ip, &letras, socklen_t(letras.count))
    } else {
      var ip = ini.insi_laddr.ina_46.i46a_addr4
      inet_ntop(AF_INET, &ip, &letras, socklen_t(letras.count))
    }
    let direccion = String(cString: letras)
    if direccion.hasPrefix("127.") || direccion == "::1" || direccion.hasPrefix("::ffff:127.") { return nil }
    // El grupo de LocalSend: las pruebas de casa solo lo oyen en `lo0` (`Red::propia`), y ahí no llega nadie.
    if direccion == "224.0.0.167" { return nil }
    return "abre \(clase) en \(direccion):\(puerto)"
  }
}

/// Las que siguen ahí al volver a mirar. Al cerrar un canal que solo hablaba con este Mac, macOS le quita antes la
/// dirección que el puerto, y durante un instante parece abierto a cualquiera.
func escuchas(_ pid: pid_t) -> [String] {
  let hay = escuchasDeAhora(pid)
  guard !hay.isEmpty else { return [] }
  usleep(2_000)
  let siguen = Set(escuchasDeAhora(pid))
  return hay.filter(siguen.contains)
}

/// Procesos que están usando el altavoz.
func sonando() -> Set<pid_t> {
  var que = AudioObjectPropertyAddress(
    mSelector: kAudioHardwarePropertyProcessObjectList, mScope: kAudioObjectPropertyScopeGlobal,
    mElement: kAudioObjectPropertyElementMain)
  let sistema = AudioObjectID(kAudioObjectSystemObject)
  var bytes: UInt32 = 0
  guard AudioObjectGetPropertyDataSize(sistema, &que, 0, nil, &bytes) == noErr else { return [] }
  var objetos = [AudioObjectID](repeating: 0, count: Int(bytes) / MemoryLayout<AudioObjectID>.size)
  guard AudioObjectGetPropertyData(sistema, &que, 0, nil, &bytes, &objetos) == noErr else { return [] }
  func numero(_ objeto: AudioObjectID, _ cual: AudioObjectPropertySelector) -> Int32 {
    var que = AudioObjectPropertyAddress(
      mSelector: cual, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var valor: Int32 = 0
    var tamano = UInt32(MemoryLayout<Int32>.size)
    return AudioObjectGetPropertyData(objeto, &que, 0, nil, &tamano, &valor) == noErr ? valor : 0
  }
  return Set(
    objetos.filter { numero($0, kAudioProcessPropertyIsRunningOutput) != 0 }
      .map { numero($0, kAudioProcessPropertyPID) })
}

/// Lo que hay en una carpeta, por inodo; `nil` si no se deja mirar.
func contenido(_ carpeta: URL) -> [UInt64: String]? {
  guard let nombres = try? FileManager.default.contentsOfDirectory(atPath: carpeta.path) else { return nil }
  var hay = [UInt64: String]()
  for nombre in nombres where nombre != ".DS_Store" {
    var s = stat()
    if lstat(carpeta.appendingPathComponent(nombre).path, &s) == 0 { hay[s.st_ino] = nombre }
  }
  return hay
}

/// Los números enteros que hay en un nombre: las pruebas ponen el de su proceso en lo que crean.
func numeros(_ nombre: String) -> Set<pid_t> {
  Set(nombre.split { !$0.isASCII || !$0.isNumber }.compactMap { pid_t($0) })
}

func vive(_ pid: pid_t) -> Bool { kill(pid, 0) == 0 || errno == EPERM }

/// Las imágenes de disco que siguen abiertas.
func imagenes() -> [String] {
  let orden = Process()
  orden.executableURL = URL(fileURLWithPath: "/usr/bin/hdiutil")
  orden.arguments = ["info"]
  let salida = Pipe()
  orden.standardOutput = salida
  orden.standardError = FileHandle.nullDevice
  guard (try? orden.run()) != nil else { return [] }
  let dicho = String(decoding: salida.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
  orden.waitUntilExit()
  return dicho.split(separator: "\n").filter { $0.hasPrefix("image-path") }
    .compactMap { $0.split(separator: ":", maxSplits: 1).last.map { $0.trimmingCharacters(in: .whitespaces) } }
}

/// Lo que ha dejado sin recoger alguno de `pids`: archivos en las temporales y discos montados. Puede haber otras
/// tandas a la vez: lo suyo no cuenta, salvo la carpeta de una prueba que ya no existe (`undaload-p` y su número).
func restos(_ pids: Set<pid_t>, _ antes: [Set<UInt64>]) -> [String] {
  var quedan = [String]()
  for (carpeta, habia) in zip(temporales, antes) {
    for (inodo, nombre) in contenido(carpeta) ?? [:] where !habia.contains(inodo) {
      let suyos = numeros(nombre)
      let huerfana = nombre.hasPrefix("undaload-p") && suyos.count == 1 && !suyos.contains(where: vive)
      if huerfana || !suyos.isDisjoint(with: pids) { quedan.append("deja «\(nombre)» en \(carpeta.path)") }
    }
  }
  for imagen in imagenes() where !numeros(imagen).isDisjoint(with: pids) {
    quedan.append("deja montado «\(imagen)»")
  }
  return quedan
}

// MARK: - Vigilar

let orden = Array(CommandLine.arguments.dropFirst())
guard !orden.isEmpty else {
  print("uso: vigilar_pruebas ORDEN [ARGUMENTO…]")
  exit(2)
}
// `--mirar PID…`: qué vería de unos procesos ya en marcha. Sirve para comprobar al propio vigilante.
if orden[0] == "--mirar" {
  let suena = sonando()
  for pid in orden.dropFirst().compactMap({ pid_t($0) }) {
    let dock = NSRunningApplication(processIdentifier: pid)?.activationPolicy == .regular
    print(ruta(pid), escuchas(pid), dock ? "Dock" : "sin Dock", suena.contains(pid) ? "suena" : "callado")
  }
  exit(0)
}
let casa = FileManager.default.homeDirectoryForCurrentUser
let vigiladas = [".Trash", "Downloads"].map { casa.appendingPathComponent($0) }
let antes = vigiladas.map(contenido)
let temporales = [FileManager.default.temporaryDirectory, URL(fileURLWithPath: "/private/tmp")]
let temporalesAntes = temporales.map { Set((contenido($0) ?? [:]).keys) }

let postiza = FileManager.default.temporaryDirectory.appendingPathComponent("undaload-casa-\(getpid())")
try! FileManager.default.createDirectory(at: postiza, withIntermediateDirectories: true)
var entorno = ProcessInfo.processInfo.environment
// cargo y rustup siguen encontrando lo suyo.
for (clave, carpeta) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] where entorno[clave] == nil {
  entorno[clave] = casa.appendingPathComponent(carpeta).path
}
entorno["HOME"] = postiza.path

let trabajo = Process()
trabajo.executableURL = URL(fileURLWithPath: "/usr/bin/env")
trabajo.arguments = orden
trabajo.environment = entorno
try! trabajo.run()

var familia: Set<Proceso> = []
/// Todos los que ha habido.
var vistos: Set<pid_t> = [trabajo.processIdentifier]
var faltas: [String: Int] = [:]
func apuntar(_ pid: pid_t, _ que: String) {
  let nombre = URL(fileURLWithPath: ruta(pid)).lastPathComponent
  let limpio = nombre.replacingOccurrences(of: "-[0-9a-f]{16}$", with: "", options: .regularExpression)
  // El puerto cambia en cada tanda: no distingue una falta de otra.
  faltas["\(limpio) \(que.replacingOccurrences(of: ":[0-9]+$", with: "", options: .regularExpression))", default: 0] += 1
}

while trabajo.isRunning {
  let vivos = todos().compactMap { pid in datos(pid).map { (pid, $0) } }
  // Quien pierde a su padre sigue siendo de la familia.
  var pids = Set(familia.map(\.pid)).union([trabajo.processIdentifier])
  var crece = true
  while crece {
    crece = false
    for (pid, d) in vivos where !pids.contains(pid) && pids.contains(pid_t(d.pbi_ppid)) {
      pids.insert(pid)
      crece = true
    }
  }
  familia = Set(vivos.filter { pids.contains($0.0) }.map { Proceso(pid: $0.0, nacio: $0.1.pbi_start_tvsec) })
  vistos.formUnion(familia.map(\.pid))
  let suena = sonando()
  for p in familia {
    escuchas(p.pid).forEach { apuntar(p.pid, $0) }
    if NSRunningApplication(processIdentifier: p.pid)?.activationPolicy == .regular { apuntar(p.pid, "sale en el Dock") }
    if suena.contains(p.pid) { apuntar(p.pid, "usa el sonido") }
  }
  usleep(50_000)
}

for (carpeta, habia) in zip(vigiladas, antes) {
  guard let habia, let hay = contenido(carpeta) else {
    print("vigilar: no se puede mirar \(carpeta.path); da acceso total al disco al terminal")
    faltas["sin mirar \(carpeta.lastPathComponent)"] = 1
    continue
  }
  for (inodo, nombre) in hay where habia[inodo] == nil {
    faltas["queda «\(nombre)» en \(carpeta.lastPathComponent) (si es tuyo, repite la prueba)"] = 1
  }
}
for carpeta in ["Downloads", ".Trash", "Library/Application Support/Undaload"] {
  for nombre in (contenido(postiza.appendingPathComponent(carpeta)) ?? [:]).values {
    faltas["escribe «\(nombre)» en ~/\(carpeta)"] = 1
  }
}
try? FileManager.default.removeItem(at: postiza)

// Lo recoge otro proceso cuando cada prueba ya ha acabado (`undaload-encierro`): se le deja un momento.
var quedan = restos(vistos, temporalesAntes)
for _ in 0..<20 where !quedan.isEmpty {
  usleep(500_000)
  quedan = restos(vistos, temporalesAntes)
}
for queda in quedan { faltas[queda] = 1 }

if faltas.isEmpty {
  print("vigilar: nadie ha molestado")
  exit(trabajo.terminationStatus)
}
print("vigilar: \(faltas.count) cosas que no deberían pasar")
for (falta, veces) in faltas.sorted(by: { $0.key < $1.key }) { print("  - \(falta)\(veces > 1 ? " (visto \(veces) veces)" : "")") }
exit(3)
