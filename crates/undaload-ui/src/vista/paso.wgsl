// Lo que pasa de un aparato a otro: una ola de puntos que cruza de izquierda a derecha y deja detrás el agua de
// lo que ya ha llegado.
//
// Parámetros: [0] x = tiempo, y = lado de la celda, z = cuánto ha pasado (0 a 1), w = viene (1) o va (0) ·
// [1..4] tintas (RGBA lineal) · [5] x = se mueve (1) o está quieta (0), y = opacidad de lo que falta,
// z = aún no pasa nada (1): la cresta va y viene, buscando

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
    let t = u_rune.params[0].x;
    let lado = u_rune.params[0].y;
    let busca = u_rune.params[5].z;
    let pasado = mix(u_rune.params[0].z, 0.5 - 0.5 * cos(t * 0.9), busca);
    let viene = u_rune.params[0].w;
    let viva = u_rune.params[5].x;
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let q = (celda + 0.5) * lado / u_rune.size;
    // Lo que viene cruza al revés: el Mac está siempre a la izquierda.
    let x = mix(q.x, 1.0 - q.x, viene);
    let largo = u_rune.size.x / 90.0;
    // Dos olas que no van a la par: el dibujo no se repite.
    let alto = 0.52 - 0.17 * sin(TAU * (x * largo - t * 0.42)) - 0.08 * sin(TAU * (x * largo * 1.73 - t * 0.67) + 1.1);
    let hondo = (q.y - alto) / max(1.0 - alto, 0.05);
    var luz = 0.0;
    if (hondo > 0.0) {
        luz = mix(1.0, 0.18, smoothstep(0.0, 1.0, hondo));
    }
    // La cresta que va delante de lo que ya ha pasado.
    let frente = exp(-pow((x - pasado) * u_rune.size.x / 26.0, 2.0)) * viva;
    let hecho = (1.0 - smoothstep(pasado - 0.012, pasado + 0.012, x)) * (1.0 - busca);
    let sube = step(alto - 0.30 * frente, q.y) * frente;
    let fuerza = clamp(max(luz * max(hecho, u_rune.params[5].y), sube), 0.0, 1.0);
    let cubre = smoothstep(-0.05, 0.12, fuerza - bayer8(vec2<u32>(celda)) * 0.82);
    let d = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    let radio = lado * (0.20 + 0.20 * fuerza);
    let punto = 1.0 - smoothstep(radio - filo, radio + filo, d);
    // Se apaga en los bordes, donde están los aparatos.
    let orilla = smoothstep(0.0, 0.05, q.x) * smoothstep(0.0, 0.05, 1.0 - q.x);
    let tinta = mix(amanecer(q.x), mix(amanecer(q.x), vec3<f32>(1.0), 0.25), frente);
    return rune_from_srgb(vec4<f32>(tinta, cubre * punto * orilla * mix(0.55, 1.0, max(hecho, frente))));
}
