// Vidrio líquido. Tres pasadas por pieza: el fondo se reduce, se desenfoca en horizontal y en
// vertical, y la pieza se pinta mezclando ese desenfoque con algo del detalle nítido, doblado en
// el borde como en una lente y con una línea de luz que sigue la forma.
//
// Adaptado de `lib/gfx/src/shaders/glass.wgsl` de Tern, © 2026 Stencil Labs, Inc., licencia MIT
// (`licencias/tern.txt`). Son nuestros el límite de luz que asegura la lectura, la cuenta con el
// escritorio de detrás y el reparto entre formar la lente y cubrir el fondo.
//
// Delante va `CLIP_WGSL` de Rune: `sd_rounded`, `clip_alpha`, `srgb_encode`.

struct Pieza {
    // x, y, ancho y alto en píxeles del destino.
    caja: vec4<f32>,
    radios: vec4<f32>,
    recorte: vec4<f32>,
    difuminado: vec4<u32>,
    // Trozo del fondo que se lee: x0, y0, x1, y1.
    zona: vec4<f32>,
    // Ancho y alto del destino, reducción y píxeles por punto.
    marco: vec4<f32>,
    // Detalle nítido, detalle de un solo lado, mezcla con el tinte y subida de medios.
    tono: vec4<f32>,
    // Tinte en sRGB y ganancia de color en lo oscuro.
    tinte: vec4<f32>,
    // Pendiente de la ganancia, ancho de la lente, luz del filo y fuerza de la lente.
    filo: vec4<f32>,
    // Luz máxima y mínima bajo el texto (lineales); lo más claro y lo más oscuro del escritorio.
    lectura: vec4<f32>,
    // Cobertura, desviación del desenfoque en téxeles, 1 si se mezcla en sRGB, 1 sin fondo que leer.
    varios: vec4<f32>,
    // Ancho y alto de la textura de trabajo.
    trabajo: vec4<f32>,
    // Hueco por el que se ve un vídeo que va debajo de la interfaz: x, y, ancho y alto. Sin ancho, no lo hay.
    hueco: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Pieza;
@group(0) @binding(1) var fondo: texture_2d<f32>;
@group(0) @binding(2) var borroso: texture_2d<f32>;
@group(0) @binding(3) var lineal: sampler;
@group(0) @binding(4) var video: texture_2d<f32>;

const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);

@vertex
fn vs_trabajo(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let c = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(c * 2.0 - 1.0, 0.0, 1.0);
}

@vertex
fn vs_pieza(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let c = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    let p = u.caja.xy - 1.0 + c * (u.caja.zw + 2.0);
    let n = p / u.marco.xy;
    return vec4<f32>(n.x * 2.0 - 1.0, 1.0 - n.y * 2.0, 0.0, 1.0);
}

fn a_srgb(c: vec4<f32>) -> vec4<f32> {
    if (u.varios.z > 0.5 || c.a <= 0.0) { return c; }
    return vec4<f32>(srgb_encode(c.rgb / c.a) * c.a, c.a);
}

fn a_lineal(c: vec3<f32>) -> vec3<f32> {
    let v = max(c, vec3<f32>(0.0));
    return select(pow((v + 0.055) / 1.055, vec3<f32>(2.4)), v / 12.92, v <= vec3<f32>(0.04045));
}

fn en_la_zona(p: vec2<f32>) -> vec2<f32> {
    return clamp(p, u.zona.xy + 0.5, u.zona.zw - 0.5);
}

// Lo que ya ha pintado la interfaz.
fn pintado(p: vec2<f32>) -> vec4<f32> {
    let q = en_la_zona(p) / vec2<f32>(textureDimensions(fondo));
    return a_srgb(textureSampleLevel(fondo, lineal, q, 0.0));
}

// Un punto del vídeo de debajo, hasta el blanco de la interfaz. Llega en luz lineal y con los colores de BT.2020.
fn punto(donde: vec2<i32>, tope: vec2<i32>) -> vec3<f32> {
    let c = textureLoad(video, clamp(donde, vec2<i32>(0), tope), 0).rgb;
    let luz = vec3<f32>(
        dot(c, vec3<f32>(1.660491, -0.5876411, -0.07284986)),
        dot(c, vec3<f32>(-0.12455048, 1.1328999, -0.008349422)),
        dot(c, vec3<f32>(-0.018150764, -0.1005789, 1.1187297)),
    );
    return srgb_encode(clamp(luz, vec3<f32>(0.0), vec3<f32>(1.0)));
}

fn del_video(p: vec2<f32>) -> vec4<f32> {
    let h = p - u.hueco.xy;
    if (u.hueco.z <= 0.0 || any(h < vec2<f32>(0.0)) || any(h >= u.hueco.zw)) { return vec4<f32>(0.0); }
    // Entero y centrado, con bandas negras si no llena.
    let mide = vec2<f32>(textureDimensions(video));
    let cabe = mide * min(u.hueco.z / mide.x, u.hueco.w / mide.y);
    let n = (h - (u.hueco.zw - cabe) * 0.5) / cabe;
    if (any(n < vec2<f32>(0.0)) || any(n > vec2<f32>(1.0))) { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    // Se promedia después de recortar: un brillo de cuatro veces el blanco mancharía a los de al lado.
    let q = n * mide - 0.5;
    let a = vec2<i32>(floor(q));
    let f = fract(q);
    let tope = vec2<i32>(mide) - 1;
    let arriba = mix(punto(a, tope), punto(a + vec2<i32>(1, 0), tope), f.x);
    let abajo = mix(punto(a + vec2<i32>(0, 1), tope), punto(a + vec2<i32>(1, 1), tope), f.x);
    return vec4<f32>(mix(arriba, abajo, f.y), 1.0);
}

// Lo que se ve a través de la pieza: lo pintado y, por donde se transparenta, el vídeo.
fn nitido(p: vec2<f32>) -> vec4<f32> {
    let c = pintado(p);
    return c + (1.0 - c.a) * del_video(en_la_zona(p));
}

// La media de cada bloque de `reducción` píxeles, con una lectura cada cuatro.
@fragment
fn fs_reducir(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let f = u.marco.z;
    let n = max(i32(f * 0.5), 1);
    let esquina = u.zona.xy + floor(pos.xy) * f;
    var suma = vec4<f32>(0.0);
    for (var y = 0; y < n; y++) {
        for (var x = 0; x < n; x++) {
            suma += nitido(esquina + vec2<f32>(f32(x), f32(y)) * 2.0 + 1.0);
        }
    }
    return suma / f32(n * n);
}

// Gauss en una dirección, leyendo de dos en dos téxeles.
fn gauss(pos: vec2<f32>, paso: vec2<f32>) -> vec4<f32> {
    let s = max(u.varios.y, 0.05);
    let tope = ceil((u.zona.zw - u.zona.xy) / u.marco.z) - 0.5;
    var suma = textureSampleLevel(borroso, lineal, pos / u.trabajo.xy, 0.0);
    var peso = 1.0;
    for (var i = 1; i < 14; i += 2) {
        let a = exp(-0.5 * f32(i * i) / (s * s));
        let b = exp(-0.5 * f32((i + 1) * (i + 1)) / (s * s));
        let w = a + b;
        if (w < 0.001) { break; }
        let d = paso * (f32(i) + b / w);
        let mas = clamp(pos + d, vec2<f32>(0.5), tope);
        let menos = clamp(pos - d, vec2<f32>(0.5), tope);
        suma += w * (textureSampleLevel(borroso, lineal, mas / u.trabajo.xy, 0.0)
            + textureSampleLevel(borroso, lineal, menos / u.trabajo.xy, 0.0));
        peso += 2.0 * w;
    }
    return suma / peso;
}

@fragment
fn fs_horizontal(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return gauss(pos.xy, vec2<f32>(1.0, 0.0));
}

@fragment
fn fs_vertical(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return gauss(pos.xy, vec2<f32>(0.0, 1.0));
}

fn ancho(p: vec2<f32>) -> vec4<f32> {
    let tope = ceil((u.zona.zw - u.zona.xy) / u.marco.z) - 0.5;
    let q = clamp((p - u.zona.xy) / u.marco.z, vec2<f32>(0.5), tope);
    return textureSampleLevel(borroso, lineal, q / u.trabajo.xy, 0.0);
}

fn forma(p: vec2<f32>) -> f32 {
    let medio = u.caja.zw * 0.5;
    return sd_rounded(p - u.caja.xy - medio, medio, u.radios);
}

fn sin_premultiplicar(c: vec4<f32>) -> vec4<f32> {
    if (c.a <= 0.0) { return vec4<f32>(0.0); }
    return vec4<f32>(c.rgb / c.a, c.a);
}

// Qué profundidad se ve a la profundidad `t`, las dos en anchos de lente: el tercio de fuera
// enseña un mismo anillo estirado hacia el borde y vuelve a su sitio antes de acabar.
fn lente(t: f32) -> f32 {
    if (t < 0.38) {
        let canto = max(1.0 - t / 0.14, 0.0);
        return 0.55 + 0.1 * canto * canto;
    }
    return t + (0.55 - t) * (1.0 - smoothstep(0.38, 0.76, t));
}

// La gota de luz del filo, a `d` puntos del borde hacia dentro.
fn gota(d: f32) -> f32 {
    let x = (d - 0.9) / 0.85;
    return 0.14 * exp(-x * x) + 0.03 * exp(-max(d - 2.0, 0.0) / 1.2);
}

// Lleva la luz bajo el texto a los límites con que se lee, contando con el escritorio que asoma.
// `c` va premultiplicado y en sRGB.
fn legible(c: vec4<f32>) -> vec4<f32> {
    var sale = c;
    let claro = a_lineal(sale.rgb + (1.0 - sale.a) * u.lectura.z);
    let mucha = dot(claro, LUMA);
    if (mucha > u.lectura.x) {
        let meta = srgb_encode(claro * (u.lectura.x / mucha));
        // Tan opaco como haga falta para que el escritorio solo no pase ya del límite.
        let a = max(sale.a, 1.0 - min(meta.r, min(meta.g, meta.b)) / max(u.lectura.z, 0.001));
        sale = vec4<f32>(meta - (1.0 - a) * u.lectura.z, a);
    }
    let oscuro = a_lineal(sale.rgb + (1.0 - sale.a) * u.lectura.w);
    let poca = dot(oscuro, LUMA);
    if (poca < u.lectura.y) {
        let m = (u.lectura.y - poca) / max(1.0 - poca, 0.001);
        let meta = srgb_encode(mix(oscuro, vec3<f32>(1.0), m));
        // Premultiplicado, ningún color puede pasar de la opacidad.
        let tope = max(meta.r, max(meta.g, meta.b));
        let a = max(sale.a, (tope - u.lectura.w) / max(1.0 - u.lectura.w, 0.001));
        sale = vec4<f32>(meta - (1.0 - a) * u.lectura.w, a);
    }
    return sale;
}

@fragment
fn fs_pieza(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let d = forma(p);
    let dentro = clamp(0.5 - d, 0.0, 1.0) * clip_alpha(p, u.recorte, u.difuminado) * u.varios.x;
    // Por fuera de la pieza se queda lo pintado: si no, taparía el vídeo.
    let detras = pintado(p);
    if (dentro <= 0.0) {
        if (u.varios.w > 0.5) { return vec4<f32>(0.0); }
        return textureLoad(fondo, vec2<i32>(p), 0);
    }
    let hondo = max(-d, 0.0);
    let normal = normalize(vec2<f32>(
        forma(p + vec2<f32>(1.0, 0.0)) - forma(p - vec2<f32>(1.0, 0.0)),
        forma(p + vec2<f32>(0.0, 1.0)) - forma(p - vec2<f32>(0.0, 1.0)),
    ) + vec2<f32>(0.0, 1e-5));
    var donde = p;
    let banda = u.filo.y;
    if (hondo < banda) {
        let t = hondo / banda;
        donde = p - normal * (lente(t) - t) * banda * u.filo.w;
    }
    let n = sin_premultiplicar(nitido(donde));
    let b = sin_premultiplicar(ancho(donde));
    let k = u.tono.x;
    let detalle = n.rgb - b.rgb;
    let base = b.rgb + k * detalle + u.tono.y * abs(detalle);
    let a = mix(b.a, n.a, k);
    let y = dot(base, LUMA);
    let vivo = y + (u.tinte.w + u.filo.x * y) * (base - y);
    let mezcla = u.tono.z;
    let cara = (vivo * (1.0 - mezcla) + u.tono.w * y * (1.0 - y)) * a;
    var sale = vec4<f32>(cara + u.tinte.rgb * mezcla, a * (1.0 - mezcla) + mezcla);
    sale = vec4<f32>(clamp(sale.rgb, vec3<f32>(0.0), vec3<f32>(sale.a)), sale.a);
    sale = legible(sale);
    // Iluminado desde arriba: más donde el borde mira al cielo, la mitad donde mira al suelo y un
    // resto por los lados, para que la línea siga la forma entera.
    let vertical = normal.y * normal.y;
    let mira = 0.22 + 0.78 * vertical * vertical * select(0.45, 1.0, normal.y < 0.0);
    let luz = u.filo.z * gota(hondo / u.marco.w) * mira;
    sale = min(sale + vec4<f32>(luz), vec4<f32>(1.0));
    sale = vec4<f32>(sale.rgb, max(sale.a, max(sale.r, max(sale.g, sale.b))));
    var junto = sale * dentro;
    if (u.varios.w < 0.5) { junto += detras * (1.0 - dentro); }
    if (u.varios.z < 0.5 && junto.a > 0.0) {
        junto = vec4<f32>(a_lineal(junto.rgb / junto.a) * junto.a, junto.a);
    }
    return junto;
}
