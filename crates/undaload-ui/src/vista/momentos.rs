//! El dibujo de cada momento: agua tramada que nace en su sitio, dura menos de dos segundos y no deja
//! nada. Fuera de ellos la capa no existe.

use std::sync::LazyLock;

use rune::{Cx, El, ElementShader, Live, ShaderSpec, ShaderUniforms, el};

use super::Lienzo;
use crate::momentos::Momento;
use crate::state::State;

/// El sombreador de los momentos.
pub(crate) static MOMENTOS: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("momentos.wgsl")));

/// Perlas que caben en una fila sin que dejen de distinguirse.
const PERLAS: usize = 26;

/// La capa del momento en marcha.
pub(crate) fn capa(s: &State, l: &Lienzo, cx: &Cx<State>) -> Option<El> {
    let momento = s.momentos.en_curso()?;
    // El reproductor es siempre oscuro.
    let de_noche = crate::reproduccion::en_la_ventana(s).map(|_| l.de_noche(s));
    let l = de_noche.as_ref().unwrap_or(l);
    let sitio = |clave: &str| cx.window_layout_with(clave, |r| r);
    let panel = sitio("panel-vivo").unwrap_or([0.0, 0.0, l.ancho, l.alto]);
    let aviso = || sitio("aviso-abajo");
    // Punto de donde sale cuando no hay a qué agarrarse: abajo, en el centro del panel.
    let abajo = [panel[0] + panel[2] * 0.5, l.alto - 60.0, 0.0, 0.0];
    let (modo, cuantas, ancla) = match momento {
        Momento::PrimeraDescarga(_) => (0.0, 0, panel),
        Momento::IdAlta => {
            let suyo = sitio("conexion").or_else(aviso).unwrap_or(abajo);
            (1.0, 0, suyo)
        }
        Momento::PrimeraVez => (2.0, 0, [0.0, 0.0, l.ancho, l.alto]),
        Momento::Temporada { capitulos, .. } => {
            (3.0, (*capitulos).min(PERLAS), aviso().unwrap_or(abajo))
        }
        Momento::Devuelto { .. } => (4.0, 0, panel),
        Momento::Instalado => {
            let suyo = sitio("instalado").or_else(aviso).unwrap_or(abajo);
            (5.0, 0, suyo)
        }
    };
    let lado = if cuantas > 0 { 2.6 } else { 3.5 };
    let cabecera = [lado, modo, cuantas as f32, panel[2]];
    Some(dibujo(l, "momento", cabecera, ancla, &s.momentos.vivo))
}

/// La luz que recorre una fila al terminar su descarga.
pub(super) fn repaso(s: &State, l: &Lienzo, id: &str) -> Option<El> {
    s.momentos.repasa(id).then(|| {
        dibujo(
            l,
            "repaso",
            [3.0, 6.0, 0.0, 0.0],
            [0.0; 4],
            &s.momentos.vivo_repaso,
        )
    })
}

fn dibujo(
    l: &Lienzo,
    clave: &'static str,
    cabecera: [f32; 4],
    ancla: [f32; 4],
    vivo: &Live<[f32; 4]>,
) -> El {
    let ajustes =
        l.tk.haz
            .iter()
            .fold(ShaderUniforms::new().vec4(cabecera), |a, tinta| {
                a.color(*tinta)
            })
            .vec4(ancla)
            .live_vec4(vivo);
    el().key(clave)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .a11y_hidden()
        .shader(
            ElementShader::new(&*MOMENTOS)
                .uniforms(ajustes)
                .hide_while_compiling(),
        )
}

#[cfg(test)]
mod pruebas {
    use std::path::Path;

    use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};

    use super::*;
    use crate::theme::Tema;

    type Visor = HeadlessStepper<State>;

    fn visor(escena: &str, ancho: f32, tema: Tema) -> Visor {
        let ajustes = HeadlessStepperConfig::default()
            .size(ancho, 740.0)
            .scene(escena)
            .gpu_timestamps(false);
        let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
        visor.update(|s, tx| {
            s.tema = tema;
            tx.instant();
        });
        visor.step_frames(8).expect("arranque");
        visor
    }

    /// Se mira en los píxeles: el árbol da por opacas las filas mientras aún se están fundiendo.
    #[test]
    fn la_paleta_nace_formada_con_todo_lo_que_lleva_dentro() {
        let mut visor = visor("ajustes", 1120.0, Tema::Oscuro);
        visor.update(|s, tx| {
            super::super::paleta::alternar(s);
            tx.animated();
        });
        // El punto más claro de los nombres de las filas.
        let mut tinta = || {
            let (f, _) = visor.step_and_read_rgba().expect("fotograma");
            let escala = f.width as f32 / 1120.0;
            let punto = |v: f32| (v * escala) as usize;
            let mut claro = 0;
            for y in punto(180.0)..punto(480.0) {
                for x in punto(320.0)..punto(560.0) {
                    claro = claro.max(f.bytes[(y * f.width as usize + x) * 4 + 1]);
                }
            }
            claro
        };
        let primeros = [tinta(), tinta(), tinta()];
        let ultimo = (0..40).map(|_| tinta()).last().expect("el último");
        assert!(ultimo > 200, "no se ven las filas: {ultimo}");
        assert!(
            primeros.iter().all(|v| v.abs_diff(ultimo) < 8),
            "{primeros:?} de {ultimo}"
        );
    }

    /// Los seis, con la escena en que ocurren.
    fn todos() -> [(&'static str, &'static str, Momento); 6] {
        [
            (
                "primera-descarga",
                "descargas-terminadas",
                Momento::PrimeraDescarga("Sintel (2010)".to_owned()),
            ),
            ("id-alta", "inicio", Momento::IdAlta),
            ("primera-vez", "reproductor", Momento::PrimeraVez),
            (
                "temporada",
                "descargas-series",
                Momento::Temporada {
                    numero: Some(2),
                    capitulos: 10,
                    nombre: "Pioneras del cine".to_owned(),
                },
            ),
            (
                "devuelto",
                "descargas-terminadas",
                Momento::Devuelto { subido: 41 << 30 },
            ),
            ("instalado", "instalado", Momento::Instalado),
        ]
    }

    /// Fotogramas de cada momento, para mirarlos: `scripts/tiras.py SALIDA`.
    #[test]
    #[ignore = "escribe las tiras donde diga UNDALOAD_TIRAS"]
    fn tiras() {
        let salida = std::env::var("UNDALOAD_TIRAS").expect("UNDALOAD_TIRAS");
        for (nombre, escena, momento) in todos() {
            for (tema, claro) in [(Tema::Oscuro, "oscuro"), (Tema::Claro, "claro")] {
                for ancho in [1120.0, 390.0] {
                    let mut visor = visor(escena, ancho, tema);
                    visor.update(|s, tx| {
                        crate::momentos::recibir(s, momento.clone());
                        tx.animated();
                    });
                    let caso = format!("{nombre}-{claro}-{ancho}");
                    grabar(&mut visor, Path::new(&salida), &caso, |s| {
                        s.momentos.en_curso().is_some()
                    });
                }
            }
        }
    }

    /// Las respuestas pequeñas: la gota de pausar, la luz de la fila que termina y el cambio de icono.
    #[test]
    #[ignore = "escribe las tiras donde diga UNDALOAD_TIRAS"]
    fn tiras_de_gestos() {
        let salida = std::env::var("UNDALOAD_TIRAS").expect("UNDALOAD_TIRAS");
        for (tema, claro) in [(Tema::Oscuro, "oscuro"), (Tema::Claro, "claro")] {
            let mut rt = visor("descargas", 1120.0, tema);
            rt.update(|s, tx| {
                s.brillos.pulsar(1014.0, 333.0);
                // Como lo deja pausar; aquí no hay motor que conteste.
                s.brillos.gotear();
                let t = s.transferencias.iter_mut().find(|t| t.progreso > 60.0);
                t.expect("una a medias").estado = undaload_engines::EstadoDescarga::Pausada;
                tx.animated();
            });
            let mut quedan = 34;
            let caso = format!("pausar-{claro}-1120");
            grabar(&mut rt, Path::new(&salida), &caso, move |_| {
                quedan -= 1;
                quedan > 0
            });
            let mut rt = visor("descargas-terminadas", 1120.0, tema);
            rt.update(|s, tx| {
                let t = s.filas().into_iter().find(|f| f.progreso >= 100.0);
                let f = t.expect("una terminada");
                crate::momentos::ya_hubo_primera(s);
                crate::momentos::al_terminar(s, &[(f.id, f.nombre)]);
                tx.animated();
            });
            let mut quedan = 60;
            let caso = format!("terminar-{claro}-1120");
            grabar(&mut rt, Path::new(&salida), &caso, move |_| {
                quedan -= 1;
                quedan > 0
            });
            let mut rt = visor("ajustes", 1120.0, tema);
            rt.update(|s, tx| {
                s.brillos.pulsar(432.0, 440.0);
                crate::icono::elegir(s, crate::icono::Icono::Lisa);
                tx.animated();
            });
            let mut quedan = 40;
            let caso = format!("icono-{claro}-1120");
            grabar(&mut rt, Path::new(&salida), &caso, move |_| {
                quedan -= 1;
                quedan > 0
            });
        }
    }

    /// El paso de una pantalla a otra: abrir una ficha, interrumpirla, cerrarla y cambiar de sección.
    #[test]
    #[ignore = "escribe las tiras donde diga UNDALOAD_TIRAS"]
    fn tiras_de_paso() {
        type Cambio = fn(&mut State);
        /// Nombre, escena de partida, ancho y cada cambio con los fotogramas que se miran después.
        type Caso = (&'static str, &'static str, f32, &'static [(Cambio, u32)]);
        fn abrir(s: &mut State) {
            s.abierto = Some(s.resultados[2].clone());
        }
        fn cerrar(s: &mut State) {
            s.abierto = None;
        }
        fn mirar(s: &mut State) {
            s.descarga_abierta = Some(s.transferencias[0].infohash.clone());
        }
        fn ajustes(s: &mut State) {
            s.ir_a(crate::state::Pantalla::Ajustes);
        }
        fn buscar(s: &mut State) {
            // Sin salir a la red: solo se mira el paso.
            s.consulta = rune::TextEdit::new("cine mudo");
            s.busqueda = Some(crate::state::Busqueda {
                texto: "cine mudo".into(),
                fuentes: crate::consultor::FUENTES
                    .map(|f| (f, crate::state::Respuesta::Esperando))
                    .to_vec(),
                ..Default::default()
            });
        }
        fn asistente(s: &mut State) {
            s.ir_a(crate::state::Pantalla::Asistente);
        }
        fn descargas(s: &mut State) {
            s.ir_a(crate::state::Pantalla::Descargas);
        }
        fn a_buscar(s: &mut State) {
            s.ir_a(crate::state::Pantalla::Buscar);
        }
        fn mirar_una_parada(s: &mut State) {
            let suya = s
                .filas()
                .into_iter()
                .find(|f| f.titulo().starts_with("Safety"));
            s.descarga_abierta = suya.map(|f| f.id);
        }
        fn cerrar_dialogo(s: &mut State) {
            s.dialogo = None;
        }
        fn abrir_dialogo(s: &mut State) {
            crate::runtime::abrir_anadir(s);
        }
        fn pausar(s: &mut State) {
            s.transferencias[0].estado = undaload_engines::EstadoDescarga::Pausada;
        }
        fn quitar_una(s: &mut State) {
            s.transferencias.remove(1);
        }
        fn abrir_licencia(s: &mut State) {
            if let Some(crate::state::Dialogo::Licencias { abierta, .. }) = &mut s.dialogo {
                *abierta = Some(0);
            }
        }
        fn desplegar(s: &mut State) {
            s.desplegados.insert(crate::state::Plegado::Datos);
        }
        fn dejar_de_ver(s: &mut State) {
            s.viendo = None;
        }
        fn abrir_obra(s: &mut State) {
            let varias = s.grupos.iter().find(|g| g.copias.len() > 1);
            let clave = varias.expect("con copias").clave.clone();
            s.alternar_obra(&clave);
        }
        let casos: [Caso; 24] = [
            ("pausar", "descargas", 1120.0, &[(pausar, 32)]),
            ("quitar-una", "descargas", 1120.0, &[(quitar_una, 32)]),
            (
                "abrir-licencia",
                "licencias",
                1120.0,
                &[(abrir_licencia, 32)],
            ),
            ("desplegar", "torrent-control", 1120.0, &[(desplegar, 32)]),
            ("cerrar-video", "reproductor", 1120.0, &[(dejar_de_ver, 24)]),
            ("abrir-obra", "resultados", 1120.0, &[(abrir_obra, 32)]),
            ("ajustes-a-portada", "ajustes", 1120.0, &[(a_buscar, 32)]),
            ("portada-a-descargas", "inicio", 1120.0, &[(descargas, 32)]),
            (
                "bajando-a-descargas",
                "buscar-con-descargas",
                1120.0,
                &[(descargas, 32)],
            ),
            (
                "descargas-a-asistente",
                "descargas",
                1120.0,
                &[(asistente, 32)],
            ),
            (
                "descargas-a-asistente",
                "descargas",
                390.0,
                &[(asistente, 32)],
            ),
            (
                "abrir-la-cuarta",
                "descargas",
                1120.0,
                &[(mirar_una_parada, 24)],
            ),
            ("cerrar-dialogo", "anadir", 1120.0, &[(cerrar_dialogo, 24)]),
            ("abrir-dialogo", "descargas", 1120.0, &[(abrir_dialogo, 24)]),
            ("portada-a-buscar", "inicio", 390.0, &[(buscar, 32)]),
            ("portada-a-buscar", "inicio", 1120.0, &[(buscar, 32)]),
            ("portada-a-asistente", "inicio", 1120.0, &[(asistente, 24)]),
            (
                "asistente-a-vacias",
                "asistente-vacio",
                1120.0,
                &[(descargas, 24)],
            ),
            ("abrir-ficha", "resultados", 1120.0, &[(abrir, 24)]),
            ("cerrar-ficha", "detalle", 1120.0, &[(cerrar, 24)]),
            (
                "interrumpir-ficha",
                "resultados",
                1120.0,
                &[(abrir, 6), (cerrar, 18)],
            ),
            ("abrir-descarga", "descargas", 1120.0, &[(mirar, 24)]),
            ("seccion", "resultados", 1120.0, &[(ajustes, 24)]),
            ("seccion", "resultados", 390.0, &[(ajustes, 24)]),
        ];
        let salida = std::env::var("UNDALOAD_TIRAS").expect("UNDALOAD_TIRAS");
        for (nombre, escena, ancho, pasos) in casos {
            let mut visor = visor(escena, ancho, Tema::Claro);
            let mut n = 0;
            for (cambio, fotogramas) in pasos {
                visor.update(|s, tx| {
                    cambio(s);
                    tx.animated();
                });
                for _ in 0..*fotogramas {
                    let (f, _) = visor.step_and_read_rgba().expect("fotograma");
                    if n % 2 == 0 {
                        let ruta = format!("{nombre}-claro-{ancho}-{n:03}.ppm");
                        guardar(&Path::new(&salida).join(ruta), f.width, &f.bytes);
                    }
                    n += 1;
                }
            }
        }
    }

    /// Guarda un fotograma de cada cuatro mientras `sigue`.
    fn grabar(visor: &mut Visor, salida: &Path, caso: &str, mut sigue: impl FnMut(&State) -> bool) {
        for n in 1..240 {
            let (f, _) = visor.step_and_read_rgba().expect("fotograma");
            if n % 4 == 1 {
                let ruta = salida.join(format!("{caso}-{n:03}.ppm"));
                guardar(&ruta, f.width, &f.bytes);
            }
            if !sigue(visor.state()) {
                break;
            }
        }
    }

    fn guardar(ruta: &Path, ancho: u32, rgba: &[u8]) {
        let alto = rgba.len() / 4 / ancho as usize;
        let mut ppm = format!("P6\n{ancho} {alto}\n255\n").into_bytes();
        ppm.extend(
            rgba.as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]]),
        );
        std::fs::write(ruta, ppm).expect("guardar");
    }
}
