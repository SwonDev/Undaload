//! Lo que arranca con la app y qué recorrido se queda corto si se desenchufa. La lista sale de quitar las llamadas
//! de una en una y ver cuál falla. Una nueva en `setup` no entra sin decir cuál es el suyo o por qué no lo tiene.

/// El recorrido que no llega sin esa llamada, o por qué no lo nota ninguno.
#[derive(Clone, Copy, Debug)]
enum Lo {
    Nota(&'static str),
    Nadie(&'static str),
}
use Lo::{Nadie, Nota};

/// Cada llamada de `setup`, por cómo empieza.
const SETUP: [(&str, Lo); 64] = [
    (
        "crate::webs::olvidar_las_de_antes(",
        Nadie(
            "solo se nota si la app se cerró en los segundos en que una web quitada se puede reponer",
        ),
    ),
    (
        "crate::agente::mcp::olvidar_los_de_antes(",
        Nadie(
            "solo se nota si la app se cerró sin acabar de borrar una clave, y lo miran las pruebas del asistente",
        ),
    ),
    (
        "crate::puerta::al_dia(",
        Nadie("abre la puerta de la Terminal, que viene apagada: está en las pruebas de `puerta`"),
    ),
    ("conectar(", Nota("lo_elegido_manda_al_abrir")),
    (
        "s.biblioteca.miniaturas.lanzador",
        Nota("lo_elegido_manda_al_abrir"),
    ),
    (
        "aplicar_a_videos(",
        Nadie("solo se nota al bajar un vídeo, y aquí no está yt-dlp"),
    ),
    (
        "s.entorno.leer_llavero(",
        Nota("un_canal_baja_solo_aunque_no_quepa_a_la_primera"),
    ),
    (
        "s.entorno.runtime.spawn_blocking(move || motores.restaurar_claves_mega())",
        Nadie("solo se nota con una descarga de MEGA a medias, y ningún recorrido sale a su web"),
    ),
    (
        "s.entorno.motores.renovar_bloqueo_desde(",
        Nota("lo_elegido_manda_al_abrir"),
    ),
    (
        "encender_privada(",
        Nota("la_busqueda_privada_sigue_puesta"),
    ),
    ("aplicar_limites(", Nota("lo_elegido_manda_al_abrir")),
    (
        "s.sin_listar =",
        Nadie(
            "dura hasta el primer listado: está en `hasta_haber_mirado_no_se_dice_que_no_hay_nada`",
        ),
    ),
    (
        "s.entorno.motores.a_la_vez(",
        Nota("bajar_a_sus_horas_y_por_su_orden"),
    ),
    (
        "coger_el_mac(",
        Nadie("un recorrido no duerme el Mac, ni lee su portapapeles, ni pide la huella"),
    ),
    (
        "crate::a_fondo::empezar(",
        Nota("lo_elegido_manda_al_abrir"),
    ),
    (
        "crate::sistema::mirar_permiso(",
        Nadie("los avisos los recoge la prueba, no macOS"),
    ),
    (
        "crate::sistema::mirar_inicio_de_sesion(",
        Nadie("solo la app instalada puede abrirse al iniciar sesión"),
    ),
    (
        "crate::obra::preparar_reglas(",
        Nadie("sin ella todo se lee igual, y la primera lista tarda más en pintarse"),
    ),
    (
        "crate::vista::ajustes::partes::leer(",
        Nadie(
            "sin ella Ajustes se ve igual: lo que mide cada apartado se calcula y se corrige al montarlo",
        ),
    ),
    (
        "crate::la_vpn::empezar(",
        Nadie(
            "sigue a la VPN elegida, y desde la caja no se mira ninguna: está en las pruebas de `la_vpn`",
        ),
    ),
    (
        "crate::red::mirar_el_mac(",
        Nadie("lee en la tabla de rutas por dónde sale el Mac: está en las pruebas de `red`"),
    ),
    (
        "crate::red::empezar(",
        Nadie("apunta en qué red está el Mac, y desde la caja no se cambia de red"),
    ),
    ("mirar_equipo(", Nota("lo_de_otros_dias_se_lee_al_abrir")),
    (
        "s.avisos.vistos =",
        Nota("lo_de_otros_dias_se_lee_al_abrir"),
    ),
    (
        "crate::sin_ver::empezar(",
        Nota("de_un_enlace_a_la_biblioteca"),
    ),
    (
        "crate::compras::empezar(",
        Nota("entrar_guardar_ponerlo_al_dia_y_salir"),
    ),
    (
        "crate::chequeo::empezar(",
        Nota("lo_de_otros_dias_se_lee_al_abrir"),
    ),
    (
        "crate::momentos::empezar(",
        Nadie("sin ella se celebra otra vez lo ya vivido: está en las pruebas de `momentos`"),
    ),
    (
        "crate::vista::undine::costumbres::empezar(",
        Nadie(
            "sin ella Undine no sabe cómo se cerró ni qué ha dicho ya: está en las pruebas de `costumbres`",
        ),
    ),
    (
        "crate::herencia::medir(",
        Nadie("mide los datos de la app de antes, y aquí no hubo ninguna"),
    ),
    (
        "crate::continuar::empezar(",
        Nota("lo_de_otros_dias_se_lee_al_abrir"),
    ),
    ("crate::fuera::empezar(", Nota("lo_elegido_manda_al_abrir")),
    (
        "crate::llegar::empezar(",
        Nota("analizar_una_carpeta_no_toca_nada_hasta_que_se_dice"),
    ),
    (
        "crate::biblioteca::obrero::empezar(",
        Nota("anadir_una_carpeta"),
    ),
    (
        "crate::reproduccion::leer_como_se_ven(",
        Nota("lo_de_otros_dias_se_lee_al_abrir"),
    ),
    (
        "seguir_las_mudanzas(",
        Nota("lo_que_se_lleva_a_otro_disco_se_sigue_viendo_oyendo_y_compartiendo"),
    ),
    (
        "crate::reproduccion::detras::empezar(",
        Nota("lo_de_otros_dias_se_lee_al_abrir"),
    ),
    (
        "crate::musica::empezar(",
        Nota("lo_de_otros_dias_se_lee_al_abrir"),
    ),
    (
        "crate::musica::podcast::empezar(",
        Nadie(
            "lee los pódcast y las emisoras que se siguen: está en las pruebas de `musica::podcast`",
        ),
    ),
    (
        "crate::de_otras::empezar(",
        Nadie(
            "solo mira la carpeta personal de verdad, y en un recorrido no se toca: está en las pruebas de `de_otras`",
        ),
    ),
    (
        "crate::copia::empezar(",
        Nadie(
            "dice si la copia del otro Mac se quedó a medio traer: está en las pruebas de `copia`",
        ),
    ),
    (
        "crate::conversaciones::empezar(",
        Nota("al_reabrir_sigue_todo"),
    ),
    ("s.instaladas =", Nota("lo_de_otros_dias_se_lee_al_abrir")),
    (
        "crate::jugar::mirar_listos(",
        Nota("lo_de_otros_dias_se_lee_al_abrir"),
    ),
    ("s.por_instalar =", Nota("lo_de_otros_dias_se_lee_al_abrir")),
    ("vigilar(", Nota("de_un_enlace_a_la_biblioteca")),
    ("seguidos::abrir(", Nota("lo_elegido_manda_al_abrir")),
    (
        "crate::novedades::empezar(",
        Nota("un_canal_baja_solo_aunque_no_quepa_a_la_primera"),
    ),
    (
        "crate::mejoras::al_dia(",
        Nadie("se repite en cuanto se sabe el sitio libre del disco"),
    ),
    (
        "vigilar_series(",
        Nadie("de serie no hay quien las publique, y con una web añadida lo mira cobertura"),
    ),
    (
        "vigilar_descargas(",
        Nota("lo_que_cae_en_la_carpeta_vigilada"),
    ),
    (
        "crate::altas::reanudar(",
        Nota("lo_que_estaba_entrando_se_vuelve_a_pedir"),
    ),
    (
        "crate::carpetas::empezar(",
        Nota("compartir_con_alguien_y_retirarlo"),
    ),
    (
        "crate::casa::empezar(",
        Nota("recibir_de_otro_aparato_de_casa"),
    ),
    (
        "crate::navegador::puente::contar_lo_del_router(",
        Nadie(
            "dice lo que se quedó a medias en el router: está en las pruebas de `navegador::puente`",
        ),
    ),
    (
        "crate::explorar::bajar::reanudar(",
        Nota("lo_elegido_manda_al_abrir"),
    ),
    (
        "crate::al_dia::preparar_lo_suyo(",
        Nadie(
            "un recorrido no baja ni instala los programas que usa la app, ni sale a las webs de los índices",
        ),
    ),
    (
        "crate::al_dia::empezar(",
        Nadie("cambia la app instalada por la versión nueva, y aquí no hay ninguna instalada"),
    ),
    (
        "crate::quitadas::al_abrir(",
        Nadie(
            "borra del Llavero lo quitado si la app murió antes: está en las pruebas de `quitadas`",
        ),
    ),
    (
        "crate::servidores::empezar(",
        Nadie("habla con los servidores de casa que haya puesto la persona, y aquí no hay ninguno"),
    ),
    (
        "programas::visto::empezar(",
        Nadie("mira qué apps hay puestas en el Mac: está en las pruebas de `programas`"),
    ),
    ("s.ventana =", Nota("lo_de_otros_dias_se_lee_al_abrir")),
    (
        "crate::disposicion::restaurar(",
        Nota("al_reabrir_sigue_todo"),
    ),
    (
        "s.entorno.runtime.spawn_blocking(undaload_engines::para_tele::limpiar_restos",
        Nota("lo_elegido_manda_al_abrir"),
    ),
];

/// Lo que se pone en marcha al abrir, cada orden en una línea: lo de `setup`, cada cosa de `PUESTA` y lo primero de ellas,
/// que está en su función.
fn ordenes() -> Vec<String> {
    let fuente = include_str!("../runtime.rs");
    let entre = |desde: &str, hasta: &str| {
        let (_, sigue) = fuente.split_once(desde).expect(desde);
        sigue.split_once(hasta).expect(hasta).0
    };
    let puesta = entre("pub(crate) static PUESTA: &[Puesta] = &[\n", "\n];\n");
    let puesta: Vec<String> = puesta.split("\n    (\"").map(de_una).collect();
    [
        entre(
            "pub fn setup(s: &mut State, despertador: Waker) {\n",
            "\n}\n",
        ),
        entre("fn poner_las_salidas(s: &mut State) {\n", "\n}\n"),
        &puesta.join("\n"),
    ]
    .into_iter()
    .flat_map(en_ordenes)
    // La que recorre `PUESTA`, y la que ya está abierta en órdenes.
    .filter(|o| o != "hacer(s);" && o != "poner_las_salidas(s);")
    .collect()
}

/// Las órdenes de una de `PUESTA`, que viene como `nombre", |s| { … }),`, `nombre", |s| orden),` o `nombre", función),`.
fn de_una(cual: &str) -> String {
    let (_, hace) = cual.split_once("\",").expect("con su nombre");
    let hace = hace.trim().trim_end_matches(',');
    let hace = hace.strip_suffix(')').expect("entre paréntesis");
    match hace.strip_prefix("|s|") {
        Some(hace) => format!("{};", hace.trim()),
        None => format!("{hace}(s);"),
    }
}

fn en_ordenes(cuerpo: &str) -> Vec<String> {
    let limpio: Vec<&str> = cuerpo
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .collect();
    limpio
        .join(" ")
        .split_inclusive(['{', '}', ';'])
        .map(|o| o.split_whitespace().collect::<Vec<_>>().join(" "))
        .map(|o| o.replace(" .", "."))
        .filter(|o| o.ends_with(';') && !o.starts_with("let ") && o != "return;" && o != ";")
        .collect()
}

#[test]
fn cada_llamada_de_setup_dice_que_recorrido_la_nota() {
    let hay = ordenes();
    assert!(hay.len() > 30, "no se lee bien `setup`: {hay:#?}");
    let sin_decir: Vec<_> = hay
        .iter()
        .filter(|o| !SETUP.iter().any(|(s, _)| o.starts_with(s)))
        .collect();
    assert!(
        sin_decir.is_empty(),
        "sin decir quién las nota: {sin_decir:#?}"
    );
    let recorridos = [
        include_str!("abrir_y_cerrar.rs"),
        include_str!("asistente.rs"),
        include_str!("avisos.rs"),
        include_str!("biblioteca.rs"),
        include_str!("casa.rs"),
        include_str!("compartir.rs"),
        include_str!("del_mac.rs"),
        include_str!("despedida.rs"),
        include_str!("compras.rs"),
        include_str!("llegar.rs"),
        include_str!("seguir.rs"),
        include_str!("sitio.rs"),
        include_str!("soltar.rs"),
        include_str!("turnos.rs"),
    ]
    .concat();
    for (orden, lo) in SETUP {
        assert!(
            hay.iter().any(|o| o.starts_with(orden)),
            "ya no está: {orden}"
        );
        match lo {
            Nota(cual) => assert!(recorridos.contains(&format!("\n    {cual},")), "{cual}"),
            Nadie(por) => assert!(por.len() > 10, "{orden}: hace falta la razón"),
        }
    }
}
