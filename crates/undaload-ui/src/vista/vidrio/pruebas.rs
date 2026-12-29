//! El vidrio, comprobado sobre los píxeles que pinta la tarjeta gráfica.

use std::rc::Rc;

use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{App, AppSpec, Color, Cx, El, col, el, row};

use super::super::Lienzo;
use super::{Pintor, de_vidrio};
use crate::temas::Identidad;
use crate::theme::{self, Aspecto, Tokens, Vista};
use crate::transparencia::contraste;

/// Lo que puede haber justo debajo de una pieza, incluido un vídeo con cualquier color.
const DEBAJO: [u32; 8] = [
    0xffffff, 0x000000, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0xff00ff, 0x808080,
];
const LADO: f32 = 100.0;

#[derive(Clone)]
struct Caso {
    tk: Tokens,
    /// Opacidad de lo que hay debajo: por el resto asoma el escritorio.
    solido: f32,
    /// En lugar de colores, rayas finas como las de un texto.
    rayas: bool,
    abierta: bool,
}

fn lienzo(tk: Tokens) -> Lienzo {
    Lienzo {
        k: Rc::new(theme::kit_de(&tk)),
        tk: Rc::new(tk),
        compacto: false,
        ancho: 800.0,
        alto: LADO,
        panel: 800.0,
        cristal: 0.0,
        barra_ficha: 0.0,
        acciones_barra: 0.0,
        flota: 0.0,
        por_obra: None,
        sitio_por_obra: None,
        sin_nada: None,
        muelle: false,
        densidad: 1.0,
        cadencia: crate::vista::marea::Cadencia::Despierta,
        donde: None,
    }
}

fn vista(c: &Caso, _: &mut Cx<Caso>) -> El {
    let l = lienzo(c.tk.clone());
    let celda = |i: usize| {
        let mut fondo = el().size(LADO, LADO);
        fondo = if c.rayas {
            fondo.child(col().absolute(0.0, 0.0).children((0..50).map(|n| {
                el().size(LADO, 2.0).fill(if n % 2 == 0 {
                    Color::WHITE
                } else {
                    Color::BLACK
                })
            })))
        } else {
            let [_, r, g, b] = DEBAJO[i].to_be_bytes();
            fondo.fill(Color {
                a: c.solido,
                ..Color::srgb_u8(r, g, b)
            })
        };
        fondo.children(c.abierta.then(|| {
            de_vidrio(&l, 16.0, el().size(LADO - 20.0, LADO - 20.0))
                .key("pieza")
                .absolute(10.0, 10.0)
        }))
    };
    row().children((0..DEBAJO.len()).map(celda))
}

fn visor(caso: Caso) -> HeadlessStepper<Caso> {
    fn iniciar() -> Caso {
        Caso {
            tk: Tokens::nuevo(true),
            solido: 1.0,
            rayas: false,
            abierta: true,
        }
    }
    let app = App::new(AppSpec::new("vidrio", (800.0, LADO), iniciar, vista))
        .effect_compositor(Pintor::default())
        .transparent(true);
    let ajustes = HeadlessStepperConfig::default()
        .transparent(true)
        .gpu_timestamps(false);
    let mut visor = HeadlessStepper::new(app, ajustes).expect("visor");
    visor.update(|s, tx| {
        *s = caso;
        tx.instant();
    });
    visor
}

/// Color y opacidad en el centro de la zona de lectura de cada celda.
fn medir(visor: &mut HeadlessStepper<Caso>) -> Vec<[f32; 4]> {
    let (f, _) = visor.step_and_read_rgba().expect("fotograma");
    (0..DEBAJO.len())
        .map(|i| {
            let (x, y) = (i * LADO as usize + 50, 50);
            let en = (y * f.width as usize + x) * 4;
            std::array::from_fn(|k| f32::from(f.bytes[en + k]) / 255.0)
        })
        .collect()
}

#[test]
fn se_lee_sobre_vidrio_con_cualquier_cosa_debajo() {
    for identidad in Identidad::TODAS {
        for dark in [true, false] {
            for nivel in [0.0, 0.7, 1.0] {
                let aspecto = Aspecto {
                    nivel,
                    ..Aspecto::de(identidad, dark)
                };
                let tk = Tokens::con(dark, Vista::default(), aspecto);
                let escrito = tk.sobre_vidrio();
                let [claro, oscuro] = tk.reparto().margen();
                for solido in [1.0, 0.3] {
                    let mut visor = visor(Caso {
                        tk: tk.clone(),
                        solido,
                        rayas: false,
                        abierta: true,
                    });
                    for (i, [r, g, b, a]) in medir(&mut visor).into_iter().enumerate() {
                        for detras in [claro, oscuro] {
                            let fondo = [r, g, b].map(|c| c * a + detras * (1.0 - a));
                            for (que, tinta) in [
                                ("principal", escrito.tinta[0]),
                                ("secundario", escrito.tinta[1]),
                                ("detalle", escrito.tinta[2]),
                                ("acento", escrito.accent),
                                ("bien", escrito.ok),
                                ("aviso", escrito.warn),
                                ("mal", escrito.bad),
                                ("ayuda", escrito.tinta_ayuda()),
                            ] {
                                let c = contraste(tinta, fondo);
                                assert!(
                                    c >= 4.5,
                                    "{identidad:?}, oscuro {dark}, nivel {nivel}: {que} sobre #{:06x} \
                                     al {solido}: {c:.2}",
                                    DEBAJO[i]
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Lo que cambia la luz entre píxeles vecinos dentro de la primera pieza: con texto nítido
/// detrás, mucho.
fn nitidez(visor: &mut HeadlessStepper<Caso>) -> f32 {
    let (f, _) = visor.step_and_read_rgba().expect("fotograma");
    let luz = |x: usize, y: usize| f32::from(f.bytes[(y * f.width as usize + x) * 4 + 1]);
    let saltos = (30..70).map(|y| (luz(50, y + 1) - luz(50, y)).abs());
    saltos.sum::<f32>() / 40.0
}

#[test]
fn desde_el_primer_fotograma_no_se_lee_nada_a_traves() {
    for dark in [true, false] {
        let mut visor = visor(Caso {
            tk: Tokens::nuevo(dark),
            solido: 1.0,
            rayas: true,
            abierta: false,
        });
        let antes = nitidez(&mut visor);
        assert!(antes > 80.0, "las rayas se ven: {antes}");
        visor.update(|s, tx| {
            s.abierta = true;
            tx.animated();
        });
        for n in 0..30 {
            let ahora = nitidez(&mut visor);
            assert!(
                ahora < antes * 0.16,
                "oscuro {dark}, fotograma {n}: {ahora:.1} de {antes:.1}"
            );
        }
        // Y al irse vuelve lo de detrás, sin saltos hasta el final.
        visor.update(|s, tx| {
            s.abierta = false;
            tx.animated();
        });
        let vuelta: Vec<f32> = (0..40).map(|_| nitidez(&mut visor)).collect();
        assert!((vuelta[39] - antes).abs() < 1.0, "se ha ido del todo");
        let salto = vuelta.windows(2).map(|p| p[1] - p[0]).fold(0.0, f32::max);
        assert!(salto < antes * 0.45, "se deshace poco a poco: {salto:.1}");
    }
}

#[test]
fn con_reducir_transparencia_la_pieza_es_opaca() {
    for dark in [true, false] {
        let vista = Vista {
            opaca: true,
            contraste: false,
        };
        let mut visor = visor(Caso {
            tk: Tokens::para(dark, vista),
            solido: 0.3,
            rayas: false,
            abierta: true,
        });
        let colores = medir(&mut visor);
        assert!(colores.iter().all(|c| *c == colores[0] && c[3] == 1.0));
    }
}

/// En la app de verdad: abrir un diálogo sobre la lista de descargas no deja leerla ni un
/// fotograma, tampoco mientras el velo se funde.
#[test]
fn un_dialogo_llega_ya_esmerilado() {
    let ajustes = HeadlessStepperConfig::default()
        .size(1120.0, 740.0)
        .scene("descargas")
        .gpu_timestamps(false);
    let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
    visor.step_frames(5).expect("arranque");
    // El margen izquierdo del diálogo, por donde cruzan los títulos de la lista.
    let nitidez = |visor: &mut HeadlessStepper<crate::state::State>| {
        let (f, _) = visor.step_and_read_rgba().expect("fotograma");
        let luz = |x: usize, y: usize| f32::from(f.bytes[(y * f.width as usize + x) * 4 + 1]);
        (322..334)
            .flat_map(|x| (225..515).map(move |y| (x, y)))
            .map(|(x, y)| (luz(x + 1, y) - luz(x, y)).abs())
            .fold(0.0, f32::max)
    };
    let antes = nitidez(&mut visor);
    assert!(antes > 60.0, "hay texto debajo: {antes}");
    visor.update(|s, tx| {
        crate::runtime::abrir_anadir(s);
        tx.animated();
    });
    for n in 0..20 {
        let ahora = nitidez(&mut visor);
        assert!(
            ahora < antes * 0.2,
            "fotograma {n}: {ahora:.0} de {antes:.0}"
        );
    }
}

/// Un vídeo HDR y una pieza de vidrio encima.
#[derive(Clone)]
struct Cine {
    /// Va en su capa, debajo de la interfaz, o lo pinta Rune.
    en_su_capa: bool,
    capa: rune::NativeView,
    video: rune::NativeSurface,
    visible: f32,
}

const MARCO: [usize; 2] = [320, 200];
/// Dónde está la pieza: x, y, ancho y alto.
const PIEZA: [usize; 4] = [60, 70, 200, 60];

/// Rayas de colores en luz lineal, con partes mucho más claras que el blanco de la interfaz.
fn poner_cuadro(video: &rune::NativeSurface, numero: u64) {
    use rune::native_surface::{ByteFrame, Format, Transfer};
    // En media precisión: 0, 0,25, 1 y 4.
    const LUZ: [u16; 4] = [0, 0x3400, 0x3c00, 0x4400];
    let [ancho, alto] = MARCO;
    let pixeles = (0..alto)
        .flat_map(|y| (0..ancho).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let n = x / 13 + y / 17 + numero as usize;
            [LUZ[n % 4], LUZ[n / 2 % 4], LUZ[n / 3 % 4], 0x3c00]
        })
        .flat_map(u16::to_ne_bytes)
        .collect();
    let color = rune::ColorInfo {
        transfer: Transfer::Linear,
        gamut: rune::ColorGamut::Bt2020,
        ..rune::ColorInfo::default()
    };
    let cuadro = ByteFrame::new(
        ancho as u32,
        alto as u32,
        Format::Rgba16Float,
        color,
        [pixeles, Vec::new()],
    );
    video.push_bytes(cuadro, numero).expect("un fotograma");
}

fn sala(c: &Cine, _: &mut Cx<Cine>) -> El {
    let l = lienzo(Tokens::nuevo(true)).en_vidrio();
    let [x, y, ancho, alto] = PIEZA.map(|n| n as f32);
    let hueco = el().absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK);
    let hueco = if c.en_su_capa {
        hueco.child(super::super::imagen::en_su_capa(&c.capa, &c.video))
    } else {
        hueco.native_surface(&c.video, rune::SurfaceFit::Fit)
    };
    el().w_full().h_full().child(hueco).child(
        de_vidrio(&l, 16.0, el().size(ancho, alto))
            .key("pieza")
            .absolute(x, y)
            .opacity(c.visible),
    )
}

fn cine(en_su_capa: bool, visible: f32) -> HeadlessStepper<Cine> {
    fn iniciar() -> Cine {
        let video = rune::NativeSurface::new();
        poner_cuadro(&video, 1);
        Cine {
            en_su_capa: false,
            capa: rune::NativeView::new(),
            video,
            visible: 1.0,
        }
    }
    let mide = MARCO.map(|n| n as f32);
    let app = App::new(AppSpec::new("cine", (mide[0], mide[1]), iniciar, sala))
        .effect_compositor(Pintor::default())
        .transparent(true);
    let ajustes = HeadlessStepperConfig::default()
        .transparent(true)
        .gpu_timestamps(false);
    let mut visor = HeadlessStepper::new(app, ajustes).expect("visor");
    visor.update(|s, tx| {
        (s.en_su_capa, s.visible) = (en_su_capa, visible);
        tx.instant();
    });
    visor
}

/// Los píxeles, sin premultiplicar.
fn mirar_cine(visor: &mut HeadlessStepper<Cine>) -> Vec<[f32; 4]> {
    let (f, _) = visor.step_and_read_rgba().expect("fotograma");
    assert_eq!([f.width as usize, f.height as usize], MARCO);
    f.bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p.map(f32::from))
        .collect()
}

/// Lo que se ve en pantalla, la interfaz sobre la capa del vídeo, es en todos los píxeles lo que se veía cuando
/// el vídeo lo pintaba Rune: la pieza, su borde, su sombra y cuando está a medio aparecer.
#[test]
fn el_vidrio_sobre_un_video_hdr_es_el_de_siempre_y_no_lo_tapa() {
    let [x, y, ancho, alto] = PIEZA;
    for visible in [1.0, 0.5] {
        // El vídeo solo, el de antes con la pieza y el de ahora.
        let mut visores = [cine(false, 0.0), cine(false, visible), cine(true, visible)];
        let mut anterior = Vec::new();
        for numero in 1..=3 {
            let [video, antes, ahora] = visores.each_mut().map(mirar_cine);
            let (mut peor, mut suma, mut solo_capa) = (0.0_f32, 0.0, 0);
            for (i, ((video, antes), ahora)) in video.iter().zip(&antes).zip(&ahora).enumerate() {
                let (px, py) = (i % MARCO[0], i / MARCO[0]);
                assert_eq!((video[3], antes[3]), (255.0, 255.0));
                let asoma = 1.0 - ahora[3] / 255.0;
                for c in 0..3 {
                    let junto = ahora[c] * (1.0 - asoma) + asoma * video[c];
                    let difiere = (junto - antes[c]).abs();
                    (peor, suma) = (peor.max(difiere), suma + difiere);
                }
                solo_capa += usize::from(*ahora == [0.0; 4]);
                let dentro =
                    (x + 2..x + ancho - 2).contains(&px) && (y + 16..y + alto - 16).contains(&py);
                if dentro && visible == 1.0 {
                    assert_eq!(ahora[3], 255.0, "el vidrio tapa la capa: {px}, {py}");
                }
            }
            let media = suma / (3 * video.len()) as f32;
            println!(
                "visible {visible}, fotograma {numero}: {peor:.2} de 255 como mucho, {media:.3} de media"
            );
            // Lo de antes pasaba dos veces por ocho bits, y aquí se redondea al juntar.
            assert!(peor <= 4.0 && media < 0.1, "{peor} {media}");
            assert!(
                solo_capa > 10_000,
                "por el hueco solo se ve la capa: {solo_capa}"
            );
            assert_ne!(
                ahora, anterior,
                "el vidrio se queda con el fotograma de antes"
            );
            anterior = ahora;
            for v in &visores {
                poner_cuadro(&v.state().video, numero + 1);
            }
        }
    }
}
