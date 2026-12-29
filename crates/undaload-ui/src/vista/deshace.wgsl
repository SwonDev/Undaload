// Lo que se lleva el tsunami: por donde lo toca el agua, lo dibujado se rompe en puntos que menguan y se van con ella.
// Lo que el agua no llega a tocar se va igual cuando pasa la cresta. Al volver el agua, lo contrario.
//
// Imagen: en qué fotograma se moja cada celda de la ventana; 255, en ninguno.
// Parámetros: [0] x = lado de la celda, y = x de la pieza en la ventana, z = ancho de la ventana,
// w = lo que tarda en deshacerse con la cresta, en puntos · [1..4] tintas (RGBA lineal) ·
// [5] x = x de la cresta, y = fotograma, z = y de la pieza en la ventana, w = si se sabe

// Fotogramas que tarda en deshacerse lo que se moja.
const TARDA: f32 = 11.0;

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

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let lado = u_rune.params[0].x;
    let paso = u_rune.params[5];
    let esquina = vec2<f32>(u_rune.params[0].y, paso.z);
    // La rejilla es la de la ventana: sus puntos caen donde los del agua.
    let p = in.uv * u_rune.size + esquina;
    let celda = floor(p / lado);
    let q = (celda + 0.5) * lado;
    let suerte = azar(celda);
    var u = clamp((paso.x - q.x - 70.0 * (suerte - 0.5)) / u_rune.params[0].w, 0.0, 1.0);
    let zona = u_rune.tex[0].atlas_uv;
    if (paso.w > 0.5 && all(celda >= vec2<f32>(0.0)) && all(celda < zona.zw)) {
        // Es un número, no un color: se deshace lo que la tarjeta le hace al leerlo.
        let cuando = round(255.0 * rune_linear_to_srgb(textureLoad(t_tex0, vec2<i32>(zona.xy + celda), 0).rgb).r);
        if (cuando < 254.5) {
            u = max(u, clamp((paso.y - cuando - 3.0 * suerte) / TARDA, 0.0, 1.0));
        }
    }
    if (u <= 0.0) {
        return rune_sample(in.uv);
    }
    if (u >= 1.0) {
        return vec4<f32>(0.0);
    }
    // De dónde viene lo que se ve aquí: el agua lo empuja hacia delante y lo levanta.
    let de = q - esquina - u * u * vec2<f32>(60.0 * (0.4 + suerte), 8.0 - 30.0 * suerte);
    let color = rune_sample_srgb(clamp(de, vec2<f32>(0.5), u_rune.size - 0.5) / u_rune.size);
    let radio = lado * mix(0.74, 0.0, smoothstep(0.02, 1.0, u));
    let filo = 0.5 / u_rune.scale;
    let punto = smoothstep(0.0, filo, radio) * (1.0 - smoothstep(radio - filo, radio + filo, length(p - q)));
    let tinta = mix(color.rgb, amanecer(q.x / u_rune.params[0].z), 0.75 * smoothstep(0.0, 0.6, u));
    // Lo que apenas se ve, como el fondo de una fila, no deja puntos sueltos.
    return rune_from_srgb(vec4<f32>(tinta, color.a * punto * (1.0 - smoothstep(0.8, 1.0, u))));
}
