//! De siete colores a un tema entero: lo que un tema de la persona no dice lo pone la app, con los pasos de los suyos.
//!
//! Lo que aquí queda legible lo es sobre fondos opacos. Con el escritorio detrás vuelve a mirarlo
//! [`crate::theme::Tokens`], igual que con los de serie.

use rune::Color;

use super::{ESTADOS_CLARO, ESTADOS_OSCURO, Paleta, hex};
use crate::transparencia::{MINIMO, Peor, en_srgb, legible};

/// Lo que elige la persona en claro o en oscuro.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Siete {
    /// El fondo de la ventana.
    pub pagina: Color,
    /// El texto.
    pub tinta: Color,
    /// Botones y enlaces.
    pub acento: Color,
    /// La ola, de izquierda a derecha.
    pub aguas: [Color; 4],
}

impl Siete {
    /// Los siete de una paleta ya hecha.
    pub fn de(p: &Paleta) -> Self {
        Self {
            pagina: p.fondos[1],
            tinta: p.tintas[0],
            acento: p.acento,
            aguas: p.ola,
        }
    }
}

/// Cuánta luz se separa cada superficie de la página: la media de los diez temas de serie. Va escrita y no calculada
/// para que tocar uno de aquellos no cambie los de la persona.
const PASOS_OSCURO: [f32; 6] = [-0.0184, 0.0, 0.0363, 0.0727, 0.1059, 0.14];
const PASOS_CLARO: [f32; 6] = [-0.0178, 0.0, 0.0448, 0.0239, 0.004, 0.0539];
/// Qué parte del color de la página guarda cada una. En claro, al subir la luz se perdería y todos parecerían blancos.
const COLOR_CLARO: [f32; 6] = [1.1, 1.0, 0.66, 0.8, 0.95, 0.35];

/// Entre qué luces puede estar la página, y su color como mucho: más, y no se lee encima.
const PAGINA_OSCURA: (f32, f32, f32) = (0.10, 0.30, 0.045);
const PAGINA_CLARA: (f32, f32, f32) = (0.88, 0.985, 0.065);

/// Lo que tienen que separarse dos aguas para que la ola no parezca de un solo color.
const ENTRE_AGUAS: f32 = 0.08;
/// Por debajo de esto, tras abrirlas, no se distinguen: se reparten.
const CASI_IGUALES: f32 = 0.06;

/// Qué estados son el aviso y el error, en el orden de la paleta.
const AVISO_Y_ERROR: [usize; 2] = [1, 2];
/// Lo que se separa de ellos el color de lo que avanza: menos, y una barra que va bien parece que ha fallado.
const SIN_CONFUNDIR: f32 = 0.10;
/// Lo mismo para quien no distingue el rojo del verde. Ve menos colores: lo que queda es sobre todo la luz.
const SIN_ROJO_NI_VERDE: f32 = 0.06;
/// Cómo ve los colores quien no tiene el cono del rojo, y quien no tiene el del verde (Machado, Oliveira y Fernandes,
/// 2009), sobre la luz de cada componente.
const SIN_UN_CONO: [[[f32; 3]; 3]; 2] = [
    [
        [0.152_286, 1.052_583, -0.204_868],
        [0.114_503, 0.786_281, 0.099_216],
        [-0.003_882, -0.048_116, 1.051_998],
    ],
    [
        [0.367_322, 0.860_646, -0.227_968],
        [0.280_085, 0.672_501, 0.047_413],
        [-0.011_820, 0.042_940, 0.968_881],
    ],
];

/// Luz, color y tono, en OKLCH.
fn lch(c: Color) -> [f32; 3] {
    let [l, a, b, _] = c.to_oklab();
    [l, a.hypot(b), b.atan2(a)]
}

fn de_lch(l: f32, c: f32, h: f32) -> Color {
    Color::from_oklab_mapped([l.clamp(0.0, 1.0), c * h.cos(), c * h.sin(), 1.0])
}

/// Cuánto se distinguen dos colores: 0,02 es lo que se empieza a notar.
pub(super) fn separacion(a: Color, b: Color) -> f32 {
    let [a, b] = [a.to_oklab(), b.to_oklab()];
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

fn sin_un_cono(c: Color, cual: &[[f32; 3]; 3]) -> Color {
    let [r, g, b] = cual.map(|[r, g, b]| (r * c.r + g * c.g + b * c.b).clamp(0.0, 1.0));
    Color { r, g, b, a: c.a }
}

/// Cuánto le sobra a `c` para no confundirse con el aviso ni con el error, lo mire quien lo mire. Desde 1 no se confunde.
fn holgura(c: Color, estados: &[Color; 4]) -> f32 {
    let mut menor = f32::MAX;
    for otro in AVISO_Y_ERROR.map(|i| estados[i]) {
        menor = menor.min(separacion(c, otro) / SIN_CONFUNDIR);
        for cono in &SIN_UN_CONO {
            let [c, otro] = [c, otro].map(|c| sin_un_cono(c, cono));
            menor = menor.min(separacion(c, otro) / SIN_ROJO_NI_VERDE);
        }
    }
    menor
}

/// El color de lo que avanza, apartado lo justo del aviso y del error si se les parece. Busca alrededor, cada vez un poco más
/// lejos, entre los que `se_lee`: el primero que ya no se confunde es el que menos cambia.
fn aparte(c: Color, estados: &[Color; 4], se_lee: impl Fn(Color) -> bool) -> Color {
    const PASO: f32 = 0.01;
    const VUELTAS: u8 = 40;
    let mut mejor = (holgura(c, estados), c);
    let [luz, color, tono] = lch(c);
    let (sen, cos) = tono.sin_cos();
    for vuelta in 1..=VUELTAS {
        if mejor.0 >= 1.0 {
            break;
        }
        let lejos = f32::from(vuelta) * PASO;
        // Más o menos luz, más o menos color y a un lado o al otro del tono.
        for hacia in 0..27_u8 {
            let [l, c, h] = [hacia / 9, hacia / 3 % 3, hacia % 3].map(|n| f32::from(n) - 1.0);
            let largo = (l * l + c * c + h * h).sqrt();
            if largo == 0.0 {
                continue;
            }
            let [l, c, h] = [l, c, h].map(|n| n / largo * lejos);
            let nueva = luz + l;
            if !(0.05..0.98).contains(&nueva) {
                continue;
            }
            let c = color + c;
            let (a, b) = (c * cos - h * sen, c * sen + h * cos);
            let otro = Color::from_oklab_mapped([nueva, a, b, 1.0]);
            let suya = holgura(otro, estados);
            if suya > mejor.0 && se_lee(otro) {
                mejor = (suya, otro);
            }
        }
    }
    mejor.1
}

/// La paleta entera.
pub fn paleta(de: &Siete, oscuro: bool) -> Paleta {
    let (menos, mas, tope) = if oscuro { PAGINA_OSCURA } else { PAGINA_CLARA };
    let [luz, color, tono] = lch(de.pagina);
    let (luz, color) = (luz.clamp(menos, mas), color.min(tope));
    let fondos: [Color; 6] = std::array::from_fn(|i| {
        if oscuro {
            de_lch((luz + PASOS_OSCURO[i]).max(0.03), color, tono)
        } else {
            de_lch(
                (luz + PASOS_CLARO[i]).min(0.992),
                color * COLOR_CLARO[i],
                tono,
            )
        }
    });
    let sobre_todo = Peor::de(fondos.map(en_srgb));
    let se_lee = |c: Color, minimo: f32| legible(c, &sobre_todo, minimo, oscuro);

    let tinta = se_lee(de.tinta, 10.0);
    let [viva, tinte, suyo] = lch(tinta);
    let panel = lch(fondos[2])[0];
    // Hacia el panel, que es donde más se lee: lo secundario pesa menos sin cambiar de color.
    let apagada = |cuanto: f32, color: f32| de_lch(viva + (panel - viva) * cuanto, color, suyo);
    let tintas = [
        tinta,
        se_lee(apagada(0.32, (tinte * 1.2).min(0.06)), MINIMO),
        se_lee(apagada(0.42, (tinte * 1.2).min(0.06)), MINIMO),
        apagada(0.68, tinte),
    ];

    let bajo_blanco = Peor::de([[1.0; 3]]);
    let estados = if oscuro {
        ESTADOS_OSCURO
    } else {
        ESTADOS_CLARO
    };
    let estados = estados.map(|h| se_lee(hex(h), MINIMO));
    let acento = aparte(se_lee(de.acento, MINIMO), &estados, |c| {
        sobre_todo.contraste(c) >= MINIMO
    });
    let relleno = legible(de.acento, &bajo_blanco, MINIMO, false);
    let relleno = aparte(relleno, &estados, |c| bajo_blanco.contraste(c) >= MINIMO);
    let ola = aguas(de.aguas, fondos[1], oscuro);
    let [_, ultimo_color, _] = lch(fondos[2]);
    Paleta {
        fondos,
        ventana: if oscuro {
            de_lch(panel + 0.015, ultimo_color * 1.2, tono)
        } else {
            de_lch(luz - 0.012, color * 1.4, tono)
        },
        panel: fondos[2],
        lavado: if oscuro {
            de_lch(0.965, color.min(0.03), tono)
        } else {
            de_lch(0.26, (color * 1.5).min(0.06), tono)
        },
        tintas,
        flotante: if oscuro {
            de_lch(lch(fondos[5])[0] + 0.035, color, tono)
        } else {
            fondos[5]
        },
        acento,
        relleno,
        estados,
        ola,
        puntos: ola,
        // El haz recorre el buscador al revés que la ola: así no parecen la misma pieza.
        haz: [ola[2], ola[3], ola[0], ola[1]],
        curva: ola,
    }
}

/// Las cuatro aguas, que se vean sobre la página y se distingan entre sí. Si dos se parecen se abren en luz, hacia donde
/// se ven mejor, y un poco en tono; no cambian de familia.
fn aguas(dichas: [Color; 4], pagina: Color, oscuro: bool) -> [Color; 4] {
    let (minimo, hacia) = if oscuro { (3.0, 1.0) } else { (2.0, -1.0) };
    let fondo = Peor::de([en_srgb(pagina)]);
    let mut suyas = dichas.map(|c| legible(c, &fondo, minimo, oscuro));
    for _ in 0..12 {
        if la_menor(&suyas) >= ENTRE_AGUAS {
            break;
        }
        let v = suyas.map(lch);
        let mut puesto = [0, 1, 2, 3];
        puesto.sort_by(|a, b| (hacia * v[*a][0]).total_cmp(&(hacia * v[*b][0])));
        for (i, cual) in puesto.into_iter().enumerate() {
            let [l, c, h] = v[cual];
            let l = (l + hacia * i as f32 * 0.012).clamp(0.2, 0.96);
            suyas[cual] = de_lch(l, c, h + (cual as f32 - 1.5) * 0.02);
        }
    }
    if la_menor(&suyas) < CASI_IGUALES {
        repartir(&mut suyas, oscuro);
    }
    suyas
}

/// Dos que ya estaban en el extremo no se pueden abrir más hacia allí. Se les da a las cuatro una luz a la misma distancia, por el
/// orden que traían y con su color, entre dos que se ven bien sobre cualquier página.
fn repartir(aguas: &mut [Color; 4], oscuro: bool) {
    let (menos, mas) = if oscuro { (0.60, 0.96) } else { (0.25, 0.61) };
    let v = aguas.map(lch);
    let mut puesto = [0, 1, 2, 3];
    puesto.sort_by(|a, b| v[*a][0].total_cmp(&v[*b][0]));
    for (i, cual) in puesto.into_iter().enumerate() {
        let [_, c, h] = v[cual];
        aguas[cual] = de_lch(menos + (mas - menos) * i as f32 / 3.0, c, h);
    }
}

/// Lo que separa a las dos aguas que más se parecen.
pub(super) fn la_menor(aguas: &[Color; 4]) -> f32 {
    let mut menor = f32::MAX;
    for (i, a) in aguas.iter().enumerate() {
        for b in &aguas[i + 1..] {
            menor = menor.min(separacion(*a, *b));
        }
    }
    menor
}

/// La página de un claro hecho hablando. Casi blanca, todos se parecen: toma el tono del acento, salvo que el tema sea de
/// grises. A quien escribe el suyo a mano no se le toca.
pub fn con_caracter(claro: &Siete) -> Color {
    let [luz, color, tono] = lch(claro.pagina);
    let [_, vivo, suyo] = lch(claro.acento);
    if vivo < 0.04 || color >= 0.032 {
        return claro.pagina;
    }
    de_lch(
        luz.min(0.935),
        0.036,
        if color > 0.012 { tono } else { suyo },
    )
}

/// Cuánto se distinguen dos temas de un vistazo, en el modo en que menos.
pub fn se_distinguen(a: &[Paleta; 2], b: &[Paleta; 2]) -> f32 {
    let uno = |a: &Paleta, b: &Paleta| {
        let aguas = a.ola.iter().zip(&b.ola).map(|(x, y)| separacion(*x, *y));
        separacion(a.fondos[1], b.fondos[1])
            + separacion(a.acento, b.acento) / 4.0
            + aguas.sum::<f32>() / 16.0
    };
    uno(&a[0], &b[0]).min(uno(&a[1], &b[1]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temas::Identidad;
    use crate::transparencia::contraste;

    /// Un generador de pega: los mismos temas en cada pasada.
    fn al_azar(semilla: &mut u32) -> f32 {
        *semilla ^= *semilla << 13;
        *semilla ^= *semilla >> 17;
        *semilla ^= *semilla << 5;
        (*semilla >> 8) as f32 / (1 << 24) as f32
    }

    fn se_lee(p: &Paleta, cual: &str) {
        for (i, fondo) in p.fondos.iter().enumerate() {
            for tinta in &p.tintas[..3] {
                let c = contraste(*tinta, en_srgb(*fondo));
                assert!(c >= 4.5, "{cual}: texto sobre {i}: {c:.2}");
            }
        }
        for c in p.estados[..3].iter().chain([&p.acento]) {
            let c = contraste(*c, en_srgb(p.fondos[2]));
            assert!(c >= 4.5, "{cual}: sobre el panel: {c:.2}");
        }
        let c = contraste(Color::WHITE, en_srgb(p.relleno));
        assert!(c >= 4.5, "{cual}: botón: {c:.2}");
        assert!(la_menor(&p.ola) >= 0.05, "{cual}: aguas iguales");
        for (que, c) in [("acento", p.acento), ("botón", p.relleno)] {
            let h = holgura(c, &p.estados);
            assert!(h >= 1.0, "{cual}: {que} se confunde: {h:.2}");
        }
    }

    #[test]
    fn con_los_siete_de_uno_de_serie_sale_casi_el_mismo() {
        for i in Identidad::TODAS {
            for oscuro in [true, false] {
                let suya = i.paleta(oscuro);
                let hecha = paleta(&Siete::de(&suya), oscuro);
                for (a, b) in hecha.fondos.iter().zip(&suya.fondos) {
                    let d = separacion(*a, *b);
                    assert!(d < 0.045, "{i:?}, oscuro {oscuro}: {d:.3}");
                }
                // Los de serie no se tocan. En una copia, el acento que se parece al aviso se aparta.
                let d = separacion(hecha.acento, suya.acento);
                let deja = if holgura(suya.acento, &hecha.estados) >= 1.0 {
                    0.03
                } else {
                    0.12
                };
                assert!(d < deja, "{i:?}, oscuro {oscuro}: {d:.3}");
            }
        }
    }

    #[test]
    fn salga_lo_que_salga_se_lee() {
        let mut semilla = 0x5eed_1234;
        for n in 0..400 {
            let mut color = || {
                let [r, g, b] = [(); 3].map(|()| al_azar(&mut semilla));
                Color::from_oklab_mapped([r, (g - 0.5) * 0.6, (b - 0.5) * 0.6, 1.0])
            };
            let de = Siete {
                pagina: color(),
                tinta: color(),
                acento: color(),
                aguas: std::array::from_fn(|_| color()),
            };
            for oscuro in [true, false] {
                se_lee(&paleta(&de, oscuro), &format!("{n}, oscuro {oscuro}"));
            }
        }
    }

    #[test]
    fn lo_que_avanza_no_parece_un_error_ni_un_aviso() {
        for oscuro in [true, false] {
            let estados = if oscuro {
                ESTADOS_OSCURO
            } else {
                ESTADOS_CLARO
            };
            // El rojo del error, el ámbar del aviso y el verde que sin el cono del verde es ese mismo ámbar.
            for acento in [estados[2], estados[1], 0x33691e].map(hex) {
                let gris = |l: f32| Color::from_oklab_mapped([l, 0.0, 0.0, 1.0]);
                let (pagina, tinta) = if oscuro { (0.2, 0.95) } else { (0.93, 0.2) };
                let de = Siete {
                    pagina: gris(pagina),
                    tinta: gris(tinta),
                    acento,
                    aguas: [0xb02020, 0xd06030, 0x4040a0, 0x208050].map(hex),
                };
                let p = paleta(&de, oscuro);
                se_lee(&p, &format!("{acento:?}, oscuro {oscuro}"));
                // Lo justo, desde el que ya se leía.
                let fondos = Peor::de(p.fondos.map(en_srgb));
                let d = separacion(p.acento, legible(acento, &fondos, MINIMO, oscuro));
                assert!(d < 0.13, "{acento:?}, oscuro {oscuro}: {d:.3}");
            }
        }
        // El que no se parece no se toca.
        let azul = hex(0x1f5f80);
        let estados = ESTADOS_CLARO.map(hex);
        assert_eq!(aparte(azul, &estados, |_| true), azul);
    }

    #[test]
    fn cuatro_aguas_iguales_acaban_siendo_cuatro() {
        for gris in [0.0, 0.5, 1.0] {
            let c = Color::from_oklab_mapped([gris, 0.0, 0.0, 1.0]);
            let de = Siete {
                pagina: c,
                tinta: c,
                acento: c,
                aguas: [c; 4],
            };
            for oscuro in [true, false] {
                se_lee(&paleta(&de, oscuro), &format!("{gris}, oscuro {oscuro}"));
            }
        }
    }

    #[test]
    fn un_claro_casi_blanco_toma_el_color_del_tema_y_uno_de_grises_no() {
        let c = |h: u32| hex(h);
        let mut de = Siete {
            pagina: c(0xfaf5f5),
            tinta: c(0x201010),
            acento: c(0xb02020),
            aguas: [c(0xb02020), c(0xd06030), c(0x803050), c(0x402020)],
        };
        let [_, color, _] = lch(con_caracter(&de));
        assert!(color > 0.03, "{color}");
        de.acento = c(0x606060);
        assert_eq!(con_caracter(&de), de.pagina);
    }
}
