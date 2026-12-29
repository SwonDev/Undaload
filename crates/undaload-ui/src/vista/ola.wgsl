// La ola de la app, viva: los puntos del icono y sus propias curvas (`scripts/icono.py`), con el agua
// corriendo. Las curvas llegan en un mapa de distancias; aquí se mueven.
//
// Todo da vueltas enteras en `VUELTA` segundos: el bucle no tiene costura.
//
// Parámetros: [0] x = tiempo, y = lado de la celda, z = opacidad, w = cuánto ha nacido ·
// [1..4] tintas (RGBA lineal) · [5] onda del puntero: x, y, edad, fuerza ·
// [6] x = blanco de la espuma

const TAU: f32 = 6.2831853;
const VUELTA: f32 = 12.0;
// Lo que se ve de la ola, en piezas de icono: de aquí a aquí a lo ancho, y desde aquí a lo alto.
const IZQUIERDA: f32 = -0.25;
const DERECHA: f32 = 1.25;
const ARRIBA: f32 = 0.05;
const ALCANCE: f32 = 0.25;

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

// Un piso del mapa, suavizado entre los cuatro vecinos. Con las funciones de Rune, según la pantalla,
// los números llegarían pasados por la curva de sRGB.
fn mapa(q: vec2<f32>, piso: f32) -> vec3<f32> {
    let zona = u_rune.tex[0].atlas_uv;
    let medida = vec2<f32>(zona.z, zona.w * 0.5);
    let p = vec2<f32>((q.x - IZQUIERDA) / (DERECHA - IZQUIERDA), q.y) * medida - 0.5;
    let base = floor(p);
    let f = p - base;
    let desde = vec2<i32>(zona.xy + vec2<f32>(0.0, piso * medida.y));
    let tope = vec2<i32>(medida) - 1;
    let a = clamp(vec2<i32>(base), vec2<i32>(0), tope);
    let b = clamp(vec2<i32>(base) + 1, vec2<i32>(0), tope);
    let x0 = mix(textureLoad(t_tex0, desde + a, 0).rgb, textureLoad(t_tex0, desde + vec2<i32>(b.x, a.y), 0).rgb, f.x);
    let x1 = mix(textureLoad(t_tex0, desde + vec2<i32>(a.x, b.y), 0).rgb, textureLoad(t_tex0, desde + b, 0).rgb, f.x);
    return mix(x0, x1, f.y);
}

// Una de las olas de delante: a qué altura va en `x`. Pasan hacia la derecha.
fn filo(x: f32, alto: f32, vaiven: f32, largo: f32, fase: f32, t: f32, vueltas: f32) -> f32 {
    return alto + vaiven * cos(TAU * (x / largo - vueltas * t) - fase)
        + 0.3 * vaiven * cos(TAU * (x / (largo * 0.41) - (2.0 * vueltas + 1.0) * t) + 2.0 * fase);
}

// Una gota que salta del labio, sube y cae: su luz en `q`.
fn gota(q: vec2<f32>, t: f32, vueltas: f32, retraso: f32, desde: vec2<f32>, salto: vec2<f32>) -> f32 {
    let p = fract(vueltas * t + retraso) * 2.2;
    if (p >= 1.0) {
        return 0.0;
    }
    let donde = desde + salto * p + vec2<f32>(0.0, 0.42) * p * p;
    let d = length(q - donde) / mix(0.030, 0.018, p);
    return exp(-d * d) * smoothstep(0.0, 0.12, p) * smoothstep(1.0, 0.7, p);
}

// El agua en un sitio: cuánto moja, densidad y espuma.
fn agua(q0: vec2<f32>, t: f32, celda: f32) -> vec3<f32> {
    // La cresta respira: cuanto más arriba, más se mece. La base no se mueve.
    let alza = smoothstep(0.86, 0.12, q0.y);
    let vaiven = TAU * 3.0 * t;
    var q = q0 - alza * vec2<f32>(0.016 * sin(vaiven + 2.2 * q0.y), 0.011 * sin(vaiven + 1.3 - 1.8 * q0.x));
    // La onda del puntero empuja el agua hacia fuera.
    let onda = u_rune.params[5];
    let hacia = q0 - onda.xy;
    let lejos = max(length(hacia), 0.001);
    let anillo = onda.w * exp(-pow((lejos - 0.85 * onda.z) / 0.075, 2.0)) * exp(-1.5 * onda.z);
    q -= 0.05 * anillo * hacia / lejos;

    let a = mapa(q, 0.0);
    let b = mapa(q, 1.0);
    let borde = (a.x - 0.5) * 2.0 * ALCANCE;
    let linde = (a.y - 0.5) * 2.0 * ALCANCE;
    // La espuma: olitas que suben por el lomo y corren hasta la punta del labio.
    let corre = 0.5 + 0.5 * cos(TAU * (3.0 * b.z - 4.0 * t));
    let grano = cos(TAU * (8.0 * b.z - 7.0 * t)) * cos(TAU * (a.z / 0.075 + 3.0 * t));
    let llena = smoothstep(1.0, 0.40, q.y);
    let espuma = (0.18 + 0.82 * exp(-a.z / 0.06)) * llena * (0.30 + 0.90 * corre);
    let blanca = vec2<f32>((0.36 + 0.62 * llena) * (0.66 + 0.40 * corre) + 0.12 * grano, espuma + 0.12 * grano);
    // La cara: hilos que siguen el tubo y trepan por él hacia el labio.
    let hilo = pow(0.5 + 0.5 * cos(TAU * (b.x / 0.092 + 1.6 * b.y + 5.0 * t)), 1.3);
    let trepa = 0.5 + 0.5 * cos(TAU * (2.0 * b.y + 4.0 * t));
    let cara = vec2<f32>(0.22 + (0.42 + 0.48 * trepa) * hilo * exp(-b.x / 0.38), 0.45 * exp(-b.x / 0.02) * (0.6 + 0.6 * trepa));
    var luz = mix(cara, blanca, smoothstep(-0.5 * celda, 0.5 * celda, linde));
    var moja = smoothstep(-0.5 * celda, 0.5 * celda, borde);

    // Las dos olas de delante, que pasan.
    for (var i = 0; i < 2; i++) {
        let detras = i == 0;
        let y = select(filo(q0.x, 0.895, 0.022, 0.60, 0.2, t, 4.0), filo(q0.x, 0.80, 0.034, 0.86, 2.0, t, 2.0), detras);
        let hondo = q0.y - 0.02 * anillo - y;
        let cresta = exp(-max(hondo, 0.0) / 0.022);
        let suya = vec2<f32>(select(0.44, 0.30, detras) + 0.80 * cresta, 0.75 * cresta);
        let dentro = smoothstep(-0.5 * celda, 0.5 * celda, hondo);
        luz = mix(luz, suya, dentro);
        moja = max(moja, dentro);
    }

    // Gotas de espuma.
    let salta = gota(q0, t, 3.0, 0.0, vec2<f32>(0.80, 0.20), vec2<f32>(0.24, -0.26))
        + gota(q0, t, 2.0, 0.42, vec2<f32>(0.60, 0.15), vec2<f32>(0.22, -0.30))
        + gota(q0, t, 3.0, 0.61, vec2<f32>(0.88, 0.32), vec2<f32>(0.18, -0.20));
    luz = mix(luz, vec2<f32>(1.0, 0.9), min(salta, 1.0) * (1.0 - moja));
    moja = max(moja, min(1.3 * salta, 1.0));

    // Sin cuadro alrededor, el mar se deshace en los bordes.
    let orilla = smoothstep(IZQUIERDA, 0.02, q0.x) * smoothstep(DERECHA, 0.98, q0.x) * smoothstep(1.0, 0.88, q0.y);
    return vec3<f32>(moja, luz.x * orilla + 0.5 * anillo * moja, (luz.y + 0.5 * anillo) * orilla);
}

// El punto de una celda: radio en celdas, espuma y luz.
fn punto_de(celda: vec2<f32>, lado: f32, t: f32) -> vec3<f32> {
    let q = sitio(celda, lado);
    let a = agua(q, t, lado * (DERECHA - IZQUIERDA) / u_rune.size.x);
    let fuerza = smoothstep(-0.02, 0.34, a.y - 0.5 * bayer8(vec2<u32>(celda)));
    let lleno = min(1.0, 0.60 * min(a.y, 1.0) + 0.5 * a.z);
    let radio = 0.47 * (0.42 + 0.58 * lleno) * sqrt(fuerza * smoothstep(0.18, 0.85, a.x));
    return vec3<f32>(radio * smoothstep(0.05, 0.10, radio), clamp(a.z, 0.0, 1.0), min(1.0, 1.15 * a.y + a.z));
}

fn sitio(celda: vec2<f32>, lado: f32) -> vec2<f32> {
    let k = (DERECHA - IZQUIERDA) / u_rune.size.x;
    return (celda + 0.5) * lado * k + vec2<f32>(IZQUIERDA, ARRIBA);
}

fn tapado(d: f32, radio: f32) -> f32 {
    let filo = 0.5 / u_rune.scale;
    return smoothstep(0.0, filo, radio) * (1.0 - smoothstep(radio - filo, radio + filo, d));
}

fn tinta(celda: vec2<f32>, lado: f32, d: vec3<f32>, tapa: f32) -> vec4<f32> {
    let q = sitio(celda, lado);
    let tono = amanecer(1.02 * q.x - 0.02 + 0.12 * (q.y - 0.5));
    let color = mix(tono, vec3<f32>(1.0), u_rune.params[6].x * d.y);
    return vec4<f32>(color, u_rune.params[0].z * (0.42 + 0.58 * d.z) * tapa);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let t = u_rune.params[0].x / VUELTA;
    let lado = u_rune.params[0].y;
    let nace = u_rune.params[0].w;
    let p = in.uv * u_rune.size;
    let celda = floor(p / lado);
    if (nace >= 1.0) {
        let centro = (celda + 0.5) * lado;
        let d = punto_de(celda, lado, t);
        let tapa = tapado(length(p - centro), d.x * lado);
        if (tapa <= 0.002) {
            return vec4<f32>(0.0);
        }
        return rune_from_srgb(tinta(celda, lado, d, tapa));
    }
    // Al nacer cada punto sube por su columna, desde el agua hasta su sitio: aquí puede estar pasando
    // cualquiera de ellos.
    let filas = i32(floor(u_rune.size.y / lado));
    let superficie = (0.86 - ARRIBA) * u_rune.size.x / (DERECHA - IZQUIERDA);
    var sale = vec4<f32>(0.0);
    for (var j = 0; j < filas; j++) {
        let suya = vec2<f32>(celda.x, f32(j));
        let q = sitio(suya, lado);
        // Primero el mar, luego la ola de la base a la punta; y la barre de izquierda a derecha.
        let turno = clamp(0.62 * (1.0 - q.y) + 0.30 * clamp(q.x, 0.0, 1.0) + 0.10 * bayer8(vec2<u32>(suya)), 0.0, 1.0);
        let va = clamp((nace - 0.52 * turno) / 0.48, 0.0, 1.0);
        if (va <= 0.0) {
            continue;
        }
        // Llega, se pasa un poco y vuelve, como el agua.
        let falta = va - 1.0;
        let sube = 1.0 + 1.9 * falta * falta * falta + 0.9 * falta * falta;
        let meta = (f32(j) + 0.5) * lado;
        let y = mix(max(superficie, meta + 2.0 * lado), meta, sube);
        if (abs(p.y - y) > 0.6 * lado) {
            continue;
        }
        let d = punto_de(suya, lado, t);
        let tapa = tapado(length(p - vec2<f32>((celda.x + 0.5) * lado, y)), d.x * lado) * smoothstep(0.0, 0.25, va);
        if (tapa > sale.a) {
            sale = tinta(suya, lado, d, tapa);
        }
    }
    if (sale.a <= 0.002) {
        return vec4<f32>(0.0);
    }
    return rune_from_srgb(sale);
}
