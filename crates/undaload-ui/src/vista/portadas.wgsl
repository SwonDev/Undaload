// Una portada propia: la escena de una obra hecha de puntos, que asoma del agua con las tintas del tema. De la
// misma familia que la ola del icono y la marea.
//
// La escena llega en un mapa (`undaload-estampas`): en el rojo, quien sale; en el verde, lo de detrás, que
// ocupa cuatro veces ese ancho y va en dos mitades, una sobre otra.
//
// Parámetros: [0] x = lado de la celda, y = lo que ocupa a lo ancho quien sale (0: se corta donde toque),
// z = semilla (de 0 a 1), w = por dónde va la ola que la recorre, de 0 a 1; en 1 ya ha pasado · [1..4] tintas
// (RGBA lineal) · [5] x e y = de qué tinta a qué tinta va, z = cuánto se apaga abajo, donde va el título,
// w = blanco de lo más vivo · [6] x = 1 si la escena llega con la ola y 2 si se la lleva, sin agua ni cielo, y = hasta dónde está llena, de 0 a 1,
// z = cuántas celdas se corre todo a la derecha

const TAU: f32 = 6.2831853;
// Ancho por alto de lo que ocupa quien sale.
const FORMA: f32 = 1.6129;

fn bayer8(p: vec2<u32>) -> f32 {
    let a = p.x ^ p.y;
    let b = p.y;
    let v = ((a & 1u) << 5u) | ((b & 1u) << 4u)
        | (((a >> 1u) & 1u) << 3u) | (((b >> 1u) & 1u) << 2u)
        | (((a >> 2u) & 1u) << 1u) | ((b >> 2u) & 1u);
    return (f32(v) + 0.5) / 64.0;
}

// Un sitio del amanecer, de la primera tinta (0) a la última (3): entre dos cualesquiera se pasa por las
// de en medio, y así no sale gris.
fn amanecer(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 3.0);
    let i = min(u32(x), 2u);
    let a = rune_linear_to_srgb(u_rune.params[1u + i].rgb);
    let b = rune_linear_to_srgb(u_rune.params[2u + i].rgb);
    return mix(a, b, x - f32(i));
}

// Un número de 0 a 1 que depende de la obra y no se parece al siguiente.
fn suerte(n: f32) -> f32 {
    return fract(sin(u_rune.params[0].z * 91.7 + n * 47.3) * 4375.85);
}

// Un trozo del mapa, con `canal` 0 para quien sale y 1 para lo de detrás. `p` va en puntos dentro del trozo.
fn leer(p: vec2<f32>, esquina: vec2<f32>, mide: vec2<f32>, canal: u32) -> f32 {
    let q = p - 0.5;
    let base = floor(q);
    let f = q - base;
    let tope = vec2<i32>(mide) - 1;
    let a = clamp(vec2<i32>(base), vec2<i32>(0), tope) + vec2<i32>(esquina);
    let b = clamp(vec2<i32>(base) + 1, vec2<i32>(0), tope) + vec2<i32>(esquina);
    let v = vec4<f32>(
        textureLoad(t_tex0, a, 0)[canal],
        textureLoad(t_tex0, vec2<i32>(b.x, a.y), 0)[canal],
        textureLoad(t_tex0, vec2<i32>(a.x, b.y), 0)[canal],
        textureLoad(t_tex0, b, 0)[canal],
    );
    let luz = mix(mix(v.x, v.y, f.x), mix(v.z, v.w, f.x), f.y);
    return rune_linear_to_srgb(vec3<f32>(luz)).x;
}

// Cuántos puntos pide la escena en ese sitio: de 0 a 1 va quien sale, y lo de detrás sigue por los lados.
fn escena(q: vec2<f32>) -> f32 {
    if (q.y <= 0.0 || q.y >= 1.0) {
        return 0.0;
    }
    let zona = u_rune.tex[0].atlas_uv;
    var densidad = 0.0;
    if (q.x > 0.0 && q.x < 1.0) {
        densidad = leer(q * zona.zw, zona.xy, zona.zw, 0u);
    }
    let x = (q.x + 1.5) * 0.5;
    if (x > 0.0 && x < 2.0) {
        let mitad = floor(x);
        let mide = zona.zw * vec2<f32>(1.0, 0.5);
        densidad = max(densidad, leer(vec2<f32>(x - mitad, q.y) * mide, zona.xy + vec2<f32>(0.0, mitad * mide.y), mide, 1u));
    }
    return densidad;
}

fn punto(p: vec2<f32>, lado: f32, radio: f32) -> f32 {
    let d = length((fract(p / lado) - 0.5) * lado);
    let filo = 0.5 / u_rune.scale;
    return smoothstep(0.0, filo, radio) * (1.0 - smoothstep(radio - filo, radio + filo, d));
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let lado = u_rune.params[0].x;
    let pasa = u_rune.params[0].w;
    let p = in.uv * u_rune.size;
    // Corrido unas celdas enteras, todo lo dibujado es lo mismo en otro sitio. La ola que lo recorre, no.
    let corre = vec2<f32>(u_rune.params[6].z, 0.0);
    let celda = floor(p / lado) - corre;
    let centro = (celda + 0.5) * lado;
    // En altos de portada: así el dibujo es el mismo en una tarjeta que en una franja.
    let alto = u_rune.size.y;
    let ancho = u_rune.size.x / alto;
    let q = centro / alto;

    // La ola entra por la izquierda, empuja lo que encuentra y se va.
    var golpe = 0.0;
    if (pasa < 1.0) {
        let frente = mix(-0.35, ancho + 0.35, pasa) + 0.07 * sin(TAU * (q.y * 1.3 - pasa * 2.0));
        let d = q.x + corre.x * lado / alto - frente;
        golpe = select(exp(-d * d / 0.030), exp(-d * d / 0.004), d > 0.0);
        // Detrás deja unas olitas.
        golpe += 0.35 * exp(min(d, 0.0) * 3.0) * smoothstep(0.0, -0.1, d) * (0.5 + 0.5 * cos(TAU * d / 0.16)) * (1.0 - pasa);
    }

    // Cada obra coloca su escena a su manera: tamaño, sitio y hacia dónde mira.
    // Si abajo va el título, todo sube para dejarle el agua.
    let suelo = mix(0.86, 0.72, step(0.01, u_rune.params[5].z));
    var grande = (suelo - 0.08) * mix(0.90, 1.06, suerte(1.0));
    // En un sitio estrecho, encoge hasta que quepa casi entero.
    let ocupa = u_rune.params[0].y;
    if (ocupa > 0.0) {
        grande = min(grande, 1.16 * ancho / (ocupa * FORMA));
    }
    let sobra = max(ancho - grande * FORMA, 0.0);
    // En una franja ancha se va a la derecha; en una tarjeta, al centro.
    let donde = ancho * 0.5 + (suerte(2.0) - 0.5) * 0.30 * sobra + 0.27 * max(ancho - 2.2, 0.0);
    var m = vec2<f32>((q.x - donde) / (grande * FORMA) + 0.5, (q.y - suelo) / grande + 1.0);
    m += golpe * vec2<f32>(-0.05, 0.05);
    var densidad = escena(m);
    // Al llegar, la ola la va dejando a su paso.
    let se_va = u_rune.params[6].x > 1.5;
    if (se_va) {
        densidad *= smoothstep(-0.02, 0.10, q.x + corre.x * lado / alto - mix(-0.35, ancho + 0.35, pasa));
    } else if (u_rune.params[6].x > 0.5 && pasa < 1.0) {
        densidad *= smoothstep(0.02, -0.10, q.x + corre.x * lado / alto - mix(-0.35, ancho + 0.35, pasa));
    }
    // Lo que falta por bajar, apenas se adivina.
    densidad *= mix(0.55, 1.0, smoothstep(-0.02, 0.02, q.y - mix(suelo, 0.04, u_rune.params[6].y)));

    // El cielo: casi nada, más hacia el horizonte, y unas estrellas.
    let horizonte = 0.16 * smoothstep(0.35, suelo, q.y);
    let astro = fract(sin(dot(celda, vec2<f32>(12.99, 78.23)) + suerte(3.0) * 40.0) * 43758.5);
    let cielo = max(horizonte, 0.42 * step(0.9935, astro) * step(q.y, 0.6));
    densidad = select(max(densidad, cielo), densidad, se_va);

    // El agua por delante: dos olas, cada obra con las suyas.
    var espuma = 0.0;
    for (var i = 0; i < 2; i++) {
        let f = f32(i);
        let largo = mix(0.55, 0.95, suerte(4.0 + f));
        let fase = TAU * suerte(6.0 + f);
        let y = suelo - 0.05 + 0.085 * f + 0.030 * cos(TAU * q.x / largo + fase) + 0.010 * cos(TAU * q.x / (largo * 0.41) + 2.0 * fase)
            - 0.07 * golpe;
        let hondo = q.y - y;
        let dentro = smoothstep(-0.5 * lado / alto, 0.5 * lado / alto, hondo);
        let cresta = exp(-max(hondo, 0.0) / 0.022);
        densidad = mix(densidad, select(0.24 + 0.14 * f + 0.62 * cresta, 0.0, se_va), dentro);
        espuma = mix(espuma, cresta, dentro);
    }

    let vivo = min(1.0, densidad + 0.45 * golpe * step(0.05, densidad));
    let fuerza = smoothstep(-0.06, 0.24, vivo - 0.46 * bayer8(vec2<u32>(celda + vec2<f32>(512.0, 0.0)) + vec2<u32>(u32(suerte(8.0) * 8.0), 0u)));
    if (vivo < 0.03 || fuerza <= 0.003) {
        return vec4<f32>(0.0);
    }
    let radio = lado * 0.47 * (0.34 + 0.66 * vivo) * sqrt(fuerza) * (1.0 + 0.12 * golpe);
    let tapa = punto(p, lado, min(radio, 0.5 * lado));
    if (tapa <= 0.002) {
        return vec4<f32>(0.0);
    }
    // De una tinta a la otra, en diagonal; cada obra la gira un poco.
    let giro = mix(0.15, 0.55, suerte(9.0));
    let t = smoothstep(0.0, 1.0, clamp(q.x / ancho * (1.0 - giro) + q.y * giro + 0.35 * golpe, 0.0, 1.0));
    let tinta = amanecer(mix(u_rune.params[5].x, u_rune.params[5].y, t));
    let claro = mix(tinta, vec3<f32>(1.0), u_rune.params[5].w * clamp(0.5 * espuma + golpe + 0.5 * smoothstep(0.8, 1.0, densidad), 0.0, 1.0));
    // Abajo va el título.
    let apaga = 1.0 - u_rune.params[5].z * smoothstep(suelo - 0.16, suelo + 0.08, q.y);
    return rune_from_srgb(vec4<f32>(claro, (0.52 + 0.48 * vivo) * tapa * apaga));
}
