// Los momentos: seis dibujos de la misma agua, cada uno con su gesto, y la luz que recorre una fila
// terminada.
//
// Parámetros: [0] x = lado de la celda, y = dibujo, z = cuántas perlas, w = ancho del panel ·
// [1..4] tintas · [5] ancla (x, y, ancho, alto) · [6] x = avance (0..1), y = fuerza (0..1)

const TAU: f32 = 6.2831853;

fn bayer8(p: vec2<u32>) -> f32 {
    let a = p.x ^ p.y;
    let b = p.y;
    let v = ((a & 1u) << 5u) | ((b & 1u) << 4u)
        | (((a >> 1u) & 1u) << 3u) | (((b >> 1u) & 1u) << 2u)
        | (((a >> 2u) & 1u) << 1u) | ((b >> 2u) & 1u);
    return (f32(v) + 0.5) / 64.0;
}

fn amanecer(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.0) * 3.0;
    let i = min(u32(x), 2u);
    let a = rune_linear_to_srgb(u_rune.params[1u + i].rgb);
    let b = rune_linear_to_srgb(u_rune.params[2u + i].rgb);
    return mix(a, b, smoothstep(0.0, 1.0, x - f32(i)));
}

fn azar(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

// Sale deprisa y se frena, como el agua al extenderse.
fn frenar(t: f32) -> f32 {
    let u = 1.0 - clamp(t, 0.0, 1.0);
    return 1.0 - u * u * u;
}

fn caja(p: vec2<f32>, medio: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - medio + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Agua con superficie en `alto`: espuma arriba y cuerpo que se apaga hacia el fondo.
fn agua(y: f32, alto: f32) -> f32 {
    let d = y - alto;
    return exp(-abs(d) / 8.0) + step(0.0, d) * (0.07 + 0.30 * exp(-d / 42.0));
}

// Primera descarga: una cresta recorre el pie de izquierda a derecha y rompe en espuma.
fn cresta(q: vec2<f32>, t: f32) -> vec2<f32> {
    let w = u_rune.size;
    let vida = smoothstep(0.0, 0.18, t) * (1.0 - smoothstep(0.62, 1.0, t));
    let x = q.x / w.x;
    let cabeza = mix(-0.15, 1.05, frenar(t * 0.95));
    let detras = cabeza - x;
    // Empinada por delante y tendida por detrás.
    let loma = exp(-pow(detras / select(0.07, 0.30, detras > 0.0), 2.0));
    let rizo = 5.0 * sin(q.x / 38.0 - t * 16.0) + 3.0 * sin(q.x / 17.0 + t * 21.0);
    let alto = w.y - vida * (w.y * 0.06 + loma * min(w.y * 0.20, 156.0) + rizo);
    var d = agua(q.y, alto) * smoothstep(0.0, 0.10, vida);
    // La espuma que salta de la cresta.
    let salto = (alto - q.y) / 74.0;
    if (salto > 0.0 && salto < 1.0) {
        let gota = azar(floor(q / 3.5) + floor(t * 18.0));
        d += step(0.90 + 0.09 * salto, gota) * loma * vida * (1.0 - salto) * 1.4;
    }
    return vec2<f32>(d, x);
}

// ID alta: los anillos vienen de fuera y llegan hasta la conexión, que contesta.
fn llegan(q: vec2<f32>, t: f32, ancla: vec4<f32>) -> vec2<f32> {
    let centro = ancla.xy + ancla.zw * 0.5;
    let r = length(q - centro);
    let angulo = atan2(q.y - centro.y, q.x - centro.x);
    var d = 0.0;
    for (var k = 0; k < 3; k++) {
        let u = clamp((t - 0.13 * f32(k)) / 0.52, 0.0, 1.0);
        let radio = 430.0 * pow(1.0 - u, 1.6) * (1.0 + 0.03 * sin(angulo * 5.0 + f32(k) * 2.0));
        let vida = smoothstep(0.0, 0.25, u) * (1.0 - smoothstep(0.92, 1.0, u));
        d += vida * exp(-abs(r - radio) / (4.0 + 10.0 * (1.0 - u))) * mix(0.42, 1.05, u);
    }
    let contesta = smoothstep(0.55, 0.68, t) * (1.0 - smoothstep(0.72, 1.0, t));
    let borde = caja(q - centro, ancla.zw * 0.5 + 6.0, 10.0);
    d += contesta * exp(-abs(borde - 14.0 * smoothstep(0.55, 1.0, t)) / 4.5);
    return vec2<f32>(d, 0.5 + 0.5 * sin(angulo + t * 2.0));
}

// Primera vez que se ve algo: un telón de puntos que se abre desde el centro.
fn telon(q: vec2<f32>, t: f32) -> vec2<f32> {
    let w = u_rune.size;
    let lado = q.x - w.x * 0.5;
    let pliegue = 16.0 * sin(q.y / 58.0 + sign(lado) * t * 7.0) + 7.0 * sin(q.y / 23.0 - t * 9.0);
    let abierto = (w.x * 0.5 + 70.0) * pow(clamp(t, 0.0, 1.0), 1.7);
    let d = abs(lado) - abierto + pliegue * smoothstep(0.0, 0.2, t);
    let tela = smoothstep(-4.0, 10.0, d) * (0.62 + 0.30 * sin(d / 26.0));
    return vec2<f32>(tela + exp(-abs(d) / 9.0) * smoothstep(0.0, 0.1, t), q.x / w.x);
}

// Temporada completa: una perla por capítulo. Se encienden en orden y una ola las une.
fn perlas(q: vec2<f32>, t: f32, ancla: vec4<f32>) -> vec2<f32> {
    let n = u_rune.params[0].z;
    let paso = min(30.0, (u_rune.params[0].w - 48.0) / n);
    let radio = paso * 0.33;
    let x0 = ancla.x + ancla.z * 0.5 - paso * (n - 1.0) * 0.5;
    let y0 = ancla.y - 20.0;
    let k = clamp(round((q.x - x0) / paso), 0.0, n - 1.0);
    let sale = 1.0 - smoothstep(0.84, 1.0, t);
    // La ola pasa cuando la última se ha encendido.
    let cabeza = x0 + (t - 0.56) / 0.26 * (paso * n + 160.0) - 80.0;
    let empuje = 9.0 * exp(-pow((q.x - cabeza) / 46.0, 2.0));
    let nace = 0.03 + 0.46 * k / n;
    let u = clamp((t - nace) / 0.10, 0.0, 1.0);
    let dist = length(q - vec2<f32>(x0 + k * paso, y0 - empuje));
    let cuerpo = step(0.001, u) * (1.0 - smoothstep(radio * frenar(u) - 1.5, radio * frenar(u) + 1.5, dist));
    let brillo = (1.0 - u) * step(0.001, u) * exp(-abs(dist - radio * (1.0 + 1.6 * u)) / 2.5);
    let dentro = step(x0 - radio, q.x) * step(q.x, x0 + paso * (n - 1.0) + radio);
    let hilo = dentro * step(q.x, cabeza) * exp(-abs(q.y - y0 + empuje) / 2.6) * 0.8;
    return vec2<f32>((cuerpo + brillo + hilo) * sale, k / max(n - 1.0, 1.0));
}

// Devuelto: dos aguas a distinta altura se igualan y se vuelven una.
fn nivelar(q: vec2<f32>, t: f32, panel: vec4<f32>) -> vec2<f32> {
    let w = u_rune.size;
    let x = (q.x - panel.x) / panel.z;
    if (x < 0.0 || x > 1.0) {
        return vec2<f32>(0.0);
    }
    let vida = smoothstep(0.0, 0.14, t) * (1.0 - smoothstep(0.78, 1.0, t));
    let tope = min(w.y * 0.26, 190.0);
    // Se pasa un poco y vuelve, como en dos vasos unidos por abajo.
    let e = 1.0 - exp(-7.0 * max(t - 0.16, 0.0)) * cos(15.0 * max(t - 0.16, 0.0));
    let reparto = smoothstep(0.44, 0.56, x);
    let nivel = mix(mix(1.0, 0.56, e), mix(0.12, 0.56, e), reparto);
    let rizo = (4.0 * sin(q.x / 46.0 - t * 12.0) + 2.0 * sin(q.x / 19.0 + t * 15.0));
    let alto = w.y - vida * (nivel * tope + rizo);
    let firme = smoothstep(0.50, 0.62, t) * (1.0 - smoothstep(0.66, 0.90, t));
    let d = agua(q.y, alto) + firme * 0.7 * exp(-abs(q.y - alto) / 14.0);
    return vec2<f32>(d * smoothstep(0.0, 0.1, vida), mix(0.12, 0.88, mix(reparto, x, smoothstep(0.4, 0.7, t))));
}

// Instalado: puntos sueltos que acuden y cuajan en la pieza.
fn cuajar(q: vec2<f32>, t: f32, ancla: vec4<f32>) -> vec2<f32> {
    let centro = ancla.xy + ancla.zw * 0.5;
    let p = q - centro;
    let r = length(p);
    if (r > 250.0) {
        return vec2<f32>(0.0);
    }
    let angulo = atan2(p.y, p.x) / TAU + 0.5;
    var d = 0.0;
    for (var capa = 0; capa < 3; capa++) {
        let rayos = 34.0 + 13.0 * f32(capa);
        let i = floor(angulo * rayos);
        let suerte = azar(vec2<f32>(i, f32(capa) + 3.0));
        let u = clamp((t - 0.22 * suerte) / 0.50, 0.0, 1.0);
        let lejos = (70.0 + 170.0 * azar(vec2<f32>(i, f32(capa) + 9.0))) * (1.0 - u * u * u);
        let de_lado = (fract(angulo * rayos) - 0.5) / rayos * TAU * r;
        let gota = length(vec2<f32>(r - lejos, de_lado));
        d += smoothstep(0.0, 0.2, u) * (1.0 - step(1.0, u)) * (1.0 - smoothstep(1.6, 3.6, gota)) * 1.1;
    }
    let medio = max(ancla.zw * 0.5, vec2<f32>(20.0));
    let borde = caja(p, medio + 5.0 + 16.0 * frenar((t - 0.62) / 0.38), 14.0);
    let cuaja = smoothstep(0.52, 0.66, t) * (1.0 - smoothstep(0.70, 1.0, t));
    return vec2<f32>(d + cuaja * exp(-abs(borde) / 5.0) * 1.1, fract(angulo + 0.25));
}

// Terminada: la luz cruza la fila de lado a lado y se va.
fn repaso(q: vec2<f32>, t: f32) -> vec2<f32> {
    let x = q.x / u_rune.size.x;
    let detras = mix(-0.10, 1.35, t * (2.0 - t)) - x - 0.03 * sin(q.y / 9.0 + t * 8.0);
    let banda = exp(-pow(detras / select(0.03, 0.16, detras > 0.0), 2.0));
    return vec2<f32>(banda * 0.62 * (1.0 - smoothstep(0.7, 1.0, t)), x);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let lado = u_rune.params[0].x;
    let dibujo = u32(u_rune.params[0].y + 0.5);
    let ancla = u_rune.params[5];
    let vivo = u_rune.params[6];
    let t = vivo.x;
    if (vivo.y <= 0.001) {
        return vec4<f32>(0.0);
    }
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let q = (celda + 0.5) * lado;
    var m: vec2<f32>;
    switch dibujo {
        case 0u: { m = cresta(q, t); }
        case 1u: { m = llegan(q, t, ancla); }
        case 2u: { m = telon(q, t); }
        case 3u: { m = perlas(q, t, ancla); }
        case 4u: { m = nivelar(q, t, ancla); }
        case 5u: { m = cuajar(q, t, ancla); }
        default: { m = repaso(q, t); }
    }
    let fuerza = smoothstep(-0.05, 0.14, m.x * vivo.y - 0.94 * bayer8(vec2<u32>(celda)));
    if (fuerza <= 0.002) {
        return vec4<f32>(0.0);
    }
    let c = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    let tam = lado * (0.20 + 0.22 * fuerza);
    let cobertura = 1.0 - smoothstep(tam - filo, tam + filo, c);
    return rune_from_srgb(vec4<f32>(amanecer(m.y), fuerza * cobertura * vivo.y));
}
