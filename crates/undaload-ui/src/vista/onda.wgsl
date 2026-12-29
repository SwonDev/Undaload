// Una onda que nace donde se pulsó y barre la ventana: frente de espuma tramada, interferencia
// detrás y nada cuando pasa. Dura menos de un segundo. En pequeño es una gota.
//
// Parámetros: [0] x = lado de la celda · [1..4] tintas · [5] x, y = origen, z = avance (0..1),
// w = fuerza, negativa si es una gota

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

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let lado = u_rune.params[0].x;
    let onda = u_rune.params[5];
    let intensa = abs(onda.w);
    let gota = onda.w < 0.0;
    if (intensa <= 0.001 || onda.z >= 1.0) {
        return vec4<f32>(0.0);
    }
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let q = (celda + 0.5) * lado;
    let r = q - onda.xy;
    let angulo = atan2(r.y, r.x);
    // El frente no es un círculo perfecto: es agua.
    let d = length(r) * (1.0 + 0.045 * sin(angulo * 3.0 + onda.z * 5.0) + 0.025 * sin(angulo * 7.0 - onda.z * 9.0));
    let lejos = length(max(onda.xy, u_rune.size - onda.xy));
    let radio = onda.z * select(lejos + 160.0, 58.0, gota);
    let detras = radio - d;
    let ancho = select(46.0 + 130.0 * onda.z, 9.0, gota);
    if (detras < -14.0 || detras > ancho * 2.4) {
        return vec4<f32>(0.0);
    }
    let frente = exp(-abs(detras) / select(11.0, 5.0, gota));
    let estela = step(0.0, detras) * exp(-detras / ancho) * (0.42 + 0.30 * cos(TAU * detras / 34.0));
    let densidad = (frente * 1.05 + estela) * intensa;
    let fuerza = smoothstep(-0.05, 0.14, densidad - 0.94 * bayer8(vec2<u32>(celda)));
    if (fuerza <= 0.002) {
        return vec4<f32>(0.0);
    }
    let c = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    let tam = lado * (0.18 + 0.20 * fuerza);
    let cobertura = 1.0 - smoothstep(tam - filo, tam + filo, c);
    return rune_from_srgb(vec4<f32>(amanecer(q.x / u_rune.size.x + 0.12 * sin(angulo)), fuerza * cobertura * min(1.0, intensa * 1.2)));
}
