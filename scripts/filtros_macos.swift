// Mide, sin abrir ventanas, qué hacen con el color los filtros que macOS aplica al escritorio, y lo
// compara con la cuenta de `crates/undaload-ui/src/transparencia.rs`.
//
//     swiftc -O scripts/filtros_macos.swift -o /tmp/filtros && /tmp/filtros
//
// `CARenderer` pinta una capa con los mismos `CAFilter` que pone Rune en `SystemMaterial::Backdrop`.
// Sale con 1 si algún color se aparta más de un nivel de 255.

import AppKit
import Metal
import QuartzCore

let ancho = 252, alto = 8, paso = 21
let gpu = MTLCreateSystemDefaultDevice()!

func filtro(_ tipo: String, _ valores: [String: Any] = [:]) -> NSObject {
  let clase = NSClassFromString("CAFilter") as! NSObject.Type
  let f = clase.perform(NSSelectorFromString("filterWithType:"), with: tipo)!.takeUnretainedValue() as! NSObject
  for (clave, valor) in valores { f.setValue(valor, forKey: clave) }
  return f
}

func matriz(_ s: Float, _ g: Float, _ l: Float) -> NSObject {
  let i = 1 - s
  let (r, v, a) = (i * 0.2126, i * 0.7152, i * 0.0722)
  var m: [Float] = [
    g * (r + s), g * v, g * a, 0, l, g * r, g * (v + s), g * a, 0, l,
    g * r, g * v, g * (a + s), 0, l, 0, 0, 0, 1, 0,
  ]
  let valor = NSValue(bytes: &m, objCType: "{CAColorMatrix=ffffffffffffffffffff}")
  return filtro("colorMatrix", ["inputColorMatrix": valor])
}

func pintar(_ colores: [[Float]], _ filtros: [NSObject]) -> [[Int]] {
  var pixeles = [UInt8](repeating: 255, count: ancho * alto * 4)
  for y in 0..<alto {
    for x in 0..<ancho {
      let c = colores[min(x / paso, colores.count - 1)]
      for k in 0..<3 { pixeles[(y * ancho + x) * 4 + k] = UInt8(c[k]) }
    }
  }
  let srgb = CGColorSpace(name: CGColorSpace.sRGB)!
  let imagen = CGContext(
    data: &pixeles, width: ancho, height: alto, bitsPerComponent: 8, bytesPerRow: ancho * 4, space: srgb,
    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!.makeImage()!
  let ficha = MTLTextureDescriptor.texture2DDescriptor(
    pixelFormat: .bgra8Unorm, width: ancho, height: alto, mipmapped: false)
  ficha.usage = [.renderTarget, .shaderRead]
  ficha.storageMode = .shared
  let textura = gpu.makeTexture(descriptor: ficha)!
  let pintor = CARenderer(mtlTexture: textura, options: [kCARendererColorSpace: srgb])
  let marco = CGRect(x: 0, y: 0, width: ancho, height: alto)
  let capa = CALayer(), raiz = CALayer()
  capa.frame = marco
  capa.contents = imagen
  capa.filters = filtros
  raiz.frame = marco
  raiz.addSublayer(capa)
  pintor.layer = raiz
  pintor.bounds = marco
  CATransaction.flush()
  pintor.beginFrame(atTime: CACurrentMediaTime(), timeStamp: nil)
  pintor.addUpdate(marco)
  pintor.render()
  pintor.endFrame()
  usleep(80_000)
  var salida = [UInt8](repeating: 0, count: ancho * alto * 4)
  textura.getBytes(
    &salida, bytesPerRow: ancho * 4, from: MTLRegionMake2D(0, 0, ancho, alto), mipmapLevel: 0)
  return colores.indices.map { i in
    let k = (4 * ancho + i * paso + paso / 2) * 4
    return [Int(salida[k + 2]), Int(salida[k + 1]), Int(salida[k])]
  }
}

func brillo(_ c: [Float]) -> Float { 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] }
func comprimir(_ c: [Float], _ tope: Float) -> [Float] {
  let freno = 1 + (1 / tope - 1) * brillo(c)
  return c.map { $0 / freno }
}

let colores: [[Float]] = [
  [0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [255, 0, 255], [0, 255, 255],
  [255, 255, 255], [30, 30, 30], [90, 90, 90], [200, 60, 40], [20, 60, 120],
]
var peor = 0
for (oscuro, s, g, l, tope) in [
  (true, Float(1.6), Float(1.15), Float(0.04), Float(0.42)), (true, 1.23, 1.14, 0.05, 0.36),
  (false, 2.3, 0.3, 0.7, 0), (false, 2.6, 0.35, 0.65, 0),
] {
  let cadena = oscuro ? [filtro("compressLuminance", ["inputAmount": tope])] : []
  let mide = pintar(colores, [matriz(s, g, l)] + cadena)
  for (c, real) in zip(colores, mide) {
    let v = c.map { $0 / 255 }
    let y = brillo(v)
    let m = v.map { g * (y + s * ($0 - y)) + l }
    let sale = oscuro ? comprimir(m, tope) : m
    let cuenta = sale.map { Int((min(max($0, 0), 1) * 255).rounded()) }
    let error = zip(cuenta, real).map { abs($0 - $1) }.max()!
    peor = max(peor, error)
    print(oscuro ? "oscuro" : "claro ", c.map { Int($0) }, "macOS", real, "cuenta", cuenta, error > 1 ? "¡\(error)!" : "")
  }
}
print("peor diferencia: \(peor) de 255")
exit(peor > 1 ? 1 : 0)
