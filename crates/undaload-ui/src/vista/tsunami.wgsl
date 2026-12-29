// El agua del tsunami, ya calculada (`undaload-agua`): aquí solo se dibuja, un punto por celda.
//
// Imagen: rojo = agua, verde = espuma, azul = lo que arrastra de lo borrado.
// Parámetros: [0] x = lado de la celda, y = blanco de la espuma, z = lo que vela lo de debajo · [1..4] tintas (RGBA
// lineal) · [5] fondo del panel · [6] tinta del texto · [7] x, y = celdas a lo ancho y a lo alto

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
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    if (celda.x >= u_rune.params[7].x || celda.y >= u_rune.params[7].y) {
        return vec4<f32>(0.0);
    }
    // Son cantidades, no colores: se deshace lo que la tarjeta les hace al leerlos.
    let agua = rune_linear_to_srgb(textureLoad(t_tex0, vec2<i32>(u_rune.tex[0].atlas_uv.xy + celda), 0).rgb);
    if (agua.r + agua.b <= 0.002) {
        return vec4<f32>(0.0);
    }
    let q = (celda + 0.5) * lado;
    let filo = 0.5 / u_rune.scale;
    let lejos = length(p - q);
    let espuma = agua.g;
    let fuerza = smoothstep(-0.02, 0.34, agua.r - 0.5 * bayer8(vec2<u32>(celda)));
    let lleno = min(1.0, 0.60 * agua.r + 0.5 * espuma);
    var radio = lado * 0.47 * (0.42 + 0.58 * lleno) * sqrt(fuerza);
    var alfa = 0.42 + 0.58 * min(1.0, 1.15 * agua.r + espuma);
    let tono = amanecer(q.x / u_rune.size.x + 0.10 * (q.y / u_rune.size.y - 0.5));
    var tinta = mix(tono, vec3<f32>(1.0), u_rune.params[0].y * espuma);
    // Un trozo de lo borrado: del color del texto, con algo del agua que lo lleva.
    if (agua.b > 0.0) {
        radio = max(radio, lado * 0.47 * agua.b);
        alfa = 1.0;
        tinta = mix(tono, rune_linear_to_srgb(u_rune.params[6].rgb), select(0.5, 0.8, u_rune.params[0].y > 0.0));
    }
    alfa *= smoothstep(0.0, filo, radio) * (1.0 - smoothstep(radio - filo, radio + filo, lejos));
    // Donde el agua va clara, se ve más de lo que hay debajo.
    let velo = u_rune.params[0].z * smoothstep(0.02, 0.40, agua.r);
    let cubre = velo + alfa * (1.0 - velo);
    if (cubre <= 0.002) {
        return vec4<f32>(0.0);
    }
    // El velo es agua: del fondo, teñido.
    let fondo = mix(rune_linear_to_srgb(u_rune.params[5].rgb), tono, 0.20);
    // Un punto sobre su velo.
    return rune_from_srgb(vec4<f32>(mix(fondo, tinta, alfa / cubre), cubre));
}
