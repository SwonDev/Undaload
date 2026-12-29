//! Interfaz de Undaload sobre rune: estado, trabajo de fondo, tema, iconos y pantallas.

#[cfg(test)]
use undaload_encierro as _;

// `t!`, `tf!` y `textos!` en todos los módulos, como `format!`.
#[macro_use]
extern crate undaload_idioma;

pub mod a_fondo;
pub mod abriendo;
pub mod accesos;
pub mod adultos;
pub mod agente;
mod agrupar;
pub mod al_acabar;
pub mod al_dia;
mod al_final;
pub mod altas;
pub mod apariencia;
pub mod apuntes;
pub mod aqui;
mod atado;
pub mod avisos;
pub mod avisos_del_mac;
pub mod bandeja;
#[cfg(test)]
mod base_rota;
pub mod biblioteca;
pub mod bloqueo;
mod calidad;
pub mod canales;
pub mod candado;
pub mod capitulo;
pub mod caratulas;
pub mod carpetas;
pub mod casa;
pub mod celebra;
pub mod chat;
pub mod chequeo;
pub mod citas;
pub mod claves;
mod cobertura;
pub mod compras;
pub mod comprimidos;
pub mod con_un_si;
pub mod conexion;
pub mod consejo;
pub mod consultor;
pub mod continuar;
pub mod conversaciones;
pub mod copia;
pub mod copiado;
mod corte;
pub mod criba;
mod cuadros;
mod cuarentena;
pub mod cuentas;
pub mod cuentas_web;
pub mod de_otra;
pub mod de_otras;
mod de_su_sitio;
pub mod de_windows;
pub mod delfin;
pub mod descarga;
pub mod desinstalar;
pub mod despedida;
pub mod dictamen;
pub mod directo;
pub mod disposicion;
pub mod dock;
pub mod donde;
mod eleccion;
pub mod elegidas;
pub mod embudo;
pub mod encargo;
pub mod encontrar;
pub mod enlace;
pub mod entera;
pub mod entregar;
pub mod errores;
mod es_esa;
pub mod escenas;
pub mod escrito;
pub mod estampas;
mod estreno;
pub mod explorar;
pub mod faltan;
pub mod foco;
pub mod formato;
pub mod fuente_nueva;
mod fuentes_de_serie;
pub mod fuera;
pub mod grabar;
mod gusto;
pub mod hallado;
mod hasta_lo_privado;
#[path = "llavero.rs"]
pub mod herencia;
pub mod hojear;
pub mod hoy;
pub mod hueco;
pub mod icono;
pub mod icons;
pub mod idioma;
pub(crate) mod iguales;
pub mod invisible;
pub mod juegos;
pub mod jugar;
mod kad;
mod la_vpn;
pub(crate) mod lector;
pub mod lengua;
pub mod lentitud;
mod licencias;
pub mod lista;
mod lista_de_virus;
pub mod lista_web;
pub mod llegar;
pub mod lote;
pub mod manejo;
pub mod marcados;
pub mod marcha;
pub mod mas;
mod mas_como_este;
pub mod mas_webs;
#[cfg(test)]
#[path = "medida/publica.rs"]
mod medida;
mod mejoras;
mod memoria;
pub mod mensajes;
mod menus;
mod mientras;
pub(crate) mod mios;
pub mod mis_extensiones;
pub mod mis_temas;
pub mod modelo;
pub mod modo;
pub mod momentos;
pub mod motivo;
pub mod movido;
pub mod musica;
pub mod navegador;
pub mod noche;
pub mod nombrar;
pub mod nombres;
pub mod novedades;
pub mod obra;
pub mod opinion;
mod ordenar;
pub mod ordenes;
pub mod paginas;
pub mod palabras;
pub mod percances;
mod perezosa;
pub mod personas;
pub mod piezas;
pub mod poniendose;
pub mod por_enlace;
pub mod por_la_normal;
mod por_su_ficha;
mod por_ver;
pub mod preferencias;
pub mod procedencia;
pub mod programas;
pub mod proximos;
pub mod proxy;
pub mod puerta;
pub mod puertos;
pub mod pulsaciones;
pub mod que_es;
pub mod que_titulo;
pub mod quiero;
pub mod quitadas;
mod rechaza_tor;
#[cfg(test)]
mod recorridos;
pub mod recuento;
pub mod recuerdos;
pub mod red;
pub mod reglas;
pub mod relevo;
mod reloj;
mod rendija;
mod reposo;
pub mod reproduccion;
mod resolver;
pub mod respaldo;
pub mod rondas;
pub mod router;
pub mod runtime;
pub mod salida;
pub mod salir;
pub mod seguidas;
pub mod seguidos;
pub mod seguimiento;
pub mod seguir_webs;
pub mod servicios;
pub mod servidores;
pub mod si_tor_falla;
mod sin_nada;
pub mod sin_ver;
pub mod sistema;
pub mod sitio;
pub mod sonidos;
pub mod state;
pub mod sugerencias;
mod teclas;
pub mod temas;
pub mod theme;
pub mod tiempo_jugado;
mod torrents;
pub mod transparencia;
pub mod tsunami;
pub mod turno;
pub mod unico;
pub mod velocidad;
mod vigilante;
pub mod visor;
pub mod vista;
pub mod vistos;
pub mod voz;
mod vueltas;
pub mod web_escrita;
pub mod webs;
pub mod ya_hay;
pub mod yendose;

use rune::{App, AppSpec, PrewarmEffects, Titlebar};

use state::State;

/// Alto con el que Rune centra los botones de la ventana, para que queden a la altura de «Undaload»: con
/// 64 puntos caían 4,5 más abajo, y cada punto de aquí los mueve medio.
const SEMAFOROS: f32 = 64.0 - 2.0 * 4.5;

/// Tamaño inicial y mínimo de la ventana, en puntos.
const TAMANO: (f32, f32) = (1120.0, 740.0);
const TAMANO_MINIMO: (f32, f32) = (390.0, 420.0);

/// Estado de la app real. Si los datos están dañados se arreglan antes; si no se pueden abrir por otra
/// cosa, la app arranca sin ellos, lo dice y no deja hacer nada que se fuera a perder.
fn iniciar() -> State {
    let s = con_datos();
    icono::al_arrancar(icono::Icono::de(&s));
    s
}

fn con_datos() -> State {
    con_datos_de(runtime::PorAbrir::del_usuario)
}

fn con_datos_de(abrir: fn() -> Result<runtime::PorAbrir, String>) -> State {
    let mut s = State::default();
    s.al_dia.comenzar();
    if s.al_dia.sin_reponer() {
        percances::sin_datos(
            &mut s,
            t!("No he podido dejar tus datos como estaban antes de actualizar"),
        );
        return s;
    }
    if s.al_dia.de_posterior() {
        percances::de_una_posterior(&mut s);
        return s;
    }
    if herencia::contar_fallo(&mut s) {
        return s;
    }
    // En el estreno de una versión no hay ventana hasta saber si puede con los datos.
    let espera = if s.al_dia.vigilada() || cfg!(test) {
        std::time::Duration::MAX
    } else {
        abriendo::AL_MOMENTO
    };
    match abrir() {
        Ok(mut por) => match por.esperar(espera) {
            Some(abierta) => poner_entorno(&mut s, por.acabar(abierta)),
            None => abriendo::empezar(&mut s, por),
        },
        Err(error) => poner_entorno(&mut s, Err(error)),
    }
    s
}

/// Los datos ya están abiertos, o no se han podido abrir.
fn poner_entorno(s: &mut State, entorno: Result<runtime::Entorno, String>) {
    match entorno {
        Ok(entorno) => {
            if let Err(fallo) = herencia::asentar() {
                // Sin ponerlo en marcha: lo que se hiciera se perdería la próxima vez.
                s.percances.push(herencia::percance(&fallo));
                return;
            }
            s.preferencias = entorno.preferencias();
            idioma::aplicar(s);
            calidad::restaurar_motor(s);
            s.tema = theme::Tema::de_id(&s.preferencias.tema).unwrap_or_default();
            s.mis_temas = entorno
                .donde_vive()
                .map(|(datos, _)| mis_temas::MisTemas::leer(&datos))
                .unwrap_or_default();
            s.mis_extensiones = entorno
                .donde_vive()
                .map(|(datos, _)| mis_extensiones::MisExtensiones::leer(&datos))
                .unwrap_or_default();
            s.apariencia = apariencia::Apariencia::de(&s.preferencias, &s.mis_temas);
            s.entorno = entorno;
            mis_extensiones::repasar(s);
            s.entorno.seguir(&s.preferencias.series);
            if let Some(arranque) = s.entorno.contar_arranque() {
                let puede = !matches!(arranque.base, undaload_engines::store::Apertura::DeCero(_))
                    && arranque.ajustes != percances::Ajustes::DeFabrica;
                s.al_dia.datos_abiertos(puede);
                percances::de_la_base(s, arranque.base);
                percances::de_los_ajustes(s, arranque.ajustes);
            }
        }
        Err(error) => {
            herencia::deshacer();
            s.al_dia.datos_abiertos(false);
            percances::sin_datos(s, &error);
        }
    }
}

fn spec(iniciar: fn() -> State, arranque: fn(&mut State, rune::Waker)) -> AppSpec<State> {
    palabras::poner();
    let mut spec = AppSpec::new(t!("Undaload"), TAMANO, iniciar, vista::view);
    spec.min_size = Some(TAMANO_MINIMO);
    spec.scenes = escenas::ESCENAS;
    spec.families = ("system-ui", "ui-monospace");
    spec.setup = Some(arranque);
    spec.poll = Some(runtime::poll);
    spec.on_key = Some(vista::tecla);
    spec
}

/// Menús, Servicios, cierre y lo que abren otras apps: igual en la app de verdad y en las pruebas.
/// Todo lo que llega de fuera enseña antes la ventana, que puede estar cerrada.
pub fn con_ganchos(mut app: App<State>) -> App<State> {
    for elemento in ordenes::menus(None) {
        app = app.menu_item(elemento);
    }
    app.effect_compositor(vista::Pintor::default())
        // Rune mete grano en los degradados y las sombras. La portada, el mar y los iconos se dibujaron sin él.
        .dither(false)
        // Antes que lo que tenga el foco: viendo algo, sus teclas mandan.
        .on_key_capture(|s, ev, tx| {
            s.momentos.teclear();
            s.celebra.teclear();
            s.sonidos.tocar();
            vista::undine::que_acabe(s);
            s.brillos.sin_raton();
            foco::tecla(s, ev, tx);
            menus::tecla(s, ev, tx)
                || vista::tecla_antes_del_foco(s, ev, tx)
                || vista::undine::gesto::tecla(s, ev)
                || llegar::atajos::tecla(s, ev, tx)
                || reproduccion::tecla(s, ev, tx)
                || visor::tecla(s, ev, tx)
        })
        // Todos los menús, también los que abre Rune, los pinta la app.
        .in_window_popup_menus(true)
        .on_popup_menu(menus::fuera::atender)
        .on_service(servicios::COMPARTIR, |s, pedido, tx| {
            sistema::abrir_ventana();
            let archivos = pedido.files.clone();
            abriendo::con_datos(s, tx, move |s, _| servicios::compartir(s, &archivos));
        })
        .on_service(servicios::DESCARGAR, |s, pedido, tx| {
            sistema::abrir_ventana();
            let (enlaces, texto) = (pedido.urls.clone(), pedido.text.clone());
            abriendo::con_datos(s, tx, move |s, _| {
                servicios::descargar(s, &enlaces, texto.as_deref());
            });
        })
        .on_service(servicios::NAVEGAR, |s, pedido, tx| {
            // La ventana que se abre es la del navegador: la de la app se queda como esté.
            let (enlaces, texto) = (pedido.urls.clone(), pedido.text.clone());
            abriendo::con_datos(s, tx, move |s, _| {
                servicios::navegar(s, &enlaces, texto.as_deref());
            });
        })
        .on_open_url(|s, url, tx| {
            sistema::abrir_ventana();
            let url = url.to_owned();
            abriendo::con_datos(s, tx, move |s, _| runtime::abrir_enlace(s, &url));
        })
        .on_open_files(|s, rutas, tx| {
            sistema::abrir_ventana();
            let rutas = rutas.to_vec();
            abriendo::con_datos(s, tx, move |s, tx| llegar::abrir::del_finder(s, &rutas, tx));
        })
        .on_spotlight_open(|s, cual, tx| {
            abriendo::con_datos(s, tx, move |s, _| fuera::abrir_de_spotlight(s, &cual));
        })
        .on_close_request(disposicion::pedir_cierre)
        .on_quit_request_with_reason(disposicion::pedir_salida)
        .on_reopen(|s, _, _| {
            // Sin el icono del Dock, Rune no trae de vuelta la ventana por su cuenta.
            s.bandeja.cerrar_panel();
            sistema::abrir_ventana();
            true
        })
        .on_close(|s, tx| {
            disposicion::al_cerrar(s, tx);
            s.al_dia.deja_de_usarse();
        })
        .on_power(red::al_cambiar_la_energia)
        .on_network_change(red::al_cambiar_la_red)
        .on_quit(|s, tx| {
            let _parte = salir::empieza().parte("guardar lo de la ventana");
            reproduccion::al_salir(s, tx);
            visor::al_salir(s);
            disposicion::guardar_ya(s);
            momentos::guardar(s);
            let motivo = rune::quit_reason();
            s.entorno
                .asentar(motivo.is_some_and(rune::QuitReason::is_session_end));
        })
        .on_quit_cleanup(salir::TOPE, salir::al_salir)
}

/// La ventana de la app, que se puede cerrar sin que se cierre la app.
fn con_ventana(app: App<State>) -> App<State> {
    vigilante::poner(app)
        // Solo lo permite: Escape se registra mientras el asistente sigue los pasos del Instalador, que
        // está en otra ventana, y se suelta al acabar.
        .allow_unmodified_shortcuts()
        .prewarm_shaders(vista::sombreadores().chain(vista::de_paso()).cloned())
        // Los de Rune que usa la app, en otro hilo y en cuanto la ventana descansa: si no, se compilan en el de la ventana
        // la primera vez que hacen falta, que solía ser al entrar en Ajustes.
        .prewarm_effects(
            PrewarmEffects::BACKDROP_BLUR | PrewarmEffects::ISOLATION | PrewarmEffects::MASK,
        )
        .on_window(sistema::recordar_ventana)
        .keep_running()
        // Sin ventana no hay nada que pintar: se devuelve lo que ocupaba.
        .release_gpu_when_closed()
        // Sin esto la ventana es opaca y el vidrio no deja pasar nada.
        .transparent(true)
        // Lo que lleve Rune por su cuenta, también a media cadencia sin foco, como el agua.
        .unfocused_fps(30.0)
        .titlebar(Titlebar::new(SEMAFOROS))
        .on_placement(disposicion::al_colocar)
        // Puede volver de Ajustes del Sistema con el permiso cambiado.
        .on_focus(|s: &mut State, activa, tx| {
            s.oceano.en_foco.set(activa);
            if let Some(obrero) = &s.biblioteca.obrero {
                obrero.ventana(activa);
            }
            servidores::ventana(s, activa);
            if activa {
                // Lo terminado que hay a la vista queda visto ya, sin esperar a la siguiente vuelta.
                tx.request_poll();
                s.bandeja.cerrar_panel();
                sistema::mirar_permiso(s);
                s.al_dia.se_usa();
            } else {
                s.al_dia.deja_de_usarse();
            }
        })
        .on_file_drag(|s: &mut State, dentro, tx| {
            vista::undine::arrastrar(s, dentro, tx.drag_paths());
            s.arrastrando = dentro;
        })
        .on_visibility(|s: &mut State, visible, tx| {
            if visible {
                tx.request_poll();
            } else {
                s.entorno.se_ve(false);
            }
        })
}

/// Todo lo de la app menos con qué datos y cómo arranca. Los recorridos pasan por aquí.
fn montar(iniciar: fn() -> State, arranque: fn(&mut State, rune::Waker)) -> App<State> {
    let app = con_ventana(con_ganchos(App::new(spec(iniciar, arranque))));
    // Antes de arrancar: el aviso pulsado puede ser lo que abre la app.
    let asa = app.handle();
    sistema::al_pulsar_un_aviso(move |aviso| {
        let que = avisos_del_mac::Pulsado::de(&aviso);
        asa.update(move |s, tx| avisos_del_mac::pulsar(s, que, tx));
    });
    app
}

/// La app: datos del usuario, motores y vigilancia. La barra de título la dibuja la interfaz y
/// los botones de la ventana se centran en ella. Cerrar la ventana no la cierra: lo que baja sigue.
pub fn app() -> App<State> {
    undaload_engines::rqbit::ampliar_archivos();
    idioma::empezar(idioma::del_mac());
    let ventana = runtime::carpeta_de_datos()
        .and_then(|datos| disposicion::Ventana::leer(&datos.join("ventana.json")));
    let sin_ventana = al_dia::sin_ventana() || bandeja::arranque::sin_ventana();
    let arranque: fn(&mut State, rune::Waker) = if sin_ventana {
        |s, despertador| {
            bandeja::arranque::al_arrancar(al_dia::sin_ventana());
            runtime::setup(s, despertador);
        }
    } else {
        runtime::setup
    };
    let mut app = montar(iniciar, arranque);
    if let Some(ventana) = ventana {
        app = app.window_placement(ventana.colocacion());
    }
    if sin_ventana {
        app = app.windowless();
    }
    sistema::recordar_asa(app.handle());
    app
}

/// La misma interfaz sin disco, motores ni red, para capturas y pruebas.
pub fn app_spec_aislada() -> AppSpec<State> {
    spec(State::default, runtime::conectar)
}

/// En una captura, detrás de la ventana se ve un escritorio, y arriba sus tres botones, salvo que se pida sin ellos.
pub(crate) fn poner_lo_de_macos() {
    let sin = |clave: &str| std::env::var_os(clave).is_some();
    if !sin("UNDALOAD_SIN_FONDO") && !sin("UNDALOAD_SIN_MATERIAL") {
        vista::escritorio::poner_uno_de_muestra();
    }
}

/// La app aislada para el visor sin ventana. El aspecto se elige por el entorno:
///
/// - `UNDALOAD_IDENTIDAD`: `marea`, `abisal`, `coral`, `arrecife`, `aurora`, `cerezo`,
///   `medusa`, `ambar`, `tinta` o `grafito`.
/// - `UNDALOAD_TEMA`: ruta de un tema de la persona, que manda sobre la identidad.
/// - `UNDALOAD_IDIOMA`: `es`, `en`, `zh-Hans` o `marcas`, que señala lo que se puede traducir.
/// - `UNDALOAD_TRANSPARENCIA`: de 0 a 1.
/// - `UNDALOAD_DENSIDAD`: `comoda`, `normal` o `compacta`.
/// - `UNDALOAD_LETRA`: `menor`, `mac`, `mayor` o `muy-grande`.
/// - `UNDALOAD_ABRIR`: ruta del archivo que abre la escena `visor-de-verdad`.
/// - `UNDALOAD_TITULO`: cómo se llama el vídeo de la escena `video`.
/// - `UNDALOAD_SIN_MATERIAL=1`: sin el escritorio de muestra ni los botones de la ventana, con el gris que pone Rune
///   cuando no hay macOS debajo. Es como salían antes todas: para comparar una captura con otra de entonces.
/// - `UNDALOAD_SIN_FONDO=1`: la captura sale con la transparencia de la ventana, para componerla
///   sobre un escritorio (`scripts/banco_vidrio.py`).
pub fn app_del_visor() -> App<State> {
    fn iniciar() -> State {
        let leer = |clave: &str| std::env::var(clave).ok();
        let suyo = leer("UNDALOAD_TEMA")
            .and_then(|ruta| std::fs::read_to_string(ruta).ok())
            .and_then(|texto| temas::suyo::TemaSuyo::leer("de-muestra", &texto).ok())
            .map(std::sync::Arc::new);
        let de_serie = || {
            leer("UNDALOAD_IDENTIDAD")
                .and_then(|id| temas::Identidad::de_id(&id))
                .unwrap_or_default()
        };
        State {
            mis_temas: mis_temas::MisTemas::con(suyo.iter().cloned().collect()),
            apariencia: apariencia::Apariencia::nueva(
                suyo.map_or_else(
                    || apariencia::Cual::DeSerie(de_serie()),
                    apariencia::Cual::Suyo,
                ),
                leer("UNDALOAD_TRANSPARENCIA")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(transparencia::DE_SERIE),
            )
            .con(
                leer("UNDALOAD_DENSIDAD")
                    .and_then(|id| apariencia::Densidad::de_id(&id))
                    .unwrap_or_default(),
                leer("UNDALOAD_LETRA")
                    .and_then(|id| apariencia::Letra::de_id(&id))
                    .unwrap_or_default(),
                leer("UNDALOAD_EFECTOS")
                    .and_then(|id| apariencia::Efectos::de_id(&id))
                    .unwrap_or_default(),
            ),
            sin_fondo: leer("UNDALOAD_SIN_FONDO").is_some(),
            estampas: estampas::Estampas::para_capturas(),
            ..State::default()
        }
    }
    if let Some(suyo) = std::env::var(undaload_idioma::VARIABLE)
        .ok()
        .and_then(|id| undaload_idioma::Idioma::de_id(&id))
    {
        idioma::empezar(suyo);
    }
    poner_lo_de_macos();
    App::new(spec(iniciar, runtime::conectar))
        .effect_compositor(vista::Pintor::default())
        .settle_ready(std::time::Duration::from_secs(10), |s| s.visor.listo())
        // Para los guiones que recorren un visor.
        .on_key_capture(visor::tecla)
        .transparent(std::env::var_os("UNDALOAD_SIN_FONDO").is_some())
}

/// La app aislada con sus menús, Servicios y cierre, para probarlos sin ventana.
pub fn app_aislada() -> App<State> {
    con_ganchos(App::new(app_spec_aislada()))
}

/// La app aislada en una ventana como la de verdad, para medirla en vivo.
pub fn app_aislada_con_ventana() -> App<State> {
    con_ventana(app_aislada())
}
