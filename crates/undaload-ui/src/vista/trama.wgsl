// El agua de un icono grande: puntos en celdas de píxeles enteros, solo dentro de su silueta. De la misma
// familia que las portadas y la ola del icono.
//
// Parámetros: [0] x = lado de la celda, y = casilla de la lámina, z = cuánta agua (de 0 a 1), w = por dónde
// va la ola que la recorre, de 0 a 1; en 1 ya ha pasado · [1..4] tintas (RGBA lineal) ·
// [5] x e y = casillas de la lámina, z = blanco de la espuma

const TAU: f32 = 6.2831853;
const VAIVEN: f32 = 0.10;

fn bayer8(p: vec2<u32>) -> f32 {
    let a = p.x ^ p.y;
    let b = p.y;
    let v = ((a & 1u) << 5u) | ((b & 1u) << 4u)
        | (((a >> 1u) & 1u) << 3u) | (((b >> 1u) & 1u) << 2u)
        | (((a >> 2u) & 1u) << 1u) | ((b >> 2u) & 1u);
    return (f32(v) + 0.5) / 64.0;
}

fn amanecer(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 3.0);
    let i = min(u32(x), 2u);
    let a = rune_linear_to_srgb(u_rune.params[1u + i].rgb);
    let b = rune_linear_to_srgb(u_rune.params[2u + i].rgb);
    return mix(a, b, x - f32(i));
}

// Si ahí cabe agua, y a qué altura de su hueco está ese sitio: 1 arriba, 0 en el fondo.
fn hueco(q: vec2<f32>) -> vec2<f32> {
    let lamina = u_rune.params[5].xy;
    let cual = u_rune.params[0].y;
    let zona = u_rune.tex[0].atlas_uv;
    let casilla = zona.zw / lamina;
    let esquina = zona.xy + vec2<f32>(cual % lamina.x, floor(cual / lamina.x)) * casilla;
    let p = vec2<i32>(esquina + clamp(q, vec2<f32>(0.0), vec2<f32>(0.999)) * casilla);
    return rune_linear_to_srgb(textureLoad(t_tex0, p, 0).rgb).xy;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let lado = u_rune.params[0].x;
    let nivel = u_rune.params[0].z;
    let pasa = u_rune.params[0].w;
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let q = (celda + 0.5) * lado / u_rune.size;
    let sitio = hueco(q);
    if (sitio.x < 0.5 || nivel <= 0.0) {
        return vec4<f32>(0.0);
    }

    // La ola entra por la izquierda, levanta el agua y deja unas olitas.
    var golpe = 0.0;
    if (pasa < 1.0) {
        let d = q.x - mix(-0.3, 1.4, pasa);
        golpe = select(exp(-d * d / 0.030), exp(-d * d / 0.006), d > 0.0);
        golpe += 0.30 * exp(min(d, 0.0) * 3.0) * smoothstep(0.0, -0.1, d) * cos(TAU * d / 0.34) * (1.0 - pasa);
    }
    // Con poca agua apenas hay ola, y siempre queda una fila: se tiene que ver que ha empezado.
    let ola = VAIVEN * min(1.0, nivel / 0.25) * sin(TAU * (q.x / 0.52 + 0.17));
    let superficie = max(nivel * (1.0 + VAIVEN) + ola, 0.12) + 0.24 * golpe * smoothstep(0.0, 0.12, nivel);
    let hondo = superficie - sitio.y;
    if (hondo < 0.0) {
        return vec4<f32>(0.0);
    }
    let cresta = exp(-hondo / 0.10);
    let vivo = min(1.0, 0.66 + 0.34 * cresta + 0.30 * max(golpe, 0.0));
    let fuerza = smoothstep(-0.05, 0.22, vivo - 0.60 * bayer8(vec2<u32>(celda)));
    let radio = min(lado * 0.5, lado * 0.47 * (0.40 + 0.60 * vivo) * sqrt(fuerza));
    let filo = 0.5 / u_rune.scale;
    let d = length((fract(p / lado) - 0.5) * lado);
    let tapa = smoothstep(0.0, filo, radio) * (1.0 - smoothstep(radio - filo, radio + filo, d));
    if (tapa <= 0.002) {
        return vec4<f32>(0.0);
    }
    let tinta = amanecer(3.0 * clamp(q.x * 0.85 + q.y * 0.30 - 0.05, 0.0, 1.0));
    let claro = mix(tinta, vec3<f32>(1.0), u_rune.params[5].z * clamp(cresta * 0.6 + max(golpe, 0.0), 0.0, 1.0));
    return rune_from_srgb(vec4<f32>(claro, (0.62 + 0.38 * vivo) * tapa));
}
