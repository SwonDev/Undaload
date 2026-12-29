// Una hoja que se vuelve: el papel se dobla sobre un cilindro que va del canto al lomo, y al final queda del
// otro lado. Lo que no es papel sale transparente, y solo lleva su sombra.
//
// `params`: 0 lo que lleva vuelta, de cero a uno · 1 qué cara (0 las dos, 1 la de delante, 2 la de detrás) ·
// 2 dónde empieza la hoja · 3 su ancho · 4 se vuelve al revés · 5 papel oscuro · 6..8 color del papel, en sRGB.

const PI: f32 = 3.14159265;

struct Vuelta {
    // Por dónde se dobla y con qué radio, desde el lomo.
    doblez: f32,
    radio: f32,
    // Dónde queda el canto suelto.
    canto: f32,
    // De cero a uno, lo que se despega de la página de debajo.
    alto: f32,
};

fn vuelta(y: f32) -> Vuelta {
    let ancho = rune_param(3u);
    let q = clamp(rune_param(0u), 0.0, 1.0);
    let mayor = ancho * 0.11;
    // La esquina de abajo va un poco por delante, como cuando se coge con el dedo.
    let ladeo = (y / u_rune.size.y - 0.5) * 0.09 * ancho * sin(PI * q);
    let pasado = clamp(q * 2.0 * ancho + ladeo, 0.0, 2.0 * ancho);
    let queda = 2.0 * ancho - pasado;
    // Al empezar y al acabar el doblez se cierra: la hoja sale plana y se posa plana.
    let radio = max(min(mayor, min(pasado, queda) / PI), 0.01);
    var v: Vuelta;
    v.radio = radio;
    v.doblez = (queda - PI * radio) * 0.5;
    v.canto = ancho - pasado;
    v.alto = radio / mayor;
    return v;
}

// El punto del dibujo que está a `s` del lomo.
fn sitio(s: f32, y: f32) -> vec2<f32> {
    let desde = rune_param(2u);
    let x = select(desde + s, desde + rune_param(3u) - s, rune_param(4u) > 0.5);
    return vec2<f32>(x, y) / u_rune.size;
}

fn encima(abajo: vec4<f32>, arriba: vec4<f32>) -> vec4<f32> {
    let a = arriba.a + abajo.a * (1.0 - arriba.a);
    if (a <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>((arriba.rgb * arriba.a + abajo.rgb * abajo.a * (1.0 - arriba.a)) / a, a);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = in.uv * u_rune.size;
    let ancho = rune_param(3u);
    let desde = rune_param(2u);
    let cara = u32(rune_param(1u) + 0.5);
    let oscuro = rune_param(5u);
    let papel = vec3<f32>(rune_param(6u), rune_param(7u), rune_param(8u));
    let s = select(p.x - desde, desde + ancho - p.x, rune_param(4u) > 0.5);
    // Una hoja suelta se acaba en su lomo; la de un libro abierto sigue hasta la otra página.
    if (s > ancho || s < select(0.0, -ancho, cara == 2u)) {
        return vec4<f32>(0.0);
    }
    let v = vuelta(p.y);
    let d = s - v.doblez;
    let filo = 1.0 / u_rune.scale;
    let fuerza = mix(0.30, 0.55, oscuro) * v.alto;

    // Donde la hoja no llega, por arriba o por abajo, tampoco hay sombra.
    let hay_hoja = rune_sample(sitio(select(ancho * 0.5, -ancho * 0.5, cara == 2u), p.y)).a;
    let sombra = fuerza * hay_hoja;

    var sale = vec4<f32>(0.0);
    if (cara != 2u) {
        if (d > v.radio) {
            // La sombra del rollo sobre lo que va descubriendo.
            sale = vec4<f32>(0.0, 0.0, 0.0, sombra * exp(-(d - v.radio) / (ancho * 0.05)));
        } else {
            let arco = asin(clamp(d / v.radio, 0.0, 1.0));
            let u = select(v.doblez + v.radio * arco, s, d <= 0.0);
            if (u <= ancho) {
                let c = rune_sample_srgb(sitio(u, p.y));
                let cae = sin(arco);
                sale = vec4<f32>(c.rgb * (1.0 - 0.30 * cae * cae), c.a);
            }
        }
    }
    // La sombra del canto sobre lo que aún está plano.
    if (s < v.canto && v.canto > -ancho) {
        let negro = vec4<f32>(0.0, 0.0, 0.0, sombra * 0.8 * exp(-(v.canto - s) / (ancho * 0.03)));
        if (cara == 2u) {
            sale = negro;
        } else if (cara == 0u) {
            sale = encima(sale, negro);
        }
    }
    if (cara != 1u && d <= v.radio) {
        let arco = asin(clamp(d / v.radio, 0.0, 1.0));
        let u = select(v.doblez + v.radio * (PI - arco), v.doblez + PI * v.radio - d, d <= 0.0);
        let hay = clamp((ancho - u) / filo + 0.5, 0.0, 1.0);
        if (hay > 0.0) {
            var c: vec4<f32>;
            if (cara == 2u) {
                c = rune_sample_srgb(sitio(-u, p.y));
            } else {
                // El revés de una hoja suelta: su papel, con lo de delante al trasluz.
                let trasluz = rune_sample_srgb(sitio(u, p.y));
                c = vec4<f32>(mix(papel, trasluz.rgb, 0.10), trasluz.a);
            }
            // Se oscurece hacia el doblez y coge luz justo antes: así se ve redondo.
            let redondo = clamp(d / v.radio, 0.0, 1.0);
            let lejos = max(-d, 0.0) / (ancho * 0.10);
            let gris = 1.0 - (0.05 + 0.24 * redondo * redondo * redondo) * v.alto;
            let brillo = mix(0.05, 0.09, oscuro) * exp(-pow((redondo - 0.35) * 3.2, 2.0)) * exp(-lejos) * v.alto;
            // El canto suelto se distingue también sobre un papel casi negro.
            let canto = exp(-(ancho - u) * u_rune.scale / 2.0) * mix(-0.06, 0.12, oscuro) * v.alto;
            c = vec4<f32>(clamp(c.rgb * gris + brillo + canto, vec3<f32>(0.0), vec3<f32>(1.0)), c.a * hay);
            sale = encima(sale, c);
        }
    }
    return rune_from_srgb(sale);
}
