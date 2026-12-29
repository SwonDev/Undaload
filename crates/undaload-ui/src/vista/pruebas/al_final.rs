//! Lo último que contesta el asistente se ve entero, sin llevarse a quien ha subido a leer ni sacarla de la charla.

use std::path::Path;

use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{App, Env, Runtime};

use super::{con_clave, donde};
use crate::runtime::poll;
use crate::state::{Mensaje, Pantalla, Rol, State};
use crate::theme::Tema;

const PIDE: &str = "Algo para esta noche, que no pase de hora y media y esté en español";
const DICE: &str = "De las que te enseño, la primera es la que mejor te encaja: dura una hora y veinte, está en español y la \
    comparte mucha gente, así que llegará pronto. La segunda es más larga de lo que me has dicho, y de la tercera no \
    consta el idioma. Si os apetece algo más tranquilo, puedo buscar una comedia de las de antes, que suelen ser cortas.\n\n\
    Dime cuál quieres y la descargo, o pídeme otras.";
const MEDIDAS: [(f32, f32); 3] = [(1120.0, 740.0), (390.0, 780.0), (1512.0, 945.0)];

/// Una charla con algo ya hablado, la petición y, si se pide, las tarjetas que le va enseñando.
fn pedir(s: &mut State) {
    let escena = crate::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == "asistente-consejo");
    escena.expect("está").1(s);
    let antes = (0..4).flat_map(|n| {
        [
            Mensaje::nuevo(Rol::Usuario, format!("Pregunta {n}")),
            Mensaje::nuevo(Rol::Asistente, format!("Respuesta {n}. {DICE}")),
        ]
    });
    s.mensajes = antes
        .chain([Mensaje::nuevo(Rol::Usuario, PIDE)])
        .collect::<Vec<_>>()
        .into();
    s.pensando = true;
    crate::directo::finge_que_contesta(s, true);
}

/// El mensaje con `cuantas` tarjetas, como lo pone la búsqueda.
fn tarjetas(cuantas: usize) -> Mensaje {
    let mut s = State::default();
    let escena = crate::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == "asistente-consejo");
    escena.expect("está").1(&mut s);
    let mut m = s.mensajes[1].clone();
    m.texto.clear();
    m.opciones.clear();
    let c = m.consejo.as_mut().expect("lleva propuestas");
    let varias = c.halladas.iter().cloned().cycle().take(cuantas);
    c.halladas = varias.collect();
    m
}

struct Charla {
    rt: Runtime<State>,
    ahora: f64,
}

impl Charla {
    fn nueva(medida: (f32, f32), letra: f32) -> Self {
        let mut rt =
            App::new(crate::app_spec_aislada()).headless_runtime(medida, Env::new(true, 1.0));
        rt.set_system_text_scale(letra);
        pedir(&mut rt.state);
        let mut c = Self { rt, ahora: 0.0 };
        c.pasa(60);
        c
    }

    fn pasa(&mut self, fotogramas: usize) {
        for _ in 0..fotogramas {
            self.ahora += 1.0 / 60.0;
            let ahora = self.ahora;
            self.rt.update(|s, tx| {
                poll(s, ahora, tx);
            });
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn llega(&mut self, m: Mensaje) {
        self.rt.update(move |s, _| s.mensajes.push(m));
    }

    /// Escribe letra a letra, y mira cada poco que se lee lo último que lleva escrito.
    fn escribe(&mut self, texto: &str, que: &str) {
        self.llega(Mensaje::nuevo(Rol::Asistente, ""));
        for (n, letra) in texto.chars().enumerate() {
            self.rt.update(move |s, _| {
                s.mensajes.last_mut().expect("hay").texto.push(letra);
            });
            self.pasa(1);
            if n % 40 == 39 {
                self.pasa(20);
                self.se_ve_lo_ultimo(&format!("{que}, con {n} letras"));
            }
        }
        self.rt.update(|s, _| {
            s.pensando = false;
            crate::directo::finge_que_contesta(s, false);
        });
        self.pasa(60);
        self.se_ve_lo_ultimo(&format!("{que}, al acabar"));
    }

    fn se_ve_lo_ultimo(&self, que: &str) {
        let hay = self.rt.elements();
        let dicho = &self.rt.state.mensajes.last().expect("hay").texto;
        let suyo = hay.iter().find(|e| e.text.as_ref() == Some(dicho));
        let [x, y, w, h] = suyo.unwrap_or_else(|| panic!("{que}: no está")).rect;
        let abajo = y + h;
        let charla = donde(&self.rt, "charla");
        // El último cinco por ciento se desvanece.
        let nitido = charla[1] + charla[3] * 0.95;
        assert!(abajo <= nitido + 0.5, "{que}: acaba en {abajo} de {nitido}");
        assert!(abajo > charla[1], "{que}: se ha ido por arriba");
        for clave in ["caja-redactor", "undine-se-asoma", "undine-dice"] {
            if let Some([ex, ey, ew, eh]) = con_clave(&self.rt, clave).map(|e| e.rect) {
                let ultimo = abajo - 14.0;
                let tapa = x < ex + ew && ex < x + w && ultimo < ey + eh && ey < abajo;
                assert!(!tapa, "{que}: lo tapa {clave}");
            }
        }
    }
}

/// Con cuatro tarjetas se veían ellas, y lo que contestaba quedaba debajo del cuadro de escribir.
#[test]
fn lo_que_contesta_despues_de_las_tarjetas_se_lee_entero() {
    for medida in MEDIDAS {
        for letra in [1.0, 1.6] {
            for cuantas in [4, 8] {
                let mut c = Charla::nueva(medida, letra);
                c.llega(tarjetas(cuantas));
                c.pasa(60);
                let que = format!("{medida:?}, letra {letra}, {cuantas} tarjetas");
                c.escribe(DICE, &que);
                assert!(
                    con_clave(&c.rt, "ir-abajo").is_none(),
                    "{que}: ya está abajo"
                );
            }
        }
    }
}

/// Quien ha subido a leer se queda donde estaba, y se le dice que hay más.
#[test]
fn a_quien_ha_subido_no_se_la_mueve_y_se_le_dice() {
    for (ancho, alto) in MEDIDAS {
        let mut c = Charla::nueva((ancho, alto), 1.0);
        c.llega(tarjetas(4));
        c.pasa(60);
        let que = format!("{ancho} × {alto}");
        let [x, y, w, h] = donde(&c.rt, "charla");
        for _ in 0..6 {
            c.rt.wheel(x + w * 0.5, y + h * 0.5, 60.0);
            c.pasa(4);
        }
        c.pasa(60);
        assert!(
            con_clave(&c.rt, "ir-abajo").is_none(),
            "{que}: aún no ha llegado nada"
        );
        let mira = |c: &Charla| {
            let hay = c.rt.elements();
            let textos = hay
                .iter()
                .filter(|e| e.rect[1] > y && e.rect[1] < y + h * 0.7);
            textos
                .filter_map(|e| Some((e.text.clone()?, e.rect[1])))
                .filter(|(t, _)| t.len() > 12)
                .collect::<Vec<_>>()
        };
        let antes = mira(&c);
        assert!(!antes.is_empty(), "{que}");
        c.llega(Mensaje::nuevo(Rol::Asistente, ""));
        for letra in DICE.chars() {
            c.rt.update(move |s, _| s.mensajes.last_mut().expect("hay").texto.push(letra));
            c.pasa(1);
        }
        c.pasa(60);
        for (texto, donde) in &antes {
            let luego = mira(&c);
            let suyo = luego.iter().find(|(t, _)| t == texto);
            let (_, ahora) = suyo.unwrap_or_else(|| panic!("{que}: ya no se ve «{texto}»"));
            assert!(
                (ahora - donde).abs() < 1.0,
                "{que}: «{texto}» se ha movido de {donde} a {ahora}"
            );
        }
        assert!(
            con_clave(&c.rt, "ir-abajo").is_some(),
            "{que}: no se le dice"
        );
        c.rt.click("ir-abajo");
        c.pasa(120);
        c.se_ve_lo_ultimo(&que);
        assert!(
            con_clave(&c.rt, "ir-abajo").is_none(),
            "{que}: ya está abajo"
        );
    }
}

/// Al pedir unos capítulos, la app cambiaba a Descargas y dejaba la conversación a medias.
#[test]
fn bajar_algo_no_saca_de_la_conversacion() {
    let mut s = State {
        pantalla: Pantalla::Asistente,
        mensajes: vec![Mensaje::nuevo(Rol::Usuario, "bájame este enlace")].into(),
        ..State::default()
    };
    crate::runtime::celebrar_alta(&mut s);
    assert_eq!(s.pantalla, Pantalla::Asistente);
    crate::runtime::decir_que_ya_esta(&mut s, "Silo");
    assert_eq!(s.pantalla, Pantalla::Asistente);
    assert!(s.aviso.is_some(), "se dice sin moverla");
    // Desde lo demás se va a verla, como siempre.
    for desde in [Pantalla::Buscar, Pantalla::Biblioteca] {
        s.pantalla = desde;
        crate::runtime::celebrar_alta(&mut s);
        assert_eq!(s.pantalla, Pantalla::Descargas);
    }
    s.mensajes.clear();
    s.pantalla = Pantalla::Asistente;
    crate::runtime::celebrar_alta(&mut s);
    assert_eq!(
        s.pantalla,
        Pantalla::Descargas,
        "en la portada no hay conversación"
    );
}

/// Cómo queda: con cuatro y ocho tarjetas, al acabar de escribir, y habiendo subido.
#[test]
#[ignore = "escribe los fotogramas donde diga UNDALOAD_TIRAS"]
fn tiras_del_final() {
    use undaload_idioma::Idioma;
    let salida = std::env::var("UNDALOAD_TIRAS").expect("UNDALOAD_TIRAS");
    for (tema, claro) in [(Tema::Claro, "claro"), (Tema::Oscuro, "oscuro")] {
        for (ancho, alto) in [(1120.0, 740.0), (390.0, 780.0)] {
            for (letra, cuantas, sube, idioma) in [
                (1.0, 4, false, Idioma::Espanol),
                (1.0, 8, false, Idioma::Espanol),
                (1.6, 4, false, Idioma::Espanol),
                (1.0, 4, true, Idioma::Espanol),
                (1.0, 4, true, Idioma::Ingles),
                (1.0, 4, true, Idioma::Chino),
            ] {
                undaload_idioma::poner_en_este_hilo(idioma);
                let ajustes = HeadlessStepperConfig::default()
                    .size(ancho, alto)
                    .scale(1.0)
                    .scene("asistente-consejo")
                    .gpu_timestamps(false);
                let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
                visor.runtime_mut().set_system_text_scale(letra);
                visor.update(|s, tx| {
                    s.tema = tema;
                    pedir(s);
                    tx.instant();
                });
                visor.step_frames(2).expect("primeros");
                for cual in crate::vista::sombreadores() {
                    visor
                        .runtime_mut()
                        .set_shader_status(cual, rune::ShaderStatus::Ready);
                }
                visor.step_frames(90).expect("arranque");
                visor.update(|s, _| s.mensajes.push(tarjetas(cuantas)));
                visor.step_frames(90).expect("tarjetas");
                if sube {
                    for _ in 0..6 {
                        visor.runtime_mut().wheel(ancho * 0.6, alto * 0.4, 60.0);
                        visor.step_frames(4).expect("sube");
                    }
                }
                visor.update(|s, _| s.mensajes.push(Mensaje::nuevo(Rol::Asistente, "")));
                for l in DICE.chars() {
                    visor.update(|s, _| s.mensajes.last_mut().expect("hay").texto.push(l));
                    visor.step_frame().expect("letra");
                }
                visor.update(|s, _| {
                    s.pensando = false;
                    crate::directo::finge_que_contesta(s, false);
                });
                visor.step_frames(120).expect("quieta");
                let (f, _) = visor.step_and_read_rgba().expect("fotograma");
                let mut ppm = format!("P6\n{} {}\n255\n", f.width, f.height).into_bytes();
                for p in f.bytes.chunks(4) {
                    ppm.extend(&p[..3]);
                }
                let que = if sube { "sube" } else { "sigue" };
                let nombre = format!("{claro}-{ancho}-{cuantas}-letra{letra}-{que}-{idioma:?}.ppm");
                std::fs::write(Path::new(&salida).join(nombre), ppm).expect("guardar");
            }
        }
    }
}
