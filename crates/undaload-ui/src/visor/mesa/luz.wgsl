// Brillo, contraste, calidez y noche, y lo que necesita un escaneo: papel blanco, y la trama junta o la línea
// perfilada.
//
// `params`: 0..15, tres filas de cinco (rojo, verde y azul), en sRGB · 15, nitidez de -1 a 1 · 16, papel limpio.

fn punto(uv: vec2<f32>, dx: f32, dy: f32) -> vec3<f32> {
    return rune_sample_srgb(uv + vec2<f32>(dx, dy) / u_rune.pixel_size).rgb;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let c = rune_sample_srgb(in.uv);
    var color = c.rgb;
    let nitidez = rune_param(15u);
    if (nitidez != 0.0) {
        // La media de alrededor, con más peso en el centro.
        let cruz = punto(in.uv, 1.0, 0.0) + punto(in.uv, -1.0, 0.0) + punto(in.uv, 0.0, 1.0) + punto(in.uv, 0.0, -1.0);
        let picos = punto(in.uv, 1.0, 1.0) + punto(in.uv, -1.0, 1.0) + punto(in.uv, 1.0, -1.0) + punto(in.uv, -1.0, -1.0);
        let media = (color * 4.0 + cruz * 2.0 + picos) / 16.0;
        if (nitidez > 0.0) {
            // Lo que se aparta de la media se aparta más, sin halos.
            color = clamp(color + clamp((color - media) * nitidez * 2.2, vec3<f32>(-0.18), vec3<f32>(0.18)), vec3<f32>(0.0), vec3<f32>(1.0));
        } else {
            color = mix(color, media, -nitidez);
        }
    }
    if (rune_param(16u) > 0.5) {
        let luz = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
        let tinte = max(color.r, max(color.g, color.b)) - min(color.r, min(color.g, color.b));
        // Es papel lo claro, casi sin color y tirando a amarillo, que es como envejece. Un cielo azul claro o una
        // piel son del dibujo y se quedan.
        let calido = smoothstep(-0.03, 0.0, color.r - color.g) * smoothstep(-0.03, 0.0, color.g - color.b);
        let papel = smoothstep(0.62, 0.86, luz) * (1.0 - smoothstep(0.10, 0.17, tinte)) * calido;
        let abierto = clamp((color - 0.07) / 0.86, vec3<f32>(0.0), vec3<f32>(1.0));
        color = mix(abierto, vec3<f32>(1.0), papel);
    }
    let entra = vec4<f32>(color, 1.0);
    let sale = vec3<f32>(
        dot(vec4<f32>(rune_param(0u), rune_param(1u), rune_param(2u), rune_param(4u)), entra),
        dot(vec4<f32>(rune_param(5u), rune_param(6u), rune_param(7u), rune_param(9u)), entra),
        dot(vec4<f32>(rune_param(10u), rune_param(11u), rune_param(12u), rune_param(14u)), entra),
    );
    return rune_from_srgb(vec4<f32>(clamp(sale, vec3<f32>(0.0), vec3<f32>(1.0)), c.a));
}
