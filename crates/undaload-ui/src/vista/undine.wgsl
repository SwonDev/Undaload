// Undine, punto a punto, con las reglas del mar (`marea.wgsl`): lo que lleva cada punto llega ya calculado en una
// imagen, un píxel por punto, y aquí se decide si se enciende, de qué tamaño y de qué color.
//
// Parámetros: [0] x = tiempo, y = lado de la celda, z = columna de su eje, w = cuánto amanecer cruza cada columna ·
// [1..4] tintas (RGBA lineal)

// La densidad más alta que cabe en la imagen: la misma que en `undine/trazo.rs`.
const TOPE: f32 = 1.4;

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
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let zona = u_rune.tex[0].atlas_uv;
    if (celda.x >= zona.z || celda.y >= zona.w - 1.0) {
        return vec4<f32>(0.0);
    }
    // Son cantidades, no colores, pero según la pantalla llegan pasadas por la curva de sRGB. La última fila lleva
    // un medio exacto: si no lo parece, se deshace.
    var lleva = textureLoad(t_tex0, vec2<i32>(zona.xy + celda), 0).rgb;
    if (textureLoad(t_tex0, vec2<i32>(zona.xy + vec2<f32>(0.0, zona.w - 1.0)), 0).r < 0.35) {
        lleva = rune_linear_to_srgb(lleva);
    }
    let fuerza = smoothstep(-0.07, 0.13, lleva.x * TOPE - bayer8(vec2<u32>(celda)));
    if (fuerza <= 0.002) {
        return vec4<f32>(0.0);
    }
    let espuma = lleva.y;
    let tono = 0.5 + (celda.x + 0.5 - u_rune.params[0].z) * u_rune.params[0].w + 0.02 * sin(t * 0.2);
    let radio = lado * mix(0.27, 0.42, espuma) * (0.45 + 0.55 * fuerza);
    let d = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    // Detrás de algo que se lee se apaga: cuánto, en azul.
    let deja = 1.0 - 0.72 * lleva.z;
    let alfa = mix(0.58, 1.0, espuma) * fuerza * deja * (1.0 - smoothstep(radio - filo, radio + filo, d));
    return rune_from_srgb(vec4<f32>(amanecer(tono), alfa));
}
