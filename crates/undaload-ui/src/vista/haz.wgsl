// Un haz de luz que recorre el borde de una pieza, contado en puntos. Vive en un lienzo algo mayor
// que la pieza, para que la luz salga del borde hacia fuera.
//
// Parámetros: [0] x = lado de la celda, y = margen, z = radio de la pieza, w = barra (0/1) ·
// [1..4] tintas · [5] x = posición (0..1), y = energía (0..1), z = segundo haz (0..1), w = quieto (0/1)

fn bayer8(p: vec2<u32>) -> f32 {
    let a = p.x ^ p.y;
    let b = p.y;
    let v = ((a & 1u) << 5u) | ((b & 1u) << 4u)
        | (((a >> 1u) & 1u) << 3u) | (((b >> 1u) & 1u) << 2u)
        | (((a >> 2u) & 1u) << 1u) | ((b >> 2u) & 1u);
    return (f32(v) + 0.5) / 64.0;
}

// Las cuatro tintas en anillo: el haz da la vuelta sin costura.
fn rueda(t: f32) -> vec3<f32> {
    let x = fract(t) * 4.0;
    let i = min(u32(x), 3u);
    let a = rune_linear_to_srgb(u_rune.params[1u + i].rgb);
    let b = rune_linear_to_srgb(u_rune.params[1u + (i + 1u) % 4u].rgb);
    return mix(a, b, smoothstep(0.0, 1.0, x - f32(i)));
}

fn borde(p: vec2<f32>, medio: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - medio + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Distancia recorrida por el perímetro, en el sentido de las agujas del reloj.
fn recorrido(p: vec2<f32>, m: vec2<f32>) -> f32 {
    let d = abs(p) - m;
    if (d.y >= d.x) {
        if (p.y < 0.0) { return p.x + m.x; }
        return 2.0 * m.x + 2.0 * m.y + (m.x - p.x);
    }
    if (p.x > 0.0) { return 2.0 * m.x + p.y + m.y; }
    return 4.0 * m.x + 2.0 * m.y + (m.y - p.y);
}

// Cuánta luz deja una cabeza en `s`: intensa delante y una cola larga detrás.
fn cometa(s: f32, cabeza: f32, total: f32, cola: f32) -> f32 {
    let detras = fract((cabeza - s) / total) * total;
    let delante = total - detras;
    return max(exp(-detras / cola), exp(-delante / 14.0));
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let lado = u_rune.params[0].x;
    let margen = u_rune.params[0].y;
    let radio = u_rune.params[0].z;
    let en_barra = u_rune.params[0].w > 0.5;
    let haz = u_rune.params[5];
    let quieto = haz.w > 0.5;
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let medio = u_rune.size * 0.5 - margen;
    let q = (celda + 0.5) * lado - u_rune.size * 0.5;
    let d = borde(q, medio, radio);
    let dentro = select(-2.5, -3.2, en_barra);
    if (d < dentro || d > margen) {
        return vec4<f32>(0.0);
    }
    let total = 4.0 * (medio.x + medio.y);
    let s = recorrido(q, medio);
    var densidad: f32;
    var umbral: f32;
    if (en_barra) {
        let cola = total * mix(0.24, 0.34, haz.y);
        var luz: f32;
        if (quieto) {
            luz = 0.62;
        } else {
            luz = cometa(s, haz.x * total, total, cola);
            luz = max(luz, haz.z * cometa(s, fract(haz.x + 0.5) * total, total, cola));
            luz = max(luz, 0.20);
        }
        let ancho = mix(3.4, 6.2, luz * (0.45 + 0.55 * haz.y));
        let suavizado = smoothstep(margen, margen - 1.8, d) * smoothstep(-3.2, -1.0, d);
        densidad = luz * mix(0.76, 1.18, haz.y) * exp(-max(0.0, abs(d) - 0.8) / ancho) * suavizado;
        umbral = 0.82;
    } else {
        let cola = total * mix(0.10, 0.22, haz.y);
        var luz: f32;
        if (quieto) {
            luz = 0.55;
        } else {
            luz = cometa(s, haz.x * total, total, cola);
            luz = max(luz, haz.z * cometa(s, fract(haz.x + 0.5) * total, total, cola));
        }
        let ancho = mix(2.6, 7.5, luz * (0.45 + 0.55 * haz.y));
        densidad = luz * mix(0.62, 1.15, haz.y) * exp(-abs(d) / ancho);
        umbral = 0.92;
    }
    let fuerza = smoothstep(-0.05, 0.14, densidad - umbral * bayer8(vec2<u32>(celda)));
    if (fuerza <= 0.002) {
        return vec4<f32>(0.0);
    }
    let c = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    let r = lado * (0.20 + 0.19 * fuerza);
    let cobertura = 1.0 - smoothstep(r - filo, r + filo, c);
    return rune_from_srgb(vec4<f32>(rueda(s / total + haz.x * 0.35), fuerza * cobertura));
}
