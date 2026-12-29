// Pasa un dibujo a tramado: su opacidad se vuelve densidad de puntos, con las tintas de la marea.
//
// Parámetros: [0] x = tiempo, y = lado de la celda, z = opacidad · [1..4] tintas (RGBA lineal)

const TAU: f32 = 6.2831853;

fn bayer8(p: vec2<u32>) -> f32 {
    let a = p.x ^ p.y;
    let b = p.y;
    let v = ((a & 1u) << 5u) | ((b & 1u) << 4u)
        | (((a >> 1u) & 1u) << 3u) | (((b >> 1u) & 1u) << 2u)
        | (((a >> 2u) & 1u) << 1u) | ((b >> 2u) & 1u);
    return (f32(v) + 0.5) / 64.0;
}

// Amanecer sobre el agua: cuatro tintas repartidas de izquierda a derecha.
fn amanecer(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.0) * 3.0;
    let i = min(u32(x), 2u);
    let a = rune_linear_to_srgb(u_rune.params[1u + i].rgb);
    let b = rune_linear_to_srgb(u_rune.params[2u + i].rgb);
    return mix(a, b, smoothstep(0.0, 1.0, x - f32(i)));
}

// Cobertura de un punto redondo dentro de su celda, suavizada a un píxel de pantalla.
fn punto(p: vec2<f32>, lado: f32, radio: f32) -> f32 {
    let d = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    return 1.0 - smoothstep(radio - filo, radio + filo, d);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let t = u_rune.params[0].x;
    let lado = u_rune.params[0].y;
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let q = (celda + 0.5) * lado / u_rune.size;
    let fondo = rune_sample(q).a;
    if (fondo <= 0.01) {
        return vec4<f32>(0.0);
    }
    // El mismo oleaje cruza el dibujo como una luz.
    let vaiven = 0.16 * sin(TAU * (q.x * 0.9 + q.y * 0.6) - t * 1.3);
    let fuerza = smoothstep(-0.07, 0.13, fondo * (0.92 + vaiven) - bayer8(vec2<u32>(celda)));
    let alfa = u_rune.params[0].z * fuerza * punto(p, lado, lado * (0.18 + 0.17 * fuerza));
    return rune_from_srgb(vec4<f32>(amanecer(q.x + 0.08 * sin(t * 0.4)), alfa));
}
