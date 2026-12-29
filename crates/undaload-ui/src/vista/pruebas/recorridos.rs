//! Los recorridos que se han acortado, pulsados de verdad y contados. Cada `paso` es una acción de la persona:
//! si a alguno le hace falta uno más, la prueba lo dice.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{asentar, con_clave, escena, fuera_de_su_panel, textos};
use crate::errores::Lleva;
use crate::reglas::LoNuevo;
use crate::state::{Dialogo, Pantalla, State};

/// Quien usa la app, contando lo que hace.
struct Persona {
    rt: Runtime<State>,
    pasos: usize,
}

impl Persona {
    fn en(nombre: &str) -> Self {
        Self {
            rt: escena(nombre, 1120.0),
            pasos: 0,
        }
    }

    /// En una ventana tan alta que no hay que deslizar nada para llegar.
    fn sin_deslizar(nombre: &str) -> Self {
        let (_, preparar) = crate::escenas::ESCENAS
            .iter()
            .find(|(n, _)| *n == nombre)
            .expect("escena");
        let mut rt = rune::App::new(crate::app_spec_aislada())
            .headless_runtime((1120.0, 2_600.0), rune::Env::new(true, 1.0));
        preparar(&mut rt.state);
        asentar(&mut rt);
        Self { rt, pasos: 0 }
    }

    fn pulsa(&mut self, clave: &str) {
        self.rt.click(clave);
        self.pasos += 1;
        asentar(&mut self.rt);
    }

    /// El primer botón cuyo nombre empieza así.
    fn pulsa_el_de(&mut self, principio: &str) {
        let elementos = self.rt.elements();
        let suyo = elementos
            .iter()
            .find(|e| {
                let nombre = e.label.as_deref().unwrap_or_default();
                nombre.starts_with(principio) && super::a_la_vista(e)
            })
            .unwrap_or_else(|| panic!("no hay «{principio}»"));
        let [x, y, ancho, alto] = suyo.rect;
        let (x, y) = (x + ancho * 0.5, y + alto * 0.5);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.pasos += 1;
        asentar(&mut self.rt);
    }

    fn s(&self) -> &State {
        &self.rt.state
    }
}

/// 1. «Ver X esta noche»: buscado, un gesto. Ni elegir copia ni echar cuentas.
#[test]
fn ver_algo_esta_noche() {
    let mut p = Persona::en("resultados");
    p.rt.state.preferencias.noche.medidas.dias = vec![(1, 50_000_000)];
    asentar(&mut p.rt);
    p.pulsa_el_de("Dejar para esta noche Metropolis");
    assert_eq!(p.pasos, 1);
    let s = p.s();
    assert_eq!((s.altas.len(), s.preferencias.noche.citas.len()), (1, 1));
    assert!(s.dialogo.is_none() && s.viendo.is_none(), "no se abre nada");
}

/// Lo cuarto, «Se me ha llenado el disco»: elegir y tirar, en el mismo sitio. Con archivos de verdad, y hasta
/// vaciar la Papelera, lo recorre `crate::recorridos::sitio`; los de la escena no existen, y eso se tiene que decir.
#[test]
fn se_ha_llenado_el_disco() {
    let mut p = Persona::en("despejar-para");
    // La escena trae dos elegidas y un aviso: se empieza sin nada.
    p.rt.state.biblioteca.despejar.elegidas.clear();
    p.rt.state.aviso = None;
    asentar(&mut p.rt);
    p.pulsa_el_de("Quitar Qwen4");
    p.pulsa("tirar-lo-elegido");
    assert_eq!(p.pasos, 2);
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mal = |s: &State| s.aviso.as_ref().is_some_and(|a| a.tono.malo());
    while !mal(p.s()) {
        assert!(std::time::Instant::now() < limite, "no se dice");
        std::thread::sleep(std::time::Duration::from_millis(10));
        asentar(&mut p.rt);
    }
}

/// 4 bis. Lo que no cabía sigue con un botón: no hay que buscarlo otra vez.
#[test]
fn lo_que_no_cabia_no_se_vuelve_a_buscar() {
    let mut p = Persona::en("despejar-cabe");
    p.pulsa("bajar-lo-que-no-cabia");
    assert_eq!((p.pasos, p.s().altas.len()), (1, 1));
}

/// 8. «Seguir una serie y que baje sola», sin ir a Ajustes.
#[test]
fn seguir_una_serie_y_que_baje_sola() {
    let mut p = Persona::en("serie-seguida");
    crate::cobertura::con_una_web(&mut p.rt.state, Some(undaload_sources::Category::Tv));
    p.rt.state.preferencias.series.clear();
    p.rt.state.preferencias.lo_nuevo.clear();
    asentar(&mut p.rt);
    p.pulsa("seguir-serie");
    p.pulsa_el_de("Descargarla sola");
    assert_eq!(p.pasos, 2);
    let s = p.s();
    assert_eq!(s.preferencias.series, ["Caminandes"]);
    assert_eq!(crate::reglas::lo_nuevo_de(s, "Caminandes"), LoNuevo::Bajar);
    assert!(!s.preferencias.bajar_series, "las demás, como estaban");
}

/// 9. Muchos enlaces: pegar y un sí, también con repetidos y cortados por medio.
#[test]
fn muchos_enlaces_de_una_vez() {
    let mut p = Persona::en("lote");
    let van = p.s().lote.as_ref().map_or(0, crate::lote::Lote::van);
    let antes = p.s().altas.len();
    p.pulsa("anadir");
    // Pegar es el otro.
    assert_eq!(p.pasos + 1, 2);
    assert!(van > 5);
    assert_eq!(p.s().altas.len(), antes + van);
    assert_eq!(p.s().pantalla, Pantalla::Descargas);
}

/// 9 bis y 18. Lo que ha fallado de un lote, de una vez y solo eso.
#[test]
fn reintentar_lo_que_fallo() {
    let mut p = Persona::en("lote-fallado");
    let reintentables = |s: &State| {
        let altas = s
            .altas
            .iter()
            .filter(|(_, a)| crate::altas::se_reintenta(a));
        altas.map(|(clave, _)| clave.clone()).collect::<Vec<_>>()
    };
    let antes = reintentables(p.s());
    let sin_pedido = p.s().altas.len() - antes.len();
    assert_eq!(antes.len(), 3);
    p.pulsa("aviso-reintentar");
    assert_eq!(p.pasos, 1);
    let s = p.s();
    // Se han pedido otra vez esas tres, con su dirección, y las demás siguen como estaban.
    assert_eq!((s.altas.len(), s.ultimo_lote), (sin_pedido + 3, 2));
    assert!(antes.iter().all(|clave| !s.altas.contains_key(clave)));
}

/// 11. «Lo de esta serie, a esta carpeta»: la primera vez, dos más; después, ninguno.
#[test]
fn siempre_a_su_carpeta() {
    let mut p = Persona::en("regla-ofrecida");
    let lleva = p.s().aviso.as_ref().and_then(|a| a.lleva);
    assert_eq!(lleva, Some(Lleva::Siempre));
    p.pulsa("aviso-siempre");
    p.pulsa("guardar-regla");
    assert_eq!(p.pasos, 2);
    let s = p.s();
    let c = crate::reglas::Cosa::de_nombre("Saga #02.cbz", None);
    let decidido = crate::runtime::decidir(s, &c, None).expect("vale");
    assert_eq!(
        decidido.carpeta,
        Some("/yo/Descargas/Undaload/Cómics".into())
    );
}

/// Escape deja las cosas como estaban, en todos los cuadros nuevos.
#[test]
fn dejarlo_no_cambia_nada() {
    for nombre in ["regla", "noche-no-llega", "lote"] {
        let mut p = Persona::en(nombre);
        let antes = p.s().altas.len();
        p.rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        asentar(&mut p.rt);
        let s = p.s();
        assert!(s.dialogo.is_none(), "{nombre} se cierra con Escape");
        assert_eq!(s.altas.len(), antes, "{nombre} no ha pedido nada");
        assert!(s.preferencias.reglas.todas.len() <= 1, "{nombre}");
    }
}

/// La primera descarga de «descargas», parada por eso.
fn parada_por(motivo: &str, ruta: Option<&std::path::Path>) -> (Persona, String) {
    use undaload_engines::EstadoDescarga;
    use undaload_engines::salud::CausaFallo;
    let mut p = Persona::en("descargas");
    let s = &mut p.rt.state;
    let t = s
        .transferencias
        .iter_mut()
        .find(|t| t.progreso < 100.0 && t.motor == undaload_engines::EngineKind::Rqbit)
        .expect("hay una");
    t.estado = EstadoDescarga::Error;
    if let Some(ruta) = ruta {
        t.ruta = Some(ruta.to_owned());
    }
    let id = t.infohash.clone();
    s.motivos.insert(id.clone(), motivo.to_owned());
    s.causas
        .insert(id.clone(), CausaFallo::clasificar_texto(motivo, None));
    asentar(&mut p.rt);
    (p, id)
}

/// El botón hace lo que dice: la carpeta vuelve a estar y la descarga sigue.
#[test]
fn crear_su_carpeta_la_crea_y_sigue() {
    use undaload_engines::EstadoDescarga;
    use undaload_engines::salud::CausaFallo;
    let base = std::env::temp_dir().join(format!("undaload-crear-{}", std::process::id()));
    let carpeta = base.join("Metropolis");
    let motivo = CausaFallo::CarpetaAusente.mensaje_usuario(None);
    let (mut p, id) = parada_por(&motivo, Some(&carpeta));
    p.pulsa_el_de("Crear la carpeta y seguir");
    assert!(carpeta.is_dir());
    let suya = p.s().transferencias.iter().find(|t| t.infohash == id);
    assert_eq!(suya.map(|t| t.estado), Some(EstadoDescarga::Descargando));
    std::fs::remove_dir_all(&base).expect("limpiar");
}

/// 18. Reintentar sigue a un paso aunque haya otro botón que lleve a la causa.
#[test]
fn reintentar_sigue_a_un_paso() {
    use undaload_engines::salud::CausaFallo;
    let motivo = CausaFallo::CarpetaSoloLectura.mensaje_usuario(None);
    let (p, _) = parada_por(&motivo, None);
    let hay = |nombre: &str| super::boton_con(&p.rt, nombre);
    assert!(hay("Ver la carpeta"), "lo que lo arregla");
    assert!(
        p.rt.elements().iter().any(|e| e
            .label
            .as_deref()
            .is_some_and(|n| n.starts_with("Reintentar "))),
        "y repetirlo"
    );
}

/// La ficha dice qué regla la ha llevado a su carpeta.
#[test]
fn la_ficha_dice_que_regla_se_aplico() {
    let mut p = Persona::en("descarga-detalle");
    let id = p.s().descarga_abierta.clone().expect("hay ficha");
    assert!(!super::se_lee(&p.rt, "Por tu regla"));
    let frase = "Los cómics, a «Cómics»".to_owned();
    p.rt.state.preferencias.reglas.aplicadas.insert(id, frase);
    asentar(&mut p.rt);
    assert!(super::se_lee(&p.rt, "Por tu regla: los cómics, a «Cómics»"));
}

/// La pregunta no tapa ninguna fila: la lista acaba encima de ella.
#[test]
fn la_pregunta_no_tapa_la_lista() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("regla-ofrecida", ancho);
        let de = |rt: &Runtime<State>, clave: &str| {
            let elementos = rt.elements();
            let suyo = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
            suyo.unwrap_or_else(|| panic!("falta {clave}")).rect
        };
        let [_, y, _, alto] = de(&rt, "lista-descargas");
        let pregunta = de(&rt, "aviso-abajo")[1];
        assert!(y + alto <= pregunta, "{ancho}: {} y {pregunta}", y + alto);
        rt.state.cerrar_aviso();
        asentar(&mut rt);
        let [_, y, _, alto] = de(&rt, "lista-descargas");
        let abajo = y + alto;
        assert!(abajo > pregunta, "{ancho}: al irse, recupera su sitio");
    }
}

/// «La semana» es un apartado más de la Biblioteca: el primero y con su misma sangría, y se pliega con ellos.
#[test]
fn la_semana_cuelga_de_la_biblioteca() {
    let mut rt = escena("semana", 1120.0);
    let icono = |rt: &Runtime<State>, nombre: &str| {
        let elementos = rt.elements();
        let e = elementos
            .iter()
            .find(|e| e.text.as_deref() == Some(nombre) && e.rect[0] < 200.0);
        e.map(|e| (e.rect[0], e.rect[1]))
    };
    let semana = icono(&rt, "La semana").expect("está");
    let peliculas = icono(&rt, "Películas").expect("están");
    assert!((semana.0 - peliculas.0).abs() < 0.5 && semana.1 < peliculas.1);
    rt.click("plegar-biblioteca");
    asentar(&mut rt);
    assert!(icono(&rt, "La semana").is_none());
}

/// La portada de Buscar no cambia por lo que se haya dejado para esta noche: ni un letrero más, ni otra marea.
#[test]
fn la_portada_no_cambia_con_lo_de_esta_noche() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("noche", ancho);
        rt.state.ir_a(Pantalla::Buscar);
        asentar(&mut rt);
        let como_se_ve = |rt: &Runtime<State>| {
            let suyos = rt.elements().into_iter();
            let suyos: Vec<_> = suyos.map(|e| (e.key, e.text, e.label, e.rect)).collect();
            (suyos, crate::vista::buscar::mar(&rt.state))
        };
        let con = como_se_ve(&rt);
        rt.state.preferencias.noche.citas.clear();
        asentar(&mut rt);
        assert!(con == como_se_ve(&rt), "{ancho}");
    }
}

/// Elige del menú que está abierto.
fn del_menu(p: &mut Persona, clave: &str) {
    p.rt.frame(0.02);
    p.rt.resolve_popup(Some(clave)).expect("está en el menú");
    p.pasos += 1;
    asentar(&mut p.rt);
}

/// Lo de un torrent que baja: por orden, dos gestos; con quién no se habla, uno en su ficha.
#[test]
fn bajar_en_orden_y_no_hablar_con_alguien() {
    let mut p = Persona::en("cola-larga");
    p.pulsa(&crate::entregar::clave_menu("a1"));
    del_menu(&mut p, "en-orden");
    assert_eq!(p.pasos, 2);
    assert!(p.s().en_orden.contains("a1"));

    let mut p = Persona::sin_deslizar("torrent-a-fondo");
    p.pulsa_el_de("No hablar con 203.0.113.24");
    assert_eq!(p.pasos, 1);
    let lleva = p.s().aviso.as_ref().and_then(|a| a.lleva);
    assert_eq!(lleva, Some(Lleva::Hablar([203, 0, 113, 24].into())));
    p.pulsa("aviso-hablar");
    assert_eq!(p.pasos, 2, "y se deshace con otro");
}

/// Los totales están a un gesto de la gráfica, y lo que trae un canal, a uno de su nombre.
#[test]
fn las_cuentas_y_lo_que_trae_un_canal() {
    let mut p = Persona::sin_deslizar("descargas");
    p.pulsa("abrir-totales");
    assert!(matches!(p.s().dialogo, Some(Dialogo::Totales(_))));
    assert_eq!(p.pasos, 1);

    let mut p = Persona::sin_deslizar("canal-abierto");
    p.rt.state.dialogo = None;
    asentar(&mut p.rt);
    p.pulsa_el_de("Ver lo que trae el canal Distribuciones");
    assert!(matches!(&p.s().dialogo, Some(Dialogo::LoDelCanal { id, .. }) if id == "c1"));
    assert_eq!(p.pasos, 1);
}

/// Un canal se para y se cambia desde lo que trae, sin quitarlo ni volver a escribir su dirección.
#[test]
fn un_canal_se_pausa_y_se_cambia_sin_quitarlo() {
    let mut p = Persona::sin_deslizar("canal-abierto");
    p.pulsa("pausar-canal");
    assert!(p.s().preferencias.canales[0].en_pausa);
    p.pulsa("pausar-canal");
    assert!(!p.s().preferencias.canales[0].en_pausa);
    let direccion = "http://127.0.0.1:1/rss?clave=NO-SE-ENSENA";
    let suyo = p.s().preferencias.canales[0].clone();
    let canales = p.s().entorno.canales_para_pruebas();
    canales
        .lock()
        .expect("canales")
        .push((suyo, direccion.to_owned()));
    p.pulsa("cambiar-canal");
    assert!(!textos(&p.rt).iter().any(|t| t.contains("NO-SE-ENSENA")));
    // Sin que conteste, su regla ya se puede cambiar.
    if let Some(Dialogo::Canal {
        contiene, prueba, ..
    }) = &mut p.rt.state.dialogo
    {
        *contiene = rune::TextEdit::new("arm64");
        *prueba = crate::state::PruebaCanal::Fallo("No contesta".into());
    }
    asentar(&mut p.rt);
    p.pulsa("anadir-canal");
    let s = p.s();
    assert!(s.dialogo.is_none());
    assert_eq!(s.preferencias.canales.len(), 1);
    assert_eq!(s.preferencias.canales[0].regla.contiene, "arm64");
    assert!(
        s.preferencias.canales[0].carpeta.is_some(),
        "conserva lo demás"
    );
    assert_eq!(
        canales.lock().expect("canales")[0].0.regla.contiene,
        "arm64"
    );
}

/// Dejar algo para luego cuesta lo mismo que bajarlo ya, y elegir archivos no quita ese botón de su sitio.
#[test]
fn anadir_en_pausa_es_un_gesto() {
    let mut p = Persona::en("anadir-eligiendo");
    let habia = p.s().altas.len();
    p.pulsa("anadir-en-pausa");
    assert_eq!(p.pasos, 1);
    let s = p.s();
    assert!(s.dialogo.is_none(), "se cierra");
    assert_eq!(s.altas.len(), habia + 1);
}

/// Lo que ocupa lo elegido se lee entero en cualquier ancho y con la letra grande.
#[test]
fn al_anadir_el_total_no_se_corta() {
    for ancho in [1512.0, 1120.0, 390.0] {
        for letra in [1.0, 1.6] {
            let mut rt = escena("anadir", ancho);
            rt.set_system_text_scale(letra);
            asentar(&mut rt);
            let total = con_clave(&rt, "lo-que-trae").expect("el total");
            assert!(!total.text_cut, "{ancho}, letra {letra}: {:?}", total.rect);
        }
    }
}

/// El carril vacío de un archivo que no ha empezado se ve: su tinta es la de la barra grande de la ficha.
#[test]
fn el_carril_de_un_archivo_sin_empezar_se_ve() {
    let rt = escena("descarga-archivos", 1120.0);
    let hay = rt.elements();
    let carril = hay
        .iter()
        .find(|e| e.key.as_deref() == Some("track") && e.path.contains("/archivo-"))
        .expect("uno a medias");
    assert!(carril.fill.a > 0.09, "{:?}", carril.fill);
}

/// Cómo se llama lo que trae un torrent espera detrás de «Más opciones», y dónde se guarda, no. Lo que se ha cambiado
/// se ve aunque se recojan.
#[test]
fn al_anadir_el_nombre_espera_en_mas_opciones_y_lo_cambiado_se_ve() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let mut rt = escena("anadir", ancho);
        let hay = |rt: &Runtime<State>, clave: &str| con_clave(rt, clave).is_some();
        assert!(hay(&rt, "elegir-archivos") && hay(&rt, "cambiar-destino"));
        assert!(!hay(&rt, "nombrar") && !hay(&rt, "nombres-de-dentro"));
        rt.click("mas-opciones");
        asentar(&mut rt);
        assert!(hay(&rt, "nombrar") && hay(&rt, "nombres-de-dentro"));
        rt.click("mas-opciones");
        asentar(&mut rt);
        assert!(!hay(&rt, "nombrar"), "{ancho}: sin tocarlo, se recoge");
        // Uno de los dos, y luego el otro.
        rt.update(|s, _| {
            let campo = s.nombrar.as_mut().and_then(|n| n.campo.as_mut());
            campo.expect("la carpeta").texto = rune::TextEdit::new("Otro nombre");
        });
        asentar(&mut rt);
        assert!(hay(&rt, "nombrar") && !hay(&rt, "nombres-de-dentro"));
        rt.update(|s, _| {
            let campo = s.nombrar.as_mut().and_then(|n| n.campo.as_mut());
            campo.expect("la carpeta").texto = rune::TextEdit::new("");
            crate::nombrar::alternar_dentro(s);
            let dentro = crate::nombrar::dentro(s).expect("abierto");
            dentro.filas[0].campo = rune::TextEdit::new("Otro");
        });
        asentar(&mut rt);
        assert!(!hay(&rt, "nombrar") && hay(&rt, "los-de-dentro"));
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
    }
}

/// Una carpeta se quita entera con su casilla y se recoge al pulsar su nombre; con el torrent leído ya no se pide un enlace.
#[test]
fn al_anadir_un_torrent_sus_carpetas_se_marcan_enteras() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("anadir-siete", ancho);
        assert!(
            !textos(&rt).iter().any(|t| t.contains("Pega un enlace")),
            "{ancho}"
        );
        let hay = |rt: &Runtime<State>, clave: &str| con_clave(rt, clave).is_some();
        assert!(
            hay(&rt, "carpeta-Extras") && hay(&rt, "archivo-3"),
            "{ancho}"
        );
        assert!(
            textos(&rt)
                .iter()
                .any(|t| t.replace('\u{a0}', " ") == "508 MB"),
            "su total: {:?}",
            textos(&rt)
        );
        let quiere = |rt: &Runtime<State>, i| {
            let n = rt.state.nombrar.as_ref().expect("mirado");
            crate::nombrar::se_quiere(n, i)
        };
        let [x, y, _, h] = con_clave(&rt, "carpeta-Extras").expect("está").rect;
        super::pulsar_en(&mut rt, x + 10.0, y + h / 2.0);
        asentar(&mut rt);
        assert!(
            !quiere(&rt, 3) && !quiere(&rt, 4) && quiere(&rt, 0),
            "{ancho}"
        );
        super::pulsar_en(&mut rt, x + 60.0, y + h / 2.0);
        asentar(&mut rt);
        assert!(!hay(&rt, "archivo-3") && hay(&rt, "archivo-5"), "{ancho}");
        assert_eq!(fuera_de_su_panel(&rt, ancho), Vec::<String>::new());
    }
}

/// Reconocido el enlace, ocupa una línea. Al pulsar en él se ve entero, y al pegar otro vuelve a una.
#[test]
fn el_enlace_reconocido_ocupa_una_linea_y_se_ve_entero_al_pulsarlo() {
    for ancho in [1512.0, 1120.0, 390.0] {
        let mut rt = escena("anadir", ancho);
        let alto = |rt: &Runtime<State>| {
            let hay = rt.elements();
            let suyo = hay.iter().find(|e| e.key.as_deref() == Some("enlace"));
            suyo.expect("campo").rect[3]
        };
        let uno = alto(&rt);
        // Seguido, aunque lleve una interrogación, y con puntos suspensivos si no cabe.
        let dicho = con_clave(&rt, "enlace-resumido").expect("en una línea");
        assert!(
            dicho.text.is_some_and(|t| t.starts_with("magnet:?xt=urn")),
            "{ancho}"
        );
        assert!(dicho.rect[2] > 200.0, "{ancho}: {:?}", dicho.rect);
        rt.click("enlace");
        asentar(&mut rt);
        let entero = alto(&rt);
        assert!(
            con_clave(&rt, "enlace-resumido").is_none(),
            "{ancho}: se ve el campo"
        );
        assert!(entero > uno * 1.5, "{ancho}: {uno} y {entero}");
        rt.update(|s, _| {
            if let Some(Dialogo::Anadir { texto, .. }) = &mut s.dialogo {
                let (largo, huella) = ("a".repeat(200), "b".repeat(32));
                let otro = format!("ed2k://|file|{largo}.avi|7|{huella}|/");
                *texto = rune::TextEdit::new(otro);
            }
            s.largo_enlace = 0;
            crate::paginas::al_escribir(s);
        });
        asentar(&mut rt);
        assert!(
            (alto(&rt) - uno).abs() < 1.0,
            "{ancho}: {uno} y {}",
            alto(&rt)
        );
    }
}

/// Al añadir se ve la ruta entera donde se guarda, y se quitan o se ponen todos los archivos de una vez. Con dos no hay
/// nada que filtrar, y sin ninguno no se puede descargar.
#[test]
fn al_anadir_se_ve_donde_va_y_se_eligen_todos_o_ninguno() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("anadir-eligiendo", ancho);
        let lee = |rt: &Runtime<State>, t: &str| textos(rt).iter().any(|dicho| dicho == t);
        assert!(
            lee(&rt, "/Volumes/Cine/Animación"),
            "{ancho}: {:?}",
            textos(&rt)
        );
        assert!(con_clave(&rt, "filtro-del-torrent").is_none(), "{ancho}");
        assert!(
            lee(&rt, "Ocultar la lista") && !lee(&rt, "Listo"),
            "{ancho}"
        );
        // Los dos a la vez y en el mismo renglón: el que no cambiaría nada, apagado.
        let caja = |rt: &Runtime<State>, k: &str| con_clave(rt, k).expect("botón").rect;
        let (todos, ninguno) = (caja(&rt, "elegir-todos"), caja(&rt, "elegir-ninguno"));
        assert!(todos[0] < ninguno[0] && (todos[1] - ninguno[1]).abs() < 1.0);
        let apagado = |rt: &Runtime<State>, k: &str| con_clave(rt, k).expect("botón").disabled;
        assert!(apagado(&rt, "elegir-todos") && !apagado(&rt, "elegir-ninguno"));
        let total = textos(&rt).iter().any(|t| t == "2 archivos · 734 MB");
        assert!(total, "{:?}", textos(&rt));
        rt.click("elegir-ninguno");
        asentar(&mut rt);
        assert!(lee(&rt, "Ninguno de 2 archivos"), "{:?}", textos(&rt));
        let habia = rt.state.altas.len();
        for boton in ["anadir", "anadir-en-pausa"] {
            if con_clave(&rt, boton).is_some() {
                rt.click(boton);
                asentar(&mut rt);
            }
        }
        rt.update(|s, _| crate::runtime::anadir(s));
        assert!(rt.state.dialogo.is_some(), "sin ninguno no se añade");
        assert_eq!(rt.state.altas.len(), habia);
        // De ninguno a uno solo.
        rt.update(|s, _| {
            let n = s.nombrar.as_ref().expect("el torrent");
            let primero = crate::nombrar::que_coinciden(n)[0];
            crate::nombrar::elegir(s, &[primero], true);
        });
        asentar(&mut rt);
        assert!(!apagado(&rt, "elegir-todos") && !apagado(&rt, "elegir-ninguno"));
        assert!(
            textos(&rt)
                .iter()
                .any(|t| t.starts_with("1 de 2 archivos · ")),
            "el total, al día: {:?}",
            textos(&rt)
        );
        let n = rt.state.nombrar.as_ref().expect("el torrent");
        let elegidos = n
            .torrent
            .as_ref()
            .and_then(|t| t.elegidos().map(<[usize]>::len));
        assert_eq!((elegidos, n.ninguno), (Some(1), false));
        rt.click("anadir");
        asentar(&mut rt);
        assert!(rt.state.dialogo.is_none(), "{ancho}: se añade");
    }
}

/// Con ocho archivos o menos se eligen sin un paso más; con nueve la lista espera. El botón de descargar no se va de la
/// ventana, y el teclado empieza en el mismo sitio.
#[test]
fn al_anadir_pocos_archivos_salen_a_la_vista() {
    for ancho in [1120.0, 390.0] {
        let foco = |nombre: &str| {
            let hay = escena(nombre, ancho).elements();
            hay.into_iter().find(|e| e.focused).map(|e| e.path)
        };
        assert_eq!(foco("anadir-siete"), foco("anadir-nueve"), "a {ancho}");
        for (cuantos, a_la_vista) in [(1, false), (2, true), (8, true), (9, false)] {
            let mut rt = escena("anadir", ancho);
            let nombres: Vec<String> = (1..=cuantos).map(|n| format!("Parte {n}.mkv")).collect();
            rt.update(move |s, _| {
                let archivos: Vec<(&str, u64)> =
                    nombres.iter().map(|n| (n.as_str(), 210_000_000)).collect();
                crate::escenas::anadir_con(s, "Caminandes", &archivos);
            });
            asentar(&mut rt);
            let caso = format!("{cuantos} archivos a {ancho}");
            let lista = |rt: &Runtime<State>| con_clave(rt, "archivos-del-torrent").is_some();
            assert_eq!(lista(&rt), a_la_vista, "{caso}");
            let boton = con_clave(&rt, "anadir").expect("el botón se ve").rect;
            assert!(boton[1] + boton[3] <= super::ALTO, "{caso}: {boton:?}");
            if cuantos > 1 {
                rt.click("elegir-archivos");
                asentar(&mut rt);
                assert_eq!(lista(&rt), !a_la_vista, "{caso}: se recoge o se abre");
            }
        }
    }
}

/// Con el candado echado, en Descargas no se lee cómo se llama lo de adultos ni aunque estuviera abierto, y se dice
/// que hay algo más.
#[test]
fn lo_de_adultos_tapado_no_se_lee_en_descargas() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("descargas", ancho);
        let suya = rt.state.filas()[0].clone();
        let (id, titulo) = (suya.id.clone(), suya.titulo());
        crate::continuar::marcar_adulta(&mut rt.state, &id);
        asentar(&mut rt);
        assert!(
            rt.a11y_json().contains(&titulo),
            "sin candado, como siempre"
        );
        rt.state.preferencias.con_candado = true;
        rt.state.descarga_abierta = Some(id);
        asentar(&mut rt);
        assert!(!rt.a11y_json().contains(&titulo));
        let textos: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(textos.iter().any(|t| t.contains("guardado con Touch ID")));
        rt.click("ver-lo-tapado");
    }
}

/// Con el candado puesto no se lee ninguna reciente ni nada de la sección, y se abre desde cualquiera de las dos.
#[test]
fn tapado_no_se_lee_nada() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("con-candado", ancho);
        let se_lee = |rt: &Runtime<State>| {
            let textos: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
            assert!(
                !textos.iter().any(|t| t.contains("Metropolis")),
                "{textos:?}"
            );
            textos.iter().any(|t| t.contains("guardado con Touch ID"))
        };
        assert!(se_lee(&rt) && rt.state.biblioteca.entradas.is_empty());
        rt.state.candado.portero = std::sync::Arc::new(|_, contesta| {
            contesta(crate::candado::Dice::No);
        });
        rt.click("abrir-candado");
        asentar(&mut rt);
        assert!(se_lee(&rt), "sin acertar sigue tapado");
    }
}
