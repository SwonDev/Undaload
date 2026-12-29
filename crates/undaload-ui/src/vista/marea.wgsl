// La marea, en tramado ordenado: el agua no se pinta, se cuenta en puntos. La matriz de Bayer
// decide qué puntos se encienden y la densidad da la profundidad.
//
// Parámetros: [0] x = tiempo, y = lado de la celda, z = opacidad, w = bravura ·
// [1..4] tintas (RGBA lineal) · [5] puntero: x, y, fuerza de la estela ·
// [6] x = desde cuán lejos se mira; 0 o 1 es a tamaño natural

const TAU: f32 = 6.2831853;

fn bayer8(p: vec2<u32>) -> f32 {
    let a = p.x ^ p.y;
    let b = p.y;
    let v = ((a & 1u) << 5u) | ((b & 1u) << 4u)
        | (((a >> 1u) & 1u) << 3u) | (((b >> 1u) & 1u) << 2u)
        | (((a >> 2u) & 1u) << 1u) | ((b >> 2u) & 1u);
    return (f32(v) + 0.5) / 64.0;
}

// Amanecer sobre el agua: cuatro tintas repartidas de izquierda a derecha.
fn amanecer(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.0) * 3.0;
    let i = min(u32(x), 2u);
    let a = rune_linear_to_srgb(u_rune.params[1u + i].rgb);
    let b = rune_linear_to_srgb(u_rune.params[2u + i].rgb);
    return mix(a, b, smoothstep(0.0, 1.0, x - f32(i)));
}

// Cobertura de un punto redondo dentro de su celda, suavizada a un píxel de pantalla.
fn punto(p: vec2<f32>, lado: f32, radio: f32) -> f32 {
    let d = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    return 1.0 - smoothstep(radio - filo, radio + filo, d);
}

// Una capa de mar: tres ondas de Gerstner con la dispersión del agua profunda (la velocidad crece
// con la raíz de la longitud), así que las largas adelantan a las cortas y el dibujo nunca se
// repite. Devuelve altura, pendiente y lo afilada que está la cresta.
fn agua(x: f32, t: f32, onda: f32, altura: f32, semilla: f32) -> vec3<f32> {
    let largo = array<f32, 3>(onda, onda * 0.587, onda * 0.331);
    let alto = array<f32, 3>(altura, altura * 0.42, altura * 0.17);
    let sentido = array<f32, 3>(1.0, 1.0, -1.0);
    // La onda de Gerstner empuja el agua hacia la cresta. Para saber la altura en x hay que
    // deshacer ese empuje: con tres pasadas de punto fijo basta.
    var u = x;
    for (var paso = 0; paso < 3; paso++) {
        var empuje = 0.0;
        for (var i = 0; i < 3; i++) {
            let k = TAU / largo[i];
            let a = k * u - sentido[i] * sqrt(k * 26.0) * t + semilla * (f32(i) + 1.0) * 1.7;
            empuje += 0.92 * alto[i] * sin(a);
        }
        u = x + empuje;
    }
    var y = 0.0;
    var pendiente = 0.0;
    var filo = 0.0;
    for (var i = 0; i < 3; i++) {
        let k = TAU / largo[i];
        let a = k * u - sentido[i] * sqrt(k * 26.0) * t + semilla * (f32(i) + 1.0) * 1.7;
        y += alto[i] * cos(a);
        pendiente -= alto[i] * k * sin(a);
        filo += 0.92 * alto[i] * k * cos(a);
    }
    return vec3<f32>(y, pendiente, filo);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let t = u_rune.params[0].x;
    let lado = u_rune.params[0].y;
    let bravura = u_rune.params[0].w;
    let estela = u_rune.params[5];
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    let lejos = max(u_rune.params[6].x, 1.0);
    let q = (celda + 0.5) * lado * lejos;

    var densidad = 0.0;
    var espuma = 0.0;
    var capa = 0.0;
    // De la ola del fondo a la de delante: más cerca, más corta, más densa y más rápida.
    let onda = array<f32, 4>(660.0, 500.0, 372.0, 270.0);
    let altura = array<f32, 4>(17.0, 16.0, 14.0, 11.0);
    let nivel = array<f32, 4>(52.0, 90.0, 130.0, 172.0);
    let cuerpo = array<f32, 4>(0.10, 0.21, 0.38, 0.62);
    for (var i = 0; i < 4; i++) {
        let f = f32(i);
        let ola = agua(q.x + f * 173.0, t * (0.72 + 0.14 * f), onda[i], altura[i] * bravura, f + 1.0);
        // Anillos que se abren donde pasa el puntero; más vivos en las capas cercanas.
        let hasta = length(vec2<f32>(q.x - estela.x, (q.y - estela.y) * 1.6));
        let anillo = estela.z * (3.0 + 2.2 * f) * cos(hasta / 15.0 - t * 5.0) * exp(-hasta / 85.0);
        let hondo = q.y - (nivel[i] - ola.x - anillo);
        // Transición de un par de puntos en la superficie: el contorno se desliza, no salta.
        let dentro = smoothstep(-0.5 * lado * lejos, 0.5 * lado * lejos, hondo);
        // La cara que mira a la luz, a la izquierda, brilla y la otra queda en sombra; al
        // hundirse, la luz se pierde.
        let luz = 1.0 + clamp(1.7 * ola.y, -0.5, 0.75) * exp(-max(hondo, 0.0) / 34.0);
        let cresta = exp(-max(hondo, 0.0) / (4.5 + 7.0 * max(ola.z, 0.0)));
        // Destellos que corren bajo la superficie.
        let brillo = 0.10 * sin(TAU * (q.x / 150.0 - q.y / 62.0) - t * 1.1 + f * 2.0)
            * exp(-max(hondo, 0.0) / 60.0);
        let masa = cuerpo[i] * luz * (0.60 + 0.40 * exp(-max(hondo, 0.0) / 36.0)) + brillo * cuerpo[i] * 2.0
            + (0.62 + 0.55 * max(ola.z, 0.0)) * cresta;
        // Bruma suelta sobre las crestas afiladas.
        let bruma = 0.13 * max(ola.z, 0.0) * exp(min(hondo, 0.0) / 11.0);
        densidad = mix(max(densidad, bruma), masa, dentro);
        espuma = mix(espuma, cresta, dentro);
        capa = mix(capa, f, dentro);
    }

    // El punto no se enciende de golpe: crece según cuánto supera su umbral.
    let fuerza = smoothstep(-0.07, 0.13, densidad - bayer8(vec2<u32>(celda)));
    if (fuerza <= 0.002) {
        return vec4<f32>(0.0);
    }
    // El color cruza el agua en diagonal y se mece con ella.
    let tono = q.x / (u_rune.size.x * lejos) + 0.05 * (capa - 1.5) + 0.05 * sin(TAU * q.x / 900.0 + t * 0.21);
    let radio = lado * mix(0.25, 0.38, espuma) * (0.45 + 0.55 * fuerza);
    let alfa = u_rune.params[0].z * mix(0.58, 1.0, espuma) * fuerza * punto(p, lado, radio);
    return rune_from_srgb(vec4<f32>(amanecer(tono), alfa));
}
