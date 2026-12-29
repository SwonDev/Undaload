// La celebración de un día grande, punto a punto, con las reglas del mar (`marea.wgsl`): cuánto hay en cada celda y de
// qué parte del amanecer es llega ya calculado en una imagen (`undaload-agua`), un píxel por punto.
//
// Parámetros: [0] x = lado de la celda, y, z = dónde empieza en la ventana lo que la lleva, w = cuánto se ve ·
// [1..4] tintas (RGBA lineal) · [5] lo que se pinta aparte · [6] lo que se lee en medio: x, y, ancho y alto

// La densidad más alta que cabe en la imagen: la misma que en `undaload-agua/src/fuegos.rs`.
const TOPE: f32 = 1.6;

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
    let p = in.uv * u_rune.size + u_rune.params[0].yz;
    let aparte = u_rune.params[5];
    if (all(p >= aparte.xy) && all(p < aparte.xy + aparte.zw)) {
        return vec4<f32>(0.0);
    }
    let celda = floor(p / lado);
    let zona = u_rune.tex[0].atlas_uv;
    if (any(celda < vec2<f32>(0.0)) || celda.x >= zona.z || celda.y >= zona.w - 1.0) {
        return vec4<f32>(0.0);
    }
    // Son cantidades, no colores, pero según la pantalla llegan pasadas por la curva de sRGB. La última fila lleva
    // un medio exacto: si no lo parece, se deshace.
    var lleva = textureLoad(t_tex0, vec2<i32>(zona.xy + celda), 0).rgb;
    if (textureLoad(t_tex0, vec2<i32>(zona.xy + vec2<f32>(0.0, zona.w - 1.0)), 0).r < 0.35) {
        lleva = rune_linear_to_srgb(lleva);
    }
    // Junto a unas letras los puntos se confundirían con ellas: ahí pasan por detrás, y no se ven.
    let letrero = u_rune.params[6];
    let medio = letrero.zw * 0.5;
    let fuera = abs((celda + 0.5) * lado - letrero.xy - medio) - medio;
    let lejos_de_letras = select(1.0, smoothstep(0.0, 12.0, max(fuera.x, fuera.y)), medio.x > 0.0);
    let ve = u_rune.params[0].w * lejos_de_letras;
    let fuerza = smoothstep(-0.05, 0.14, lleva.x * TOPE * ve - 0.94 * bayer8(vec2<u32>(celda)));
    if (fuerza <= 0.002) {
        return vec4<f32>(0.0);
    }
    let lejos = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    let radio = lado * (0.20 + 0.26 * fuerza);
    let alfa = fuerza * (1.0 - smoothstep(radio - filo, radio + filo, lejos));
    return rune_from_srgb(vec4<f32>(amanecer(lleva.y), alfa));
}
