// La forma de una canción contada en puntos: lo oído lleva las tintas de la marea, y lo que falta, la tinta
// apagada. Encima, por dónde va.
//
// Parámetros: [0] x = lado de la celda, y = por dónde va, de 0 a 1, z = dónde señala el puntero (menos de
// cero, en ninguna parte), w = hay onda; si no, una línea de puntos · [1..4] tintas de la marea (RGBA
// lineal) · [5] tinta de lo que falta · [6] color del cabezal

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

// Lo más alto que suena entre dos sitios de la canción.
fn pico(de: f32, a: f32) -> f32 {
    let zona = u_rune.tex[0].atlas_uv;
    let n = zona.z;
    let i = i32(clamp(floor(de * n), 0.0, n - 1.0));
    let j = i32(clamp(ceil(a * n) - 1.0, f32(i), n - 1.0));
    var alto = 0.0;
    // Una celda abarca pocos tramos: en la barra más estrecha, ocho.
    for (var k = i; k <= min(j, i + 12); k++) {
        let v = textureLoad(t_tex0, vec2<i32>(i32(zona.x) + k, i32(zona.y)), 0).r;
        alto = max(alto, rune_linear_to_srgb(vec3<f32>(v)).x);
    }
    return alto;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let lado = u_rune.params[0].x;
    let va = u_rune.params[0].y;
    let senala = u_rune.params[0].z;
    let p = in.uv * u_rune.size;
    let filo = 0.5 / u_rune.scale;
    let mitad = u_rune.size.y * 0.5;

    // El cabezal manda sobre los puntos.
    let x_va = clamp(va * u_rune.size.x, 1.0, u_rune.size.x - 1.0);
    let raya = 1.0 - smoothstep(1.0 - filo, 1.0 + filo, abs(p.x - x_va));
    let bola = 1.0 - smoothstep(4.0 - filo, 4.0 + filo, length(p - vec2<f32>(x_va, mitad)));
    let cabezal = max(raya, bola);

    // Las filas van a los dos lados de la del medio, que siempre se ve.
    let fila = round((p.y - mitad) / lado);
    let columna = floor(p.x / lado);
    let centro = vec2<f32>((columna + 0.5) * lado, mitad + fila * lado);
    let u = centro.x / u_rune.size.x;
    let tope = max(floor(mitad / lado - 0.5), 1.0);
    var alto = 0.0;
    if (u_rune.params[0].w > 0.5) {
        alto = pico(columna * lado / u_rune.size.x, (columna + 1.0) * lado / u_rune.size.x);
    }
    let lejos = abs(fila) / tope;
    // El borde se deshace en puntos sueltos en vez de cortarse.
    let trama = bayer8(vec2<u32>(u32(columna), u32(fila + 64.0)));
    let dentro = select(smoothstep(-0.10, 0.12, alto - lejos + 0.16 * (trama - 0.5)), 1.0, fila == 0.0);
    var color = vec3<f32>(0.0);
    var alfa = 0.0;
    if (dentro > 0.01 && abs(fila) <= tope) {
        let oido = centro.x <= x_va;
        let nucleo = 1.0 - 0.55 * lejos;
        let radio = lado * (0.24 + 0.17 * nucleo) * (0.5 + 0.5 * dentro);
        let bola_suya = 1.0 - smoothstep(radio - filo, radio + filo, length(p - centro));
        if (oido) {
            color = amanecer(u);
            alfa = (0.62 + 0.38 * nucleo) * bola_suya * dentro;
        } else {
            color = rune_linear_to_srgb(u_rune.params[5].rgb);
            // Entre donde va y donde se señala, se adelanta lo que se saltaría.
            let salto = senala > 0.0 && u <= senala;
            alfa = select(0.16 + 0.18 * nucleo, 0.42 + 0.20 * nucleo, salto) * bola_suya * dentro;
        }
    }
    let final_color = mix(color, rune_linear_to_srgb(u_rune.params[6].rgb), cabezal);
    return rune_from_srgb(vec4<f32>(final_color, max(alfa, cabezal)));
}
