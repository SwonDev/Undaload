//! Lo que la interfaz promete, mirado sobre el árbol que Rune dispone, sin abrir ventana.

use rune::{App, ElementInfo, Env, Key, KeyEvent, Runtime};
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

use crate::escenas::{self, ESCENAS};
use crate::paginas::{Pagina, QueHay};
use crate::state::{Alta, Dialogo, Pantalla, Respuesta, State};
use crate::vista::EN_MAS;
use undaload_sources::SourceKind;

mod a_primera_vista;
mod abrir_y_cerrar;
/// Lo que se remató después de las críticas de la 58 y la 60.
mod acabado;
mod al_final;
mod arreglos;
/// Densidad, letra y lo que hace que ninguna pantalla se quede atrás.
mod aspecto;
/// El panel de la barra de menús.
mod barra;
mod biblioteca;
mod compras;
mod con_teclado;
mod costumbre;
mod detalles;
mod detras;
mod ficha_entera;
mod fichas;
mod filtros;
mod fuentes_nuevas;
mod gente;
mod hoy;
mod llegar;
mod mano;
/// Todos los casos de una descarga.
mod matriz;
/// Lo de la música.
mod musica;
/// Que nadie pierda nada ni se quede sin saber.
mod nada_se_pierde;
/// Lo de la obra entera.
mod obra;
/// Descargas por otro orden y en columnas.
mod ordenadas;
/// La portada de Buscar, punto por punto.
mod portada;
/// Lo que se promete, comparado con lo que se hace.
mod promesas;
/// Lo de la quinta crítica.
mod quinta;
/// Lo que se ha acortado, pulsado y contado.
mod recorridos;
pub(crate) mod se_ve;
/// Una por cada cosa que la app decía y no era verdad.
mod verdad;
/// Lo mismo, con lo que se añadió para arreglarlo.
mod verdad_nueva;

mod webs;

const ALTO: f32 = 740.0;

/// En el idioma en el que se llama: dentro de `undaload_idioma::con`, en ese.
fn escena(nombre: &str, ancho: f32) -> Runtime<State> {
    match undaload_idioma::actual() {
        undaload_idioma::Idioma::Espanol => escena_con(nombre, ancho, |_| {}),
        otro => escena_en(otro, nombre, ancho),
    }
}

/// La escena en otro idioma. `undaload_idioma::con` a secas no basta: al arrancar, la app pone el de sus ajustes, y como ahí
/// no hay ninguno vuelve al español. Aun así hay que llamarla dentro de `con`, que al acabar deja el que había.
fn escena_en(idioma: undaload_idioma::Idioma, nombre: &str, ancho: f32) -> Runtime<State> {
    escena_con(nombre, ancho, |s| {
        idioma.id().clone_into(&mut s.preferencias.idioma);
        crate::idioma::aplicar(s);
    })
}

fn escena_con(nombre: &str, ancho: f32, antes: impl FnOnce(&mut State)) -> Runtime<State> {
    let preparar = ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .unwrap_or_else(|| panic!("no hay escena «{nombre}»"))
        .1;
    let mut rt =
        App::new(crate::app_spec_aislada()).headless_runtime((ancho, ALTO), Env::new(true, 1.0));
    preparar(&mut rt.state);
    antes(&mut rt.state);
    asentar(&mut rt);
    rt
}

/// El aviso de que va lento lleva a donde se pone el modelo de otro ordenador.
#[test]
fn si_va_lento_el_aviso_lleva_a_su_ajuste() {
    let mut rt = escena("asistente-vacio", 1280.0);
    rt.state.avisar_con_su_ajuste(
        "En este Mac Undine contesta despacio. Hay una calidad más ligera, que va más deprisa: ponla en Ajustes",
    );
    let lleva = rt.state.aviso.as_ref().and_then(|a| a.lleva);
    assert_eq!(lleva, Some(crate::errores::Lleva::Ajustes));
    crate::runtime::contestar_con(&mut rt.state, crate::runtime::OTRO_ORDENADOR);
    assert_eq!(rt.state.pantalla, Pantalla::Ajustes);
    assert_eq!(rt.state.selectores.filtro.text, "Asistente");
}

/// En uno de 8 GB se dice qué se descarga, y que se puede usar el modelo de otro ordenador.
#[test]
fn en_un_mac_pequeno_se_dice_que_modelo_lleva() {
    let rt = escena("asistente-falta-pequeno", 1120.0);
    assert!(
        se_lee(&rt, "otro ordenador con más memoria"),
        "{:?}",
        textos(&rt)
    );
    let rt = escena("asistente-bajando-pequeno", 1120.0);
    let suyo = &undaload_brain::eleccion::Calidad::PEQUENA.pesos().nombre;
    assert!(se_lee(&rt, suyo), "{:?}", textos(&rt));
    let rt = escena("calidad-ocho", 1120.0);
    assert!(se_lee(&rt, "8 GB · este Mac"), "{:?}", textos(&rt));
}

/// Con el de otro ordenador puesto, da igual que el de aquí no quepa.
#[test]
fn con_otro_servidor_el_asistente_esta_disponible() {
    let mut rt = escena("asistente-impedido", 1280.0);
    rt.state.asistente.motor_elegido = true;
    rt.state.preferencias.motor_asistente_elegido = true;
    asentar(&mut rt);
    assert!(se_lee(&rt, "Pídelo como lo dirías"), "{:?}", textos(&rt));
    assert!(crate::calidad::se_puede_escribir(&rt.state));
}

/// Llegue o no la imagen, lo de debajo no se mueve; y de lo que solo está en la lista no se pide nada.
#[test]
fn las_imagenes_de_una_ficha_tienen_su_sitio_desde_el_principio() {
    for ancho in [390.0, 1120.0] {
        let sitio = |nombre| donde(&escena(nombre, ancho), "un-vistazo");
        let llega = sitio("vistazo-cargando");
        for otra in ["vistazo-cargado", "vistazo-fallido"] {
            assert_eq!(sitio(otra), llega, "{ancho} {otra}");
        }
    }
    let mut s = State {
        pantalla: Pantalla::Buscar,
        ..State::default()
    };
    let r = escenas::resultado(
        "Don Quijote",
        SourceKind::Gutenberg,
        undaload_sources::Category::Libros,
        0,
        0,
    );
    assert!(crate::consultor::InfraRed::hay_vistazo(&r));
    s.resultados = vec![r];
    crate::vista::vistazo::pedir(&mut s);
    assert!(s.detalle_vistazo.is_empty());
}

#[test]
fn un_trozo_se_ofrece_y_no_suena_solo() {
    for (nombre, boton) in [
        ("vistazo-audio", "Escuchar un trozo"),
        // Es un archivo suelto en su web: se ve entero.
        ("vistazo-peertube", "Ver sin descargar"),
    ] {
        for ancho in [390.0, 1120.0] {
            let rt = escena(nombre, ancho);
            assert!(boton_con(&rt, boton), "{ancho}: {:?}", textos(&rt));
            assert!(rt.state.viendo.is_none());
        }
    }
    // Por Tor solo se trae el principio.
    let mut rt = escena("vistazo-peertube", 1120.0);
    rt.state.preferencias.privada = true;
    rt.frame(0.1);
    assert!(boton_con(&rt, "Ver un trozo"), "{:?}", textos(&rt));
}

#[test]
fn la_imagen_de_una_ficha_se_abre_en_el_visor() {
    let mut rt = escena("vistazo-cargado", 1120.0);
    rt.click("un-vistazo-siguiente");
    rt.click("un-vistazo-imagen-1");
    let abierto = rt
        .state
        .visor
        .abierto
        .as_ref()
        .expect("visor de la muestra");
    assert_eq!(abierto.pase.especie, crate::visor::Especie::Imagen);
    assert_eq!(abierto.pase.titulo, "Carta náutica del Atlántico");
    assert_eq!(abierto.pase.descarga, None);
}

/// Pinta hasta que lo que depende del fotograma anterior ya está en su sitio.
fn asentar(rt: &mut Runtime<State>) {
    for _ in 0..2 {
        rt.frame(0.0);
        rt.settle_all();
    }
}

/// Baja hasta que se pueda pulsar: Ajustes no cabe entero.
fn traer_a_la_vista(rt: &mut Runtime<State>, clave: &str) {
    for _ in 0..60 {
        let elementos = rt.elements();
        let suyo = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some(clave))
            .unwrap_or_else(|| panic!("no está «{clave}»"));
        if suyo.rect[1] + suyo.rect[3] < 600.0 {
            return;
        }
        // Encima de él: más a un lado, en ancho, se movería la barra lateral.
        let x = suyo.rect[0] + suyo.rect[2] / 2.0;
        rt.wheel(x, 400.0, -120.0);
        asentar(rt);
    }
}

fn es_control(e: &ElementInfo) -> bool {
    e.focusable || e.role == "button"
}

fn a_la_vista(e: &ElementInfo) -> bool {
    !e.exiting && e.opacity > 0.01 && e.rect[2] > 0.0 && e.rect[3] > 0.0
}

/// Los controles que asoman por fuera de su panel (o de la ventana, si van por encima de él).
fn fuera_de_su_panel(rt: &Runtime<State>, ancho: f32) -> Vec<String> {
    let elementos = rt.elements();
    let panel = elementos
        .iter()
        .find(|e| e.key.as_deref() == Some("panel-vivo"))
        .expect("la ventana tiene panel");
    // Lo que se desliza de lado puede asomar: para eso se desliza. La cabecera de una tabla va con sus filas.
    let deslizan: Vec<String> = elementos
        .iter()
        .filter(|e| e.scroll_axes[0] || e.key.as_deref() == Some("cabecera-tabla"))
        .map(|e| format!("{}/", e.path))
        .collect();
    let dentro_de_panel = format!("{}/", panel.path);
    elementos
        .iter()
        .filter(|e| es_control(e) && a_la_vista(e))
        .filter(|e| !deslizan.iter().any(|d| e.path.starts_with(d)))
        .filter_map(|e| {
            let (izquierda, derecha) = if e.path.starts_with(&dentro_de_panel) {
                (panel.rect[0], panel.rect[0] + panel.rect[2])
            } else {
                (0.0, ancho)
            };
            let sobra = (izquierda - e.rect[0]).max(e.rect[0] + e.rect[2] - derecha);
            (sobra > 1.0).then(|| format!("{} se sale {sobra:.0} pt", e.path))
        })
        .collect()
}

#[test]
fn ningun_control_se_sale_de_su_panel_a_ningun_ancho() {
    // Cada escena es independiente y disponer miles de ventanas en un solo hilo tarda minutos.
    let hilos = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let elegidas = &escenas::elegidas();
    let fallos: Vec<String> = std::thread::scope(|ambito| {
        let tandas: Vec<_> = (0..hilos)
            .map(|hilo| {
                ambito.spawn(move || {
                    elegidas
                        .iter()
                        .skip(hilo)
                        .step_by(hilos)
                        .flat_map(|(nombre, _)| barrer(nombre))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        tandas
            .into_iter()
            .flat_map(|t| t.join().expect("el barrido no entra en pánico"))
            .collect()
    });
    assert!(
        fallos.is_empty(),
        "{} casos:\n{}",
        fallos.len(),
        fallos.join("\n")
    );
}

/// Un texto se corta en un renglón o se parte en varios. Con las dos cosas puestas, unos anchos lo enseñan entero y
/// otros lo dejan a medias con sitio de sobra debajo: «Película de 1927 dirigida por Fritz Lang · Cienc…».
#[test]
fn ningun_texto_se_parte_y_se_corta_a_la_vez() {
    let mut fallos = Vec::new();
    for (nombre, _) in escenas::elegidas() {
        let rt = escena(nombre, 1120.0);
        let malos = rt.elements().into_iter();
        fallos.extend(malos.filter_map(|e| {
            let [_, _, _, alto] = e.rect;
            let [_, escrito] = e.text_size?;
            let renglon = e.text_style.as_ref()?.line_height;
            // Se ha medido con varios renglones y se ha escrito uno.
            let a_medias = e.text_cut && escrito < 1.5 * renglon && alto > 1.5 * renglon;
            a_medias.then(|| format!("{nombre}: {}", e.text.unwrap_or_default()))
        }));
    }
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}

/// De 640 a 2560 puntos, de 40 en 40, con el lateral abierto y cerrado.
fn barrer(nombre: &str) -> Vec<String> {
    let mut fallos = Vec::new();
    let mut rt = escena(nombre, 640.0);
    for abierto in [true, false] {
        rt.state.lateral.set_open(abierto);
        for paso in 0..=48 {
            let ancho = 640.0 + 40.0 * paso as f32;
            rt.set_viewport((ancho, ALTO), 1.0);
            asentar(&mut rt);
            if let Some(primero) = fuera_de_su_panel(&rt, ancho).first() {
                fallos.push(format!(
                    "{nombre} a {ancho:.0} (lateral {abierto}): {primero}"
                ));
            }
        }
    }
    fallos
}

/// El lateral se puede ensanchar arrastrando: nada puede salirse tampoco entonces.
#[test]
fn con_el_lateral_al_maximo_nada_se_sale() {
    let mut fallos = Vec::new();
    for nombre in [
        "inicio",
        "resultados",
        "detalle",
        "descargas",
        "descarga-detalle",
    ] {
        let mut rt = escena(nombre, 720.0);
        rt.state.lateral.set_width(300.0);
        for paso in 0..=12 {
            let ancho = 720.0 + 40.0 * paso as f32;
            rt.set_viewport((ancho, ALTO), 1.0);
            asentar(&mut rt);
            fallos.extend(
                fuera_de_su_panel(&rt, ancho)
                    .first()
                    .map(|f| format!("{nombre} a {ancho:.0}: {f}")),
            );
        }
    }
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}

/// Quien no ve la pantalla solo tiene el nombre para saber a qué fila pertenece un botón.
#[test]
fn cada_boton_se_distingue_por_su_nombre() {
    let mut fallos = Vec::new();
    for (nombre, _) in escenas::elegidas() {
        let rt = escena(nombre, 1120.0);
        let mut vistos = std::collections::BTreeMap::<String, usize>::new();
        for e in rt.elements() {
            if e.role == "button" && a_la_vista(&e) && !e.inert {
                let nombre = e.accessible_name.clone().unwrap_or_default();
                *vistos.entry(nombre).or_default() += 1;
            }
        }
        for (boton, veces) in vistos {
            if boton.trim().is_empty() || veces > 1 {
                fallos.push(format!("{nombre}: {veces} botones «{boton}»"));
            }
        }
    }
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}

/// ¿Lleva ese botón esa cuenta?
fn cuenta_de(rt: &Runtime<State>, clave: &str, cuantos: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| a_la_vista(e) && e.path.contains(clave) && e.text.as_deref() == Some(cuantos))
}

/// Lo que se lee en pantalla.
fn textos(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(a_la_vista)
        .filter_map(|e| e.text)
        // Las cifras van pegadas a su unidad; aquí da igual con qué espacio. Y por dónde se puede partir no se lee.
        .map(|t| t.replace('\u{a0}', " ").replace('\u{200b}', ""))
        .collect()
}

fn se_lee(rt: &Runtime<State>, trozo: &str) -> bool {
    textos(rt).iter().any(|t| t.contains(trozo))
}

/// Cuántas dice cada grupo de Descargas que tiene, de arriba abajo.
fn cuentas(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some("cuantas"))
        .filter_map(|e| e.text)
        .collect()
}

fn boton_con(rt: &Runtime<State>, etiqueta: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| es_control(e) && e.label.as_deref().is_some_and(|l| l.contains(etiqueta)))
}

#[test]
fn cada_cosa_que_le_pasa_a_una_de_ed2k_se_dice() {
    let rt = escena("ed2k-descargas", 1120.0);
    for frase in [
        "Comprobando lo que ya hay en el disco",
        "Terminando: se lleva a su carpeta",
        "No está en su carpeta",
        "Comprobando cuál es su archivo",
        "El disco «Cine» no está conectado",
        "ya se está volviendo a pedir",
        "Subiendo a otros",
    ] {
        assert!(se_lee(&rt, frase), "{frase}: {:?}", textos(&rt));
    }
    assert!(!se_lee(&rt, "esperando a quien comparta"));
    assert!(boton_con(&rt, "Hacer sitio para") && boton_con(&rt, "Continuar Un perro"));
    // Sin saber cuál es su archivo no se ofrece verlo.
    assert!(!boton_con(&rt, "Ver Nosferatu") && !boton_con(&rt, "Ver Metropolis"));

    let rt = escena("ed2k-apagado", 1120.0);
    assert!(se_lee(&rt, "eD2k está apagado"), "{:?}", textos(&rt));
    assert!(boton_con(&rt, "Encender eD2k para"));
    assert!(!se_lee(&rt, "Esperando a que arranque la red eD2k"));
}

#[test]
fn al_anadir_se_dice_donde_acabara_cada_uno() {
    let rt = escena("anadir-ed2k", 1120.0);
    assert!(
        se_lee(&rt, "/Volumes/Cine/Películas/eD2k"),
        "{:?}",
        textos(&rt)
    );
    let rt = escena("anadir-mezcla", 1120.0);
    assert!(
        se_lee(
            &rt,
            "/Volumes/Cine/Películas; lo de eD2k, en /Volumes/Cine/Películas/eD2k"
        ),
        "{:?}",
        textos(&rt)
    );
}

#[test]
fn antes_de_compartir_se_dice_si_se_podra_buscar_en_ed2k() {
    let mut rt = escena("compartir", 1120.0);
    let avisa = "cualquiera puede encontrarlo buscando su nombre";
    assert!(se_lee(&rt, avisa), "{:?}", textos(&rt));
    let mut con = |en_ed2k| {
        rt.state.dialogo = Some(Dialogo::Compartir(crate::state::Reparto::Elegido {
            ruta: "/tmp/a".into(),
            en_ed2k,
            privado: None,
            como: Box::default(),
        }));
        asentar(&mut rt);
        (se_lee(&rt, "Publicarlo también"), se_lee(&rt, avisa))
    };
    assert_eq!(con(Some(false)), (true, false));
    assert_eq!(
        con(None),
        (false, false),
        "sin eD2k en marcha no se habla de él"
    );
    // Una carpeta también se publica, aunque no tenga un enlace.
    rt.state.dialogo = Some(Dialogo::Compartir(crate::state::Reparto::Hecho {
        nombre: "a".into(),
        magnet: "magnet:?xt=urn:btih:aa".into(),
        en_ed2k: true,
        ed2k: None,
        aviso: None,
        privado: None,
    }));
    asentar(&mut rt);
    assert!(se_lee(&rt, "También en eD2k y Kad"));
}

/// El primer texto que contiene `trozo` cabe entero.
fn entero(rt: &Runtime<State>, trozo: &str) -> bool {
    rt.elements()
        .into_iter()
        .find(|e| {
            a_la_vista(e)
                && e.text
                    .as_deref()
                    .is_some_and(|t| t.replace('\u{a0}', " ").contains(trozo))
        })
        .is_some_and(|e| !e.text_cut)
}

fn torrent(id: &str, velocidad: Option<u64>, progreso: f64) -> Transferencia {
    Transferencia {
        infohash: id.to_owned(),
        nombre: "Big Buck Bunny".to_owned(),
        progreso,
        estado: EstadoDescarga::Descargando,
        tamano: Some(276_000_000),
        motor: EngineKind::Rqbit,
        velocidad,
        // Como lo da el motor propio: sin red todavía y revisando el disco.
        comprobando: velocidad.is_none(),
        restante: None,
        ruta: None,
        subida: None,
        subido: None,
        pares: None,
    }
}

/// La pantalla de Descargas con solo lo que se le ponga.
fn descargas(preparar: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut rt = escena("descargas-vacias", 1120.0);
    preparar(&mut rt.state);
    asentar(&mut rt);
    rt
}

#[test]
fn mientras_comprueba_no_dice_que_esta_al_cien_por_cien_bajado() {
    let rt = descargas(|s| s.transferencias = vec![torrent("a", None, 100.0)]);
    assert!(se_lee(&rt, "Comprobando lo que ya hay en el disco · 100 %"));
    assert!(!se_lee(&rt, "esperando a quien comparta"));
    // Lo que quedará en pausa también se comprueba antes: no está «en pausa al 100 %».
    let rt = descargas(|s| {
        let mut en_pausa = torrent("a", None, 100.0);
        en_pausa.estado = EstadoDescarga::Pausada;
        s.transferencias = vec![en_pausa];
    });
    assert!(se_lee(&rt, "Comprobando lo que ya hay en el disco · 100 %"));
    assert!(!se_lee(&rt, "En pausa"), "{:?}", textos(&rt));
    assert!(
        rt.elements()
            .iter()
            .any(|e| { e.accessible_name.as_deref() == Some("Comprobación de Big Buck Bunny") })
    );
    // En la red y sin velocidad todavía, sí es esperar.
    let rt = descargas(|s| s.transferencias = vec![torrent("a", Some(0), 5.0)]);
    assert!(se_lee(&rt, "esperando a quien comparta"));
}

#[test]
fn el_muelle_no_pierde_cuantas_mas_bajan_ni_hace_pasar_el_total_por_una() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("buscar-con-descargas", ancho);
        rt.state.transferencias[0].nombre = "Un nombre larguísimo que no cabe de ninguna manera \
                                             en el hueco que le deja el muelle"
            .to_owned();
        asentar(&mut rt);
        // «y 2 más», del muelle: en los resultados también se lee «la que más se comparte».
        assert!(entero(&rt, "y 2 más"), "a {ancho}: {:?}", textos(&rt));
        assert!(entero(&rt, "en total"), "a {ancho}: {:?}", textos(&rt));
    }
}

#[test]
fn el_aviso_flota_sin_encoger_la_ventana() {
    let solapa = |a: [f32; 4], b: [f32; 4]| {
        a[0] < b[0] + b[2] - 0.5
            && a[0] + a[2] > b[0] + 0.5
            && a[1] < b[1] + b[3] - 0.5
            && a[1] + a[3] > b[1] + 0.5
    };
    let mut con_aviso = 0usize;
    let elegidas = escenas::elegidas();
    let todas = elegidas.len() == ESCENAS.len();
    for (nombre, _) in elegidas {
        for ancho in [390.0, 720.0, 1120.0, 1600.0, 2560.0] {
            let rt = escena(nombre, ancho);
            let elementos = rt.elements();
            let Some(aviso) = elementos
                .iter()
                .find(|e| e.key.as_deref() == Some("aviso-abajo"))
            else {
                continue;
            };
            con_aviso += 1;
            let alto = elementos
                .iter()
                .find(|e| e.key.as_deref() == Some("undaload"))
                .expect("raiz")
                .rect[3];
            let suyo = format!("{}/", aviso.path);
            let panel = elementos
                .iter()
                .find(|e| e.key.as_deref() == Some("panel-vivo"))
                .expect("panel");
            assert!(
                panel.rect[1] + panel.rect[3] >= alto - 12.0,
                "{nombre} a {ancho}: el panel {:?} quedó encogido por el aviso {:?} (alto {alto})",
                panel.rect,
                aviso.rect
            );
            assert!(aviso.rect[0] >= 0.0 && aviso.rect[1] >= 0.0);
            assert!(aviso.rect[0] + aviso.rect[2] <= ancho + 0.5);
            assert!(aviso.rect[1] + aviso.rect[3] <= alto + 0.5);
            // Lo que está pasando no se cierra: se va solo cuando acaba.
            let en_curso = matches!(
                rt.state.aviso_a_la_vista(),
                Some(std::borrow::Cow::Owned(_))
            );
            assert!(
                en_curso
                    || elementos
                        .iter()
                        .any(|e| es_control(e) && e.path.starts_with(&suyo))
            );
            // El reproductor y los visores ocupan la ventana entera: lo de debajo ni se ve ni se puede pulsar. Con ellos
            // delante cuentan sus mandos y lo que va encima, y también en estrecho.
            let sala = elementos
                .iter()
                .position(|e| matches!(e.key.as_deref(), Some("reproductor" | "visor")));
            if ancho >= 720.0 || sala.is_some() {
                // Un menú abierto va encima del aviso: no lo tapa él.
                let menu = elementos.iter().find(|e| e.key.as_deref() == Some("menu"));
                let del_menu = |e: &ElementInfo| menu.is_some_and(|m| e.path.starts_with(&m.path));
                // Ningún botón de acción visible en las filas queda tapado por el aviso.
                for e in elementos.iter().skip(sala.unwrap_or(0)) {
                    if !es_control(e) || !a_la_vista(e) || e.path.starts_with(&suyo) || del_menu(e)
                    {
                        continue;
                    }
                    // Una lista entera no es un botón: se desplaza, y deja sitio debajo.
                    // Lo mismo el «5 con error» de un título: va con ella.
                    if e.key.as_deref() == Some("abrir-ficha")
                        || e.key
                            .as_deref()
                            .is_some_and(|k| k.starts_with("con-error-"))
                        || matches!(e.role, "listbox" | "option")
                    {
                        continue;
                    }
                    assert!(
                        // De una fila que acaba antes que el aviso, lo de debajo ya no se ve.
                        e.visible[3] < 1.0 || !solapa(aviso.rect, e.visible),
                        "{nombre} a {ancho}: el aviso {:?} tapa el botón {:?} ({:?})",
                        aviso.rect,
                        e.label,
                        e.rect
                    );
                }
            }
        }
    }
    assert!(
        con_aviso > 0 || !todas,
        "debe haber al menos una escena con aviso"
    );
}

#[test]
fn resultados_alinea_orden_y_filas_en_todos_los_anchos() {
    for nombre in ["resultados", "detalle"] {
        for ancho in [390.0, 720.0, 1120.0, 1600.0, 2560.0] {
            if nombre == "detalle" && ancho < 980.0 {
                continue;
            }
            let rt = escena(nombre, ancho);
            let els = rt.elements();
            let orden = els
                .iter()
                // Con columnas es un botón que dice cuál es el puesto; sin ellas, una palabra delante de los órdenes.
                .find(|e| {
                    e.text.as_deref() == Some("Ordenar")
                        || e.text.is_some() && e.path.contains("columna-orden")
                })
                .expect("el orden");
            let titulos: Vec<_> = els
                .iter()
                .filter(|e| e.key.as_deref() == Some("portada-propia") && a_la_vista(e))
                // La de la ficha va a su aire.
                .filter(|e| e.rect[2] < 60.0)
                .collect();
            assert!(titulos.len() > 3, "{nombre} a {ancho}: faltan filas");
            assert!(
                (orden.rect[0] - titulos[0].rect[0]).abs() <= 0.5,
                "{nombre} a {ancho}: «Ordenar» x={} != portada x={}",
                orden.rect[0],
                titulos[0].rect[0]
            );
            // La palabra de cuánto se comparte acaba en la misma vertical en todas las filas.
            let finales: Vec<f32> = els
                .iter()
                .filter(|e| {
                    a_la_vista(e)
                        && e.label
                            .as_deref()
                            .is_some_and(|l| l.starts_with("Descarga ") && l.contains(": lo "))
                })
                .map(|e| e.rect[0] + e.rect[2])
                .collect();
            if ancho >= 720.0 {
                assert!(finales.len() > 3, "{nombre} a {ancho}: faltan celdas");
            }
            assert!(
                finales.windows(2).all(|p| (p[0] - p[1]).abs() <= 0.5),
                "{nombre} a {ancho}: {finales:?}"
            );
        }
    }
}

#[test]
fn ayuda_sin_hueco_y_2560_acotado() {
    let rt = escena("ayuda", 1120.0);
    let els = rt.elements();
    let dialogo = els
        .iter()
        .find(|e| e.key.as_deref() == Some("dialogo"))
        .expect("dialogo");
    let ayuda = els
        .iter()
        .find(|e| e.key.as_deref() == Some("ayuda"))
        .expect("ayuda");
    let abajo_dialogo = dialogo.rect[1] + dialogo.rect[3];
    let abajo_ayuda = ayuda.rect[1] + ayuda.rect[3];
    assert!(
        abajo_dialogo - abajo_ayuda <= 30.0,
        "demasiado aire bajo ayuda: {} pt",
        abajo_dialogo - abajo_ayuda
    );

    let rt_ancho = escena("descargas", 2560.0);
    let franja = rt_ancho
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("franja"))
        .expect("franja");
    assert!(
        franja.rect[2] <= 1241.0,
        "la franja se estiró demasiado a 2560: {}",
        franja.rect[2]
    );
}

#[test]
fn antes_de_instalar_lo_de_video_se_avisa() {
    let url = "https://ejemplo.org/ver/1".to_owned();
    let rt = descargas(|s| {
        // Sin `abrir`, que la miraría de verdad.
        s.dialogo = Some(Dialogo::Anadir {
            texto: rune::TextEdit::new(&url),
            carpeta: None,
        });
        s.pagina = Some(Pagina::nueva(url.clone(), Some(Ok(QueHay::FaltanVideos))));
    });
    assert!(
        se_lee(&rt, "hay que instalar antes las herramientas de vídeo"),
        "{:?}",
        textos(&rt)
    );
    assert!(
        se_lee(&rt, &crate::paginas::peso_de_videos(&rt.state)),
        "{:?}",
        textos(&rt)
    );
    assert!(entero(&rt, "hay que instalar"), "el aviso se lee entero");
    assert!(se_lee(&rt, "Instalar y ver qué hay"));
}

#[test]
fn solo_se_puede_adelantar_lo_que_espera_detras() {
    let esperando = |id: &str| Transferencia {
        estado: EstadoDescarga::EnCola,
        comprobando: false,
        nombre: id.to_uppercase(),
        ..torrent(id, None, 0.0)
    };
    let mut rt = descargas(|s| {
        s.transferencias = vec![esperando("b"), esperando("c")];
        s.cola = vec!["b".into(), "c".into()];
    });
    let ofrecidas = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .filter_map(|e| e.label.clone())
            .filter(|t| t.starts_with("Poner primera"))
            .collect::<Vec<_>>()
    };
    assert_eq!(ofrecidas(&rt), ["Poner primera C"]);
    // Y cuánto ocupa: con eso se decide si dejarla ahí.
    assert!(se_lee(&rt, "En cola: es la siguiente · 276 MB"));

    crate::runtime::ordenar(&mut rt.state, crate::runtime::Orden::Primera, "c");
    asentar(&mut rt);
    assert_eq!(rt.state.cola, ["c", "b"]);
    assert_eq!(ofrecidas(&rt), ["Poner primera B"]);
}

/// La que cedió su sitio por lenta dice por qué espera, y «Conexión», que se deja sitio a otros.
#[test]
fn se_cuenta_quien_cede_el_turno_y_a_quien_se_deja_sitio() {
    let mut rt = escena("deja-sitio", 1120.0);
    assert!(se_lee(&rt, "dejarle sitio"), "{:?}", textos(&rt));
    rt.state.dialogo = None;
    asentar(&mut rt);
    let dicho = "cedió su sitio por ir muy lenta y volverá sola";
    assert!(se_lee(&rt, dicho), "{:?}", textos(&rt));
    rt.state.cedieron.clear();
    asentar(&mut rt);
    assert!(!se_lee(&rt, dicho));
}

#[test]
fn con_ed2k_aun_buscando_no_se_dice_que_no_hay_nada() {
    let mut rt = escena("sin-resultados", 1120.0);
    assert!(se_lee(&rt, "Nada para"), "{:?}", textos(&rt));
    let busqueda = rt.state.busqueda.as_mut().expect("búsqueda");
    busqueda
        .fuentes
        .push((SourceKind::Ed2k, Respuesta::Esperando));
    assert_eq!(busqueda.pendientes(), 0, "eD2k no la deja abierta");
    assert!(busqueda.ed2k_pendiente());
    asentar(&mut rt);
    assert!(!se_lee(&rt, "Nada para"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "eD2k"), "{:?}", textos(&rt));
}

#[test]
fn lo_que_no_tiene_acceso_empieza_plegado() {
    let mut rt = descargas(|s| s.pantalla = Pantalla::Fuentes);
    let motivo = crate::consultor::NO_DISPONIBLES[0].1;
    assert!(se_lee(&rt, "Sin acceso ahora mismo"), "{:?}", textos(&rt));
    assert!(!se_lee(&rt, motivo));
    rt.state.ver_sin_acceso = true;
    asentar(&mut rt);
    assert!(se_lee(&rt, motivo), "{:?}", textos(&rt));
}

#[test]
fn una_direccion_web_no_se_busca_entre_quien_comparte() {
    let rt = descargas(|s| {
        s.altas.insert(
            "https://ejemplo.org/a".into(),
            Alta {
                titulo: "a · ejemplo.org".into(),
                fallo: None,
                de_la_web: true,
                ..Alta::default()
            },
        );
    });
    assert!(se_lee(&rt, "Preguntando al servidor"));
    assert!(!se_lee(&rt, "quien lo comparte"));
}

#[test]
fn lo_que_ya_se_tiene_se_dice_y_no_se_anuncia_como_nuevo() {
    let hash = "08ada5a7a6183aae1e09d831df6748d566095a10";
    let magnet = format!("magnet:?xt=urn:btih:{hash}&dn=Sintel");
    let mut rt = descargas(|s| {
        s.transferencias = vec![torrent(hash, Some(0), 100.0)];
        s.abrir(Dialogo::Anadir {
            texto: rune::TextEdit::new(&magnet),
            carpeta: None,
        });
    });
    assert!(se_lee(&rt, "Ya está en tus descargas"), "{:?}", textos(&rt));
    crate::runtime::anadir(&mut rt.state);
    assert!(rt.state.altas.is_empty(), "no se pide otra vez");
    let aviso = rt.state.aviso.as_ref().expect("se dice algo");
    assert_eq!(aviso.texto, "Ya está en tus descargas");
}

#[test]
fn el_espacio_libre_es_el_mismo_en_toda_la_ventana() {
    const GB: u64 = 1_000_000_000;
    let mut rt = descargas(|s| {
        // Bajando de verdad: sin nada que se mueva no hay tarjeta.
        s.transferencias = vec![torrent("a", Some(4_000_000), 5.0)];
        s.disco = Some((352 * GB, 994 * GB));
        if let Some(equipo) = &mut s.equipo {
            // La cifra que se midió al arrancar, ya vieja.
            equipo.disk_free_gib = Some(999.0);
        }
    });
    let libre = crate::formato::tamano(352 * GB);
    assert!(se_lee(&rt, &format!("{libre} libres")), "lateral");
    let cifra = libre.split(' ').next().unwrap_or_default();
    assert!(textos(&rt).iter().any(|t| t == cifra), "tarjeta");
    rt.state.pantalla = Pantalla::Ajustes;
    asentar(&mut rt);
    assert!(!se_lee(&rt, "999"), "{:?}", textos(&rt));
    // Y el asistente cuenta la misma.
    assert_eq!(
        crate::runtime::situacion(&rt.state, &[]).disco_libre_gb,
        Some(352)
    );
}

#[test]
fn en_estrecho_no_se_cortan_las_cifras_ni_la_carpeta() {
    let rt = escena("red-ed2k", 390.0);
    let cortados: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| a_la_vista(e) && e.text_cut)
        .filter_map(|e| e.text)
        .filter(|t| t.contains("personas"))
        .collect();
    assert!(cortados.is_empty(), "{cortados:?}");
    for nombre in ["enlaces-varios", "video-preparando"] {
        let rt = escena(nombre, 390.0);
        assert!(entero(&rt, "Undaload"), "{nombre}: {:?}", textos(&rt));
    }
}

#[test]
fn una_fuente_sin_preguntar_no_parece_un_enlace_a_una_lista() {
    let rt = escena("canales", 1120.0);
    assert!(se_lee(&rt, "Preparada") && se_lee(&rt, "3 preparadas"));
    assert!(!textos(&rt).iter().any(|t| t == "Lista"));
}

/// Tapada o minimizada, Rune no dibuja pero sigue pasando por `poll` con cada aviso. De ahí salen
/// los avisos del sistema y la descompresión: si dejara de ocurrir, habría que sacarlos de ahí.
#[test]
fn con_la_ventana_tapada_lo_que_llega_se_sigue_aplicando() {
    let mut rt = escena("descargas-vacias", 1120.0);
    let buzon = rt.state.entorno.buzon();
    buzon.enviar(crate::runtime::Evento::Disco(Some((1, 2))));
    assert_ne!(rt.state.disco, Some((1, 2)), "nada lo ha recogido todavía");
    // Lo que hace el anfitrión de Rune al despertarle un aviso con la ventana tapada.
    rt.covered_wake();
    assert_eq!(rt.state.disco, Some((1, 2)));
}

#[test]
fn quitar_un_archivo_pregunta_y_cancelar_no_toca_nada() {
    let mut rt = escena("descarga-sin-uno", 1120.0);
    let hay = |rt: &Runtime<State>, clave: &str| {
        let suya = |e: &ElementInfo| e.key.as_deref() == Some(clave);
        rt.elements().iter().any(|e| suya(e) && a_la_vista(e))
    };
    assert!(hay(&rt, "papelera-0") && hay(&rt, "papelera-3"));
    assert!(!hay(&rt, "papelera-2"), "el que ya se quitó no se ofrece");
    rt.click("papelera-0");
    asentar(&mut rt);
    let Some(Dialogo::QuitarArchivo { indice, nombre, .. }) = &rt.state.dialogo else {
        panic!("no pregunta: {:?}", rt.state.dialogo);
    };
    assert_eq!(*indice, 0);
    assert!(nombre.starts_with("Metropolis"));
    let antes = rt.state.detalle.clone();
    rt.click("cancelar");
    asentar(&mut rt);
    assert!(rt.state.dialogo.is_none() && rt.state.cambiando.is_empty());
    assert_eq!(rt.state.detalle, antes);

    rt.click("papelera-0");
    asentar(&mut rt);
    let id = rt.state.descarga_abierta.clone().expect("abierta");
    assert!(rt.state.aviso.is_none());
    rt.click("archivo-a-la-papelera");
    assert!(rt.state.dialogo.is_none());
    // El motor de la prueba no tiene ese torrent, y a veces ya lo ha dicho.
    let en_marcha = rt.state.cambiando.get(&id) == Some(&"Quitando el archivo");
    assert!(en_marcha || rt.state.aviso.is_some(), "se ha pedido");
}

/// Una terminada y limpia ofrece lo mismo venga de donde venga, y si falta el archivo lo dice.
#[test]
fn las_terminadas_ofrecen_lo_mismo_en_todos_los_motores() {
    use undaload_engines::EngineKind::{Amule, Directa, Rqbit, Video};
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("descargas-terminadas", ancho);
        let limpio = rt
            .state
            .verificaciones
            .values()
            .find(|v| super::es_limpia(v))
            .cloned();
        let mut molde = escena("descargas", ancho).state.transferencias[0].clone();
        molde.estado = undaload_engines::EstadoDescarga::Completada;
        molde.progreso = 100.0;
        molde.comprobando = false;
        let motores = [Rqbit, Amule, Directa, Video];
        rt.state.registro.clear();
        rt.state.transferencias = motores
            .into_iter()
            .chain([Amule])
            .enumerate()
            .map(|(i, motor)| {
                let mut t = molde.clone();
                (t.infohash, t.motor) = (format!("t{i}"), motor);
                t.nombre = format!("Obra {i}.mp4");
                t.ruta = (i < motores.len()).then(|| format!("/tmp/Obra {i}.mp4").into());
                t
            })
            .collect();
        for i in 0..motores.len() {
            let limpio = limpio.clone().expect("una limpia");
            rt.state.verificaciones.insert(format!("t{i}"), limpio);
            rt.state
                .para_ver
                .insert(format!("t{i}"), crate::reproduccion::Clase::Video);
        }
        asentar(&mut rt);
        let de = |rt: &Runtime<State>, i: usize| -> Vec<String> {
            let mut v: Vec<String> = rt
                .elements()
                .iter()
                .filter(|e| a_la_vista(e) && es_control(e))
                .filter_map(|e| e.label.clone())
                .filter(|l| l.contains(&format!("Obra {i}")))
                .map(|l| l.replace(&format!("Obra {i}"), "Obra"))
                .collect();
            v.sort();
            v
        };
        let primera = de(&rt, 0);
        assert!(
            primera.len() >= 5,
            "ficha, ver, Finder, más y quitar: {primera:?}"
        );
        for (i, motor) in motores.iter().enumerate().skip(1) {
            assert_eq!(de(&rt, i), primera, "{motor:?} a {ancho}");
        }
        let textos: String = rt.elements().iter().map(|e| format!("{e:?}")).collect();
        assert!(textos.contains("Comprobando cuál es su archivo"));
    }
}

/// Lo que se vuelve a pedir de un torrent terminado aún no lo ha mirado nadie.
#[test]
fn lo_que_vuelve_a_bajar_no_hereda_el_visto_bueno() {
    let mut rt = escena("descarga-sin-uno", 1120.0);
    let id = rt.state.descarga_abierta.clone().expect("abierta");
    let se_ofrece = |rt: &Runtime<State>| {
        let filas = rt.state.filas();
        let fila = filas.iter().find(|f| f.id == id).expect("fila").clone();
        crate::descarga::a_mano(&rt.state, &fila).is_some()
    };
    for f in rt
        .state
        .transferencias
        .iter_mut()
        .filter(|f| f.infohash == id)
    {
        f.ruta = Some("/tmp/obra".into());
    }
    assert!(se_ofrece(&rt), "limpia y terminada");
    // Dejar de querer uno que ya está no cambia lo que se miró.
    rt.update(|s, _| crate::runtime::elegir_varios(s, &[3], false));
    assert!(se_ofrece(&rt));
    rt.update(|s, _| crate::runtime::elegir_varios(s, &[2], true));
    assert!(!se_ofrece(&rt), "falta mirar el que se ha pedido");

    // Con un cambio a medias no se toca la lista: podría pedir otra vez lo que se está quitando.
    let antes = rt.state.detalle.clone();
    rt.state.cambiando.insert(id.clone(), "Quitando el archivo");
    rt.update(|s, _| crate::runtime::elegir_varios(s, &[2], false));
    assert_eq!(rt.state.detalle, antes);
}

/// Posición de cada icono y nombre de sección en un fotograma concreto.
fn posiciones_secciones(rt: &Runtime<State>) -> std::collections::BTreeMap<String, [f32; 2]> {
    let mut out = std::collections::BTreeMap::new();
    for e in rt.elements() {
        if !a_la_vista(&e) {
            continue;
        }
        let Some(key) = e.key.as_deref() else {
            continue;
        };
        if !matches!(key, "icono" | "nombre") {
            continue;
        }
        if let Some(seccion) = e.path.split('/').find(|seg| seg.starts_with("seccion-")) {
            out.insert(format!("{seccion}/{key}"), [e.rect[0], e.rect[1]]);
        }
    }
    out
}

#[test]
fn el_cambio_de_seccion_no_mueve_iconos_ni_nombres_en_ningun_fotograma() {
    let secuencia = [
        Pantalla::Asistente,
        Pantalla::Descargas,
        Pantalla::Fuentes,
        Pantalla::Ajustes,
        Pantalla::Buscar,
        Pantalla::Descargas,
    ];
    for ancho in [390.0_f32, 1120.0] {
        let mut rt = escena("inicio", ancho);
        let base = posiciones_secciones(&rt);
        // En estrecho, las últimas están en «Más»; en ancho, Compartir va en la barra de arriba.
        let en_mas = if ancho < 720.0 { EN_MAS.len() } else { 1 };
        let caben = Pantalla::TODAS.len() - en_mas;
        assert_eq!(
            base.len(),
            caben * 2,
            "a {ancho:.0} faltan iconos o nombres: {base:?}"
        );
        // Comprobamos cada cambio y una interrupción a mitad de vuelo.
        let mut reloj = 0.0_f64;
        for (idx, destino) in secuencia.iter().enumerate() {
            rt.update(|s, _| s.ir_a(*destino));
            let pasos = if idx == secuencia.len() - 1 { 3 } else { 20 };
            for paso in 0..pasos {
                reloj += 1.0 / 60.0;
                rt.frame(reloj);
                let ahora = posiciones_secciones(&rt);
                for (clave, pos0) in &base {
                    let Some(pos) = ahora.get(clave) else {
                        continue;
                    };
                    let dx = (pos[0] - pos0[0]).abs();
                    let dy = (pos[1] - pos0[1]).abs();
                    assert!(
                        dx <= 0.5 && dy <= 0.5,
                        "a {ancho:.0} hacia {destino:?} paso {paso}: {clave} se movió ({dx:.2}, {dy:.2}) pt ({pos0:?} -> {pos:?})"
                    );
                }
            }
        }
        // Interrupción: saltamos a Ajustes antes de que asiente Descargas.
        rt.update(|s, _| s.ir_a(Pantalla::Ajustes));
        for paso in 0..24 {
            reloj += 1.0 / 60.0;
            rt.frame(reloj);
            let ahora = posiciones_secciones(&rt);
            for (clave, pos0) in &base {
                let Some(pos) = ahora.get(clave) else {
                    continue;
                };
                let dx = (pos[0] - pos0[0]).abs();
                let dy = (pos[1] - pos0[1]).abs();
                assert!(
                    dx <= 0.5 && dy <= 0.5,
                    "a {ancho:.0} interrupción hacia Ajustes paso {paso}: {clave} se movió ({dx:.2}, {dy:.2}) pt"
                );
            }
        }
    }
}

#[test]
fn la_barra_superior_alinea_el_buscador_y_el_haz_cabe_dentro() {
    for ancho in [1120.0_f32, 2560.0] {
        let rt = escena("descargas", ancho);
        let els = rt.elements();
        let por_clave = |k: &str| {
            els.iter()
                .find(|e| e.key.as_deref() == Some(k) && a_la_vista(e))
                .unwrap_or_else(|| panic!("falta {k} a {ancho:.0}"))
                .clone()
        };
        let panel = por_clave("panel-vivo");
        let pastilla = por_clave("pastilla-barra");
        let haz = por_clave("con-haz");
        let compartir = por_clave("compartir");
        let cp = panel.rect[0] + panel.rect[2] * 0.5;
        let cc = pastilla.rect[0] + pastilla.rect[2] * 0.5;
        assert!(
            (cc - cp).abs() <= 1.0,
            "a {ancho:.0}: pastilla centrada en {cc:.1}, panel en {cp:.1}"
        );
        let min_w = if ancho >= 2000.0 { 480.0 } else { 360.0 };
        assert!(
            pastilla.rect[2] >= min_w,
            "a {ancho:.0}: pastilla encogida ({:.1} < {min_w})",
            pastilla.rect[2]
        );
        assert!(
            haz.rect[1] >= -0.5 && haz.rect[1] + haz.rect[3] <= 56.5,
            "a {ancho:.0}: con-haz se sale de la barra ({:?})",
            haz.rect
        );
        assert!(
            compartir.rect[2] >= 80.0,
            "a {ancho:.0}: Compartir debe llevar texto visible ({:?})",
            compartir.rect
        );
    }
}

#[test]
fn el_pie_del_lateral_mide_24_y_ahora_no_se_duplica_en_descargas() {
    let rt_inicio = escena("descargas", 1120.0);
    let els = rt_inicio.elements();
    assert!(
        !els.iter()
            .any(|e| e.key.as_deref() == Some("En curso") && a_la_vista(e)),
        "«Ahora» no debe repetirse en Descargas"
    );
    for clave in ["tranquilo", "conexion"] {
        let el = els
            .iter()
            .find(|e| e.key.as_deref() == Some(clave) && a_la_vista(e))
            .unwrap_or_else(|| panic!("falta {clave}"));
        assert!(
            el.rect[3] >= 24.0,
            "{clave} mide {:.1} pt (< 24)",
            el.rect[3]
        );
    }
    let mut rt = rt_inicio;
    rt.update(|s, _| s.ir_a(Pantalla::Ajustes));
    asentar(&mut rt);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("En curso") && a_la_vista(e)),
        "«Ahora» sí debe verse fuera de Descargas"
    );
}

#[test]
fn en_estrecho_descargas_muestra_cuenta_y_el_aviso_se_pega_al_icono() {
    let mut rt = escena("aviso-terminada", 390.0);
    rt.state.transferencias = vec![torrent("a", Some(1024), 40.0)];
    rt.state.pantalla = Pantalla::Buscar;
    asentar(&mut rt);
    let els = rt.elements();
    let cuenta = els
        .iter()
        .find(|e| {
            e.key.as_deref() == Some("cuenta")
                && e.path.contains("seccion-Descargas")
                && a_la_vista(e)
        })
        .expect("a 390 Descargas debe enseñar la cuenta");
    assert!(cuenta.rect[2] >= 12.0);
    if let Some(aviso) = els.iter().find(|e| {
        e.key.as_deref() == Some("aviso") && e.path.contains("seccion-Asistente") && a_la_vista(e)
    }) {
        let icono = els
            .iter()
            .find(|e| {
                e.key.as_deref() == Some("icono-marco")
                    && e.path.contains("seccion-Asistente")
                    && a_la_vista(e)
            })
            .expect("icono-marco en Asistente");
        assert!(
            aviso.rect[0] >= icono.rect[0] && aviso.rect[0] <= icono.rect[0] + icono.rect[2] + 4.0,
            "aviso suelto: aviso={:?} icono={:?}",
            aviso.rect,
            icono.rect
        );
    }
}

#[test]
fn ajustes_agrupa_por_apartados_y_pliega_avanzado() {
    let mut rt = escena("ajustes", 1120.0);
    for titulo in [
        "Aspecto",
        "Descargas",
        "Conexión",
        "Privacidad",
        "Undaload en el Mac",
        "Undaload se encarga",
    ] {
        assert!(se_lee(&rt, titulo), "falta grupo {titulo}");
    }
    assert!(
        !se_lee(&rt, "Rastreadores públicos"),
        "Avanzado empieza plegado"
    );
    assert!(!se_lee(&rt, "Traer de otro programa"));
    rt.update(|s, _| s.selectores.avanzado = Some(true));
    asentar(&mut rt);
    assert!(se_lee(&rt, "Rastreadores públicos"));
    assert!(se_lee(&rt, "Traer de otro programa"));
    rt.update(|s, _| s.selectores.avanzado = Some(false));
    asentar(&mut rt);
    assert!(!se_lee(&rt, "Rastreadores públicos"));
    // También se abre y cierra pulsando la fila cuando está a la vista.
    let fila = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some("toggle-avanzado"))
        .map(|e| e.rect[1])
        .expect("la fila de Avanzado");
    rt.wheel(600.0, 400.0, 400.0 - fila);
    asentar(&mut rt);
    rt.click("toggle-avanzado");
    asentar(&mut rt);
    assert!(se_lee(&rt, "Rastreadores públicos"));
    rt.click("toggle-avanzado");
    asentar(&mut rt);
    assert!(!se_lee(&rt, "Rastreadores públicos"));

    let bloqueo = escena("ajustes-bloqueo", 1120.0);
    assert!(
        se_lee(&bloqueo, "Direcciones que Undaload evita"),
        "con bloqueo activo Avanzado se abre solo"
    );
}

const ANCHOS: [f32; 4] = [390.0, 720.0, 1120.0, 2560.0];

fn con_clave(rt: &Runtime<State>, clave: &str) -> Option<ElementInfo> {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(clave) && a_la_vista(e))
        .cloned()
}

fn donde(rt: &Runtime<State>, clave: &str) -> [f32; 4] {
    con_clave(rt, clave)
        .unwrap_or_else(|| panic!("no está «{clave}»"))
        .rect
}

#[test]
fn ver_desde_la_fila_la_abre_sin_pasar_por_la_ficha() {
    for ancho in ANCHOS {
        let mut rt = escena("descargas", ancho);
        // Una directa terminada es un solo archivo: no hay que preguntarle a nadie qué trae.
        let hecha = &mut rt.state.transferencias[3];
        assert_eq!(hecha.infohash, "a4");
        hecha.motor = EngineKind::Directa;
        hecha.ruta = Some("/tmp/Viaje a la Luna.mp4".into());
        asentar(&mut rt);
        assert!(con_clave(&rt, "ver-a1").is_some(), "aún baja");
        assert!(con_clave(&rt, "ver-a3").is_none(), "a medias y en pausa");
        assert!(con_clave(&rt, "ver-a6").is_none(), "malware");

        rt.state.altas.clear();
        rt.state.transferencias.retain(|t| t.infohash == "a4");
        asentar(&mut rt);
        // Se titula como en su fila, no como su archivo.
        let en_la_fila = rt.state.fila_por_id("a4").expect("está").titulo();
        rt.click("ver-a4");
        let v = rt.state.viendo.as_ref().expect("se abre");
        assert_eq!(
            (v.id.as_str(), v.titulo.as_str()),
            ("a4", en_la_fila.as_str())
        );
        assert_eq!(rt.state.descarga_abierta, None);
    }
}

/// Con muchos, cada archivo cabe en un renglón y no repite lo que dice el de al lado.
#[test]
fn con_muchos_archivos_cada_uno_va_en_su_renglon() {
    let rt = escena("descarga-archivos", 1512.0);
    let [primero, segundo] = ["archivo-12", "archivo-13"].map(|a| donde(&rt, a));
    assert!(segundo[1] - primero[1] < 40.0, "{primero:?} {segundo:?}");
    let ver = ["ver-12", "ver-14"].map(|v| donde(&rt, v)[0]);
    assert!((ver[0] - ver[1]).abs() < 0.5, "en su columna: {ver:?}");
    let veces = textos(&rt).iter().filter(|t| *t == "Temporada 2").count();
    assert_eq!(veces, 1, "su carpeta se dice una vez");
    // Cuánto lleva cada uno está escrito, también el que no ha empezado y el que ya está.
    let lleva = |i: usize| con_clave(&rt, &format!("lleva-{i}")).and_then(|e| e.text);
    assert!(lleva(12).is_some_and(|t| t.starts_with("100")));
    assert!(lleva(14).is_some_and(|t| t.starts_with('0')));
}

#[test]
fn la_ficha_empieza_por_lo_que_se_puede_hacer_y_pliega_lo_tecnico() {
    for ancho in ANCHOS {
        let mut rt = escena("descarga-detalle", ancho);
        let ver = donde(&rt, "ver-descarga");
        // Lo principal, con palabras; la pausa y lo demás, a su lado y en la misma línea.
        let (pausa, mas) = (
            donde(&rt, "pausar-descarga"),
            donde(&rt, "ficha-mas-descarga"),
        );
        assert!(ver[0] < pausa[0] && pausa[0] < mas[0]);
        assert!((ver[1] - mas[1]).abs() < 4.0, "{ancho}: {ver:?} {mas:?}");
        assert!(mas[1] + mas[3] < donde(&rt, "archivo-0")[1]);
        assert!(donde(&rt, "archivo-0")[1] < donde(&rt, "plegar-torrent")[1]);
        assert!(!se_lee(&rt, "203.0.113.24") && !se_lee(&rt, "opentrackr"));
        assert!(con_clave(&rt, "control-torrent").is_none());

        // Lo técnico va al final: hay que bajar hasta ello.
        rt.set_viewport((ancho, 1100.0), 1.0);
        asentar(&mut rt);
        rt.click("plegar-datos");
        asentar(&mut rt);
        assert!(se_lee(&rt, "203.0.113.24") && se_lee(&rt, "opentrackr"));
        rt.click("plegar-datos");
        rt.click("plegar-torrent");
        asentar(&mut rt);
        assert!(!se_lee(&rt, "203.0.113.24"));
        // Los dos primeros van en el mismo renglón, y el tercero, justo debajo.
        let (orden, comprobar) = (
            donde(&rt, "en-orden-descarga"),
            donde(&rt, "comprobar-datos"),
        );
        let mover = donde(&rt, "mover-datos");
        assert!(
            (orden[1] - comprobar[1]).abs() < 1.0,
            "{ancho}: {orden:?} {comprobar:?}"
        );
        assert!(mover[1] - orden[1] < 40.0, "{ancho}: {orden:?} {mover:?}");
    }
}

/// La ficha de una en marcha dice encima de los botones cómo va y de cuánto, aunque en su fila no quepa, y cada archivo, cuánto lleva. Lo de antes
/// sigue leyéndose.
#[test]
fn la_ficha_dice_como_va_y_cuanto_lleva_cada_archivo() {
    let rt = escena("descarga-detalle", 1120.0);
    let va = con_clave(&rt, "como-va").expect("cómo va");
    let dice = va.text.map(|t| t.replace('\u{a0}', " "));
    assert_eq!(
        dice.as_deref(),
        Some("64 % de 6,4 GB · 8,6 MB/s · quedan 4 min")
    );
    assert!(va.rect[1] + va.rect[3] <= donde(&rt, "ver-descarga")[1]);
    let leido = textos(&rt);
    let dice = |que: &str| leido.iter().any(|t| t == que);
    assert!(dice("65 % · 6,8 GB"), "{leido:?}");
    // El que ya está entero y el que no se quiere solo dicen lo que ocupan.
    assert!(dice("2,1 MB") && dice("1,3 GB"), "{leido:?}");
    // Con la fila fuera de la vista ya lo decía ella, y no se repite.
    let rt = escena("descarga-detalle", 390.0);
    assert!(con_clave(&rt, "como-va").is_none());
}

/// Lo que queda se lee en la ficha con cualquier letra: antes ceden la velocidad y de cuánto es, o baja a otro renglón.
#[test]
fn la_ficha_no_pierde_lo_que_queda() {
    for ancho in [1512.0, 1120.0] {
        for letra in [1.0, 1.3, 1.6, 2.0] {
            for restante in [240, 18 * 3600 + 17 * 60] {
                let mut rt = escena("descarga-detalle", ancho);
                rt.set_system_text_scale(letra);
                let id = rt.state.descarga_abierta.clone();
                for t in &mut rt.state.transferencias {
                    if Some(&t.infohash) == id.as_ref() {
                        t.restante = Some(restante);
                    }
                }
                asentar(&mut rt);
                let va = con_clave(&rt, "como-va").expect("cómo va");
                let dicho = va.text.as_deref().unwrap_or_default();
                let queda = crate::descarga::lo_que_queda(restante);
                assert!(
                    dicho.replace('\u{a0}', " ").ends_with(&queda),
                    "{ancho}, letra {letra}: {dicho:?}"
                );
                assert!(!va.text_cut, "{ancho}, letra {letra}: {:?}", va.rect);
            }
        }
    }
}

/// Con un solo archivo o un solo rastreador, la ficha no habla en plural.
#[test]
fn la_ficha_no_dice_archivos_si_hay_uno() {
    let mut rt = escena("descarga-detalle", 1120.0);
    let dice = |rt: &Runtime<State>, que: &str| textos(rt).iter().any(|t| t == que);
    rt.update(|s, _| {
        s.desplegados.insert(crate::state::Plegado::Datos);
    });
    asentar(&mut rt);
    for varios in ["Archivos", "Cambiar nombres"] {
        assert!(dice(&rt, varios), "{varios}: {:?}", textos(&rt));
    }
    rt.update(|s, _| {
        if let Some(Ok(d)) = &mut s.detalle {
            d.archivos.truncate(1);
            d.rastreadores.truncate(1);
        }
    });
    asentar(&mut rt);
    for uno in ["Archivo", "Cambiar el nombre", "Rastreador"] {
        assert!(dice(&rt, uno), "{uno}: {:?}", textos(&rt));
    }
    assert!(!dice(&rt, "Archivos") && !dice(&rt, "Rastreadores"));
}

/// Lo que se hace con los filtrados no se sale del campo por el que se filtran. Con la letra normal van en un renglón.
#[test]
fn lo_que_se_hace_con_los_filtrados_cabe_bajo_su_campo() {
    for ancho in [1512.0, 1120.0, 390.0] {
        for letra in [1.0, 1.6] {
            let mut rt = escena("descarga-archivos", ancho);
            rt.set_system_text_scale(letra);
            asentar(&mut rt);
            let campo = donde(&rt, "filtro-archivos");
            let [primero, quitar] =
                ["priorizar-filtrados", "elegir-filtrados"].map(|b| donde(&rt, b));
            for boton in [primero, quitar] {
                assert!(
                    boton[0] + boton[2] <= campo[0] + campo[2] + 0.5,
                    "{ancho}, letra {letra}: {boton:?} en {campo:?}"
                );
            }
            assert!(
                letra > 1.0 || (primero[1] - quitar[1]).abs() < 1.0,
                "{ancho}: {primero:?} {quitar:?}"
            );
        }
    }
}

/// Lo que ocupa cada archivo se lee siempre entero: si falta sitio, cede su carpeta.
#[test]
fn lo_que_ocupa_un_archivo_no_se_corta() {
    for cual in ["descarga-archivos", "descarga-detalle"] {
        for ancho in [1512.0, 1120.0, 390.0] {
            for letra in [1.0, 1.6] {
                let mut rt = escena(cual, ancho);
                rt.set_system_text_scale(letra);
                asentar(&mut rt);
                let tamanos: Vec<ElementInfo> = rt
                    .elements()
                    .into_iter()
                    .filter(|e| {
                        let dicho = e.text.as_deref().unwrap_or_default();
                        e.path.contains("/archivo-") && dicho.ends_with('B')
                    })
                    .collect();
                assert!(!tamanos.is_empty(), "{cual} a {ancho}, letra {letra}");
                for t in tamanos {
                    assert!(!t.text_cut, "{cual} a {ancho}, letra {letra}: {:?}", t.text);
                }
            }
        }
    }
}

/// Lo que lleva cada archivo no le quita sitio a su nombre: el que se leía entero sin el dato se lee entero con él.
#[test]
fn cuanto_lleva_un_archivo_no_corta_su_nombre() {
    let mut sale = false;
    for cual in ["descarga-archivos", "descarga-detalle"] {
        for ancho in [1512.0, 1120.0, 390.0] {
            for letra in [1.0, 1.6] {
                let mut rt = escena(cual, ancho);
                rt.set_system_text_scale(letra);
                // De cada archivo, lo que se lee entero sin contar lo que ocupa.
                let enteros = |rt: &mut Runtime<State>, parte: f64| {
                    let Some(Ok(d)) = &mut rt.state.detalle else {
                        panic!("hay ficha");
                    };
                    for a in &mut d.archivos {
                        a.bajado = (a.tamano as f64 * parte) as u64;
                    }
                    asentar(rt);
                    let suyos = rt
                        .elements()
                        .into_iter()
                        .filter(|e| a_la_vista(e) && !e.text_cut && e.path.contains("/archivo-"));
                    let dicho = suyos.filter_map(|e| Some((e.path, e.text?)));
                    let (datos, nombres): (Vec<_>, Vec<_>) =
                        dicho.partition(|(_, t)| t.ends_with("B"));
                    (datos, nombres)
                };
                let (_, antes) = enteros(&mut rt, 0.0);
                let (datos, despues) = enteros(&mut rt, 0.99);
                assert!(!antes.is_empty(), "{cual} a {ancho}, letra {letra}");
                assert_eq!(antes, despues, "{cual} a {ancho}, letra {letra}");
                sale |= datos.iter().any(|(_, t)| t.starts_with("99"));
            }
        }
    }
    assert!(sale, "donde cabe, se dice");
}

/// Lleva el puntero al medio de ese botón, lo pulsa y deja pasar un fotograma.
fn pulsar_con_el_raton(rt: &mut Runtime<State>, [x, y, w, h]: [f32; 4]) {
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// La que se pausa sigue bajo el puntero, sea la lista corta o larga: otra pulsación la sigue a ella, y no para a la de
/// debajo. Al salir el puntero va a su grupo.
#[test]
fn la_que_se_pausa_no_se_va_de_debajo_del_puntero() {
    let larga = |n: usize| format!("{n:040x}");
    for (cual, esta, otra) in [
        ("descargas", "a1".to_owned(), "a2".to_owned()),
        ("mil-descargas", larga(0), larga(10)),
    ] {
        let mut rt = escena(cual, 1120.0);
        let estado = |rt: &Runtime<State>, id: &str| {
            let suya = rt.state.transferencias.iter().find(|t| t.infohash == id);
            suya.expect("está").estado
        };
        let alto = |rt: &Runtime<State>, id: &str| donde(rt, &format!("renglon-{id}"))[1];
        let boton = donde(&rt, &format!("marcha-{esta}"));
        let antes = [alto(&rt, &esta), alto(&rt, &otra)];
        for toca in [
            EstadoDescarga::Pausada,
            EstadoDescarga::Descargando,
            EstadoDescarga::Pausada,
        ] {
            pulsar_con_el_raton(&mut rt, boton);
            assert_eq!(estado(&rt, &esta), toca, "{cual}");
            assert_eq!(estado(&rt, &otra), EstadoDescarga::Descargando, "{cual}");
            let ahora = [alto(&rt, &esta), alto(&rt, &otra)];
            assert!(
                (ahora[0] - antes[0]).abs() < 1.0 && (ahora[1] - antes[1]).abs() < 1.0,
                "{cual}: {antes:?} y {ahora:?}"
            );
        }
        rt.pointer_move(4.0, 4.0);
        asentar(&mut rt);
        assert!(alto(&rt, &otra) < antes[1] - 20.0, "{cual}: ocupa su sitio");
        let suya = con_clave(&rt, &format!("renglon-{esta}"));
        assert!(
            suya.is_none_or(|e| e.rect[1] > antes[0] + 20.0),
            "{cual}: ya está en su grupo"
        );
    }
}

/// Sin mover el puntero de encima, a los dos segundos también se va. Moviéndolo, no.
#[test]
fn la_que_se_pausa_se_va_a_los_dos_segundos_sin_mover_el_puntero() {
    let mut rt = escena("descargas", 1120.0);
    let boton = donde(&rt, "marcha-a1");
    let alto = |rt: &Runtime<State>| donde(rt, "renglon-a1")[1];
    let antes = alto(&rt);
    let pasar = |rt: &mut Runtime<State>, segundos: f64| {
        for _ in 0..(segundos * 30.0) as usize {
            rt.frame(1.0 / 30.0);
        }
    };
    pulsar_con_el_raton(&mut rt, boton);
    pasar(&mut rt, 1.5);
    rt.pointer_move(boton[0] + 2.0, boton[1] + 2.0);
    pasar(&mut rt, 1.5);
    assert!((alto(&rt) - antes).abs() < 1.0, "se ha movido hace poco");
    pasar(&mut rt, 1.5);
    assert!(alto(&rt) > antes + 20.0, "{antes} y {}", alto(&rt));
}

/// La que se quita con el puntero encima se queda apagada y sin botones hasta que se va.
#[test]
fn la_que_se_quita_no_deja_otra_debajo_del_puntero() {
    use crate::yendose;
    let mut rt = escena("descargas", 1120.0);
    let [x, y, w, h] = donde(&rt, "renglon-a1");
    let otra = donde(&rt, "renglon-a2")[1];
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| {
        let numero = yendose::de_descargas(s, [("a1".to_owned(), 1)], false);
        yendose::va_una(s, numero, "a1", Ok(false));
        s.transferencias.retain(|t| t.infohash != "a1");
        s.registro.retain(|d| d.infohash != "a1");
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(
        (donde(&rt, "renglon-a1")[1] - y).abs() < 1.0,
        "sigue en su sitio"
    );
    assert!((donde(&rt, "renglon-a2")[1] - otra).abs() < 1.0);
    let boton = con_clave(&rt, "marcha-a1");
    assert!(boton.is_none_or(|b| b.inert), "ya no se puede pulsar");
    rt.pointer_move(4.0, 4.0);
    asentar(&mut rt);
    assert!(con_clave(&rt, "renglon-a1").is_none(), "se ha ido");
    assert!(donde(&rt, "renglon-a2")[1] < otra - 20.0);
}

/// Al pausarse, fallar o acabar cambian los botones de una fila. Los que siguen son los mismos: sin su clave heredarían lo
/// del que se va, y con el puntero encima parpadearían.
#[test]
fn al_cambiar_una_descarga_sus_botones_siguen_siendo_los_suyos() {
    for ancho in ANCHOS {
        let mut rt = escena("descargas", ancho);
        rt.enable_key_warnings();
        let mut avisos = Vec::new();
        for estado in [
            EstadoDescarga::Pausada,
            EstadoDescarga::Error,
            EstadoDescarga::Completada,
            EstadoDescarga::Descargando,
        ] {
            for t in &mut rt.state.transferencias {
                t.estado = estado;
            }
            // Solo guarda los del último fotograma que ha cambiado algo.
            for _ in 0..5 {
                rt.frame(1.0 / 60.0);
                avisos.extend_from_slice(rt.key_warnings().expect("se han pedido"));
            }
        }
        avisos.retain(|a| a.contains("acciones"));
        assert!(avisos.is_empty(), "{ancho}: {avisos:#?}");
    }
}

#[test]
fn con_miles_tambien_hay_grupos_con_su_cuenta_y_se_puede_ver_uno_solo() {
    let mut rt = escena("carga-descargas", 1120.0);
    for cuenta in [
        "Todas 2.000",
        "En marcha 300",
        "Paradas 200",
        "Terminadas 1.500",
    ] {
        assert!(entero(&rt, cuenta), "{cuenta}: {:?}", textos(&rt));
    }
    assert!(con_clave(&rt, "grupo-En marcha").is_some());

    let montadas = |rt: &Runtime<State>| -> Vec<EstadoDescarga> {
        let filas = rt.state.filas();
        rt.elements()
            .iter()
            .filter_map(|e| e.key.as_deref()?.strip_prefix("descarga-"))
            .filter_map(|id| Some(filas.iter().find(|f| f.id == id)?.estado))
            .collect()
    };
    rt.click("segment2");
    asentar(&mut rt);
    assert!(
        cuentas(&rt) == ["200"] && entero(&rt, "100 con error"),
        "{:?}",
        textos(&rt)
    );
    let paradas = montadas(&rt);
    assert!(paradas.len() > 5);
    assert!(
        paradas
            .iter()
            .all(|e| matches!(e, EstadoDescarga::Pausada | EstadoDescarga::Error))
    );

    // Si ese grupo se vacía, no queda una lista en blanco.
    rt.state
        .transferencias
        .retain(|t| t.estado == EstadoDescarga::Completada);
    let quedan: Vec<String> = rt
        .state
        .transferencias
        .iter()
        .map(|t| t.infohash.clone())
        .collect();
    rt.state.registro.retain(|d| quedan.contains(&d.infohash));
    asentar(&mut rt);
    assert!(montadas(&rt).len() > 5);
}

/// Con menos de doce no hay botones para volver a «Todas»: lo elegido deja de contar.
#[test]
fn al_quedar_pocas_el_grupo_elegido_no_esconde_las_demas() {
    let mut rt = escena("descargas", 1120.0);
    let otra = rt.state.transferencias[0].clone();
    for i in 0..3 {
        rt.state.transferencias.push(Transferencia {
            infohash: format!("b{i}"),
            ..otra.clone()
        });
    }
    rt.state.altas.remove("x");
    asentar(&mut rt);
    let total = rt.state.filas().len() + rt.state.altas.len();
    assert_eq!(total, 12);
    rt.click("segment2");
    asentar(&mut rt);
    assert!(con_clave(&rt, "grupo-Terminadas").is_none());

    rt.state.transferencias.pop();
    rt.state.descarga_abierta = Some("a1".into());
    asentar(&mut rt);
    assert!(con_clave(&rt, "elegir-grupo").is_none());
    assert!(con_clave(&rt, "descarga-a1").is_some());
    assert!(con_clave(&rt, "grupo-Paradas").is_some());
    assert!(con_clave(&rt, "avance").is_none(), "su fila está al lado");
}

#[test]
fn todos_los_grupos_se_ven_a_cualquier_ancho() {
    for ancho in ANCHOS {
        let rt = escena("carga-terminadas", ancho);
        let lista = donde(&rt, "lista-descargas");
        for i in 0..4 {
            let [x, _, w, _] = donde(&rt, &format!("segment{i}"));
            let dentro = x >= lista[0] && x + w <= lista[0] + lista[2];
            assert!(dentro, "segment{i} a {ancho}");
        }
        assert!(entero(&rt, "Terminadas 1.500"), "a {ancho}");
    }
}

/// Hasta once no hay nada que filtrar, pero los grupos siguen.
#[test]
fn con_pocas_no_se_ofrece_elegir_grupo() {
    let rt = escena("descargas", 1120.0);
    assert!(con_clave(&rt, "elegir-grupo").is_none());
    assert!(cuentas(&rt).contains(&"4".to_owned()) && se_lee(&rt, "2 con error"));
}

/// «2 con error» se pulsa: quedan solo esas, y pulsándolo otra vez, eligiendo otro grupo o arregladas todas, vuelven
/// las demás.
#[test]
fn lo_que_tiene_un_error_se_puede_ver_solo() {
    let ids = |rt: &Runtime<State>| -> Vec<String> {
        let ven = crate::vista::descargas::en_orden(&rt.state).into_iter();
        ven.flat_map(|r| r.ids).collect()
    };
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("descargas", ancho);
        let todas = ids(&rt);
        rt.click("con-error-Paradas");
        asentar(&mut rt);
        let fallan = ids(&rt);
        // La otra es una que no llegó a entrar: no se puede elegir, pero se ve.
        assert_eq!(fallan.len(), 1, "a {ancho}: {fallan:?}");
        assert!(se_lee(&rt, "Un perro andaluz") && se_lee(&rt, "Safety Last"));
        assert!(!se_lee(&rt, "En marcha"));
        rt.click("con-error-Paradas");
        asentar(&mut rt);
        assert_eq!(ids(&rt), todas);

        rt.click("con-error-Paradas");
        asentar(&mut rt);
        for t in &mut rt.state.transferencias {
            if fallan.contains(&t.infohash) {
                t.estado = EstadoDescarga::Pausada;
            }
        }
        rt.state.altas.retain(|_, a| a.fallo.is_none());
        crate::lista::soltar_los_errores(&mut rt.state);
        asentar(&mut rt);
        assert_eq!(ids(&rt).len(), todas.len());
        assert!(
            !rt.state.solo_con_error,
            "el próximo error no vacía la lista"
        );
    }
}

#[test]
fn abrir_la_ficha_no_mueve_la_lista() {
    for ancho in [1120.0, 1600.0, 2000.0, 2560.0] {
        let mut rt = escena("descargas", ancho);
        let (antes, titulo) = (donde(&rt, "franja"), donde(&rt, "descarga-a1"));
        rt.update(|s, _| crate::runtime::mirar(s, Some("a1".into())));
        asentar(&mut rt);
        let despues = donde(&rt, "franja");
        assert!(con_clave(&rt, "detalle-descarga").is_some());
        assert!(antes[2] <= 1240.5 && despues[2] <= 1240.5);
        if ancho >= 2560.0 || ancho <= 1120.0 {
            assert_eq!(antes[0], despues[0], "a {ancho}");
            assert_eq!(titulo[1], donde(&rt, "descarga-a1")[1], "a {ancho}");
        } else {
            // Si no cabe donde estaba, se arrima a la izquierda lo justo.
            assert!(despues[0] <= antes[0], "a {ancho}");
            let ficha = donde(&rt, "columna-detalle");
            assert!(despues[0] + despues[2] <= ficha[0], "a {ancho}");
        }
    }
}

/// Con una dirección ya escrita, buscar y no encontrar ninguno no decía nada.
#[test]
fn si_no_contesta_ningun_servidor_se_dice_aunque_haya_una_direccion() {
    for ancho in ANCHOS {
        let mut rt = escena("biblioteca-servidor-no-entra", ancho);
        // Este sí ha contestado, y dice qué pasa.
        assert!(se_lee(&rt, "no son esos") && !se_lee(&rt, "No ha contestado"));
        rt.update(|s, _| {
            let e = crate::servidores::entrada(s).expect("el cuadro");
            e.fallo = None;
        });
        asentar(&mut rt);
        assert!(se_lee(&rt, "No ha contestado ninguno"), "a {ancho}");
        assert!(se_lee(&rt, "la dirección que has escrito"), "a {ancho}");
    }
}

#[test]
fn las_dos_semanas_dicen_que_dias_son_y_cuanto_fue_el_mejor() {
    for ancho in ANCHOS {
        let rt = escena("descargas", ancho);
        let hoy = undaload_engines::estadisticas::dia_de_aqui(crate::consultor::ahora());
        let primero = crate::formato::dia_sin_hora(hoy - 13 * 86_400);
        let suyo = donde(&rt, "historial");
        let dentro: Vec<ElementInfo> = rt
            .elements()
            .iter()
            .filter(|e| e.path.contains("/historial/"))
            .cloned()
            .collect();
        for texto in [primero.as_str(), "hoy", "22,5 GB"] {
            let e = dentro
                .iter()
                .find(|e| {
                    e.text
                        .as_ref()
                        .is_some_and(|t| t.replace('\u{a0}', " ") == texto)
                })
                .unwrap_or_else(|| panic!("falta «{texto}» a {ancho}"));
            assert!(e.rect[0] >= suyo[0] - 0.5);
            assert!(e.rect[0] + e.rect[2] <= suyo[0] + suyo[2] + 0.5);
        }
        let aguas = dentro
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tramado")));
        assert_eq!(aguas.count(), 1, "una sola, repartida por los catorce días");
    }
}

#[test]
fn elegir_tele_es_un_boton_con_texto_y_de_la_tele_se_vuelve() {
    for ancho in ANCHOS {
        let rt = escena("reproductor-tele", ancho);
        let (boton, panel) = (donde(&rt, "elegir-tele"), donde(&rt, "panel-tele"));
        assert!(entero(&rt, "Elegir tele"));
        assert_eq!(boton[2], panel[2] - 16.0, "todo lo ancho del panel");
        assert!(boton[3] >= 36.0);

        let mut rt = escena("reproductor-en-la-tele", ancho);
        let titulo = rt.state.viendo.as_ref().expect("viendo").titulo.clone();
        let veces = rt
            .elements()
            .iter()
            .filter(|e| e.path.contains("/reproductor/"))
            .filter(|e| e.text.as_deref() == Some(titulo.as_str()))
            .count();
        assert_eq!(veces, 1, "solo en la cabecera");
        rt.click("volver-de-la-tele");
        let v = rt.state.viendo.as_ref().expect("sigue abierto");
        assert!(!v.en_la_tele() && !v.pausa, "sigue aquí, sin pararse");
    }
}

/// Unos fotogramas más, para lo que entra o sale con animación.
fn seguir(rt: &mut Runtime<State>) {
    for i in 1..30 {
        rt.frame(f64::from(i) * 0.05);
        rt.settle_all();
    }
}

fn hay_control(rt: &Runtime<State>, nombre: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| a_la_vista(e) && e.accessible_name.as_deref() == Some(nombre))
}

#[test]
fn varios_enlaces_pegados_uno_por_linea_se_leen_como_varios() {
    let mut rt = descargas(|s| {
        s.abrir(Dialogo::Anadir {
            texto: rune::TextEdit::new(""),
            carpeta: None,
        });
    });
    rt.click_by_role("textbox", "Enlace");
    rt.paste(
        "https://www.gutenberg.org/ebooks/11.epub3.images\nhttps://www.gutenberg.org/cache/epub/1342/pg1342.txt",
    );
    seguir(&mut rt);
    for dicho in ["2 para descargar", "11.epub3.images", "pg1342.txt"] {
        assert!(se_lee(&rt, dicho), "{dicho}: {:?}", textos(&rt));
    }
    // Intro sigue añadiendo, no salta de línea.
    rt.key(rune::KeyEvent::from(rune::Key::Enter));
    seguir(&mut rt);
    assert!(rt.state.dialogo.is_none(), "{:?}", textos(&rt));
}

#[test]
fn sin_permiso_para_avisar_ajustes_lo_dice_y_abre_el_sitio() {
    rune_notify::take_open_settings_requests();
    let mut rt = escena("ajustes", 1120.0);
    rt.state.permiso_avisos = Some(rune_notify::Permission::Denied);
    asentar(&mut rt);
    assert!(se_lee(&rt, "macOS no deja a Undaload enviar avisos"));
    assert!(rt.accessibility_action("arreglar-avisos-ya", rune::rune_a11y::Action::Click, None));
    seguir(&mut rt);
    assert!(rune_notify::take_open_settings_requests() > 0);

    // Cada uno recién abierto: al rato, de Ajustes solo sigue montado lo que está cerca.
    let mut rt = escena("ajustes", 1120.0);
    rt.state.permiso_avisos = Some(rune_notify::Permission::NotDetermined);
    asentar(&mut rt);
    assert!(hay_control(&rt, "Permitir avisos"));
    let mut rt = escena("ajustes", 1120.0);
    rt.state.permiso_avisos = Some(rune_notify::Permission::Allowed);
    asentar(&mut rt);
    assert!(se_lee(&rt, "Avisar al terminar"));
    assert!(!hay_control(&rt, "Permitir avisos") && !hay_control(&rt, "Abrir Ajustes del Sistema"));
}

#[test]
fn sin_permiso_lo_que_termina_se_dice_dentro_de_la_app() {
    let terminada = || {
        let mut t = torrent("a", Some(0), 100.0);
        t.estado = EstadoDescarga::Completada;
        let panorama = undaload_engines::manager::Panorama {
            motores: vec![EngineKind::Rqbit],
            filas: vec![t],
            fallos: Vec::new(),
            cola: Vec::new(),
            ..Default::default()
        };
        crate::runtime::Evento::Motores(Ok((panorama, Vec::new())))
    };
    for (permiso, dentro) in [
        (rune_notify::Permission::Denied, true),
        (rune_notify::Permission::Allowed, false),
    ] {
        let mut rt = descargas(|s| {
            s.transferencias = vec![torrent("a", Some(1), 50.0)];
            s.permiso_avisos = Some(permiso);
        });
        rt.update(|s, _| crate::runtime::aplicar(s, terminada()));
        let dicho = rt.state.aviso.as_ref().map(|a| a.texto.as_str());
        assert_eq!(dicho == Some("Descarga terminada"), dentro, "{dicho:?}");
    }
}

#[test]
fn las_recientes_se_quitan_se_vacian_y_se_pueden_no_guardar() {
    let mut rt = escena("inicio", 1120.0);
    rt.state.preferencias.recientes = ["uno", "dos", "tres"].map(str::to_owned).to_vec();
    asentar(&mut rt);
    rt.click_by_role("button", "Quitar «dos» de las recientes");
    asentar(&mut rt);
    assert_eq!(rt.state.preferencias.recientes, ["uno", "tres"]);
    rt.click_by_role("button", "Vaciar las búsquedas recientes");
    asentar(&mut rt);
    assert!(rt.state.preferencias.recientes.is_empty());
    assert!(!hay_control(&rt, "Vaciar las búsquedas recientes"));

    for (guardar, privada, esperado) in [(false, false, 0), (true, true, 0), (true, false, 1)] {
        rt.state.preferencias.recientes.clear();
        rt.state.preferencias.recordar_busquedas = guardar;
        rt.state.preferencias.privada = privada;
        rt.update(|s, _| crate::runtime::buscar_texto(s, "gutenberg"));
        assert_eq!(
            rt.state.preferencias.recientes.len(),
            esperado,
            "guardar {guardar}, privada {privada}"
        );
    }
}

#[test]
fn el_modo_tranquilo_dice_hasta_cuanto_baja() {
    let mut rt = escena("inicio", 1120.0);
    rt.update(|s, _| crate::runtime::alternar_tranquilo(s));
    asentar(&mut rt);
    let aviso = rt.state.aviso.as_ref().expect("se dice");
    assert!(aviso.detalle.contains("512 KB/s"), "{}", aviso.detalle);
    assert!(hay_control(
        &rt,
        "Tranquilo, lo pusiste tú. Pulsa para quitarlo"
    ));
}

#[test]
fn un_desplegable_se_abre_y_se_elige_como_lo_haria_un_lector_de_pantalla() {
    let mut rt = escena("ajustes", 1120.0);
    rt.state.selectores.pedido = Some(crate::vista::ajustes::Apartado::Descargas);
    seguir(&mut rt);
    rt.click_by_role("combobox", "Límite de descarga");
    seguir(&mut rt);
    rt.click_by_role("option", "1 MB/s");
    assert_eq!(rt.state.preferencias.bajada_kib, 1024);
}

#[test]
fn el_menu_de_subtitulos_deja_a_mano_lo_demas_y_su_boton_lo_cierra() {
    let mut rt = escena("reproductor-subtitulos", 1120.0);
    seguir(&mut rt);
    assert!(hay_control(&rt, "Dejar de ver (Esc)"));
    rt.click_by_role("button", "Subtítulos (S)");
    assert!(rt.state.viendo.as_ref().is_some_and(|v| v.lista.is_none()));
}

#[test]
fn el_separador_de_la_ficha_se_lee_y_se_mueve_en_puntos() {
    use rune::rune_a11y::{Action, ActionData, Role};
    let mut rt = escena("detalle", 1120.0);
    seguir(&mut rt);
    let ancho = |rt: &Runtime<State>| {
        rt.accessibility_tree()
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Splitter && n.label() == Some("Anchura de la ficha"))
            .and_then(|(_, n)| n.numeric_value())
    };
    assert_eq!(ancho(&rt), Some(340.0));
    // El agarre cae del lado de la ficha y allí se puede coger: se arrastra desde su otro borde.
    let [x, y, ancho_asa, alto] = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("ficha-al-lado-asa"))
        .expect("asa")
        .rect;
    let (x, y) = (x + ancho_asa - 3.0, y + alto / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 40.0, y);
    rt.pointer_up(x - 40.0, y);
    seguir(&mut rt);
    assert_eq!(rt.state.ancho_detalle, 380.0);
    rt.state.ancho_detalle = 340.0;
    seguir(&mut rt);
    assert!(rt.accessibility_action(
        "ficha-al-lado-asa",
        Action::SetValue,
        Some(ActionData::NumericValue(400.0))
    ));
    seguir(&mut rt);
    assert_eq!(rt.state.ancho_detalle, 400.0);
    // Con las flechas: a la izquierda, la raya se va hacia la lista y la ficha crece.
    rt.focus_by_role("splitter", "Anchura de la ficha");
    seguir(&mut rt);
    rt.key(rune::KeyEvent::from(rune::Key::Left));
    seguir(&mut rt);
    assert_eq!(rt.state.ancho_detalle, 416.0);
}

#[test]
fn el_muelle_cuenta_tambien_lo_que_se_esta_dando_de_alta() {
    let mut rt = escena("buscar-con-descargas", 1120.0);
    let antes = rt.state.activas();
    rt.state.altas.insert(
        "https://ejemplo.org/a".into(),
        Alta {
            titulo: "a · ejemplo.org".into(),
            fallo: None,
            de_la_web: true,
            ..Alta::default()
        },
    );
    asentar(&mut rt);
    assert!(
        se_lee(&rt, &format!("y {antes} más")),
        "{antes}: {:?}",
        textos(&rt)
    );
}

#[test]
fn un_magnet_sin_nombre_toma_el_del_torrent_en_cuanto_se_mira() {
    let magnet = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10";
    let mirado = undaload_engines::manager::TorrentMirado::leer(
        crate::escenas::torrent_de_muestra("Sintel 4K"),
    )
    .expect("torrent de muestra");
    let mut rt = descargas(|s| {
        s.abrir(Dialogo::Anadir {
            texto: rune::TextEdit::new(magnet),
            carpeta: None,
        });
    });
    // La consulta de prueba no llega a nadie; lo mirado se pone como si hubiera contestado.
    seguir(&mut rt);
    rt.state.nombrar = Some(crate::nombrar::Nombrar::de_torrent(
        magnet.to_owned(),
        mirado,
    ));
    asentar(&mut rt);
    assert!(se_lee(&rt, "Sintel 4K"), "{:?}", textos(&rt));
    assert!(!se_lee(&rt, "Torrent 08ada5a7"));
}

#[test]
fn escape_cierra_el_menu_de_subtitulos_y_no_el_video() {
    // Con las teclas que captura la app de verdad, que van por delante de todo.
    let mut rt = App::new(crate::app_spec_aislada())
        .on_key_capture(crate::reproduccion::tecla)
        .headless_runtime((1120.0, ALTO), Env::new(true, 1.0));
    let preparar = ESCENAS
        .iter()
        .find(|(n, _)| *n == "reproductor-subtitulos")
        .expect("escena")
        .1;
    preparar(&mut rt.state);
    seguir(&mut rt);
    rt.key(rune::KeyEvent::from(rune::Key::Escape));
    seguir(&mut rt);
    let viendo = rt.state.viendo.as_ref().expect("el vídeo sigue abierto");
    assert!(viendo.lista.is_none(), "el menú se cierra");
}

/// Apretar y soltar sin que dé tiempo a pintar, como con el trackpad.
#[test]
fn un_clic_muy_corto_en_la_barra_no_la_deja_cogida() {
    let mut rt = escena("reproductor-saltando", 1120.0);
    let [x, y, w, h] = donde(&rt, "barra-tiempo");
    let (medio, alto) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_down(medio, alto);
    rt.pointer_up(medio, alto);
    rt.frame(0.1);
    let va = |rt: &Runtime<State>| {
        let v = rt.state.viendo.as_ref().expect("abierto");
        (v.arrastre, v.ahora())
    };
    let (cogida, segundo) = va(&rt);
    assert_eq!(cogida, None);
    rt.pointer_move(medio - 200.0, 300.0);
    rt.frame(0.1);
    assert_eq!(va(&rt), (None, segundo), "mover el puntero ya no la lleva");
}

fn pulsar_en(rt: &mut Runtime<State>, x: f32, y: f32) {
    rt.pointer_down(x, y);
    rt.frame(0.5);
    rt.pointer_up(x, y);
    rt.frame(0.6);
}

/// Los nombres de las filas de resultados que se pintan, contando los que se van.
fn filas_pintadas(rt: &Runtime<State>, titulo: &str) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| {
            e.opacity > 0.01
                && e.key.as_deref() == Some("abrir-ficha")
                && e.label.as_deref().is_some_and(|l| l.starts_with(titulo))
        })
        .collect()
}

#[test]
fn abrir_una_ficha_no_mueve_ni_duplica_la_fila_pulsada() {
    for ancho in [1120.0, 1600.0, 2560.0] {
        let mut rt = escena("resultados", ancho);
        let antes = filas_pintadas(&rt, "Haxan")
            .pop()
            .expect("la fila de Haxan");
        let [x, y, w, h] = antes.rect;
        pulsar_en(&mut rt, x + w.min(120.0) / 2.0, y + h / 2.0);
        assert!(rt.state.abierto.is_some(), "a {ancho}: no abre");
        for i in 0..30 {
            rt.frame(1.0 + f64::from(i) * 0.016);
            let ahora = filas_pintadas(&rt, "Haxan");
            assert_eq!(ahora.len(), 1, "a {ancho}, fotograma {i}: fila doble");
            assert!(
                (ahora[0].rect[0] - x).abs() <= 0.5 && (ahora[0].rect[1] - y).abs() <= 0.5,
                "a {ancho}, fotograma {i}: la fila va de {x},{y} a {:?}",
                ahora[0].rect
            );
        }
    }
}

#[test]
fn el_tabulador_sigue_lo_que_se_ve_y_la_lista_es_una_sola_parada() {
    for (ancho, orden) in [(390.0, "orden-Fecha"), (1120.0, "columna-Fecha")] {
        let mut rt = escena("resultados", ancho);
        let foco = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.focused);
        let pulsar = |rt: &mut Runtime<State>, tecla: Key| {
            rt.key(KeyEvent::from(tecla));
            rt.frame(1.0);
            rt.settle_all();
        };
        let [lista_izquierda, lista_arriba, ..] = filas_pintadas(&rt, "")
            .iter()
            .map(|e| e.rect)
            .min_by(|a, b| a[1].total_cmp(&b[1]))
            .expect("filas");
        let mut vistos = Vec::new();
        for _ in 0..60 {
            pulsar(&mut rt, Key::Tab);
            let Some(e) = foco(&rt) else { continue };
            if e.key.as_deref() == Some("abrir-ficha") {
                break;
            }
            vistos.push(e);
        }
        let primera = foco(&rt).expect("foco en la lista");
        assert_eq!(primera.key.as_deref(), Some("abrir-ficha"), "a {ancho}");
        // Los filtros y el orden, que se ven encima, se alcanzan antes que la lista.
        assert!(
            vistos.iter().any(|e| e.key.as_deref() == Some(orden)),
            "a {ancho}: se llega a la lista sin pasar por el orden"
        );
        // El lateral va aparte, a la izquierda.
        assert!(
            vistos
                .iter()
                .filter(|e| e.rect[0] + e.rect[2] > lista_izquierda)
                .all(|e| e.rect[1] < lista_arriba),
            "a {ancho}: antes de la lista hay algo que está debajo"
        );
        // Con las flechas se baja; con el tabulador no se pasa a otra fila.
        pulsar(&mut rt, Key::Down);
        let segunda = foco(&rt).expect("foco");
        assert_eq!(segunda.key.as_deref(), Some("abrir-ficha"), "a {ancho}");
        assert!(segunda.rect[1] > primera.rect[1], "a {ancho}: no baja");
        for _ in 0..3 {
            pulsar(&mut rt, Key::Tab);
            assert!(
                foco(&rt).is_none_or(|e| e.key.as_deref() != Some("abrir-ficha")),
                "a {ancho}: el tabulador recorre las filas"
            );
        }
    }
}

/// Las copias del primer resultado salen abiertas; plegarlas vale para la próxima búsqueda, y abrirlas otra vez también.
#[test]
fn las_copias_del_primero_salen_abiertas_y_plegarlas_se_recuerda() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let mut rt = escena("resultados", ancho);
        let copias = |rt: &Runtime<State>| {
            let suya = |l: &&crate::agrupar::Linea| matches!(l, crate::agrupar::Linea::Copia(0, _));
            rt.state.lineas.iter().filter(suya).count()
        };
        // Nada se llama «cine mudo»: el primero no es la respuesta, y lo que sirve es llegar a lo demás.
        assert_eq!(copias(&rt), 0, "{ancho}");
        rt.state.busqueda.as_mut().expect("busca").texto = "metropolis 1927".to_owned();
        rt.state.reordenar();
        asentar(&mut rt);
        assert_eq!(copias(&rt), 3, "{ancho}");
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
        let abre = rt
            .elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("copias"))
            .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
            .expect("tiene su botón");
        let [x, y, w, h] = abre.rect;
        pulsar_en(&mut rt, x + w / 2.0, y + h / 2.0);
        asentar(&mut rt);
        assert_eq!(copias(&rt), 0, "{ancho}");
        assert!(!rt.state.preferencias.copias_abiertas);
        rt.state.soltar_orden();
        asentar(&mut rt);
        assert_eq!(copias(&rt), 0, "{ancho}: siguen plegadas");
        let primera = rt.state.grupos[0].clave.clone();
        rt.state.alternar_obra(&primera);
        assert!(rt.state.preferencias.copias_abiertas);
    }
}

#[test]
fn una_obra_se_abre_y_se_cierra_con_las_flechas() {
    let mut rt = escena("resultados", 1120.0);
    let lineas = rt.state.lineas.len();
    let pulsar = |rt: &mut Runtime<State>, tecla: Key| {
        rt.key(KeyEvent::from(tecla));
        asentar(rt);
    };
    // Hasta la lista con el tabulador y, ya en ella, con las flechas hasta la obra de dos copias.
    let en = |rt: &Runtime<State>, titulo: &str| {
        rt.elements().into_iter().any(|e| {
            e.focused
                && e.key.as_deref() == Some("abrir-ficha")
                && e.label.is_some_and(|l| l.starts_with(titulo))
        })
    };
    for _ in 0..60 {
        if en(&rt, "") {
            break;
        }
        pulsar(&mut rt, Key::Tab);
    }
    for _ in 0..lineas {
        if en(&rt, "Nosferatu") {
            break;
        }
        pulsar(&mut rt, Key::Down);
    }
    assert!(
        en(&rt, "Nosferatu"),
        "no se llega a la obra con las flechas"
    );
    pulsar(&mut rt, Key::Right);
    assert_eq!(rt.state.lineas.len(), lineas + 2);
    pulsar(&mut rt, Key::Left);
    assert_eq!(rt.state.lineas.len(), lineas);
}

#[test]
fn si_cuesta_elegir_se_puede_contar_al_asistente() {
    let mut rt = escena("resultados", 1120.0);
    // Va detrás de la última fila: con la lista más larga que la ventana, al final.
    rt.update(|_, tx| tx.scroll_into_view_in("resultados", "puente-asistente"));
    asentar(&mut rt);
    rt.click("puente-asistente");
    assert_eq!(rt.state.pantalla, Pantalla::Asistente);
    assert!(
        rt.state
            .mensajes
            .iter()
            .any(|m| m.texto.contains("cine mudo")),
        "no le pasa lo que se buscaba"
    );
}

#[test]
fn si_solo_hay_version_para_intel_esa_es_la_principal() {
    let rt = escena("programa-intel", 390.0);
    assert!(se_lee(&rt, "Descargar para Mac con Intel"));
    assert!(se_lee(&rt, "Código fuente"));
}

#[test]
fn mientras_busca_dice_cuantas_han_contestado() {
    let rt = escena("buscando", 1120.0);
    assert!(se_lee(&rt, "han respondido 0"), "{:?}", textos(&rt));
}

/// Con el foco en una fila, el tabulador lleva a sus botones y no a los de otra.
fn los_botones_son_los_de_su_fila(rt: &mut Runtime<State>, caso: &str) {
    let pulsar = |rt: &mut Runtime<State>, tecla: Key| {
        rt.key(KeyEvent::from(tecla));
        asentar(rt);
    };
    let foco = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.focused);
    for _ in 0..60 {
        if foco(rt).is_some_and(|e| e.key.as_deref() == Some("abrir-ficha")) {
            break;
        }
        pulsar(rt, Key::Tab);
    }
    let fila = foco(rt).unwrap_or_else(|| panic!("{caso}: no se llega a la lista"));
    assert_eq!(fila.key.as_deref(), Some("abrir-ficha"), "{caso}");
    pulsar(rt, Key::Tab);
    let boton = foco(rt).unwrap_or_else(|| panic!("{caso}: sin botón"));
    let [_, y, _, h] = fila.rect;
    let centro = boton.rect[1] + boton.rect[3] / 2.0;
    assert!(
        centro > y - 8.0 && centro < y + h + 8.0,
        "{caso}: de la fila en {y} se va a {:?} en {centro}",
        boton.label
    );
}

#[test]
fn pulsar_con_el_raton_no_separa_los_botones_del_foco() {
    let mut rt = escena("resultados", 1120.0);
    let [x, y, _, h] = filas_pintadas(&rt, "Haxan")
        .pop()
        .expect("la fila de Haxan")
        .rect;
    pulsar_en(&mut rt, x + 8.0, y + h / 2.0);
    asentar(&mut rt);
    los_botones_son_los_de_su_fila(&mut rt, "tras pulsar otra fila");
}

#[test]
fn recoger_una_obra_estando_en_una_copia_deja_sus_botones_a_mano() {
    let mut rt = escena("resultados", 1120.0);
    let obra = rt
        .state
        .grupos
        .iter()
        .find(|g| g.copias.len() > 2)
        .expect("una obra con varias copias")
        .clave
        .clone();
    rt.state.alternar_obra(&obra);
    let copia = rt.state.lineas[2];
    rt.state.fila_activa = Some(rt.state.clave_de_linea(copia));
    asentar(&mut rt);
    rt.state.alternar_obra(&obra);
    assert_eq!(
        rt.state.fila_activa.as_deref(),
        Some(format!("obra-{obra}").as_str())
    );
    asentar(&mut rt);
    los_botones_son_los_de_su_fila(&mut rt, "tras recoger");
}

#[test]
fn el_asistente_se_ajusta_sin_ver_ni_una_sigla() {
    for (nombre, ancho) in [
        ("calidad", 1120.0),
        ("calidad", 390.0),
        ("calidad-pequeno", 390.0),
    ] {
        let rt = escena(nombre, ancho);
        assert!(se_lee(&rt, "Ligero"), "{nombre}: {:?}", textos(&rt));
        for sigla in ["IQ2", "Q4_K", "GGUF", "token", "KV", "Splash", "llama"] {
            assert!(!se_lee(&rt, sigla), "{nombre} enseña {sigla}");
        }
    }
    let mut rt = escena("calidad", 1120.0);
    assert!(se_lee(&rt, "Equilibrado (recomendado)"));
    // Las cifras y las siglas, para quien las pida.
    rt.click("ver-todas");
    asentar(&mut rt);
    assert!(se_lee(&rt, "IQ3_S") && se_lee(&rt, "Q8_0") && se_lee(&rt, "tokens/s"));
}

#[test]
fn cuanto_piensa_se_elige_y_se_guarda() {
    let mut rt = escena("calidad", 1120.0);
    rt.state.asistente.chat_model = "Qwen4-35B-A3B-Uncensored".to_owned();
    asentar(&mut rt);
    assert_eq!(crate::calidad::cuanto_piensa(&rt.state), Some("high"));
    // Está más abajo de lo que se ve al abrir.
    rt.update(|_, tx| tx.scroll_into_view("piensa-low"));
    asentar(&mut rt);
    rt.click("piensa-low");
    assert_eq!(rt.state.preferencias.razona_asistente, "low");
    let pide = crate::conversaciones::para_preguntar(&rt.state);
    assert_eq!(pide.razona.as_deref(), Some("low"));
    // Con uno del que no se sabe nada, no se ofrece.
    rt.state.asistente.chat_model = "otro-9b".to_owned();
    asentar(&mut rt);
    assert!(con_clave(&rt, "piensa-low").is_none());
}

/// Lo que trae una copia lo ha podido escribir otro: se lee antes, uno a uno, y se puede dejar fuera.
#[test]
fn de_una_copia_se_lee_lo_que_recordaria_undine_antes_de_traerla() {
    use crate::copia::Parte;
    let mut rt = escena("traer", 1120.0);
    assert!(
        !se_lee(&rt, "Lee en un Kobo"),
        "las conversaciones no van si no se eligen"
    );
    let charlas = Parte::TODAS
        .iter()
        .position(|p| *p == Parte::Conversaciones)
        .expect("parte");
    rt.click(&format!("parte-{charlas}"));
    asentar(&mut rt);
    assert!(se_lee(&rt, "Lee en un Kobo") && se_lee(&rt, "cine japonés"));
    rt.click("con-recuerdos");
    asentar(&mut rt);
    let Some(Dialogo::TraerCopia(t)) = &rt.state.dialogo else {
        panic!("sigue abierto");
    };
    assert!(t.previsto.sin_recuerdos);
}

#[test]
fn cuando_resume_se_elige_y_se_guarda() {
    let mut rt = escena("calidad", 1120.0);
    for (clave, tokens) in [
        ("resume-400000", 400_000),
        ("resume-100000", 100_000),
        ("resume-0", 0),
    ] {
        rt.update(|_, tx| tx.scroll_into_view(clave));
        asentar(&mut rt);
        rt.click(clave);
        asentar(&mut rt);
        assert_eq!(rt.state.preferencias.resume_asistente, tokens);
    }
}

#[test]
fn elegir_calidad_y_memoria_se_guarda_y_se_puede_deshacer() {
    let mut rt = escena("calidad", 1120.0);
    rt.click("calidad-Q3_K");
    assert_eq!(rt.state.preferencias.calidad_asistente, "Q3_K");
    asentar(&mut rt);
    // Se marca en el acto, sin esperar a que se vuelva a mirar el Mac.
    let marcada = |rt: &Runtime<State>, empieza: &str| {
        let arbol = rt.accessibility_tree();
        arbol.nodes.iter().any(|(_, n)| {
            n.role() == rune::rune_a11y::Role::RadioButton
                && n.toggled() == Some(rune::rune_a11y::Toggled::True)
                && n.label().is_some_and(|l| l.starts_with(empieza))
        })
    };
    assert!(marcada(&rt, "Mejor"));
    rt.click("contexto-32768");
    assert_eq!(rt.state.preferencias.contexto_asistente, 32 * 1024);
    asentar(&mut rt);
    assert!(marcada(&rt, "Unas 80 páginas") && marcada(&rt, "Mejor"));
    assert!(con_clave(&rt, "automatico").is_some());
    rt.click("automatico");
    asentar(&mut rt);
    assert!(!rt.state.preferencias.eleccion().propia());
    assert!(con_clave(&rt, "automatico").is_none());
}

#[test]
fn lo_que_no_puede_ser_no_se_elige_y_dice_por_que() {
    let mut rt = escena("calidad-pequeno", 1120.0);
    rt.click("ver-todas");
    asentar(&mut rt);
    assert!(se_lee(&rt, "en este Mac"), "{:?}", textos(&rt));
    rt.update(|_, tx| tx.scroll_into_view("calidad-Q4_K_S"));
    asentar(&mut rt);
    rt.click("calidad-Q4_K_S");
    assert_eq!(rt.state.preferencias.calidad_asistente, "");
}

#[test]
fn borrar_una_calidad_pregunta_antes() {
    let mut rt = escena("calidad", 1120.0);
    assert!(se_lee(&rt, "«Ligero» ya no se usa"));
    rt.click("borrar-Q2_K_XL");
    asentar(&mut rt);
    assert!(se_lee(&rt, "¿Borrar «Ligero»?"), "{:?}", textos(&rt));
}

/// Desde que se abre la app, sin entrar en Undine; pero no antes de haberlo dicho, ni sin Internet.
#[test]
fn el_modelo_viene_solo_sin_entrar_en_undine() {
    let mut rt = escena("asistente-falta", 1120.0);
    let s = &mut rt.state;
    s.pantalla = Pantalla::Buscar;
    assert!(crate::runtime::se_instala_solo(s));
    s.sin_red = true;
    assert!(!crate::runtime::se_instala_solo(s));
    s.sin_red = false;
    crate::al_dia::abrir_primera(s);
    assert!(!crate::runtime::se_instala_solo(s), "se está contando");
    s.dialogo = None;
    assert!(crate::runtime::se_instala_solo(s));
    s.modelo = crate::modelo::Modelo::FaltaLigera(1);
    assert!(crate::runtime::se_instala_solo(s), "el que quepa");
    s.preferencias.instalar_asistente = false;
    assert!(!crate::runtime::se_instala_solo(s), "lo dejó para luego");
}

#[test]
fn el_asistente_se_instala_solo_en_todos_los_mac() {
    for ram in [8.0, 16.0, 24.0] {
        let mut rt = escena("asistente-falta", 1120.0);
        rt.state.pantalla = Pantalla::Asistente;
        rt.state.equipo.as_mut().expect("equipo").ram_gib = ram;
        assert!(crate::runtime::se_instala_solo(&rt.state), "{ram} GB");
    }
}

/// El modelo de otro programa que se ha callado: se dan las dos salidas, y lo que sobra del nuestro se puede quitar.
#[test]
fn si_se_calla_el_modelo_de_otro_programa_se_dan_las_dos_salidas() {
    let mut rt = escena("asistente-ya-hay-callado-charla", 1120.0);
    asentar(&mut rt);
    assert!(se_lee(&rt, "Volver a mirar"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "Descargar el de Undaload ("));
    let mut rt = escena("asistente-ya-hay-a-medias", 1120.0);
    asentar(&mut rt);
    rt.click("quitar-lo-bajado");
    asentar(&mut rt);
}

/// Al cambiar de nivel se movía dos veces: de la portada a la Biblioteca subía de golpe 285 puntos antes de irse, y de
/// los resultados al asistente se hundía antes de subir.
#[test]
fn el_agua_va_derecha_a_su_nivel() {
    type Hacer = fn(&mut State);
    let casos: [(&str, &str, Hacer); 4] = [
        ("resultados-serie", "abrir una ficha", |s| {
            let r = s.resultados[0].clone();
            s.abrir_ficha(&r);
        }),
        ("resultados-serie", "ir al asistente", |s| {
            s.ir_a(Pantalla::Asistente);
        }),
        ("inicio", "ir a la Biblioteca", |s| {
            s.ir_a(Pantalla::Biblioteca);
        }),
        ("asistente", "ir a Buscar", |s| s.ir_a(Pantalla::Buscar)),
    ];
    // Retirada del todo mide cero de alto, y entonces `donde` no la da por visible.
    let altura = |rt: &Runtime<State>| {
        let elementos = rt.elements();
        let agua = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("agua") && e.path.contains("/marea/"));
        agua.expect("está el agua").rect[1]
    };
    for (nombre, que, hacer) in casos {
        let mut rt = escena(nombre, 1512.0);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let mut va = vec![altura(&rt)];
        rt.update(move |s, tx| {
            hacer(s);
            tx.animated();
        });
        for _ in 0..240 {
            rt.frame(1.0 / 60.0);
            va.push(altura(&rt));
        }
        let llega = va[240];
        assert!((va[0] - llega).abs() > 40.0, "{que}: no cambia de nivel");
        for (n, par) in va.windows(2).enumerate() {
            assert!(
                (par[1] - llega).abs() <= (par[0] - llega).abs() + 0.5,
                "{que}: en el fotograma {n} se aleja, de {:.0} a {:.0}, y va a {llega:.0}",
                par[0],
                par[1]
            );
        }
    }
}

/// Los elementos con esa clave que se ven ahora, también los que se están yendo.
fn a_la_vez(rt: &Runtime<State>, clave: &str) -> usize {
    let elementos = rt.elements();
    let visibles = elementos
        .iter()
        .filter(|e| e.key.as_deref() == Some(clave) && e.opacity > 0.02);
    visibles.count()
}

#[test]
fn al_abrir_y_cerrar_una_ficha_hay_una_sola_lista() {
    for quieto in [false, true] {
        for (nombre, lista) in [("resultados", "lineas"), ("descargas", "lista-descargas")] {
            let mut rt = escena(nombre, 1120.0);
            rt.set_system_reduced_motion(quieto);
            asentar(&mut rt);
            // Se abre, se cierra a la mitad y se vuelve a abrir y a cerrar.
            for (abrir, fotogramas) in [(true, 4), (false, 3), (true, 30), (false, 30)] {
                rt.update(move |s, tx| {
                    if nombre == "resultados" {
                        s.abierto = abrir.then(|| s.resultados[2].clone());
                    } else {
                        let id = s.transferencias[0].infohash.clone();
                        s.descarga_abierta = abrir.then_some(id);
                    }
                    tx.animated();
                });
                for n in 0..fotogramas {
                    rt.frame(1.0 / 60.0);
                    let caso = format!("{nombre}, quieto {quieto}, abrir {abrir}, {n}");
                    assert_eq!(a_la_vez(&rt, lista), 1, "{caso}");
                    // Al cerrarse se recoge hacia el borde: se la ve irse, y la lista no llega a tocarla.
                    if !abrir && a_la_vez(&rt, "columna-detalle") == 0 {
                        continue;
                    }
                    assert!(abrir || n < 24, "{caso}: aún se ve la ficha");
                    let [x, _, ancho, _] = donde(&rt, "lista-al-lado");
                    let todos = rt.elements();
                    // También la que se está yendo.
                    let suya = todos
                        .iter()
                        .rfind(|e| e.key.as_deref() == Some("columna-detalle"));
                    let ficha = suya.expect("se ve").rect;
                    assert!(
                        ficha[0] + 0.5 >= x + ancho,
                        "{caso}: la ficha, en {}, pisa la lista, hasta {}",
                        ficha[0],
                        x + ancho
                    );
                }
            }
        }
    }
}

#[test]
fn dos_pantallas_no_se_leen_a_la_vez() {
    for (quieto, ancho) in [(false, 1120.0), (true, 1120.0), (false, 390.0)] {
        let mut rt = escena("resultados", ancho);
        rt.set_system_reduced_motion(quieto);
        asentar(&mut rt);
        for pantalla in [Pantalla::Ajustes, Pantalla::Descargas, Pantalla::Buscar] {
            rt.update(move |s, tx| {
                s.ir_a(pantalla);
                tx.animated();
            });
            for n in 0..30 {
                rt.frame(1.0 / 60.0);
                let elementos = rt.elements();
                let vistas: Vec<_> = elementos
                    .iter()
                    .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("pantalla-")))
                    .filter(|e| e.opacity > 0.02)
                    .map(|e| (e.key.clone(), e.opacity))
                    .collect();
                assert!(vistas.len() <= 1, "{pantalla:?}, {n}: {vistas:?}");
            }
            let clave = format!("pantalla-{}-lista", pantalla.titulo());
            assert_eq!(a_la_vez(&rt, &clave), 1);
        }
    }
}

#[test]
fn el_haz_del_buscador_no_toca_el_canto_de_la_ventana() {
    let rt = escena("ajustes", 1120.0);
    let [_, y, _, alto] = donde(&rt, "haz");
    assert!(
        y >= 2.0 && y + alto <= super::CABECERA - 2.0,
        "{y} + {alto}"
    );
    // El botón deja el mismo hueco por los tres lados.
    let [px, py, pancho, palto] = donde(&rt, "pastilla-barra");
    let [bx, by, bancho, balto] = donde(&rt, "boton-buscar");
    let derecha = px + pancho - (bx + bancho);
    let (arriba, abajo) = (by - py, py + palto - (by + balto));
    assert!(
        (derecha - arriba).abs() < 0.6 && (arriba - abajo).abs() < 0.6,
        "{derecha} {arriba} {abajo}"
    );
}

#[test]
fn de_lo_que_nadie_comparte_se_busca_otra_copia() {
    let mut rt = escena("descargas", 1120.0);
    rt.click_by_role("button", "Buscar otra copia de Un perro andaluz (1929)");
    assert_eq!(rt.state.pantalla, Pantalla::Buscar);
    assert_eq!(rt.state.consulta.text, "Un perro andaluz 1929");
    assert!(rt.state.busqueda.is_some());
}

#[test]
fn lo_que_se_espera_se_puede_cancelar_desde_su_fila() {
    let mut rt = escena("descargas", 1120.0);
    assert!(rt.state.altas.contains_key("x"));
    rt.click_by_role("button", "Cancelar Sherlock Jr (1924)");
    assert!(!rt.state.altas.contains_key("x"));
}

#[test]
fn en_estrecho_una_descarga_dice_como_va_en_dos_renglones() {
    let rt = escena("descargas", 390.0);
    let elementos = rt.elements();
    let linea = elementos
        .iter()
        .find(|e| {
            e.text
                .as_deref()
                .is_some_and(|t| t.starts_with("8\u{a0}% de"))
        })
        .expect("la de The General");
    let texto = linea.text.as_deref().unwrap_or_default();
    assert!(
        texto.ends_with("quedan\u{a0}1\u{a0}h\u{a0}32\u{a0}min · 1080p"),
        "{texto}"
    );
    assert!(linea.rect[3] < 40.0, "ocupa {}", linea.rect[3]);
}

#[test]
fn el_nombre_que_puso_la_persona_se_respeta_en_la_fila_y_al_quitarla() {
    const ORIGINAL: &str = "Metropolis (1927) Restored 1080p BluRay x265";
    let abrir = |suyo: bool| {
        descargas(move |s| {
            let mut t = torrent("a", None, 50.0);
            t.nombre = ORIGINAL.into();
            t.comprobando = false;
            s.transferencias = vec![t];
            if suyo {
                s.puestos.insert("a".into());
            }
        })
    };
    for (suyo, titulo) in [(false, "Metropolis (1927)"), (true, ORIGINAL)] {
        let mut rt = abrir(suyo);
        assert!(textos(&rt).iter().any(|t| t == titulo), "fila: {suyo}");
        let fila = rt.state.filas().remove(0);
        rt.state.dialogo = Some(crate::entregar::quitar(&rt.state, &fila));
        asentar(&mut rt);
        let leido = textos(&rt);
        let veces = leido.iter().filter(|t| *t == ORIGINAL).count();
        assert_eq!(
            veces,
            if suyo { 2 } else { 1 },
            "en el diálogo se ve qué copia es: {leido:?}"
        );
        assert!(leido.iter().filter(|t| *t == titulo).count() >= 2);
    }
}

#[test]
fn ver_ahora_solo_sale_en_los_archivos_si_se_bajan_varios_videos() {
    let mut rt = escena("descarga-detalle", 1120.0);
    let hay = |rt: &Runtime<State>| boton_con(rt, "Ver ahora: ");
    assert!(!hay(&rt), "«Ver» ya está arriba");
    if let Some(Ok(d)) = &mut rt.state.detalle {
        for a in &mut d.archivos {
            a.elegido = true;
        }
    }
    asentar(&mut rt);
    assert!(hay(&rt));
}

#[test]
fn otra_copia_se_ofrece_solo_si_el_problema_es_que_nadie_la_tiene() {
    for (fallo, ofrece) in [
        ("Todavía nadie lo comparte; sigue buscando sola.", true),
        ("No queda espacio en el disco", false),
    ] {
        let rt = descargas(|s| {
            let alta = Alta {
                titulo: "Sintel (2010)".into(),
                fallo: Some(fallo.into()),
                consulta: Some("Sintel 2010".into()),
                ..Alta::default()
            };
            s.altas.insert("x".into(), alta);
        });
        assert_eq!(se_lee(&rt, "Buscar otra"), ofrece, "{fallo}");
    }
}

#[test]
fn el_agua_no_se_va_al_cambiar_de_seccion() {
    let mut rt = escena("inicio", 1120.0);
    let alto = donde(&rt, "agua")[3];
    rt.update(|s, tx| {
        s.ir_a(Pantalla::Asistente);
        tx.animated();
    });
    for n in 0..20 {
        rt.frame(1.0 / 60.0);
        let elementos = rt.elements();
        let aguas: Vec<_> = elementos
            .iter()
            .filter(|e| e.key.as_deref() == Some("agua"))
            .map(|e| (e.opacity, e.rect[3]))
            .collect();
        assert_eq!(aguas, [(1.0, alto)], "{n}");
    }
}

#[test]
fn traer_una_copia_ensena_a_donde_iran_los_archivos_sin_desplazar() {
    for ancho in [1120.0, 390.0] {
        let rt = escena("traer-copia", ancho);
        let elementos = rt.elements();
        let destino = elementos
            .iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|t| t.starts_with("Aquí, sin elegir"))
            })
            .expect("a dónde van");
        assert!(
            destino.visible[3] + 0.5 >= destino.rect[3],
            "a {ancho} se ven {} de {}",
            destino.visible[3],
            destino.rect[3]
        );
    }
}

#[test]
fn los_campos_de_los_nombres_acaban_a_la_misma_altura_y_dicen_como_se_llamaban() {
    let rt = escena("nombres", 1120.0);
    let elementos = rt.elements();
    let bordes: Vec<f32> = elementos
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("nombre-")))
        .map(|e| e.rect[0] + e.rect[2])
        .collect();
    assert!(bordes.len() > 3);
    assert!(
        bordes.iter().all(|b| (b - bordes[0]).abs() < 0.6),
        "{bordes:?}"
    );
    assert!(se_lee(&rt, "Antes: La.Serie.S01.1080p.WEB-DL-GRUPO"));
    assert!(se_lee(&rt, "Volver a los originales"));
}

#[test]
fn en_estrecho_el_tamano_y_la_rapidez_no_se_cortan() {
    for (nombre, ancho) in [
        ("resultados", 390.0),
        ("resultados-nombres", 390.0),
        ("detalle-versiones", 1000.0),
    ] {
        let rt = escena(nombre, ancho);
        let cortados: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                let texto = e.text.as_deref().unwrap_or_default();
                let cifra = [" GB", " MB", "baja rápido", "baja lento"]
                    .iter()
                    .any(|c| texto.ends_with(c));
                cifra && e.text_cut
            })
            .map(|e| e.text)
            .collect();
        assert!(cortados.is_empty(), "{nombre}: {cortados:?}");
    }
}

/// «No consta si es par…  · 3,9 GB · baja rápido»: al alargarse un dato se partía el primero, que es el que más dice.
#[test]
fn en_estrecho_cada_dato_de_una_fila_se_lee_entero_o_no_sale() {
    for (nombre, primero) in [
        ("resultados-por-fuente", "No consta si es para Mac"),
        ("resultados-programa", "Aquí, en una máquina virtual"),
        ("resultados-nombres", "Varios idiomas"),
    ] {
        let rt = escena(nombre, 390.0);
        assert!(entero(&rt, primero), "{nombre}: {:?}", textos(&rt));
        let elementos = rt.elements();
        let partidos: Vec<&str> = elementos
            .iter()
            .filter(|e| e.path.contains("/datos/") && e.text_cut && e.visible[3] > 1.0)
            .filter_map(|e| e.text.as_deref())
            .filter(|t| t.trim_start_matches(" · ").chars().count() <= 24)
            .collect();
        assert!(partidos.is_empty(), "{nombre}: {partidos:?}");
        // Lo que no cabe no asoma por debajo.
        let asoman = elementos
            .iter()
            .filter(|e| e.path.contains("/datos/") && e.visible[3] > 0.5)
            .any(|e| e.visible[3] + 1.0 < e.rect[3]);
        assert!(!asoman, "{nombre}");
    }
}

/// Con 86 fuentes cabían a 390 y con 105 los puntos se salían de la ventana: que quepan no depende de cuántas haya.
#[test]
fn los_puntos_de_las_fuentes_no_se_salen_de_su_tarjeta() {
    for ancho in [390.0, 720.0, 1120.0] {
        for nombre in ["fuentes", "fuentes-rotas"] {
            let rt = escena(nombre, ancho);
            let (tarjeta, puntos) = (
                donde(&rt, "resumen-de-fuentes"),
                donde(&rt, "malla-de-fuentes"),
            );
            assert!(
                puntos[0] + puntos[2] <= tarjeta[0] + tarjeta[2] - 12.0,
                "{nombre} a {ancho}: {puntos:?} en {tarjeta:?}"
            );
        }
    }
}

#[test]
fn lo_bajado_de_un_proyecto_se_llama_como_el() {
    let rt = escena("asistente-plan-bajando", 1120.0);
    assert!(!se_lee(&rt, "OBS-Studio-33"), "{:?}", textos(&rt));
    let titulo = |s: &State| s.titulo_de("obs", "OBS-Studio-33.0.3-macOS-Apple.dmg");
    let mut s = rt.state;
    assert_eq!(titulo(&s), "obs-studio");
    // El que le ponga la persona manda, y al quitarlo no queda rastro.
    s.puestos.insert("obs".into());
    assert_eq!(titulo(&s), "OBS-Studio-33.0.3-macOS-Apple.dmg");
    crate::runtime::ordenar(&mut s, crate::runtime::Orden::Quitar, "obs");
    assert!(s.preferencias.proyectos.is_empty());
}

#[test]
fn ningun_texto_se_sale_de_su_dialogo() {
    for (nombre, _) in escenas::elegidas() {
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            let elementos = rt.elements();
            let Some(i) = elementos
                .iter()
                .position(|e| e.key.as_deref() == Some("dialogo"))
            else {
                continue;
            };
            let [x, _, w, _] = elementos[i].rect;
            let dentro = |e: &ElementInfo| {
                std::iter::successors(e.parent, |p| elementos[*p].parent).any(|p| p == i)
            };
            let fuera: Vec<_> = elementos
                .iter()
                .filter(|e| e.wrap && dentro(e))
                .filter_map(|e| Some((e.text.as_deref()?, e.rect[0], e.text_size?[0])))
                .filter(|(_, izquierda, mide)| *izquierda < x || izquierda + mide > x + w)
                .collect();
            assert!(fuera.is_empty(), "{nombre} a {ancho}: {fuera:?}");
        }
    }
}

#[test]
fn un_motivo_largo_se_lee_entero_en_la_ficha() {
    let largo = "El servidor contesta con otra cosa: puede que haya que entrar en su web y volver a \
                 pedir el enlace desde allí";
    for ancho in [390.0, 1120.0, 1600.0] {
        let mut rt = escena("enlace-caducado", ancho);
        rt.update(|s, _| {
            s.motivos.insert("d1".into(), largo.to_owned());
            crate::runtime::mirar(s, Some("d1".into()));
        });
        asentar(&mut rt);
        let sin_cortar = rt.elements().iter().any(|e| {
            let texto = e.text.as_deref().unwrap_or_default();
            a_la_vista(e) && !e.text_cut && texto.replace('\u{a0}', " ") == largo
        });
        assert!(sin_cortar, "a {ancho}: {:?}", textos(&rt));
    }
}

#[test]
fn lo_apartado_se_cuenta_al_final_y_se_ve_al_pedirlo() {
    let mut rt = escena("resultados-dudosos", 1120.0);
    assert!(cuenta_de(&rt, "ver-dudosos", "4"), "{:?}", textos(&rt));
    let antes: Vec<String> = claves_de_la_lista(&rt);
    rt.click("ver-dudosos");
    asentar(&mut rt);
    let ahora = claves_de_la_lista(&rt);
    assert_eq!(ahora.len(), antes.len() + 4);
    assert_eq!(ahora[..antes.len()], antes[..], "van detrás de todo");
    rt.click("ver-dudosos");
    asentar(&mut rt);
    assert_eq!(claves_de_la_lista(&rt), antes);
}

#[test]
fn si_todo_se_ha_apartado_se_dice_y_se_puede_ver() {
    let rt = escena("resultados-nada-claro", 1120.0);
    assert!(
        se_lee(&rt, "Nada se llama «metropolis». Estos 4 se parecen poco"),
        "{:?}",
        textos(&rt)
    );
    assert_eq!(rt.state.resultados.len(), 4);
}

/// Lo que solo comparte una palabra con lo buscado va detrás y plegado, se ordene como se ordene.
#[test]
fn lo_que_no_se_ha_pedido_no_tapa_lo_pedido() {
    use crate::state::Orden;
    let mut rt = escena("resultados-cancion", 1120.0);
    for orden in [
        Orden::Mejores,
        Orden::Compartidos,
        Orden::Tamano,
        Orden::TamanoMenor,
        Orden::Recientes,
    ] {
        rt.state.orden = orden;
        rt.state.soltar_orden();
        asentar(&mut rt);
        let titulos: Vec<&str> = rt
            .state
            .resultados
            .iter()
            .map(|r| r.hit.title.as_str())
            .collect();
        assert_eq!(titulos.len(), 2, "{orden:?}: {titulos:?}");
        assert!(titulos.iter().all(|t| t.contains("Canon")), "{titulos:?}");
        assert!(cuenta_de(&rt, "ver-dudosos", "5"), "{:?}", textos(&rt));
    }
    // Con lo que nadie comparte detrás, lo primero es la canción.
    rt.state.orden = Orden::Compartidos;
    rt.state.soltar_orden();
    asentar(&mut rt);
    assert!(rt.state.resultados[0].hit.title.starts_with("musica-Ana"));
    rt.click("ver-dudosos");
    asentar(&mut rt);
    assert_eq!(rt.state.resultados.len(), 7);
    assert!(rt.state.resultados[0].hit.title.starts_with("musica-Ana"));
}

/// Por dónde va la lista, en puntos.
fn desplazada(rt: &Runtime<State>) -> f32 {
    let primera = filas_a_la_vista(rt).into_iter().next().expect("hay filas");
    let lista = donde(rt, "lineas");
    primera.1[1] - lista[1]
}

#[test]
fn sin_moverla_la_lista_enseña_siempre_el_principio() {
    let mut rt = larga(400);
    let id = rt.state.busqueda.as_ref().expect("busca").id;
    // Aún no se ha parado quieta: lo que llega se pone en su sitio, que es delante.
    let b = rt.state.busqueda.as_mut().expect("busca");
    b.asentada = false;
    b.fijas.clear();
    b.elegidas.clear();
    let arriba = |rt: &Runtime<State>| {
        let clave = rt.state.clave_de_linea(rt.state.lineas[0]);
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(clave.as_str()) && a_la_vista(e))
            && desplazada(rt) < 1.0
    };
    for tanda in 0..3_usize {
        let mut mas: Vec<_> = (1_000 + tanda * 100..1_100 + tanda * 100)
            .map(pelicula)
            .collect();
        for r in &mut mas {
            r.hit.seeders = Some(90_000 + tanda as u64);
        }
        crate::runtime::aplicar(
            &mut rt.state,
            crate::runtime::Evento::Parcial { busqueda: id, mas },
        );
        rt.state.asegurar_resultados();
        asentar(&mut rt);
        assert!(arriba(&rt), "con la tanda {tanda} aparece desplazada");
    }
    // Al cambiar el orden después de haber bajado, vuelve arriba.
    rt.wheel(600.0, 400.0, -150.0 * 52.0);
    asentar(&mut rt);
    assert!(!arriba(&rt));
    rt.click("columna-Tamaño");
    asentar(&mut rt);
    assert!(arriba(&rt), "tras ordenar no se ve lo primero");
}

#[test]
fn una_errata_corregida_se_dice_y_se_puede_deshacer() {
    let mut rt = escena("resultados-errata", 390.0);
    assert!(se_lee(&rt, "Mostrando «metrópolis»."), "{:?}", textos(&rt));
    rt.click("buscar-lo-escrito");
    let b = rt.state.busqueda.as_ref().expect("busca");
    assert_eq!((b.texto.as_str(), b.literal), ("metropils", true));
    assert_eq!(b.errata, None);
}

fn claves_de_la_lista(rt: &Runtime<State>) -> Vec<String> {
    let claves = rt.state.resultados.iter();
    claves.map(crate::state::Resultado::clave).collect()
}

/// Una búsqueda ya contestada con `cuantas` películas distintas y una página más por pedir, a una fuente
/// que no existe: no sale nada a la red.
fn larga(cuantas: usize) -> Runtime<State> {
    let mut rt = escena("resultados", 1120.0);
    let s = &mut rt.state;
    let b = s.busqueda.as_mut().expect("busca");
    b.brutos = (0..cuantas).map(pelicula).collect();
    b.asentada = true;
    b.siguientes = vec![crate::embudo::Siguiente {
        kind: SourceKind::DE_MUESTRA_CERRADA,
        texto: "cine mudo".to_owned(),
        categoria: None,
        paso: crate::embudo::Paso::Ruta {
            primera: "/".to_owned(),
            ruta: "/".to_owned(),
            numero: 2,
        },
    }];
    s.reordenar();
    asentar(&mut rt);
    rt
}

fn pelicula(i: usize) -> crate::state::Resultado {
    crate::escenas::resultado(
        &format!("Cine mudo tomo {i:05} (1927) 1080p"),
        SourceKind::OTRA_DE_MUESTRA,
        undaload_sources::Category::Movies,
        4,
        5_000_u64.saturating_sub(i as u64),
    )
}

#[test]
fn al_llegar_al_final_se_pide_mas_y_no_antes() {
    let mut rt = larga(200);
    let por_pedir = |rt: &Runtime<State>| rt.state.busqueda.as_ref().map(|b| b.siguientes.len());
    assert_eq!(por_pedir(&rt), Some(1), "lejos del final no se pide nada");
    rt.wheel(600.0, 400.0, -200.0 * 60.0);
    asentar(&mut rt);
    assert_eq!(por_pedir(&rt), Some(0));
    // La fuente de mentira contesta enseguida: se la deja acabar y se pone a la espera otra vez para verlo.
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.busqueda.as_ref().is_some_and(|b| b.trayendo > 0) {
        assert!(std::time::Instant::now() < limite, "no contesta");
        std::thread::sleep(std::time::Duration::from_millis(5));
        rt.frame(0.0);
    }
    rt.update(|s, _| s.busqueda.as_mut().expect("busca").trayendo = 1);
    asentar(&mut rt);
    assert!(se_lee(&rt, "Trayendo más"), "{:?}", textos(&rt));
}

/// Dónde está pintada cada fila de la lista.
fn filas_a_la_vista(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    rt.elements()
        .iter()
        .filter(|e| e.role == "listitem" && a_la_vista(e))
        // Las que Rune prepara fuera de la ventana no se están mirando.
        .filter(|e| e.rect[1] + e.rect[3] > 0.0 && e.rect[1] < ALTO)
        .map(|e| (e.label.clone().unwrap_or_default().to_string(), e.rect))
        .collect()
}

#[test]
fn las_fotos_numeradas_van_en_una_fila_y_debajo_de_los_videos() {
    let mut rt = escena("resultados-fotos", 1120.0);
    // El cartel suelto que nadie ha pedido se aparta; la serie de fotos, no.
    assert_eq!(rt.state.resultados.len(), 44);
    assert_eq!(rt.state.grupos.len(), 5);
    let apartadas = |s: &State| s.busqueda.as_ref().map(|b| b.dudosos);
    assert_eq!(apartadas(&rt.state), Some(1), "no se pierde ninguna");
    let nombres: Vec<String> = textos(&rt);
    let puesto = |trozo: &str| nombres.iter().position(|t| t.contains(trozo));
    let (video, fotos) = (puesto("(1927)"), puesto("Fotos Metropolis · 40 imágenes"));
    assert!(video.is_some() && fotos > video, "{nombres:?}");
    // Lo que no está clasificado dice lo que es.
    for clase in [
        "Vídeo",
        "Comprimido",
        "Documento",
        "Imagen de disco",
        "Imagen",
    ] {
        assert!(se_lee(&rt, clase), "{clase}: {nombres:?}");
    }
    assert!(!se_lee(&rt, "Otros · "), "{nombres:?}");
    // Pulsar la fila la abre: no hay una ficha de las cuarenta.
    let clave = |rt: &Runtime<State>| rt.state.lineas.len();
    let antes = clave(&rt);
    rt.click("copias");
    asentar(&mut rt);
    assert_eq!(clave(&rt), antes + 40);
    assert!(rt.state.abierto.is_none());
    crate::mas::alternar_dudosos(&mut rt.state);
    assert_eq!(rt.state.resultados.len(), 45, "y se puede ver");
}

#[test]
fn una_serie_de_fotos_se_baja_entera() {
    let mut rt = escena("resultados-fotos", 1120.0);
    let fotos: Vec<_> = {
        let s = &rt.state;
        let serie = s.grupos.iter().find(|g| g.son_fotos()).expect("la serie");
        serie
            .copias
            .iter()
            .map(|&i| s.resultados[i].clone())
            .collect()
    };
    crate::runtime::descargar_todas(&mut rt.state, &fotos);
    assert_eq!(rt.state.altas.len(), 40);
}

/// Se recorre y se quita con el teclado, y el foco no se pierde.
#[test]
fn la_tira_de_continuar_se_maneja_con_el_teclado() {
    let mut rt = escena("continuar", 1120.0);
    let tarjetas = &rt.state.continuar.tarjetas;
    let botones: Vec<(String, String)> = tarjetas
        .iter()
        .map(|t| (crate::continuar::boton_de(&t.obra), t.dicha()))
        .collect();
    rt.focus_by_role("button", &botones[0].1);
    let foco = |rt: &Runtime<State>| {
        let suyo = rt.elements().into_iter().find(|e| e.focused);
        suyo.and_then(|e| e.key)
    };
    let mut teclear = |tecla: Key| {
        rt.key(KeyEvent::from(tecla));
        asentar(&mut rt);
        (foco(&rt), rt.state.continuar.tarjetas.len())
    };
    let en = |i: usize, quedan: usize| (Some(botones[i].0.clone()), quedan);
    let todas = botones.len();
    assert_eq!(teclear(Key::Right), en(1, todas));
    assert_eq!(teclear(Key::Left), en(0, todas));
    assert_eq!(teclear(Key::Left), en(0, todas), "no se sale");
    assert_eq!(
        teclear(Key::Delete),
        en(1, todas - 1),
        "pasa a la de al lado"
    );
}

/// Ninguna tarjeta se queda a medias en el borde, y las flechas pasan de página.
#[test]
fn las_tarjetas_de_continuar_caben_enteras_y_se_pasan_de_pagina() {
    for (nombre, ancho) in [
        ("continuar", 1120.0),
        ("continuar", 860.0),
        ("continuar", 390.0),
        ("continuar-muchas", 1120.0),
    ] {
        let mut rt = escena(nombre, ancho);
        let caso = format!("{nombre} a {ancho}");
        // Las que asoman por poco o por mucho, y las que se ven enteras.
        let ver = |rt: &Runtime<State>| -> Vec<f32> {
            let todas = rt.elements();
            let tira = todas
                .iter()
                .find(|e| e.key.as_deref() == Some("continuar-tira"))
                .expect("tira");
            let (desde, hasta) = (tira.rect[0], tira.rect[0] + tira.rect[2]);
            let mut enteras = Vec::new();
            for e in &todas {
                if e.key.as_deref() != Some("continuar-imagen") {
                    continue;
                }
                let (x, fin) = (e.rect[0], e.rect[0] + e.rect[2]);
                let asoma = fin.min(hasta) - x.max(desde);
                // Su recuadro puede venir ya recortado: a medias mide menos que la imagen de al lado.
                let entera = e.rect[2] > e.rect[3] * 1.7;
                if x >= desde && fin <= hasta && entera {
                    enteras.push(x);
                } else {
                    assert!(asoma <= 1.0, "{caso}: asoman {asoma} puntos");
                }
            }
            enteras
        };
        let antes = ver(&rt);
        assert!(!antes.is_empty(), "{caso}");
        rt.click("continuar-siguientes");
        for _ in 0..120 {
            rt.frame(1.0 / 60.0);
        }
        let despues = ver(&rt);
        assert_eq!(antes.len(), despues.len(), "{caso}: otra página entera");
    }
}

/// Sin imagen, el título se lee una vez.
#[test]
fn una_tarjeta_sin_imagen_no_repite_su_titulo() {
    let rt = escena("continuar-sin-imagen", 1120.0);
    let titulo = &rt.state.continuar.tarjetas[0].titulo;
    let veces = rt
        .elements()
        .iter()
        .filter(|e| e.text.as_deref() == Some(titulo.as_str()))
        .count();
    assert_eq!(veces, 1);
}

/// Con el buscador vacío, «Continuar viendo»; en Juegos, solo su escaparate; y en «Adultos», lo suyo.
#[test]
fn cada_categoria_ensena_lo_suyo_antes_de_buscar() {
    let mut rt = escena("continuar", 1120.0);
    let hay = |rt: &Runtime<State>, clave: &str| {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(clave))
    };
    assert!(hay(&rt, "continuar-tira") && !hay(&rt, "escaparate"));
    for (categoria, tira, escaparate) in [
        (Some(undaload_sources::Category::Games), false, true),
        (Some(undaload_sources::Category::Adult), false, false),
        (Some(undaload_sources::Category::Movies), true, false),
        (None, true, false),
    ] {
        rt.state.categoria = categoria;
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
        asentar(&mut rt);
        assert_eq!(hay(&rt, "continuar-tira"), tira, "{categoria:?}");
        let suyo = hay(&rt, "escaparate") || hay(&rt, "repetir-juegos");
        assert_eq!(suyo, escaparate, "{categoria:?}");
    }
}

/// Con quinientas, solo existen las que se ven.
#[test]
fn con_quinientas_a_medias_solo_se_montan_las_que_caben() {
    let rt = escena("continuar-muchas", 1120.0);
    assert_eq!(rt.state.continuar.tarjetas.len(), 500);
    let montadas = rt
        .elements()
        .iter()
        .filter(|e| e.key.as_deref() == Some("continuar-imagen"))
        .count();
    assert!((3..=16).contains(&montadas), "{montadas}");
}

/// La ola contesta al puntero sin quitárselo al haz ni al mar que hay detrás.
#[test]
fn la_ola_viva_nota_el_puntero_y_el_panel_tambien() {
    let mut rt = escena("inicio", 1120.0);
    let suya = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("ola-viva")))
            .map(|e| e.rect)
            .expect("la ola")
    };
    let [x, y, ancho, alto] = suya(&rt);
    rt.pointer_move(x + ancho * 0.4, y + alto * 0.5);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.ola.con_onda());
    assert_eq!(
        rt.state.brillos.puntero(),
        Some([x + ancho * 0.4, y + alto * 0.5])
    );
    // Y no hay ola donde ya no se ve.
    rt.state.pantalla = Pantalla::Fuentes;
    asentar(&mut rt);
    assert!(!rt.state.ola.a_la_vista());
}

/// Todo lo vacío lleva la ola de la portada, viva, y no mueve la de la portada. Tapada, para.
#[test]
fn las_pantallas_vacias_llevan_la_ola_viva() {
    let hay = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("ola-viva")))
    };
    // En el asistente recibe Undine, y sin ella, la ola.
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("asistente-vacio", ancho);
        let undine = |rt: &Runtime<State>| {
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("undine")))
        };
        assert!(undine(&rt) && !hay(&rt), "a {ancho}");
        rt.update(|s, _| s.preferencias.undine = false);
        asentar(&mut rt);
        assert!(!undine(&rt) && hay(&rt), "sin ella, a {ancho}");
    }
    for nombre in [
        "biblioteca-nada",
        "biblioteca-vacia",
        "conversaciones-vacia",
        "descargas-vacias",
        "explorar-sin-red",
        "musica-vacia",
        "reproductor-solo-suena",
        "semana-tranquila",
        "sin-conexion",
        "sin-resultados",
    ] {
        for ancho in [1120.0, 390.0] {
            let rt = escena(nombre, ancho);
            assert!(hay(&rt), "{nombre} a {ancho}");
            assert!(rt.state.ola_vacia.a_la_vista(), "{nombre} a {ancho}");
            assert!(!rt.state.ola.a_la_vista(), "{nombre} a {ancho}");
        }
    }
    let mut rt = escena("reproductor-solo-suena", 1120.0);
    rt.state.viendo.as_mut().expect("suena").pausa = true;
    asentar(&mut rt);
    assert!(hay(&rt) && !rt.state.ola_vacia.a_la_vista(), "en pausa");
    // Una pantalla vacía con el reproductor delante.
    let de_atras = rt.state.viendo.take();
    let mut rt = escena("descargas-vacias", 1120.0);
    rt.state.viendo = de_atras;
    asentar(&mut rt);
    assert!(!rt.state.ola_vacia.a_la_vista(), "tapada");
}

/// Pulsar el aviso de macOS lleva a la descarga y la da por vista; los que no son de ninguna, a lo suyo.
#[test]
fn el_aviso_pulsado_lleva_a_lo_que_cuenta() {
    use crate::avisos_del_mac::{self, AvisoDelMac, Destino, pulsar};
    let mut rt = escena("descargas-terminadas", 1120.0);
    let s = &mut rt.state;
    s.pantalla = Pantalla::Ajustes;
    let id = s.transferencias[0].infohash.clone();
    let suyo = avisos_del_mac::de_descarga(s, &id, "Descarga terminada", "Una");
    let novedades = AvisoDelMac::nuevo("novedades", "Silo", "T3", Destino::Descargas);
    let permiso = AvisoDelMac::nuevo("permiso-red", "Falta", "", Destino::Puertos);
    let asistente = AvisoDelMac::nuevo("asistente", "Te pide permiso", "", Destino::Asistente);
    let ids = [id.clone(), "otra".to_owned()].into();
    crate::sin_ver::al_listar(s, &ids, &ids);
    let tx = &mut rune::Tx::default();
    pulsar(s, clic(&asistente, None), tx);
    assert_eq!(s.pantalla, Pantalla::Asistente);
    pulsar(s, clic(&permiso, None), tx);
    assert!(matches!(s.dialogo.take(), Some(Dialogo::Puertos { .. })));
    pulsar(s, clic(&novedades, None), tx);
    assert_eq!(s.pantalla, Pantalla::Descargas);
    assert_eq!(s.descarga_abierta, None, "a ninguna en concreto");
    s.pantalla = Pantalla::Ajustes;
    assert_eq!(crate::sin_ver::cuantas(s), 2);
    pulsar(s, clic(&suyo, None), tx);
    assert_eq!(s.pantalla, Pantalla::Descargas);
    assert_eq!(s.descarga_abierta.as_ref(), Some(&id));
    assert_eq!(s.sin_ver.claves(), ["otra"]);
    // El aviso es lo que abre la app: las descargas se saben un momento después.
    let suyas = std::mem::take(&mut s.transferencias);
    crate::runtime::mirar(s, None);
    s.pantalla = Pantalla::Buscar;
    pulsar(s, clic(&suyo, None), tx);
    assert_eq!(s.pantalla, Pantalla::Buscar);
    s.transferencias = suyas;
    crate::sin_ver::al_listar(s, &std::collections::HashSet::new(), &ids);
    avisos_del_mac::atender(s, tx);
    assert_eq!(s.pantalla, Pantalla::Descargas);
    assert_eq!(s.descarga_abierta.as_ref(), Some(&id));
    assert!(s.aviso_pulsado.is_none() && s.aviso_por_hacer.is_none());
}

/// Al quitarla de eD2k se borra lo bajado, sin Papelera: el botón rojo no puede decir solo «Quitar».
#[test]
fn quitar_de_ed2k_dice_que_borra() {
    for (borra, dice) in [(true, "Quitar y borrar"), (false, "Quitar de la lista")] {
        let mut rt = escena("descargas", 1120.0);
        rt.update(move |s, _| {
            s.abrir(Dialogo::Quitar {
                id: "e1".into(),
                nombre: "Metropolis".into(),
                trozos: 1,
                borra,
                propia: false,
            });
        });
        rt.frame(0.1);
        let boton = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("quitar-ya"));
        let nombre = boton.and_then(|b| b.accessible_name);
        assert_eq!(nombre.as_deref(), Some(dice));
        assert_eq!(rt.find("a-la-papelera").is_some(), !borra);
    }
}

/// Los botones hacen lo mismo que en la ventana y con las mismas garantías: el aviso sale antes de que acabe el
/// análisis.
#[test]
fn los_botones_del_aviso_no_se_saltan_el_analisis() {
    use crate::avisos_del_mac::{self, Boton, pulsar};
    use crate::state::Verificacion;
    let base = std::env::temp_dir().join(format!("undaload-botones-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let archivo = base.join("nota.txt");
    std::fs::write(&archivo, "algo").unwrap();
    let mut rt = escena("descargas-terminadas", 1120.0);
    let id = rt.state.transferencias[0].infohash.clone();
    let (suyo, ruta) = (id.clone(), archivo.clone());
    rt.update(move |s, _| {
        s.pantalla = Pantalla::Ajustes;
        s.sueltos.remove(&suyo);
        s.verificaciones.insert(suyo, Verificacion::Analizando);
        s.transferencias[0].ruta = Some(ruta);
    });
    let aviso = avisos_del_mac::de_descarga(&rt.state, &id, "Descarga terminada", "nota.txt");
    assert_eq!(aviso.botones, [Boton::Ver, Boton::Finder]);
    let finder = clic(&aviso, Some("finder"));
    let otra_vez = finder.clone();
    rt.update(move |s, tx| pulsar(s, finder, tx));
    rt.frame(0.02);
    assert!(
        rt.take_path_requests().is_empty(),
        "aún no se sabe si es bueno"
    );
    assert_eq!(
        rt.state.pantalla,
        Pantalla::Descargas,
        "se explica en la ventana"
    );
    assert!(rt.state.aviso.take().is_some());

    let suyo = id.clone();
    rt.update(move |s, tx| {
        s.pantalla = Pantalla::Ajustes;
        let limpio = undaload_engines::verificacion::Resumen::default();
        s.verificaciones.insert(suyo, Verificacion::Hecha(limpio));
        pulsar(s, otra_vez, tx);
    });
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let pedido = loop {
        rt.update(|_, tx| tx.request_poll());
        rt.frame(0.02);
        if let Some(p) = rt.take_path_requests().pop() {
            break format!("{p:?}");
        }
        assert!(std::time::Instant::now() < limite, "no lo enseña");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert!(pedido.contains("nota.txt"), "{pedido}");
    assert_eq!(
        rt.state.pantalla,
        Pantalla::Ajustes,
        "la app no se pone delante"
    );
    std::fs::remove_dir_all(base).unwrap();
}

/// Un aviso lo lee cualquiera que pase: de lo de adultos ni el nombre ni la palabra.
#[test]
fn el_aviso_de_algo_de_adultos_no_lo_nombra() {
    let mut rt = escena("descargas-terminadas", 1120.0);
    let id = rt.state.transferencias[0].infohash.clone();
    crate::continuar::marcar_adulta(&mut rt.state, &id);
    let aviso =
        crate::avisos_del_mac::de_descarga(&rt.state, &id, "Descarga terminada", "Título propio");
    let dicho = format!("{} {}", aviso.titulo, aviso.cuerpo).to_lowercase();
    assert!(
        !dicho.contains("propio") && !dicho.contains("adult"),
        "{dicho}"
    );
}

/// Lo que devuelve macOS al pulsar ese aviso, o uno de sus botones.
fn clic(
    aviso: &crate::avisos_del_mac::AvisoDelMac,
    boton: Option<&str>,
) -> crate::avisos_del_mac::Pulsado {
    let mut info = aviso.lo_que_vuelve();
    info.extend(boton.map(|b| ("rune.action".to_owned(), b.to_owned())));
    crate::avisos_del_mac::Pulsado::de(&rune_notify::Click {
        id: aviso.id.clone(),
        info,
    })
}

/// El icono que lleva una sección del lateral: sus piezas, por su clave.
fn piezas_de_seccion(rt: &Runtime<State>, seccion: &str) -> Vec<String> {
    let elementos = rt.elements();
    let raiz = elementos
        .iter()
        .position(|e| e.key.as_deref() == Some(&format!("seccion-{seccion}")))
        .expect("la sección");
    let dentro = |mut i: usize| {
        while let Some(p) = elementos[i].parent {
            if p == raiz {
                return true;
            }
            i = p;
        }
        false
    };
    elementos
        .iter()
        .enumerate()
        .filter(|(i, e)| !e.exiting && dentro(*i))
        .filter_map(|(_, e)| e.key.clone())
        .filter(|k| matches!(k.as_str(), "linea" | "lleno" | "flecha"))
        .collect()
}

#[test]
fn la_seccion_elegida_se_llena() {
    let mut rt = escena("descargas", 1120.0);
    seguir(&mut rt);
    assert_eq!(piezas_de_seccion(&rt, "Descargas"), ["lleno", "flecha"]);
    assert_eq!(piezas_de_seccion(&rt, "Buscar"), ["linea"]);
    rt.state.ir_a(crate::state::Pantalla::Buscar);
    seguir(&mut rt);
    assert_eq!(piezas_de_seccion(&rt, "Descargas"), ["linea", "flecha"]);
    assert_eq!(piezas_de_seccion(&rt, "Buscar"), ["lleno"]);
}

#[test]
fn el_torrent_no_pide_su_lista_de_archivos_antes_de_pulsar() {
    let rt = escena("detalle", 1512.0);
    assert!(rt.state.previa_torrent.is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|elemento| elemento.key.as_deref() == Some("ver-archivos-torrent"))
    );
    assert!(rt.state.previa_torrent.is_none());
}

/// Con todo desplegado y diez colecciones, las secciones y el pie siguen a la vista a cualquier alto; lo que
/// no cabe se desplaza y se puede llegar a ello.
#[test]
fn en_el_lateral_las_secciones_se_ven_siempre() {
    for escena_de in ["biblioteca-llena", "biblioteca-diez-mil", "inicio"] {
        for alto in [640.0, 740.0, 900.0] {
            let (_, preparar) = ESCENAS
                .iter()
                .find(|(n, _)| *n == escena_de)
                .expect("escena");
            let mut rt =
                crate::app_aislada().headless_runtime((1120.0, alto), rune::Env::new(true, 1.0));
            preparar(&mut rt.state);
            seguir(&mut rt);
            let elementos = rt.elements();
            let caja = |clave: &str| {
                let e = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
                e.unwrap_or_else(|| panic!("{escena_de} {alto}: falta {clave}"))
                    .rect
            };
            for p in Pantalla::TODAS {
                let clave = match p {
                    Pantalla::Compartir => "compartir".to_owned(),
                    _ => format!("seccion-{}", p.titulo()),
                };
                let [_, y, _, h] = caja(&clave);
                assert!(y > 0.0 && y + h <= alto, "{escena_de} {alto}: {p:?} en {y}");
            }
            let [_, y, _, h] = caja("equipo");
            assert!(y + h <= alto + 0.5, "{escena_de} {alto}: el pie");
            // Lo de en medio no se mete debajo de lo fijo, y le queda sitio para verse.
            let medio = caja("lateral-vivo");
            let abajo = caja("secciones-abajo");
            assert!(medio[1] + medio[3] <= abajo[1], "{escena_de} {alto}");
            assert!(medio[3] >= 90.0, "{escena_de} {alto}: quedan {}", medio[3]);
            if escena_de == "biblioteca-llena" {
                rt.wheel(60.0, medio[1] + 40.0, -4_000.0);
                seguir(&mut rt);
                let hasta = rt.elements();
                let ultima = hasta
                    .iter()
                    .find(|e| e.key.as_deref() == Some("sitio-espacio"))
                    .expect("se llega al final");
                assert!(ultima.rect[1] < medio[1] + medio[3], "{alto}");
            }
        }
    }
}

#[test]
fn opinion_de_undine_se_ensena_solo_cuando_la_hay_y_sin_botones_extra() {
    use crate::state::Verificacion;
    use undaload_brain::opinar::{Opinion, Veredicto};
    use undaload_engines::verificacion::Resumen;

    let sin_opinion = escena("descargas", 1120.0);
    assert!(!se_lee(&sin_opinion, "Undine opina:"));

    for ancho in [1120.0, 390.0] {
        let mut encaja = escena("opinion-encaja", ancho);
        seguir(&mut encaja);
        // Que todo encaje no hace falta decirlo.
        assert!(!se_lee(&encaja, "Undine opina"), "{ancho}");
        let botones_encaja: Vec<_> = encaja
            .elements()
            .into_iter()
            .filter(|e| e.role == "button")
            .filter_map(|e| e.accessible_name)
            .filter(|n| n.to_lowercase().contains("undine") || n.to_lowercase().contains("opini"))
            .collect();
        assert!(botones_encaja.is_empty(), "{botones_encaja:?}");

        let mut dudosa = escena("opinion-dudosa", ancho);
        seguir(&mut dudosa);
        assert!(
            se_lee(
                &dudosa,
                "Undine opina: Pediste una película y dentro hay un programa"
            ),
            "{ancho}: {:?}",
            textos(&dudosa)
        );
        let fila = dudosa.state.fila_por_id("a4").expect("a4");
        assert_eq!(
            crate::descarga::acceso(&dudosa.state, &fila),
            crate::descarga::Acceso::ConCuidado
        );
    }

    let mut cuadro = escena("opinion-cuadro", 1120.0);
    seguir(&mut cuadro);
    assert!(se_lee(&cuadro, "Undine opina: Pediste una película"));

    // Una opinión buena no quita un aviso previo ni abre nada.
    let mut con_aviso = escena("descargas", 1120.0);
    con_aviso.state.transferencias[0].estado = EstadoDescarga::Completada;
    con_aviso.state.transferencias[0].progreso = 100.0;
    let id = con_aviso.state.transferencias[0].infohash.clone();
    con_aviso.state.verificaciones.insert(
        id.clone(),
        Verificacion::Hecha(Resumen {
            analizados: 1,
            dudosos: vec!["raro.bin".into()],
            ..Resumen::default()
        }),
    );
    con_aviso.state.opiniones.insert(
        id.clone(),
        Opinion {
            veredicto: Veredicto::Cuadra,
            motivo: "Parece normal.".into(),
            hecho: "tamano".into(),
        },
    );
    con_aviso.state.descarga_abierta = Some(id.clone());
    seguir(&mut con_aviso);
    let fila = con_aviso.state.fila_por_id(&id).expect("fila");
    assert_eq!(
        crate::descarga::acceso(&con_aviso.state, &fila),
        crate::descarga::Acceso::ConCuidado
    );
    assert!(se_lee(&con_aviso, "Sin garantías"));
}

#[test]
fn la_ficha_dbip_en_licencias_da_origen_licencia_y_atribucion() {
    let rt = escena("licencia-dbip", 1120.0);
    assert!(se_lee(&rt, "DB-IP Lite (país)"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "DB-IP.com"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "CC-BY-4.0"), "{:?}", textos(&rt));
    assert!(se_lee(&rt, "sin cambios"), "{:?}", textos(&rt));
}

#[test]
fn lo_de_diario_se_ve_y_solo_sale_cuando_toca() {
    // 1. Conflicto de tecla global visible también en el cuadro del grabador.
    let mut rt = escena("desde-fuera", 1120.0);
    rt.update(|s, _| {
        s.preferencias.atajo_global = "alt+space".into();
        s.llegar.desde_fuera.sin_tecla = true;
    });
    asentar(&mut rt);
    assert!(se_lee(&rt, "la tiene cogida otra app: elige otra"));

    // 2. «Faltan archivos» solo sale cuando a alguna le faltan, y cae solo al desaparecer.
    let sin_faltas = escena("descargas", 1120.0);
    assert!(!se_lee(&sin_faltas, "Faltan archivos"));
    let mut rt = escena("descargas-filtro", 1120.0);
    assert!(se_lee(&rt, "Faltan archivos 3"));
    rt.update(|s, _| {
        s.solo_faltan = true;
        s.en_disco.clear();
    });
    asentar(&mut rt);
    assert!(!se_lee(&rt, "Faltan archivos"));

    // 3. Extras, tráilers y escenas reproducibles en «También venía».
    let rt = escena("biblioteca-tambien-venia", 1120.0);
    for etiqueta in ["Tráiler · ", "Escena · ", "Muestra · ", "Extra · "] {
        assert!(se_lee(&rt, etiqueta), "falta {etiqueta}");
    }
    assert!(
        rt.elements().iter().any(|e| {
            e.label
                .as_deref()
                .is_some_and(|l| l.starts_with("Ver sintel.2010.trailer.mkv"))
        }),
        "el tráiler se anuncia para verse"
    );

    // 4. Rango en el cuadro de añadir: cuenta, tope y selección antes de bajar.
    let rt = escena("enlaces-rango", 1120.0);
    assert!(se_lee(&rt, "99 para descargar"));
    assert!(se_lee(&rt, "Del rango salen 140 enlaces"));
    assert!(se_lee(&rt, "Caben 100 de una vez"));
}
