// Los botones que salen al señalar una portada, hechos de puntos como ella: un aro con agua dentro y el signo en puntos
// blancos. Lleno, el agua lo cubre entero.
//
// Parámetros: [0] x = puntos de lado a lado (impar), y = cuánto está lleno, de 0 a 1, z = el signo:
// 0 el triángulo, 1 el corazón y 2 el corazón lleno, w = 1 sobre claro · [1..4] tintas (RGBA lineal) ·
// [5] x e y = de qué tinta a qué tinta va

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
    let x = clamp(t, 0.0, 3.0);
    let i = min(u32(x), 2u);
    let a = rune_linear_to_srgb(u_rune.params[1u + i].rgb);
    let b = rune_linear_to_srgb(u_rune.params[2u + i].rgb);
    return mix(a, b, x - f32(i));
}

// El signo, por filas de puntos: cada bit, una columna, y la primera la de la izquierda. El triángulo mide 8 por 9; los
// corazones, 7 por 6.
const TRIANGULO = array<u32, 9>(1u, 7u, 31u, 127u, 255u, 127u, 31u, 7u, 1u);
const CORAZON = array<u32, 9>(54u, 73u, 65u, 34u, 20u, 8u, 0u, 0u, 0u);
const CORAZON_LLENO = array<u32, 9>(54u, 127u, 127u, 62u, 28u, 8u, 0u, 0u, 0u);

fn fila_de(cual: u32, fila: i32) -> u32 {
    if (fila < 0 || fila > 8) {
        return 0u;
    }
    var triangulo = TRIANGULO;
    var corazon = CORAZON;
    var corazon_lleno = CORAZON_LLENO;
    if (cual == 0u) {
        return triangulo[fila];
    }
    return select(corazon_lleno[fila], corazon[fila], cual == 1u);
}

// `c` va contada desde el punto de en medio.
fn signo(cual: u32, c: vec2<i32>) -> bool {
    let x = c.x + 3;
    let y = c.y + select(2, 4, cual == 0u);
    return x >= 0 && x < 8 && ((fila_de(cual, y) >> u32(x)) & 1u) == 1u;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let cuantos = u_rune.params[0].x;
    let lleno = u_rune.params[0].y;
    let ancho = u_rune.size.x;
    let lado = ancho / cuantos;
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let mitad = floor(cuantos * 0.5);
    let q = (celda - mitad) / cuantos;
    let r = length(q) * 2.0;
    let d = length(p - (celda + 0.5) * lado);
    let filo = 0.5 / u_rune.scale;

    let cual = u32(u_rune.params[0].z);
    let c = vec2<i32>(celda - mitad);
    if (signo(cual, c)) {
        let tinta = mix(vec3<f32>(1.0), vec3<f32>(0.07, 0.11, 0.16), u_rune.params[0].w);
        return rune_from_srgb(vec4<f32>(tinta, 1.0 - smoothstep(lado * 0.5 - filo, lado * 0.5 + filo, d)));
    }
    // Un punto de aire alrededor, y lo de dentro del corazón: el signo se lee sobre el agua.
    var cerca = signo(select(2u, 0u, cual == 0u), c);
    for (var i = 0; i < 9; i++) {
        cerca = cerca || signo(cual, c + vec2<i32>(i % 3 - 1, i / 3 - 1));
    }

    // El agua, hasta media altura; lleno, hasta arriba.
    let ola = mix(0.13, -0.62, lleno) + 0.045 * sin(TAU * q.x * 1.1 + 0.6);
    let hondo = q.y - ola;
    let agua = smoothstep(-0.5 / cuantos, 0.5 / cuantos, hondo) * mix(0.26, 0.86, lleno)
        + 0.44 * exp(-max(hondo, 0.0) / 0.07) * step(0.0, hondo);
    let aro = 0.95 * exp(-pow((r - 0.90) / 0.075, 2.0));
    var densidad = max(max(agua, aro), 0.10);
    densidad *= select(1.0, 0.0, cerca) * step(r, 1.0);
    let fuerza = smoothstep(-0.06, 0.24, densidad - 0.42 * bayer8(vec2<u32>(celda)));
    if (densidad < 0.03 || fuerza <= 0.003) {
        return vec4<f32>(0.0);
    }
    let radio = lado * 0.47 * (0.34 + 0.66 * densidad) * sqrt(fuerza);
    let tapa = smoothstep(0.0, filo, radio) * (1.0 - smoothstep(radio - filo, radio + filo, d));
    let t = smoothstep(0.0, 1.0, clamp(0.5 + (q.x + q.y) * 0.62, 0.0, 1.0));
    let tinta = amanecer(mix(u_rune.params[5].x, u_rune.params[5].y, t));
    let clara = mix(tinta, vec3<f32>(1.0), 0.18 * smoothstep(0.75, 1.0, densidad) * (1.0 - u_rune.params[0].w));
    return rune_from_srgb(vec4<f32>(clara, (0.55 + 0.45 * densidad) * tapa));
}
