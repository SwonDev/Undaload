// Los lados que deja una imagen que no tiene la forma de su hueco: puntos con los colores que ella tiene ahí, quietos.
// De la misma familia que las portadas.
//
// La imagen llega en un mapa muy pequeño, que se estira por todo el hueco.
//
// Parámetros: [0] x = lado de la celda, y = 1 si el tema es oscuro

// El color de la imagen en ese sitio del hueco, de 0 a 1.
fn color(q: vec2<f32>) -> vec3<f32> {
    let zona = u_rune.tex[0].atlas_uv;
    let p = q * zona.zw - 0.5;
    let base = floor(p);
    let f = p - base;
    let tope = vec2<i32>(zona.zw) - 1;
    let a = clamp(vec2<i32>(base), vec2<i32>(0), tope) + vec2<i32>(zona.xy);
    let b = clamp(vec2<i32>(base) + 1, vec2<i32>(0), tope) + vec2<i32>(zona.xy);
    let arriba = mix(textureLoad(t_tex0, a, 0).rgb, textureLoad(t_tex0, vec2<i32>(b.x, a.y), 0).rgb, f.x);
    let abajo = mix(textureLoad(t_tex0, vec2<i32>(a.x, b.y), 0).rgb, textureLoad(t_tex0, b, 0).rgb, f.x);
    return rune_linear_to_srgb(mix(arriba, abajo, f.y));
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let lado = u_rune.params[0].x;
    let oscuro = u_rune.params[0].y;
    let p = in.uv * u_rune.size;
    let suyo = color((floor(p / lado) + 0.5) * lado / u_rune.size);
    let luz = dot(suyo, vec3<f32>(0.299, 0.587, 0.114));
    // Sobre oscuro pesa lo claro y sobre claro lo oscuro, sin que ninguno desaparezca.
    let peso = mix(0.35, 1.0, mix(1.0 - luz, luz, oscuro));
    let radio = lado * mix(0.20, 0.40, peso);
    let d = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    let tapa = 1.0 - smoothstep(radio - filo, radio + filo, d);
    // En oscuro, los colores de una imagen oscura se suben sin cambiarles el tono: si no, el lado parece un hueco negro.
    let fuerte = max(max(suyo.r, suyo.g), max(suyo.b, 0.001));
    let subido = max(suyo * clamp(0.52 / fuerte, 1.0, 5.0), vec3<f32>(0.17));
    let punto = mix(min(suyo, vec3<f32>(0.80)), subido, oscuro);
    // Debajo de los puntos, el mismo color muy apagado: nunca el fondo de la ventana.
    let debajo = mix(mix(suyo, vec3<f32>(1.0), 0.80), subido * 0.40, oscuro);
    let visto = mix(debajo, punto, tapa * mix(0.50, 0.70, oscuro));
    return rune_from_srgb(vec4<f32>(visto, 1.0));
}
