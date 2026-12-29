// El delfín que salta en la marea. No es un sombreador entero: `vista/delfin.rs` lo une a `marea.wgsl`, que se
// queda como está, y así va en su misma rejilla, entre sus olas y con sus tintas. Dónde está y cómo se dobla
// llega ya calculado (`delfin.rs`); la silueta, estirada, en un mapa de distancias (`scripts/delfin.py`).
//
// Parámetros, detrás de los de la marea: [6] y = lo que esta pieza sube por encima del agua, z = ola de la que
// sale, w = largo · [7] x, y, ángulo y curva del cuerpo · [8] x = coletazo, y = hacia dónde salta (1 o -1),
// z = cuánto se ve, w = gravedad · [9] y [10] la salida y la entrada: x, segundos, fuerza y arrastre

// Lo mismo que en `scripts/delfin.py`.
const PERFIL = vec4<f32>(-0.08, 1.16, -0.24, 0.24);
const ALCANCE: f32 = 0.08;
// El punto del cuerpo que sigue la parábola, desde el morro.
const CENTRO: f32 = 0.42;
// Lo que duran las gotas y la corona.
const GOTAS: f32 = 1.05;
const CORONA: f32 = 0.62;

fn azar(n: f32) -> f32 {
    return fract(sin(n * 127.1 + 3.7) * 43758.5453);
}

// La quinta no es una ola: es el agua de aquí delante, un poco por debajo de la última.
fn altura_de(ola: i32) -> f32 {
    return array<f32, 5>(52.0, 90.0, 130.0, 172.0, 212.0)[ola];
}

// Distancia al borde (dentro, positiva) y lo clara que es la piel, con el cuerpo estirado.
fn perfil(s: f32, n: f32) -> vec2<f32> {
    if (s <= PERFIL.x || s >= PERFIL.y || n <= PERFIL.z || n >= PERFIL.w) {
        return vec2<f32>(-ALCANCE, 0.0);
    }
    let zona = u_rune.tex[0].atlas_uv;
    let p = vec2<f32>((s - PERFIL.x) / (PERFIL.y - PERFIL.x), (PERFIL.w - n) / (PERFIL.w - PERFIL.z)) * zona.zw - 0.5;
    let base = floor(p);
    let f = p - base;
    let desde = vec2<i32>(zona.xy);
    let tope = vec2<i32>(zona.zw) - 1;
    let a = clamp(vec2<i32>(base), vec2<i32>(0), tope);
    let b = clamp(vec2<i32>(base) + 1, vec2<i32>(0), tope);
    let x0 = mix(textureLoad(t_tex0, desde + a, 0).rg, textureLoad(t_tex0, desde + vec2<i32>(b.x, a.y), 0).rg, f.x);
    let x1 = mix(textureLoad(t_tex0, desde + vec2<i32>(a.x, b.y), 0).rg, textureLoad(t_tex0, desde + b, 0).rg, f.x);
    let m = mix(x0, x1, f.y);
    return vec2<f32>((m.x - 0.5) * 2.0 * ALCANCE, m.y);
}

// Deshace el salto: lleva el punto al cuerpo estirado. El lomo es un arco de círculo.
fn piel(q: vec2<f32>) -> vec2<f32> {
    let largo = u_rune.params[6].w;
    let cuerpo = u_rune.params[7];
    let hacia = u_rune.params[8].y;
    let d = vec2<f32>((q.x - cuerpo.x) * hacia, cuerpo.y - q.y);
    if (dot(d, d) > largo * largo) {
        return vec2<f32>(-ALCANCE * largo, 0.0);
    }
    let c = cos(cuerpo.z);
    let s = sin(cuerpo.z);
    let radio = largo / cuerpo.w;
    let e = vec2<f32>(d.x * c + d.y * s, d.y * c - d.x * s + radio);
    let a_lo_largo = CENTRO - radio * atan2(e.x, e.y) / largo;
    // La cola va por su cuenta: da el golpe después que el cuerpo.
    let k = clamp((a_lo_largo - 0.55) / 0.5, 0.0, 1.3);
    let m = perfil(a_lo_largo, (length(e) - radio) / largo - u_rune.params[8].x * k * k);
    return vec2<f32>(m.x * largo, m.y);
}

// Lo que salta en un sitio: gotas en tiro parabólico y una corona de espuma que se abre y cae.
fn salpica(q: vec2<f32>, golpe: vec4<f32>, semilla: f32, gotas: i32) -> f32 {
    let t = golpe.y;
    let pie = altura_de(i32(u_rune.params[6].z)) + 4.0;
    if (t <= 0.0 || t >= GOTAS || abs(q.x - golpe.x) > 230.0) {
        return 0.0;
    }
    let g = u_rune.params[8].w;
    let talla = sqrt(u_rune.params[6].w / 150.0);
    let fuerza = golpe.z;
    var hay = 0.0;
    for (var i = 0; i < gotas; i++) {
        let n = semilla + f32(i);
        let a = azar(n);
        let b = azar(n + 0.37);
        let suyo = t - 0.20 * azar(n + 0.71);
        if (suyo > 0.0) {
            let lado = 2.0 * a - 1.0;
            let v = vec2<f32>(golpe.w + lado * (52.0 + 46.0 * b) * fuerza,
                (150.0 + 210.0 * b * (1.0 - 0.45 * abs(lado))) * fuerza * talla);
            let donde = vec2<f32>(golpe.x + lado * 13.0 + v.x * suyo, pie - v.y * suyo + 0.5 * g * suyo * suyo);
            let r = (5.6 - 2.6 * b) * (1.0 - 0.40 * min(suyo / 0.8, 1.0));
            let d = q - donde;
            hay = max(hay, 1.25 * exp(-dot(d, d) / (r * r)));
        }
    }
    if (t < CORONA) {
        // La corona: dos láminas que se abren hacia fuera, deshilachadas, y una lengua baja en medio.
        let u = t / CORONA;
        let alto = 62.0 * fuerza * talla * 4.0 * u * (1.0 - u) * (1.0 - 0.25 * u);
        let sube = (pie - q.y) / max(alto, 1.0);
        let alza = clamp(sube, 0.0, 1.0);
        let lado = abs(q.x - golpe.x - 0.4 * golpe.w * t) / ((7.0 + 40.0 * pow(u, 0.7)) * talla);
        let columna = floor(q.x / u_rune.params[0].y) + semilla;
        let peine = 0.45 + 0.35 * azar(columna) + 0.20 * azar(floor(columna / 3.0) + 9.0);
        let lamina = exp(-pow((lado - 0.62 - 0.55 * alza) / 0.24, 2.0)) * smoothstep(-0.12, 0.18, peine - sube);
        let lengua = 0.55 * exp(-pow(lado / 0.6, 2.0)) * (1.0 - smoothstep(0.05, 0.42, alza));
        hay = max(hay, 1.05 * (1.0 - 0.55 * u) * (lamina + lengua) * step(-0.4, sube));
    }
    return hay;
}

// El delfín y sus gotas, por delante de las olas de detrás y por detrás de las que faltan.
fn salta(q: vec2<f32>, antes: vec3<f32>, ola: f32) -> vec3<f32> {
    let lado = u_rune.params[0].y;
    let ve = u_rune.params[8].z;
    let p = piel(q);
    // Un hueco alrededor lo despega de los puntos de detrás.
    var hay = vec3<f32>(antes.xy * (1.0 - ve * smoothstep(-1.9 * lado, -0.9 * lado, p.x)), antes.z);
    let dentro = ve * smoothstep(-0.55 * lado, 0.55 * lado, p.x);
    hay = mix(hay, vec3<f32>(mix(1.10, 0.40, p.y), mix(0.92, 0.50, p.y), ola), dentro);
    let agua = ve * max(salpica(q, u_rune.params[9], 1.0, 16), salpica(q, u_rune.params[10], 41.0, 22));
    return vec3<f32>(max(hay.x, agua), max(hay.y, min(agua, 1.0)), hay.z);
}

// Lo que se levanta el agua: se abomba antes del golpe y después se abre en anillos.
fn anillos(x: f32, golpe: vec4<f32>) -> f32 {
    let t = golpe.y;
    let d = abs(x - golpe.x);
    if (t <= -0.18) {
        return 0.0;
    }
    if (t < 0.0) {
        return 9.0 * golpe.z * smoothstep(-0.18, 0.0, t) * exp(-pow(d / 34.0, 2.0));
    }
    let va = d - 95.0 * t;
    return 13.0 * golpe.z * exp(-1.9 * t - d / 190.0) * cos(va / 13.5) * exp(-pow(va / (30.0 + 34.0 * t), 2.0));
}

fn empuje(x: f32, ola: i32) -> f32 {
    let cerca = max(1.0 - 0.34 * abs(f32(ola) - u_rune.params[6].z), 0.0) * u_rune.params[8].z;
    return cerca * (anillos(x, u_rune.params[9]) + anillos(x, u_rune.params[10]));
}

// El que sale del agua de aquí delante: por encima de todas las olas, y cortado por donde está el agua.
fn salta_delante(q: vec2<f32>, antes: vec3<f32>, t: f32, bravura: f32) -> vec3<f32> {
    let ola = agua(q.x + 519.0, t * 1.14, 270.0, 11.0 * bravura, 4.0);
    let filo = altura_de(4) - ola.x - empuje(q.x, 3) - q.y;
    let lado = u_rune.params[0].y;
    return mix(antes, salta(q, antes, 3.0), smoothstep(-0.5 * lado, 0.5 * lado, filo));
}
