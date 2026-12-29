// El mar de la música: la marea de siempre, movida por lo que suena. Los graves levantan las olas del fondo,
// los medios encrespan las de delante y los agudos les ponen brillo. Sin sonido queda un agua lisa y quieta.
//
// Parámetros: [0] x = tiempo, y = lado de la celda, z = opacidad, w = alto del agua, de 0 a 1 ·
// [1..4] tintas (RGBA lineal) · [5] graves, medios, agudos y fuerza, de 0 a 1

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

fn punto(p: vec2<f32>, lado: f32, radio: f32) -> f32 {
    let d = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    return 1.0 - smoothstep(radio - filo, radio + filo, d);
}

// Tres ondas que no casan nunca: altura y pendiente.
fn ola(x: f32, t: f32, largo: f32, alto: f32, semilla: f32) -> vec2<f32> {
    let largos = array<f32, 3>(largo, largo * 0.587, largo * 0.331);
    let altos = array<f32, 3>(alto, alto * 0.42, alto * 0.18);
    let sentido = array<f32, 3>(1.0, 1.0, -1.0);
    var y = 0.0;
    var pendiente = 0.0;
    for (var i = 0; i < 3; i++) {
        let k = TAU / largos[i];
        let a = k * x - sentido[i] * sqrt(k * 26.0) * t + semilla * (f32(i) + 1.0) * 1.7;
        y += altos[i] * cos(a);
        pendiente -= altos[i] * k * sin(a);
    }
    return vec2<f32>(y, pendiente);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let t = u_rune.params[0].x;
    let lado = u_rune.params[0].y;
    let golpe = u_rune.params[5];
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let q = (celda + 0.5) * lado;
    let alto = u_rune.size.y;

    var densidad = 0.0;
    var espuma = 0.0;
    var capa = 0.0;
    let largo = array<f32, 4>(980.0, 690.0, 470.0, 310.0);
    let nivel = array<f32, 4>(0.30, 0.46, 0.62, 0.78);
    let cuerpo = array<f32, 4>(0.07, 0.13, 0.22, 0.36);
    // Cuánto le toca a cada ola de los graves y de los medios.
    let de_graves = array<f32, 4>(1.0, 0.8, 0.45, 0.25);
    let de_medios = array<f32, 4>(0.15, 0.35, 0.75, 1.0);
    for (var i = 0; i < 4; i++) {
        let f = f32(i);
        let empuje = golpe.x * de_graves[i] + golpe.y * de_medios[i];
        let o = ola(q.x + f * 211.0, t * (0.70 + 0.16 * f), largo[i], 9.0 + 34.0 * empuje * (1.0 - 0.13 * f), f + 1.0);
        let superficie = alto * (nivel[i] + (1.0 - u_rune.params[0].w)) - 26.0 * golpe.x * de_graves[i] - o.x;
        let hondo = q.y - superficie;
        let dentro = smoothstep(-0.5 * lado, 0.5 * lado, hondo);
        let luz = 1.0 + clamp(2.0 * o.y, -0.45, 0.7) * exp(-max(hondo, 0.0) / 40.0);
        let cresta = exp(-max(hondo, 0.0) / (5.0 + 9.0 * empuje));
        // Los agudos corren por la superficie como destellos sueltos.
        let chispa = golpe.z * 0.55 * max(sin(q.x * 0.11 + t * 7.0 + f * 2.1) * sin(q.x * 0.037 - t * 3.0), 0.0)
            * exp(-max(hondo, 0.0) / 16.0);
        let masa = cuerpo[i] * luz * (0.55 + 0.45 * exp(-max(hondo, 0.0) / 60.0))
            + (0.30 + 0.45 * empuje) * cresta + chispa;
        densidad = mix(densidad, masa, dentro);
        espuma = mix(espuma, clamp(cresta + chispa, 0.0, 1.0), dentro);
        capa = mix(capa, f, dentro);
    }

    let fuerza = smoothstep(-0.07, 0.13, densidad - bayer8(vec2<u32>(celda)));
    if (fuerza <= 0.002) {
        return vec4<f32>(0.0);
    }
    let tono = q.x / u_rune.size.x + 0.05 * (capa - 1.5) + 0.04 * sin(TAU * q.x / 900.0 + t * 0.21);
    let radio = lado * mix(0.25, 0.38, espuma) * (0.45 + 0.55 * fuerza);
    let alfa = u_rune.params[0].z * mix(0.58, 1.0, espuma) * fuerza * punto(p, lado, radio);
    return rune_from_srgb(vec4<f32>(amanecer(tono), alfa));
}
