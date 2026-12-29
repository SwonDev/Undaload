//! Escenas: cada estado que importa, con datos fijos, para capturas y pruebas. Ninguna toca disco,
//! motores ni red.

mod agente;
mod aspecto;
mod barra;
mod cine;
mod fuentes_nuevas;
mod mas_webs;
mod musica;
mod piezas;
mod por_dentro;
mod programas;
mod quinta;
mod recordar;
mod recuerdos;
mod tengo;
mod vistazo;
#[cfg(test)]
pub(crate) use recordar::bajada as transferencia_de;

use std::time::{Duration, SystemTime};
use undaload_brain::acciones::{Accion, EnDescarga, Faena};
use undaload_brain::assistant::MachineFacts;
use undaload_brain::significado::EstadoSignificado;
use undaload_engines::componentes::{Componente, EstadoComponente};

use undaload_engines::detalle::{
    Archivo as ArchivoDescarga, Detalle, EstadoRastreador, FalloRastreador, Par, Rastreador,
};
use undaload_engines::emule::{Cual, Perfil};
use undaload_engines::estadisticas::{Punto, Totales};
use undaload_engines::importar::{Candidato, Descartado, Examen, Programa};
use undaload_engines::instalar::{Firma, Preparada};
use undaload_engines::manager::{
    Causa, DeEmule, EstadoBloqueo, Importacion, Mudanza, Reserva, TorrentMirado,
};
use undaload_engines::store::{AjustesTorrent, Descarga, ReglaCompartir};
use undaload_engines::tele::{
    Clase as ClaseDeTele, Estado, Fase as FaseDeTele, Hallazgo, Tele, Traba,
};
use undaload_engines::verificacion::Resumen;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_reproductor::{Pista, Tipo};
use undaload_sources::abierto::{Adjunto, Proyecto, Version};
use undaload_sources::hash::InfoHash;
use undaload_sources::hit::SearchHit;
use undaload_sources::red_privada::Via;
use undaload_sources::{Category, SourceKind};

mod biblioteca;
#[cfg(test)]
pub(crate) use biblioteca::poner as poner_en_la_biblioteca;
mod carpetas;
pub(crate) mod casa;
mod compras;
mod comprimidos;
mod consejo;
mod encontrar;
mod entera;
mod explorar;
mod extensiones;
mod fondo;
mod gente;
mod juegos;
mod lectura;
mod llegar;
mod material;
mod menus;
mod obras;
mod pasos;
mod por_tor;
mod ritmo;
mod suyas;

use crate::avisos::Atasco;
use crate::canales::{Canal, Regla};
use crate::consultor::{self, FUENTES, Filtros};
use crate::encargo::Marcha;
use crate::la_vpn::SeVe;
use crate::manejo::{Guiado, Siguiendo};
use crate::modelo::Modelo;
use crate::nombrar::Nombrar;
use crate::preferencias::Indexador;
use crate::programas::{Instalacion, Origen};
use crate::relevo::Paso;
use crate::reproduccion::{
    Aparato, Buscando, Clase, Corte, EnTele, Fase, FaseTele, Lista, Salida, Siguiente, Viendo,
    apuntar_a, sacar_de_muestra,
};
use crate::state::{
    Alta, Archivo, Busqueda, DeOtros, Dialogo, EnLista, EnOtros, EstadoPropuesta, Grupo, Luego,
    Mensaje, Pantalla, Plegado, Propuesta, PruebaCanal, Puertos, Reparto, Respuesta, Resultado,
    Rol, SinPreguntar, State, Tono, Traida, Verificacion,
};
use crate::visor::muestras;
use crate::vista::undine::Gesto;

const GIB: u64 = 1_073_741_824;

/// Nombre de una escena y cómo deja el estado.
pub type Escena = (&'static str, fn(&mut State));

/// Todas las escenas, por nombre.
pub const ESCENAS: &[Escena] = &[
    ("menu-bajando", menus::descarga_bajando),
    ("menu-terminada", menus::descarga_terminada),
    ("menu-sin-analizar", menus::descarga_sin_analizar),
    ("menu-varias", menus::varias),
    ("menu-biblioteca", menus::biblioteca),
    ("menu-libro-con-kindle", menus::libro_con_un_kindle),
    ("menu-en-el-borde", menus::biblioteca_en_el_borde),
    ("menu-musica", menus::musica),
    ("menu-video", menus::video),
    ("menu-imagen", menus::imagen),
    ("menu-orden-descargas", menus::orden_de_descargas),
    ("menu-pdf", menus::pdf),
    ("menu-resultado", menus::resultado),
    ("menu-seguido", menus::seguido),
    ("menu-carpeta", menus::carpeta),
    ("menu-fondo-descargas", menus::fondo_de_descargas),
    ("menu-fondo-biblioteca", menus::fondo_de_biblioteca),
    ("menu-fondo-buscar", menus::fondo_de_buscar),
    ("menu-marca", menus::marca),
    ("menu-disco", menus::disco),
    ("menu-conexion", menus::conexion),
    ("menu-aviso", menus::aviso),
    ("abrir-con", llegar::abrir_con),
    ("paleta-encuentra", llegar::paleta_encuentra),
    ("paleta-espacio", llegar::paleta_espacio),
    ("paleta-sola", llegar::paleta_sola),
    ("desde-fuera", llegar::desde_fuera),
    ("desde-fuera-elegida", llegar::desde_fuera_elegida),
    ("ayuda-grabando", llegar::ayuda_grabando),
    ("analizar", llegar::analizar),
    ("analizar-marcha", llegar::analizar_marcha),
    ("analizar-informe", llegar::analizar_informe),
    ("analizar-limpio", llegar::analizar_limpio),
    ("quitar-apps", llegar::quitar_apps),
    ("quitar-app", llegar::quitar_app),
    ("quitar-app-hecha", llegar::quitar_app_hecha),
    ("quitar-app-abierta", llegar::quitar_app_abierta),
    ("restos-de-apps", llegar::restos_de_apps),
    ("restos-ninguno", llegar::restos_ninguno),
    ("arranca-solo", llegar::arranca_solo),
    ("arranca-mirando", llegar::arranca_mirando),
    ("ajustes-seguridad", llegar::ajustes_seguridad),
    ("soltada-una-app", llegar::soltada_una_app),
    ("ayuda-choca", llegar::ayuda_choca),
    ("abrir-con-mirando", llegar::abrir_con_mirando),
    ("abrir-con-ofrecido", llegar::abrir_con_ofrecido),
    ("inicio", equipo),
    ("reyes", |s| {
        equipo(s);
        s.celebra.hoy = Some((2027, 1, 5));
        s.celebra.hora = Some(20);
        s.celebra.pais = Some("ES".to_owned());
    }),
    ("reyes-el-6", |s| {
        equipo(s);
        s.celebra.hoy = Some((2027, 1, 6));
        s.celebra.hora = Some(9);
        s.celebra.pais = Some("MX".to_owned());
    }),
    ("navidad", |s| dia_grande(s, "GB", (2027, 12, 25), 9)),
    ("ano-nuevo-lunar", |s| dia_grande(s, "CN", (2027, 2, 6), 9)),
    ("san-juan", |s| dia_grande(s, "ES", (2027, 6, 23), 21)),
    ("cumple", |s| {
        dia_grande(s, "ES", (2027, 3, 14), 9);
        "03-14".clone_into(&mut s.preferencias.cumple);
    }),
    ("encuentro", |s| {
        equipo(s);
        crate::vista::undine::gesto::queda_pendiente(s);
    }),
    ("ano-nuevo", |s| {
        equipo(s);
        s.celebra.hoy = Some((2027, 1, 1));
    }),
    ("buscando", buscando),
    ("resultados", resultados),
    ("sin-nadie", sin_nadie),
    ("resultados-en-espanol", resultados_en_espanol),
    ("resultados-una-fuente", resultados_una_fuente),
    ("resultados-adultos-aparte", resultados_adultos_aparte),
    ("resultados-solo-de-adultos", resultados_solo_de_adultos),
    ("resultados-con-adultos", resultados_con_adultos),
    ("t198-fuentes", fuentes_t198),
    ("t198-libros", busqueda_libros_t198),
    ("t198-material", busqueda_material_t198),
    ("resultados-nombres", resultados_nombres),
    ("resultados-dudosos", resultados_dudosos),
    (
        "resultados-dudosos-a-la-vista",
        resultados_dudosos_a_la_vista,
    ),
    ("resultados-por-fuente", resultados_por_fuente),
    ("resultados-filtrados", resultados_filtrados),
    ("resultados-marcados", resultados_marcados),
    ("filtrar-por-fuente", filtrar_por_fuente),
    ("filtrar-por-calidad", filtrar_por_calidad),
    ("filtrar-por-tamano", filtrar_por_tamano),
    ("filtrar-por-todo", filtrar_por_todo),
    ("filtros-sin-nada", filtros_sin_nada),
    ("resultados-por-fuente-entera", resultados_por_fuente_entera),
    ("resultados-sueltos", resultados_sueltos),
    ("resultados-nada-claro", resultados_nada_claro),
    ("resultados-errata", resultados_errata),
    ("resultados-fotos", resultados_fotos),
    ("resultados-programa", programas::lista),
    ("resultados-programa-copias", programas::abierta),
    ("resultados-programa-ficha", programas::ficha),
    ("resultados-programa-de-intel", programas::ficha_de_intel),
    ("resultados-recomendada", programas::pelicula_recomendada),
    (
        "resultados-programa-de-windows",
        programas::ficha_de_windows,
    ),
    (
        "resultados-programa-solo-windows",
        programas::solo_de_windows,
    ),
    (
        "resultados-programa-solo-windows-ficha",
        programas::solo_de_windows_abierta,
    ),
    ("resultados-programa-por-obra", programas::por_obra),
    ("detalle-versiones", detalle_versiones),
    ("condiciones", condiciones),
    ("detalle", detalle),
    ("detalle-pais", detalle_pais),
    ("resultados-serie", resultados_serie),
    ("programas-ajenos", programas_ajenos),
    ("detalle-serie", detalle_serie),
    ("detalle-serie-seguida", detalle_serie_seguida),
    ("resultados-musica", resultados_musica),
    ("detalle-musica-archive", detalle_musica_archive),
    ("no-cabe", no_cabe),
    ("novedades", novedades),
    ("seguir", seguir_a_alguien),
    ("seguir-mirando", seguir_mirando),
    ("seguir-elegir", seguir_elegir),
    ("seguir-elegir-chat", seguir_elegir_chat),
    ("seguir-fallo", seguir_fallo),
    ("seguidos", seguidos),
    ("seguidos-ajustes", seguidos_ajustes),
    ("detalle-musica", detalle_musica),
    ("sin-resultados", sin_resultados),
    ("que-sera-mirando", |s| {
        que_sera(s, crate::que_titulo::QueSera::Mirando, false)
    }),
    ("que-sera", |s| {
        let sera = crate::que_titulo::de_muestra(&[("Metrópolis", Some(1927))]);
        que_sera(s, sera, false);
    }),
    ("que-sera-dos", |s| {
        let suyos = [
            ("El gabinete del doctor Caligari", Some(1920)),
            ("Nosferatu, una sinfonía del horror", Some(1922)),
        ];
        que_sera(s, crate::que_titulo::de_muestra(&suyos), true);
    }),
    ("que-sera-no-se-sabe", |s| {
        que_sera(s, crate::que_titulo::QueSera::NoSeSabe, true)
    }),
    ("sin-resultados-categoria", sin_resultados_en_su_categoria),
    ("sin-resultados-frase", |s| {
        con_busqueda(
            s,
            "quiero ver el faro del norte",
            vec![],
            Respuesta::Lista(0),
        );
    }),
    ("sin-resultados-de-mas", |s| {
        con_busqueda(
            s,
            "el faro del norte temporada 3",
            vec![],
            Respuesta::Lista(0),
        );
    }),
    ("sin-resultados-hola", |s| {
        con_busqueda(s, "hola", vec![], Respuesta::Lista(0));
    }),
    ("ed2k-pendiente", ed2k_pendiente),
    ("por-tamano", por_tamano),
    ("sin-conexion", sin_conexion),
    ("conexion-explicada", conexion_explicada),
    ("conexion-por-partes", conexion_por_partes),
    ("conexion-sin-comprobar", conexion_sin_comprobar),
    ("conexion-puerto-de-otro", conexion_puerto_de_otro),
    ("extremo", extremo),
    ("asistente-vacio", asistente_vacio),
    ("undine-quieta", |s| con_undine(s, Gesto::Quieta)),
    ("undine-escucha", |s| con_undine(s, Gesto::Escucha)),
    ("undine-piensa", |s| con_undine(s, Gesto::Piensa)),
    ("undine-trabaja", |s| con_undine(s, Gesto::Trabaja)),
    ("undine-consigue", |s| con_undine(s, Gesto::Consigue)),
    ("undine-no-puede", |s| con_undine(s, Gesto::NoPuede)),
    ("undine-pregunta", |s| con_undine(s, Gesto::Pregunta)),
    ("undine-duerme", |s| con_undine(s, Gesto::Duerme)),
    ("undine-miedo", |s| con_humor(s, "una de miedo")),
    ("undine-risa", |s| con_humor(s, "una comedia")),
    ("undine-lista", |s| con_humor(s, "un programa")),
    ("undine-amor", |s| con_humor(s, "una de amor")),
    ("undine-pirata", |s| con_humor(s, "una de piratas")),
    ("undine-heroina", |s| con_humor(s, "una de superhéroes")),
    ("undine-anime", |s| con_humor(s, "una serie de anime")),
    ("undine-robot", |s| con_humor(s, "un modelo de ia")),
    ("undine-gatos", |s| con_humor(s, "vídeos de gatitos")),
    ("undine-verano", |s| con_humor(s, "algo para la playa")),
    ("undine-lluvia", |s| con_humor(s, "sonidos de lluvia")),
    ("undine-fiesta", |s| con_humor(s, "música de cumpleaños")),
    ("undine-rock", |s| con_humor(s, "rock en directo")),
    ("undine-saludo", |s| con_humor(s, "hola")),
    ("undine-guardia", |s| con_humor(s, "un antivirus")),
    ("undine-calma", |s| con_humor(s, "música para meditar")),
    ("undine-abrigo", |s| con_traje(s, "abrigo")),
    ("undine-escafandra", |s| con_traje(s, "escafandra")),
    ("undine-detective", |s| con_traje(s, "detective")),
    ("undine-al-lado-abrigo", |s| {
        asistente(s);
        s.undine.fijar_traje("abrigo");
    }),
    ("ajustes-undine", |s| {
        s.pantalla = Pantalla::Ajustes;
        s.selectores.filtro = rune::TextEdit::new("undine");
    }),
    ("undine-ordenador", |s| {
        asistente_vacio(s);
        s.undine.fijar_faena(0);
    }),
    ("undine-al-lado", |s| {
        asistente(s);
        s.undine.fijar_humor("una de miedo");
    }),
    ("undine-contesta", |s| {
        en_mitad_de_la_charla(
            s,
            "¿Me la pones?",
            "¡Claro! La que tienes está restaurada y con subtítulos. ¿La pongo ya, o la dejas para esta noche?",
        );
    }),
    ("undine-contesta-largo", |s| {
        en_mitad_de_la_charla(s, "¿De qué va?", &"Una ciudad de rascacielos vive del trabajo de quienes no la ven nunca. El hijo del que manda baja un día y ya no puede mirar a otro lado. ".repeat(5));
    }),
    ("undine-lo-ve-venir", |s| {
        asistente_vacio(s);
        s.arrastrando = true;
        s.undine.fijar_arrastre("Metropolis.mkv");
    }),
    ("undine-al-lado-lo-ve-venir", |s| {
        asistente(s);
        s.arrastrando = true;
        s.undine.fijar_arrastre("ubuntu.torrent");
    }),
    ("undine-vuelve", |s| {
        asistente_vacio(s);
        s.undine.fijar_vuelta("Metrópolis");
    }),
    ("undine-propone", |s| {
        asistente(s);
        s.undine.fijar_ocurrencia("El maquinista de la General");
    }),
    ("asistente", asistente),
    ("asistente-propone", asistente_propone),
    ("asistente-desde-el-movil", asistente_desde_el_movil),
    ("asistente-plan", asistente_plan),
    ("asistente-plan-marcha", asistente_plan_marcha),
    ("asistente-plan-bajando", asistente_plan_bajando),
    ("asistente-plan-pregunta", asistente_plan_pregunta),
    ("asistente-plan-fallo", asistente_plan_fallo),
    ("asistente-plan-hecho", asistente_plan_hecho),
    ("asistente-plan-copia", asistente_plan_copia),
    ("asistente-paquete", asistente_paquete),
    ("asistente-paquete-permiso", asistente_paquete_permiso),
    (
        "asistente-paquete-permiso-por-apps",
        asistente_paquete_permiso_por_apps,
    ),
    ("asistente-paquete-negado", asistente_paquete_negado),
    ("asistente-paquete-siguiendo", asistente_paquete_siguiendo),
    ("asistente-paquete-te-toca", asistente_paquete_te_toca),
    ("asistente-paquete-a-mano", asistente_paquete_a_mano),
    ("asistente-sitio", asistente_sitio),
    ("asistente-recuerda", asistente_recuerda),
    ("asistente-acciones", asistente_acciones),
    ("asistente-mas-nuevos", asistente_mas_nuevos),
    ("asistente-ver", asistente_ver),
    ("asistente-en-lista", asistente_en_lista),
    ("asistente-reabierta", asistente_reabierta),
    ("aviso-terminada", aviso_terminada),
    ("aviso-sin-nadie", aviso_sin_nadie),
    ("aviso-disco", aviso_disco),
    ("aviso-primer-torrent", aviso_primer_torrent),
    ("aviso-conexiones", aviso_conexiones),
    ("aviso-novedad", aviso_novedad),
    ("aviso-no-se-busca", aviso_no_se_busca),
    ("aviso-fuera", aviso_fuera),
    ("asistente-tarea", agente::en_marcha),
    ("asistente-tarea-pensando", agente::pensando),
    ("asistente-tarea-permiso", agente::permiso),
    ("asistente-manda-lo-ultimo", agente::manda_lo_ultimo),
    ("asistente-tarea-tras-leer", agente::tras_leer),
    ("asistente-tarea-repetidas", agente::repetidas),
    ("asistente-tarea-hecha", agente::hecha),
    ("asistente-tarea-desplegada", agente::desplegada),
    ("asistente-tarea-pregunta", agente::pregunta),
    ("asistente-tarea-pregunta-leido", agente::pregunta_tras_leer),
    ("asistente-tarea-cortada", agente::cortada),
    ("asistente-tarea-cita", agente::cita),
    ("asistente-no-entiende", agente::no_entiende),
    ("asistente-es-esta", encontrar::es_esta),
    ("asistente-ficha-de-otro-dia", encontrar::ficha_de_otro_dia),
    ("asistente-ficha-al-lado", encontrar::ficha_al_lado),
    ("asistente-es-esta-otras", encontrar::es_esta_y_otras),
    ("asistente-quiza", encontrar::quiza),
    ("asistente-no-esta", encontrar::no_esta),
    ("asistente-duda", encontrar::duda),
    ("asistente-a-fondo", encontrar::a_fondo),
    ("buscar-a-fondo", encontrar::buscar_a_fondo),
    ("buscar-nada-aun", encontrar::buscar_nada),
    ("asistente-consejo", consejo::entero),
    ("asistente-consejo-empieza", consejo::empieza),
    ("asistente-consejo-llegando", consejo::llegando),
    ("asistente-consejo-pocos", consejo::pocos),
    ("asistente-consejo-ninguno", consejo::ninguno),
    ("asistente-consejo-largo", consejo::largo),
    ("asistente-fuentes", fuentes_nuevas::propuestas),
    ("asistente-fuentes-probando", fuentes_nuevas::probando),
    ("asistente-fuentes-puestas", fuentes_nuevas::puestas),
    ("asistente-fuente-falla", fuentes_nuevas::falla),
    ("asistente-fuente-seguir", fuentes_nuevas::solo_lo_ultimo),
    ("asistente-fuente-se-muda", fuentes_nuevas::se_muda),
    ("fuentes-lo-que-les-pasa", fuentes_nuevas::lo_que_les_pasa),
    ("asistente-investiga", fuentes_nuevas::investigando),
    ("asistente-investiga-nada", fuentes_nuevas::sin_encontrar),
    ("mas-webs-temas", mas_webs::temas),
    ("mas-webs-buscando", mas_webs::buscando),
    ("mas-webs-en-pausa", mas_webs::en_pausa),
    ("mas-webs-elegir", mas_webs::elegir),
    ("mas-webs-puestas", mas_webs::puestas),
    ("mas-webs-ninguna", mas_webs::ninguna),
    ("asistente-fuente-en-su-web", fuentes_nuevas::en_su_web),
    ("asistente-fuente-larga", fuentes_nuevas::larga),
    ("asistente-sin-sitio", agente::sin_sitio),
    ("asistente-sin-sitio-video", agente::sin_sitio_video),
    ("asistente-encargado", agente::encargado),
    ("asistente-encargado-luego", agente::encargado_luego),
    ("asistente-encargado-pregunta", agente::encargado_pregunta),
    ("asistente-encargado-lista", agente::encargado_lista),
    ("ajustes-claves", agente::claves_guardadas),
    ("clave-de-una-web", agente::clave_de_una_web),
    ("clave-de-tu-router", agente::clave_de_tu_router),
    ("asistente-clave-del-router", agente::clave_del_router),
    ("asistente-encargado-recibo", agente::encargado_recibo),
    ("asistente-ocupado", agente::ocupado),
    ("asistente-a-medias", agente::a_medias),
    ("asistente-pensando", agente::pensando_una_pregunta),
    ("asistente-tarea-sin-sitio", agente::tarea_sin_sitio),
    ("asistente-tarea-ocupada", agente::tarea_ocupada),
    ("asistente-servidor", agente::servidor),
    ("asistente-servidor-fallo", agente::servidor_fallo),
    ("asistente-servidores", agente::servidores),
    ("ajustes-puerta", agente::puerta),
    ("asistente-tarea-servidor", agente::usa_servidor),
    ("asistente-tarea-servidor-largo", agente::usa_servidor_largo),
    (
        "asistente-tarea-servidor-entero",
        agente::usa_servidor_entero,
    ),
    ("asistente-en-la-web", agente::web),
    ("asistente-en-la-web-marcha", agente::web_marcha),
    ("asistente-en-la-web-pregunta", agente::web_pregunta),
    ("asistente-en-la-web-subir", agente::web_subir),
    ("asistente-en-la-web-aparte", agente::web_mandar),
    (
        "asistente-en-la-web-aparte-grande",
        agente::web_mandar_grande,
    ),
    ("asistente-en-la-web-hecha", agente::web_hecha),
    ("asistente-otra-app", agente::otra_app),
    ("asistente-otra-app-marcha", agente::otra_app_marcha),
    ("asistente-otra-app-pregunta", agente::otra_app_pregunta),
    ("asistente-otra-app-hecha", agente::otra_app_hecha),
    ("ajustes-otras-apps", agente::manos_apagadas),
    ("ajustes-otras-apps-permiso", agente::manos_sin_permiso),
    (
        "ajustes-otras-apps-permiso-por-apps",
        agente::manos_sin_permiso_por_apps,
    ),
    ("ajustes-otras-apps-puestas", agente::manos_puestas),
    ("asistente-obra", entera::serie),
    ("asistente-obra-descargada", entera::descargada),
    ("asistente-de-un-vistazo", entera::de_un_vistazo),
    ("asistente-se-parecen", encontrar::se_parecen),
    ("asistente-obra-llegando", entera::llegando),
    ("asistente-obra-no-existe", entera::no_existe),
    ("asistente-obra-mismo-nombre", entera::mismo_nombre),
    ("obra-serie", entera::serie_en_buscar),
    ("obra-temporada", entera::temporada_abierta),
    ("obra-primera-temporada", entera::primera_abierta),
    ("obra-larga", entera::larga),
    ("obra-larga-empezada", entera::larga_empezada),
    ("obra-lo-mio", entera::con_lo_mio),
    ("obra-esperando", entera::esperando),
    ("obra-sin-ficha", entera::sin_ficha),
    ("obra-mil", entera::mil),
    ("obra-artista", entera::artista),
    ("obra-saga", entera::saga),
    ("obra-persona", entera::persona),
    ("obra-tres", entera::tres),
    ("obra-modelo", entera::modelo),
    ("obra-corto", entera::corto),
    ("obra-corto-bajando", entera::corto_bajando),
    ("obra-corto-mio", entera::corto_mio),
    ("obra-cancion", entera::cancion),
    ("resultados-cancion", entera::cancion_en_lista),
    ("resultados-se-parecen-poco", entera::nada_se_llama_asi),
    ("asistente-falta", asistente_falta),
    ("asistente-ya-hay-callado", asistente_ya_hay_callado),
    (
        "asistente-ya-hay-callado-charla",
        asistente_ya_hay_callado_charla,
    ),
    ("asistente-ya-hay-a-medias", asistente_ya_hay_a_medias),
    ("asistente-ligera", asistente_ligera),
    ("asistente-no-cabe", asistente_no_cabe),
    ("asistente-bajando", asistente_bajando),
    ("asistente-impedido", asistente_impedido),
    ("asistente-falta-pequeno", asistente_falta_pequeno),
    ("asistente-bajando-pequeno", asistente_bajando_pequeno),
    ("asistente-falta-macos", asistente_falta_macos),
    ("asistente-fallo", asistente_fallo),
    ("descargas-vacias", descargas_vacias),
    ("descargas-leyendo", descargas_leyendo),
    ("descargas", descargas),
    ("lateral-asomado", lateral_asomado),
    ("descargas-sin-leer", descargas_sin_leer),
    ("descargas-cola", descargas_cola),
    ("comprimidos", comprimidos::lista),
    ("comprimidos-trozos", comprimidos::trozos),
    ("comprimidos-clave", comprimidos::clave),
    ("comprimidos-clave-mal", comprimidos::clave_mal),
    ("comprimidos-hacer", comprimidos::hacer),
    ("que-es", comprimidos::que_es),
    ("que-es-ajeno", comprimidos::que_es_ajeno),
    ("que-es-nada", comprimidos::que_es_nada),
    ("que-es-foto", comprimidos::que_es_foto),
    ("que-es-sin-analizar", comprimidos::que_es_sin_analizar),
    ("que-es-malware", comprimidos::que_es_malware),
    ("que-es-visor", lectura::que_es),
    ("visor-incompleto", lectura::incompleto),
    ("comprimidos-hacer-mal", comprimidos::hacer_mal),
    ("descargas-sin-sitio", descargas_sin_sitio),
    ("descarga-sin-sitio", descarga_sin_sitio),
    ("datos-abiertos", datos_abiertos),
    ("fuentes", fuentes),
    ("fuentes-webs", fuentes_webs),
    ("fuentes-apagadas", fuentes_apagadas),
    ("web-nueva", web_nueva),
    ("web-probando", web_probando),
    ("web-hallada", web_hallada),
    ("web-prohibe", web_prohibe),
    ("proxy", proxy),
    ("proxy-fallo", proxy_fallo),
    ("ajustes-proxy", ajustes_proxy),
    ("ajustes-voz", ajustes_voz),
    ("ajustes-voz-apagada", |s| {
        ajustes_voz(s);
        s.preferencias.elegir_sonidos(false, false);
    }),
    ("fuentes-pausa", fuentes_pausa),
    ("fuentes-pausa-final", fuentes_pausa_final),
    ("fuentes-sin-acceso", fuentes_sin_acceso),
    ("fuentes-rotas", fuentes_rotas),
    ("kiwix", kiwix),
    ("descarga-detalle", descarga_detalle),
    ("descarga-datos", descarga_datos),
    ("descarga-sin-uno", descarga_sin_uno),
    ("descarga-un-archivo-al-final", descarga_un_archivo_al_final),
    ("quitar-archivo", quitar_archivo),
    ("descarga-opiniones", descarga_opiniones),
    ("descarga-archivos", descarga_archivos),
    ("descargas-series", descargas_series),
    ("descargas-ficha-de-novedad", |s| {
        descargas_series(s);
        let nueva = s.novedades[0].clone();
        s.abrir_ficha(&nueva);
    }),
    ("descargas-terminadas", descargas_terminadas),
    ("descargas-recien", descargas_recien),
    ("torrent-control", torrent_control),
    ("torrent-rastreadores", torrent_rastreadores),
    ("torrent-comprobando", torrent_comprobando),
    ("torrent-privado", torrent_privado),
    ("torrent-moviendo", torrent_moviendo),
    ("torrent-desplegado", torrent_desplegado),
    ("rastreadores", rastreadores),
    ("velocidad-a-mano", velocidad_a_mano),
    ("velocidad-de-varias", velocidad_de_varias),
    ("velocidad-sin-entender", velocidad_sin_entender),
    ("fuera-de-la-lista", fuera_de_la_lista),
    ("descargas-con-miniatura", descargas_con_miniatura),
    ("menu-movida", menus::descarga_movida),
    ("enlace-caducado", enlace_caducado),
    ("enlace-caducado-ficha", enlace_caducado_ficha),
    ("otro-enlace", otro_enlace),
    ("otro-enlace-comprobando", otro_enlace_comprobando),
    ("otro-enlace-fallo", otro_enlace_fallo),
    ("otro-enlace-distinto", otro_enlace_distinto),
    ("asistente-otro-enlace", asistente_otro_enlace),
    ("traer-mirando", traer_mirando),
    ("traer-vacio", traer_vacio),
    ("traer", traer),
    ("traer-hecho", traer_hecho),
    ("traer-otras-apps", traer_otras_apps),
    (
        "traer-otras-apps-con-torrents",
        traer_otras_apps_con_torrents,
    ),
    ("traer-otras-apps-hecho", traer_otras_apps_hecho),
    ("traer-apple-music", traer_apple_music),
    ("traer-fallo", traer_fallo),
    ("traer-amule", traer_amule),
    ("traer-amule-abierto", traer_amule_abierto),
    ("traer-amule-copiando", traer_amule_copiando),
    ("traer-amule-hecho", traer_amule_hecho),
    ("buscar-con-descargas", buscar_con_descargas),
    ("anadir", anadir),
    ("anadir-vacio", anadir_vacio),
    ("anadir-mirando", anadir_mirando),
    ("anadir-nombres", anadir_nombres),
    ("anadir-ed2k", anadir_ed2k),
    ("anadir-mezcla", anadir_mezcla),
    ("ed2k-descargas", ed2k_descargas),
    ("ed2k-apagado", ed2k_apagado),
    ("nombres", nombres),
    ("guardar-copia", guardar_copia),
    ("traer-copia", traer_copia),
    ("copias-de-antes", copias_de_antes),
    ("ajustes-copias-de-antes", ajustes_copias_de_antes),
    ("ajustes-respaldo", ajustes_respaldo),
    ("ajustes-respaldo-copiando", ajustes_respaldo_copiando),
    ("ajustes-respaldo-tarde", ajustes_respaldo_tarde),
    ("ajustes-canal-pendiente", ajustes_canal_pendiente),
    ("archivo-directo", archivo_directo),
    ("pegar-emisora", emisora),
    ("compartir", compartir),
    ("compartir-como-se-hace", compartir_como),
    ("compartir-varios", compartir_varios),
    ("compartido", compartido),
    ("indexador", indexador),
    ("sin-garantias", sin_garantias_por_que),
    ("ver-sin-garantias", ver_sin_garantias),
    ("opinion-encaja", opinion_encaja),
    ("opinion-dudosa", opinion_dudosa),
    ("opinion-cuadro", opinion_cuadro),
    ("con-malware", con_malware),
    ("con-malware-abierta", con_malware_abierta),
    ("propias", propias),
    ("propia-cambiada", propia_cambiada),
    ("faltan", faltan),
    ("terminadas-paradas", terminadas_paradas),
    ("terminada-parada-abierta", terminada_parada_abierta),
    ("trabajo-en-la-ficha", trabajo_en_la_ficha),
    ("cuarentena", cuarentena),
    ("cuarentena-vacia", cuarentena_vacia),
    ("cuarentena-devolver", cuarentena_devolver),
    ("ajustes-cuarentena", ajustes_cuarentena),
    ("dejar-de-compartir", dejar_de_compartir),
    ("demasiado-grande", demasiado_grande),
    ("licencias", licencias),
    ("calidad", calidad),
    ("calidad-todas", calidad_todas),
    ("calidad-pequeno", calidad_pequeno),
    ("recuerda", recuerda),
    ("recuerda-nada", recuerda_nada),
    ("undine-sola", undine_sola),
    ("undine-sola-nada", undine_sola_nada),
    ("undine-con-firecrawl", undine_con_firecrawl),
    ("undine-con-su-recibo", agente::con_su_recibo),
    ("recuerda-borrar", recuerda_borrar),
    ("recuerda-borrar-uno", recuerda_borrar_uno),
    ("recuerda-cambiar", recuerda_cambiar),
    ("calidad-m2", calidad_m2),
    ("calidad-ocho", calidad_ocho),
    ("calidad-en-su-lugar", calidad_en_su_lugar),
    ("calidad-mirando", calidad_mirando),
    ("base-reparada", base_reparada),
    ("base-de-cero", base_de_cero),
    ("sin-datos", sin_datos),
    ("datos-de-otra", |s| {
        let app = std::path::Path::new("/Applications/Undaload.app");
        s.percances.push(crate::de_otra::percance(Some(app)));
        crate::percances::ensenar(s);
    }),
    ("datos-de-otra-que-no-esta", |s| {
        s.percances.push(crate::de_otra::percance(None));
        crate::percances::ensenar(s);
    }),
    ("poniendose-al-dia", |s| {
        s.percances
            .push(crate::poniendose::percance(crate::poniendose::Que::SePone));
        crate::percances::ensenar(s);
    }),
    ("poniendose-tarda", |s| {
        s.percances
            .push(crate::poniendose::percance(crate::poniendose::Que::Tarda));
        crate::percances::ensenar(s);
    }),
    ("datos-posteriores", datos_posteriores),
    ("datos-posteriores-bajando", datos_posteriores_bajando),
    ("arreglando-datos", arreglando_datos),
    ("ajustes-danados", ajustes_danados),
    ("red-por-elegir", red_por_elegir),
    ("red-por-elegir-ajustes", red_por_elegir_ajustes),
    ("licencias-filtradas", licencias_filtradas),
    ("licencia-abierta", licencia_abierta),
    ("licencia-dbip", licencia_dbip),
    ("demasiado-grande-abrir", demasiado_grande_abrir),
    ("programas", programas),
    ("programa", programa),
    ("programa-codigo", programa_codigo),
    ("programa-intel", programa_intel),
    ("programas-p2p", programas_p2p),
    ("programa-homebrew", programa_homebrew),
    ("programa-homebrew-puesto", |s| homebrew_puesto(s, "3.0.24")),
    ("programa-homebrew-otra", |s| homebrew_puesto(s, "3.0.21")),
    ("programas-de-homebrew", programas_de_homebrew),
    ("programas-que-hacen", programas_que_hacen),
    ("modelo-hugging-face", modelo_hugging_face),
    ("modelo-con-varios-tamanos", modelo_con_varios_tamanos),
    ("modelo-en-pareja", modelo_en_pareja),
    ("modelo-en-partes", modelo_en_partes),
    ("sistemas", sistemas),
    ("instalar", instalar),
    ("instalar-por-torrent", tengo::cuadro_por_torrent),
    ("tengo-instalar", tengo::ficha_instalar),
    ("tengo-actualizar", tengo::ficha_actualizar),
    ("tengo-abrir", tengo::ficha_abrir),
    ("tengo-no-va", tengo::ficha_no_va),
    ("tengo-de-cada-clase", tengo::de_cada_clase),
    ("paquete", tengo::paquete),
    ("paquete-anonimo", tengo::paquete_anonimo),
    ("paquete-sin-app", tengo::paquete_sin_app),
    ("instalado", instalado),
    ("puertos-a-mano", puertos_a_mano),
    ("permiso-pendiente", permiso_pendiente),
    ("puertos-mudanza", puertos_mudanza),
    ("puertos-firewall", puertos_firewall),
    ("puertos-de-otro", puertos_de_otro),
    ("puertos-dos-reparten", puertos_dos_reparten),
    ("puertos-repetidor", puertos_repetidor),
    ("aviso-repetidor", aviso_repetidor),
    ("red-con-filtro", red_con_filtro),
    ("ed2k-nombres", ed2k_nombres),
    ("video", video),
    ("drive-archivo-grande", drive_archivo_grande),
    ("mega-archivo", mega_archivo),
    ("mega-carpeta", mega_carpeta),
    ("mega-carpeta-larga", mega_carpeta_larga),
    ("carpeta-pixeldrain", carpeta_pixeldrain),
    ("enlace-requiere-web", enlace_requiere_web),
    ("video-repetido", quinta::video_repetido),
    ("enlaces-varios", enlaces_varios),
    ("enlaces-en-lineas", enlaces_en_lineas),
    ("enlace-y-cortado", enlace_y_cortado),
    ("descargas-buscando-gente", gente::buscando),
    ("resultados-comprobados", gente::comprobada),
    ("descargas-con-error", |s| {
        descargas(s);
        s.aviso = None;
        s.solo_con_error = true;
    }),
    ("video-lista", video_lista),
    ("video-canal", video_canal),
    ("video-opciones", video_opciones),
    ("video-calidades", video_calidades),
    ("video-trozo", video_trozo),
    ("video-directo", directo),
    ("video-preparando", video_preparando),
    ("video-falta", video_falta),
    ("video-galeria", video_galeria),
    ("video-falta-galeria", video_falta_galeria),
    ("video-con-cuenta", video_con_cuenta),
    ("video-entrar", video_entrar),
    ("video-entrando", video_entrando),
    ("red-ed2k", red_ed2k),
    ("asistente-puertos", asistente_puertos),
    ("instalar-anonimo", instalar_anonimo),
    ("asistente-instala", asistente_instala),
    ("canales", canales),
    ("canales-en-pausa", canales_en_pausa),
    ("canal-cambiar", canal_cambiar),
    ("fuentes-sin-clave", fuentes_sin_clave),
    ("canal", canal),
    ("arrastrar", arrastrar),
    ("paleta", paleta),
    ("ajustes", ajustes),
    ("ajustes-red", ajustes_red),
    ("ajustes-puertos-con-vpn", ajustes_puertos_con_vpn),
    ("ajustes-dejar-vpn", |s| {
        let ip = std::net::Ipv4Addr::new(203, 0, 113, 9);
        dejar_vpn(s, true, SeVe::LaSuya(Some(ip.into())));
    }),
    ("ajustes-dejar-vpn-sin-saber", |s| {
        dejar_vpn(s, false, SeVe::LaSuya(None));
    }),
    ("ajustes-dejar-vpn-de-todo", |s| {
        dejar_vpn(s, true, SeVe::LaDeLaVpn);
    }),
    ("ajustes-puertos-entrando", |s| {
        ajustes_puertos(s);
        crate::router::solo::de_ejemplo(s, false);
    }),
    ("ajustes-puertos-en-su-pagina", |s| {
        ajustes_puertos(s);
        crate::router::solo::puestas_de_ejemplo(s);
    }),
    ("puertos-entrando", |s| {
        ajustes_puertos(s);
        crate::router::solo::de_ejemplo(s, false);
        s.abrir(Dialogo::Puertos { comprobado: false });
    }),
    ("puertos-pide-la-clave", |s| {
        ajustes_puertos(s);
        crate::claves::pedir_para_entrar(s, None);
    }),
    ("puertos-clave-mala", |s| {
        ajustes_puertos(s);
        crate::claves::pedir_para_entrar(s, Some(t!("El router no ha aceptado esa clave")));
    }),
    ("puertos-no-reconoce", |s| {
        ajustes_puertos(s);
        crate::router::solo::falla_de_ejemplo(s);
    }),
    ("puertos-elige-este-mac", |s| {
        ajustes_puertos(s);
        crate::router::solo::elige_de_ejemplo(s);
    }),
    ("puertos-abiertos-solo", |s| {
        ajustes_puertos(s);
        crate::router::solo::puestas_de_ejemplo(s);
        crate::router::solo::acaba_de_ejemplo(s);
    }),
    ("ajustes-adultos", ajustes_adultos),
    ("si-tor-falla-aviso", |s| sin_tor(s, Via::Avisando)),
    ("si-tor-falla-normal", |s| sin_tor(s, Via::Normal)),
    ("si-tor-falla-ajustes", |s| {
        privada(s, undaload_sources::EstadoTor::Volviendo);
        s.via = Via::Normal;
    }),
    ("resultados-rechazan-a-tor", por_tor::rechazan),
    ("descarga-por-tor", por_tor::descarga),
    ("descargas-sin-cifrar-por-tor", por_tor::sin_cifrar),
    ("anadir-desde-tor", |s| {
        anadir_mezcla(s);
        s.preferencias.privada = true;
    }),
    ("anadir-en-privado", |s| {
        anadir_mirando(s);
        s.preferencias.privada = true;
        (s.pagina, s.nombrar) = (None, None);
        s.dialogo = Some(Dialogo::Anadir {
            texto: rune::TextEdit::new("https://v.example/watch?v=faro"),
            carpeta: None,
        });
    }),
    ("ajustes-privada-entra-solo", |s| {
        privada(s, undaload_sources::EstadoTor::Lista);
        s.preferencias.vigilar = true;
        s.casa.recuerdo.api_qb_local = true;
    }),
    ("privada-con-descargas", |s| {
        descargas(s);
        s.preferencias.privada = true;
        crate::hasta_lo_privado::decir_lo_que_sigue(s);
    }),
    ("ajustes-i2p", |s| {
        privada(s, undaload_sources::EstadoTor::Lista);
        s.preferencias.privada = false;
    }),
    ("ajustes-i2p-entrando", |s| {
        con_i2p(s, undaload_engines::i2p::EstadoI2p::Entrando);
    }),
    ("ajustes-i2p-dentro", |s| {
        con_i2p(s, undaload_engines::i2p::EstadoI2p::Dentro);
    }),
    ("ajustes-i2p-fallo", |s| {
        con_i2p(s, undaload_engines::i2p::EstadoI2p::Fallo);
    }),
    ("ajustes-privada-volviendo", |s| {
        privada(s, undaload_sources::EstadoTor::Volviendo);
    }),
    ("ajustes-privada-sin-tor", |s| {
        privada(
            s,
            undaload_sources::EstadoTor::Fallo("no ha podido conectar".to_owned()),
        );
    }),
    ("ajustes-api-qb-apagada", ajustes_api_qb_apagada),
    ("ajustes-api-qb", ajustes_api_qb),
    ("ajustes-api-qb-vacio", ajustes_api_qb_vacio),
    ("ajustes-api-qb-puerto", ajustes_api_qb_puerto),
    ("ajustes-motor-casa", ajustes_motor_casa),
    ("ajustes-fuera", ajustes_fuera),
    ("navegador-chromium", |s| pasos_del_navegador(s, "brave")),
    ("navegador-firefox", |s| pasos_del_navegador(s, "firefox")),
    ("navegador-safari", |s| pasos_del_navegador(s, "safari")),
    ("ajustes-sin-permiso", ajustes_sin_permiso),
    ("ajustes-parado", ajustes_parado),
    ("mudar-carpeta", mudar_carpeta),
    ("mudar-carpeta-sin-sitio", mudar_carpeta_sin_sitio),
    ("mudando-carpeta", mudando_carpeta),
    ("mudada-a-medias", mudada_a_medias),
    ("sin-resultados-caidas", sin_resultados_caidas),
    ("fuentes-motivos", fuentes_motivos),
    ("kad-aparte", kad_aparte),
    ("kad-aparte-hecho", kad_aparte_hecho),
    ("kad-aparte-sin-nada", kad_aparte_sin_nada),
    ("ya-en-descargas", ya_en_descargas),
    ("descargas-sin-vpn", descargas_sin_vpn),
    ("estreno", estreno),
    ("lo-guardado", |s| {
        con_lo_guardado(s);
        crate::herencia::preguntar(s);
    }),
    ("ajustes-lo-guardado", con_lo_guardado),
    ("ajustes-piezas", piezas::al_dia),
    ("ajustes-piezas-mal", piezas::con_problemas),
    ("ajustes-piezas-vacio", piezas::sin_mirar),
    ("ajustes-lista-sin-tor", piezas::lista_sin_tor),
    ("ajustes-lista-sin-tor-espera", |s| {
        piezas::lista_sin_tor(s);
        s.preferencias.si_tor_falla_esperar = true;
    }),
    ("sin-traspaso-abierta", |s| {
        sin_traspaso(s, undaload_engines::herencia::Fallo::Abierta);
    }),
    ("sin-traspaso-lleno", |s| {
        let lleno = undaload_engines::herencia::Fallo::from(std::io::Error::from_raw_os_error(28));
        sin_traspaso(s, lleno);
    }),
    ("primera-vez", |s| {
        equipo(s);
        s.modelo = Modelo::Falta(27_900_000_000);
        crate::al_dia::abrir_primera(s);
    }),
    ("vuelta", vuelta),
    ("version-lista", version_lista),
    ("version-bajando", version_bajando),
    ("version-por-colocar", version_por_colocar),
    ("version-descartada", version_descartada),
    ("version-pide-macos", version_pide_macos),
    ("version-no-se-deja", version_no_se_deja),
    ("version-no-contesta", version_no_contesta),
    ("modo-tranquilo", modo_tranquilo),
    ("ajustes-bloqueo", ajustes_bloqueo),
    ("lista-bloqueo", lista_bloqueo),
    ("lista-bloqueo-fallo", lista_bloqueo_fallo),
    ("ayuda", ayuda),
    ("acerca", acerca),
    ("salir", salir),
    ("barra-vacia", barra::vacia),
    ("barra", barra::tres),
    ("barra-treinta", barra::treinta),
    ("barra-quitar", barra::quitar),
    ("barra-aviso", barra::con_aviso),
    ("barra-senal", barra::senal),
    ("barra-senal-oculta", barra::senal_oculta),
    ("resistencia-descargas", resistencia_descargas),
    ("resistencia-ajustes", resistencia_ajustes),
    ("carga-resultados", carga_resultados),
    ("carga-descargas", carga_descargas),
    ("carga-terminadas", carga_terminadas),
    ("carga-detalle", carga_detalle),
    ("carga-ejemplos", explorar::carga_ejemplos),
    ("reproductor", reproductor),
    ("reproductor-perfil-5", reproductor_perfil_5),
    ("reproductor-subtitulos", reproductor_subtitulos),
    ("reproductor-seguir", reproductor_seguir),
    (
        "reproductor-seguir-de-otro-mac",
        reproductor_seguir_de_otro_mac,
    ),
    ("reproductor-siguiente", reproductor_siguiente),
    ("cine-capitulos", cine::capitulos),
    ("cine-suena-por", cine::suena_por),
    ("cine-suena-ausente", cine::suena_ausente),
    ("cine-subtitulos", cine::subtitulos),
    ("cine-subtitulos-mac", cine::subtitulos_del_mac),
    ("cine-descripcion", cine::con_descripcion),
    ("cine-subtitulos-disco", cine::subtitulos_de_disco),
    ("cine-dos-subtitulos", cine::dos_subtitulos),
    ("cine-idiomas", cine::idiomas),
    ("cine-letrero", cine::letrero),
    ("cine-imagen", cine::imagen),
    ("cine-lista", cine::lista),
    ("cine-lista-vacia", cine::lista_vacia),
    ("cine-minuto", cine::minuto),
    ("cine-minuto-fuera", cine::minuto_fuera),
    ("cine-datos", cine::datos),
    ("cine-cuenta", cine::cuenta),
    ("cine-sigues", cine::sigues),
    ("cine-tecnica", cine::tecnica),
    ("cine-vistos", cine::vistos),
    ("cine-traer-sin-cuenta", cine::traer_sin_cuenta),
    ("cine-cabecera", cine::cabecera),
    ("cine-creditos", cine::creditos),
    ("cine-otra", cine::otra),
    ("cine-otra-quieta", cine::otra_quieta),
    ("cine-otra-fallo", cine::otra_fallo),
    ("reproductor-audio", reproductor_audio),
    ("reproductor-solo-suena", reproductor_solo_suena),
    ("reproductor-espera", reproductor_espera),
    ("elegidas", fondo::elegidas),
    ("elegidas-ficha", fondo::elegidas_con_ficha),
    ("cola-larga", fondo::cola_larga),
    ("cola-arrastrando", fondo::cola_arrastrando),
    ("fuera-de-hora", fondo::fuera_de_hora),
    ("deja-sitio", fondo::deja_sitio),
    ("mil-descargas", fondo::mil),
    ("mil-descargas-elegidas", fondo::mil_elegidas),
    ("mil-descargas-buscar", fondo::mil_buscando),
    ("quitar-varias", fondo::quitar_varias),
    ("quitar-varias-sin-copia", fondo::quitar_varias_sin_copia),
    ("descargas-tiradas", fondo::tiradas),
    ("papelera-vaciada-fuera", fondo::vaciada_fuera),
    ("papelera-vaciada-en-buscar", fondo::vaciada_en_buscar),
    ("por-apagar", fondo::por_apagar),
    ("ajustes-horas", fondo::ajustes_horas),
    ("ajustes-compartir", fondo::ajustes_compartir),
    ("espera-para-compartirse", fondo::espera_para_compartirse),
    ("ajustes-al-anadir", fondo::ajustes_al_anadir),
    ("torrent-a-fondo", fondo::torrent_a_fondo),
    ("web-con-limite", fondo::web_con_limite),
    ("ed2k-con-nota", fondo::ed2k_con_nota),
    ("ed2k-compartida", fondo::ed2k_compartida),
    ("ed2k-sin-recoger", fondo::ed2k_sin_recoger),
    ("ed2k-comentario", fondo::comentario),
    ("anadir-eligiendo", fondo::alta_eligiendo),
    ("anadir-siete", fondo::alta_con_siete),
    ("anadir-nueve", fondo::alta_con_nueve),
    ("anadir-sin-cifrar", fondo::alta_en_claro),
    ("anadir-sin-cifrar-clave", fondo::alta_con_contrasena),
    ("totales", fondo::totales),
    ("canal-abierto", fondo::canal_abierto),
    ("con-candado", fondo::con_candado),
    ("con-candado-descargas", fondo::con_candado_descargas),
    ("copiado", fondo::copiado),
    ("compartir-privado", fondo::compartir_privado),
    ("lote", pasos::lote),
    ("lote-repetido", pasos::lote_repetido),
    ("lote-fallado", pasos::lote_fallado),
    ("enlaces-rango", pasos::enlaces_rango),
    ("descargas-filtro", fondo::descargas_filtro),
    ("descargas-por-tamano", fondo::descargas_por_tamano),
    ("descargas-columnas", fondo::descargas_en_columnas),
    (
        "descargas-columnas-ficha",
        fondo::descargas_en_columnas_y_ficha,
    ),
    ("descargas-columnas-mil", fondo::descargas_en_columnas_mil),
    ("noche", pasos::noche),
    ("noche-ficha", pasos::noche_en_la_ficha),
    ("noche-no-llega", pasos::noche_no_llega),
    ("noche-ninguna", pasos::noche_ninguna_llega),
    ("despejar", pasos::despejar),
    ("despejar-para", pasos::despejar_para),
    ("despejar-cabe", pasos::despejar_cabe),
    ("despejar-sin-copia", pasos::despejar_sin_copia),
    ("semana", pasos::semana),
    ("semana-tranquila", pasos::semana_tranquila),
    ("serie-seguida", pasos::serie_seguida),
    ("regla", pasos::regla),
    ("regla-serie", pasos::regla_de_serie),
    ("regla-web", pasos::regla_de_una_web),
    ("regla-nombre", pasos::regla_de_un_nombre),
    ("regla-ofrecida", pasos::regla_ofrecida),
    ("reglas-ajustes", pasos::reglas_en_ajustes),
    ("ajustes-temas-suyos", extensiones::temas),
    ("extensiones-en-descargas", extensiones::en_descargas),
    ("extension-nueva", extensiones::nueva),
    ("extension-regla", extensiones::regla),
    ("extension-codigo", extensiones::codigo),
    ("extension-falla", extensiones::falla),
    ("extension-panel", extensiones::panel),
    ("ajustes-extensiones", extensiones::en_ajustes),
    ("biblioteca-vacia", biblioteca::vacia),
    ("biblioteca-suya", suyas::anadida),
    ("biblioteca-suya-coleccion", suyas::coleccion),
    ("biblioteca-suya-leyendo", suyas::leyendo),
    ("biblioteca-cerca", suyas::cerca),
    ("biblioteca-cerca-sin-permiso", suyas::cerca_sin_permiso),
    ("biblioteca-tirando", suyas::tirando),
    ("biblioteca-tirando-lista", suyas::tirando_en_lista),
    ("biblioteca-tirando-una-no", suyas::una_no),
    ("biblioteca-tirando-ya-no-esta", suyas::ya_no_esta),
    ("biblioteca-tiradas", suyas::tiradas),
    ("descargas-tirando", suyas::tirando_descargas),
    ("biblioteca-leyendo", biblioteca::leyendo),
    ("biblioteca-tres", biblioteca::tres),
    ("biblioteca-rejilla", biblioteca::rejilla),
    ("biblioteca-diez-mil", biblioteca::diez_mil),
    ("biblioteca-diez-mil-lista", biblioteca::diez_mil_en_lista),
    ("biblioteca-lista", biblioteca::lista),
    ("biblioteca-columnas", biblioteca::columnas),
    ("biblioteca-ficha", biblioteca::con_ficha),
    ("biblioteca-ficha-grupo", biblioteca::ficha_de_grupo),
    ("biblioteca-elegidas", biblioteca::elegidas),
    ("biblioteca-una", biblioteca::una),
    ("biblioteca-pegas", biblioteca::con_pegas),
    ("biblioteca-falta-algo", biblioteca::falta_algo),
    ("biblioteca-sin-favoritos", biblioteca::sin_favoritos),
    ("biblioteca-nada", biblioteca::nada_buscado),
    ("biblioteca-papelera", biblioteca::papelera),
    (
        "biblioteca-papelera-sin-leer",
        biblioteca::papelera_sin_leer,
    ),
    (
        "biblioteca-papelera-de-antes",
        biblioteca::papelera_de_antes,
    ),
    ("biblioteca-sin-mirar", biblioteca::sin_mirar),
    ("biblioteca-espacio", biblioteca::espacio),
    ("biblioteca-ordenar", biblioteca::ordenar),
    ("biblioteca-a-coleccion", biblioteca::a_coleccion),
    ("biblioteca-etiquetas", biblioteca::etiquetas),
    ("biblioteca-traer", biblioteca::traer),
    ("biblioteca-vaciar", biblioteca::vaciar),
    ("biblioteca-rotos", biblioteca::rotos),
    ("biblioteca-renombrar", biblioteca::renombrar),
    ("biblioteca-renombrar-varios", biblioteca::renombrar_varios),
    ("biblioteca-renombrar-mal", biblioteca::renombrar_mal),
    ("biblioteca-servidor", biblioteca::con_servidor),
    ("biblioteca-servidor-ficha", biblioteca::ficha_de_servidor),
    ("biblioteca-anadir-servidor", biblioteca::anadir_servidor),
    ("biblioteca-buscar-servidor", biblioteca::buscar_servidor),
    (
        "biblioteca-servidor-no-entra",
        biblioteca::servidor_no_entra,
    ),
    ("ajustes-servidores", biblioteca::ajustes_servidores),
    ("ajustes-teles", biblioteca::ajustes_teles),
    (
        "ajustes-teles-otra-red",
        biblioteca::ajustes_teles_en_otra_red,
    ),
    ("ajustes-certificados", biblioteca::ajustes_certificados),
    (
        "biblioteca-servidor-por-confiar",
        biblioteca::servidor_por_confiar,
    ),
    ("biblioteca-otro-certificado", biblioteca::otro_certificado),
    ("biblioteca-deshacer", biblioteca::deshacer),
    ("biblioteca-llena", biblioteca::llena),
    ("biblioteca-para-ver", biblioteca::para_ver),
    ("biblioteca-adultos", biblioteca::adultos),
    ("biblioteca-con-adultos", biblioteca::con_adultos),
    ("biblioteca-llevados", biblioteca::llevados),
    ("que-veo", obras::que_veo),
    ("que-veo-nada", obras::que_veo_nada),
    ("biblioteca-serie", obras::serie),
    ("biblioteca-serie-sin-ficha", obras::serie_sin_ficha),
    ("biblioteca-serie-dudosa", obras::serie_dudosa),
    ("biblioteca-serie-porques", obras::serie_con_porques),
    ("siguiendo", obras::siguiendo),
    ("siguiendo-buscando", obras::siguiendo_buscando),
    ("biblioteca-lo-que-viene", obras::lo_que_viene),
    ("biblioteca-corregir", obras::corregir_una),
    ("biblioteca-corregir-sin-nadie", obras::corregir_sin_nadie),
    ("biblioteca-corregir-privada", obras::corregir_privada),
    ("biblioteca-oferta", obras::oferta),
    ("biblioteca-otras-apps", biblioteca_otras_apps),
    ("biblioteca-corregir-libro", obras::corregir_libro),
    ("biblioteca-por-meses", biblioteca::por_meses),
    ("biblioteca-tambien-venia", biblioteca::tambien_venia),
    ("biblioteca-por-dentro", biblioteca::por_dentro),
    ("biblioteca-por-dentro-pie", biblioteca::por_dentro_al_pie),
    ("paleta-recuerdos", recuerdos::paleta),
    ("biblioteca-recuerdos", recuerdos::biblioteca),
    ("asistente-recuerdos", recuerdos::asistente),
    ("ajustes-recuerdos", recuerdos::ajustes),
    ("biblioteca-pelicula", obras::pelicula),
    ("biblioteca-todo-aparte", biblioteca::todo_aparte),
    ("biblioteca-aparte", biblioteca::algo_aparte),
    ("biblioteca-aparte-lista", biblioteca::algo_aparte_en_lista),
    (
        "biblioteca-aparte-columnas",
        biblioteca::algo_aparte_en_columnas,
    ),
    ("biblioteca-ajustes", biblioteca::en_ajustes),
    ("visor-comprimido", visor_comprimido),
    ("visor-comprimido-esperando", visor_comprimido_esperando),
    ("visor-comprimido-fallo", visor_comprimido_fallo),
    ("visor-comic", |s| visor_comic(s, muestras::Escena::Doble)),
    ("visor-comic-manga", |s| {
        visor_comic(s, muestras::Escena::Manga)
    }),
    ("visor-comic-tira", |s| {
        visor_comic(s, muestras::Escena::Tira)
    }),
    ("visor-comic-vineta", |s| {
        visor_comic(s, muestras::Escena::Vineta)
    }),
    ("visor-comic-miniaturas", |s| {
        visor_comic(s, muestras::Escena::Miniaturas)
    }),
    ("visor-comic-ajustes", |s| {
        visor_comic(s, muestras::Escena::Ajustes)
    }),
    ("visor-comic-ficha", |s| {
        visor_comic(s, muestras::Escena::Ficha)
    }),
    ("visor-comic-noche", |s| {
        visor_comic(s, muestras::Escena::Noche)
    }),
    ("visor-comic-pasando", |s| {
        visor_comic(s, muestras::Escena::Pasando)
    }),
    ("visor-comic-limpio", |s| {
        visor_comic(s, muestras::Escena::Limpio)
    }),
    ("visor-comic-lupa", |s| {
        visor_comic(s, muestras::Escena::Lupa)
    }),
    ("visor-comic-fin", |s| visor_comic(s, muestras::Escena::Fin)),
    ("visor-comic-fin-sin-siguiente", |s| {
        visor_comic(s, muestras::Escena::FinSinSiguiente)
    }),
    ("visor-comic-cortado", |s| {
        visor_comic(s, muestras::Escena::Cortado)
    }),
    ("visor-comic-pagina-rota", |s| {
        visor_comic(s, muestras::Escena::Rota)
    }),
    ("visor-comic-fallo", |s| {
        visor_comic(s, muestras::Escena::Fallo)
    }),
    ("visor-comic-clave", |s| {
        visor_comic(s, muestras::Escena::Clave)
    }),
    ("visor-comic-esperando", |s| {
        visor_comic(s, muestras::Escena::Espera)
    }),
    ("visor-de-verdad", visor_de_verdad),
    ("visor-imagen", |s| {
        visor_imagen(s, muestras::EscenaImagen::Entera)
    }),
    ("visor-imagen-ficha", |s| {
        visor_imagen(s, muestras::EscenaImagen::Ficha)
    }),
    ("visor-imagen-comparar", |s| {
        visor_imagen(s, muestras::EscenaImagen::Comparar)
    }),
    ("visor-imagen-color", |s| {
        visor_imagen(s, muestras::EscenaImagen::Color)
    }),
    ("visor-imagen-recortar", |s| {
        visor_imagen(s, muestras::EscenaImagen::Recortar)
    }),
    ("visor-imagen-guardar", |s| {
        visor_imagen(s, muestras::EscenaImagen::Guardar)
    }),
    ("libro", lectura::libro),
    ("libro-aparte", lectura::libro_aparte),
    ("libro-curva", lectura::libro_curva),
    ("libro-curva-noche", lectura::libro_curva_noche),
    ("libro-desliza", lectura::libro_desliza),
    ("libro-fin", lectura::libro_fin),
    ("web-escrita", |s| {
        s.consulta = rune::TextEdit::new("archive.org/details/nosferatu-1922");
        crate::web_escrita::mirar(s);
        s.web_escrita.elegida = Some(0);
    }),
    ("web-escrita-arriba", |s| {
        s.pantalla = Pantalla::Ajustes;
        s.consulta = rune::TextEdit::new("https://www.gutenberg.org/ebooks/2000");
        crate::web_escrita::mirar(s);
    }),
    ("web-escrita-portada", |s| {
        s.consulta = rune::TextEdit::new("biblioteca.example");
        crate::web_escrita::mirar(s);
    }),
    ("sugerencias", |s| {
        resultados(s);
        s.consulta = rune::TextEdit::new("el padr");
        s.preferencias.recientes.push("El padre Brown".to_owned());
        crate::sugerencias::mirar_ya(s);
        s.sugerencias.elegida = Some(1);
    }),
    ("sugerencias-portada", |s| {
        equipo(s);
        s.consulta = rune::TextEdit::new("el padr");
        s.preferencias.recientes.push("El padre Brown".to_owned());
        crate::sugerencias::mirar_ya(s);
    }),
    ("libro-letra", lectura::libro_letra),
    ("libro-mio", lectura::libro_mio),
    ("libro-indice", lectura::libro_indice),
    ("libro-buscar", lectura::libro_buscar),
    ("libro-apuntes", lectura::libro_apuntes),
    ("libro-otra-edicion", lectura::libro_otra_edicion),
    ("enciclopedia", lectura::enciclopedia),
    ("enciclopedia-buscar", lectura::enciclopedia_buscar),
    ("enciclopedia-indice", lectura::enciclopedia_indice),
    ("enciclopedia-ficha", lectura::enciclopedia_ficha),
    ("libro-nota", lectura::libro_nota),
    ("libro-escribir", lectura::libro_escribir),
    ("libro-seleccion", lectura::libro_seleccion),
    ("libro-dislexia", lectura::libro_dislexia),
    ("libro-separadas", lectura::libro_separadas),
    ("libro-todas", lectura::libro_todas),
    ("libro-preguntar", lectura::libro_preguntar),
    ("libro-sin-cargar", lectura::libro_sin_cargar),
    ("libro-traducir", lectura::libro_traducir),
    ("libro-falta-traducir", lectura::libro_falta_traducir),
    ("libro-seguido", lectura::libro_seguido),
    ("libro-vertical", lectura::libro_vertical),
    ("libro-vertical-letra", lectura::libro_vertical_letra),
    ("libro-lamina", lectura::libro_lamina),
    ("libro-medio", lectura::libro_medio),
    ("libro-ficha", lectura::libro_ficha),
    ("informe", lectura::informe),
    ("lectura-pdf", lectura::pdf),
    ("lectura-pdf-pasando", lectura::pdf_pasando),
    ("lectura-pdf-minis", lectura::pdf_minis),
    ("lectura-pdf-indice", lectura::pdf_indice),
    ("lectura-pdf-numeros", lectura::pdf_numeros),
    ("lectura-pdf-formulario", lectura::pdf_formulario),
    ("lectura-pdf-buscar", lectura::pdf_buscar),
    ("lectura-pdf-marcas", lectura::pdf_marcas),
    ("lectura-pdf-seleccion", lectura::pdf_seleccion),
    ("lectura-pdf-preguntar", lectura::pdf_preguntar),
    ("lectura-codigo", lectura::codigo),
    ("lectura-subtitulos", lectura::subtitulos),
    ("lectura-tabla", lectura::tabla),
    ("lectura-json", lectura::json),
    ("lectura-torrent", lectura::torrent),
    ("lectura-desconocido", lectura::desconocido),
    ("lectura-largo", lectura::largo),
    ("lectura-previa", lectura::previa),
    ("visor-pieza", lectura::pieza),
    ("visor-pieza-aristas", lectura::pieza_aristas),
    ("reproductor-instalando", reproductor_instalando),
    ("reproductor-revisando", reproductor_revisando),
    ("reproductor-fallo", reproductor_fallo),
    ("reproductor-arreglando", reproductor_arreglando),
    ("reproductor-sin-arreglo", reproductor_sin_arreglo),
    ("reproductor-no-contesta", reproductor_no_contesta),
    ("reproductor-tele", reproductor_tele),
    ("reproductor-tele-prepara", reproductor_tele_prepara),
    ("reproductor-en-la-tele", reproductor_en_la_tele),
    ("tele-explica", tele_explica),
    ("tele-buscando", tele_buscando),
    ("tele-ninguna", tele_ninguna),
    ("tele-ninguna-con-vpn", tele_ninguna_con_vpn),
    ("tele-sin-permiso", tele_sin_permiso),
    ("tele-una", tele_una),
    ("tele-muchas", tele_muchas),
    ("tele-conectando", tele_conectando),
    ("tele-convirtiendo", tele_convirtiendo),
    ("tele-puesta", tele_puesta),
    ("tele-puesta-panel", tele_puesta_panel),
    ("tele-recogida", |s| {
        tele_puesta(s);
        s.ir_a(Pantalla::Descargas);
    }),
    ("tele-musica", tele_musica),
    ("tele-apagada", tele_apagada),
    ("tele-no-puede", tele_no_puede),
    ("reproductor-sonido", reproductor_sonido),
    ("flotante", flotante),
    ("flotante-quieta", flotante_quieta),
    ("flotante-siguiente", flotante_siguiente),
    ("flotante-espera", flotante_espera),
    ("flotante-fallo", flotante_fallo),
    ("flotante-vertical", flotante_vertical),
    ("explorar", explorar::muro),
    ("explorar-sin-cuenta", explorar::sin_cuenta),
    ("explorar-chat", explorar::chat),
    ("explorar-cargando", explorar::cargando),
    ("explorar-sin-red", explorar::sin_red),
    ("explorar-a-medias", explorar::a_medias),
    ("explorar-nada", explorar::nada),
    ("explorar-largo", explorar::largo),
    ("modelo", explorar::ficha_imagen),
    ("modelo-chat", explorar::ficha_chat),
    ("modelo-llega", explorar::ficha_llega),
    ("modelo-fallo", explorar::ficha_fallo),
    ("modelo-esperando", explorar::ficha_esperando),
    ("modelo-sin-ejemplo", explorar::ficha_sin_ejemplo),
    ("modelo-tapado", explorar::ficha_tapada),
    ("vistazo-cargado", vistazo::cargado),
    ("vistazo-cargando", vistazo::cargando),
    ("resultado-github", por_dentro::programa),
    ("resultado-github-entera", por_dentro::programa_entera),
    ("resultado-github-llega", por_dentro::programa_llega),
    (
        "resultado-github-sin-capturas",
        por_dentro::programa_sin_capturas,
    ),
    ("resultado-gutenberg", por_dentro::libro),
    ("resultado-gutenberg-entera", por_dentro::libro_entera),
    (
        "resultado-gutenberg-con-portada",
        por_dentro::libro_con_portada,
    ),
    ("resultado-gutenberg-llega", por_dentro::libro_llega),
    ("resultado-audiolibro", por_dentro::audiolibro),
    ("resultado-audiolibro-entera", por_dentro::audiolibro_entera),
    ("vistazo-sin-muestra", vistazo::sin_muestra),
    ("vistazo-fallido", vistazo::fallido),
    ("vistazo-audio", vistazo::audio_directo),
    ("vistazo-peertube", vistazo::video_peertube),
    ("vistazo-leeme", vistazo::leeme),
    ("vistazo-largo", vistazo::largo),
    ("modelo-condiciones", explorar::ficha_condiciones),
    ("modelo-sin-disco", explorar::ficha_sin_disco),
    ("modelo-antiguo", explorar::ficha_pickle),
    ("modelo-cerrado", explorar::ficha_cerrada),
    ("modelo-bajando", explorar::ficha_bajando),
    ("modelo-listo", explorar::ficha_lista),
    ("modelo-dudoso", explorar::ficha_dudosa),
    ("modelo-no-pudo", explorar::ficha_no_pudo),
    ("modelo-falta-cuenta", explorar::ficha_falta_cuenta),
    ("descarga-falta-cuenta", explorar::descarga_falta_cuenta),
    ("cuenta", explorar::cuenta),
    ("cuenta-comprobando", explorar::cuenta_comprobando),
    ("cuenta-fallo", explorar::cuenta_fallo),
    ("cuentas", explorar::cuentas),
    ("lentas", ritmo::lentas),
    ("lentas-ficha", ritmo::lenta),
    ("lentas-su-limite", ritmo::con_su_limite),
    ("acceso-pide", ritmo::pide_usuario),
    ("acceso-cuadro", ritmo::acceso),
    ("acceso-probando", ritmo::acceso_probando),
    ("acceso-mal", ritmo::acceso_mal),
    ("acceso-en-claro", ritmo::acceso_en_claro),
    ("acceso-guardados", ritmo::accesos),
    ("modelos-sin-cuenta", explorar::buscar_sin_cuenta),
    ("resultado-civitai", explorar::resultado_civitai),
    (
        "resultado-civitai-entera",
        explorar::resultado_civitai_entera,
    ),
    ("resultado-civitai-llega", explorar::resultado_civitai_llega),
    ("resultado-huggingface", explorar::resultado_huggingface),
    (
        "resultado-huggingface-entera",
        explorar::resultado_huggingface_entera,
    ),
    (
        "resultado-civitai-en-ingles",
        explorar::resultado_civitai_en_ingles,
    ),
    ("musica", musica::discos),
    ("musica-vacia", musica::vacia),
    ("musica-artistas", musica::artistas),
    ("musica-canciones", musica::canciones),
    ("musica-una-cancion", musica::una_cancion),
    ("musica-generos", musica::generos),
    ("musica-decadas", musica::decadas),
    ("musica-compositores", musica::compositores),
    ("musica-listas", musica::las_listas),
    ("musica-libros", musica::libros),
    ("musica-podcast", musica::podcast),
    ("musica-podcast-buscando", musica::podcast_buscando),
    ("musica-podcast-abierto", musica::podcast_abierto),
    ("musica-disco", musica::disco),
    ("musica-diez-mil", musica::diez_mil),
    ("musica-lista-nueva", musica::lista_nueva),
    ("musica-etiquetas", musica::etiquetas),
    ("musica-etiquetas-varias", musica::etiquetas_de_varias),
    ("musica-entera", musica::entera),
    ("musica-entera-foto", musica::entera_con_foto),
    ("musica-entera-pausa", musica::entera_en_pausa),
    ("musica-entera-cola", musica::entera_cola),
    ("musica-entera-ordenando", musica::entera_ordenando),
    ("musica-entera-sin-letra", musica::entera_sin_letra),
    ("musica-entera-letra", musica::entera_letra_abierta),
    ("musica-entera-sonido", musica::entera_sonido),
    ("musica-entera-dormir", musica::entera_dormir),
    ("musica-libro", musica::libro),
    ("musica-barra", musica::barra),
    ("musica-barra-cola", musica::barra_cola),
    ("musica-barra-ayer", musica::barra_de_ayer),
    ("musica-ventanita", musica::ventanita),
    ("casa-apagada", casa::apagada),
    ("casa-buscando", casa::buscando),
    ("casa-nadie", casa::nadie),
    ("casa-sin-wifi", casa::sin_wifi),
    ("casa-con-gente", casa::con_gente),
    ("casa-uno-es-mio", casa::uno_es_mio),
    ("casa-iguales", casa::iguales),
    ("casa-iguales-con-algo", casa::iguales_con_algo),
    ("casa-enlaces", casa::enlaces),
    ("casa-enlace-antes", casa::enlace_antes),
    ("casa-enlace-copiado", casa::enlace_copiado),
    ("casa-enlace-mal", casa::enlace_mal),
    ("casa-mandando", casa::mandando),
    ("casa-esperando", casa::esperando),
    ("casa-recibiendo", casa::recibiendo),
    ("casa-rechazado", casa::rechazado),
    ("casa-piden", casa::piden),
    ("casa-pide-un-navegador", casa::pide_un_navegador),
    ("casa-piden-sin-cuadro", casa::piden_sin_cuadro),
    ("casa-mandan-un-enlace", casa::mandan_un_enlace),
    ("casa-numero", casa::numero),
    ("casa-numero-mal", casa::numero_mal),
    ("casa-numero-confirmar", casa::numero_confirmar),
    ("casa-numero-agotado", casa::numero_agotado),
    ("casa-escribir", casa::escribir),
    ("casa-escribir-a-medias", casa::escribir_a_medias),
    ("casa-escribir-mal", casa::escribir_mal),
    ("casa-escribir-comprobando", casa::escribir_comprobando),
    ("casa-escribir-espera", casa::escribir_espera),
    ("casa-escribir-agotado", casa::escribir_agotado),
    ("casa-escribir-caducado", casa::escribir_caducado),
    ("casa-emparejados", casa::emparejados),
    ("casa-a-quien", casa::a_quien),
    ("casa-a-quien-apagada", casa::a_quien_apagada),
    ("casa-a-quien-sin-wifi", casa::a_quien_sin_wifi),
    ("casa-clave", casa::clave),
    ("casa-clave-vacia", casa::clave_vacia),
    ("casa-direccion", casa::direccion),
    ("casa-direccion-vacia", casa::direccion_vacia),
    ("casa-nombre", casa::nombre),
    ("casa-moviles", casa::moviles),
    ("casa-emparejar-movil", casa::emparejar_movil),
    ("casa-emparejar-por-nombre", casa::emparejar_por_nombre),
    ("casa-aceptar-movil", casa::aceptar_movil),
    ("casa-fuera-lista", casa::fuera_lista),
    ("casa-fuera-preparando", casa::fuera_preparando),
    ("casa-fuera-fallo", casa::fuera_fallo),
    ("casa-emparejar-desde-fuera", casa::emparejar_desde_fuera),
    ("casa-aceptar-desde-fuera", casa::aceptar_desde_fuera),
    ("casa-emparejar-lector", casa::emparejar_lector),
    ("casa-aceptar-lector", casa::aceptar_lector),
    ("casa-invitado", casa::invitado),
    (
        "casa-recibir-de-un-navegador",
        casa::recibir_de_un_navegador,
    ),
    ("casa-recibir-en-otra-red", casa::recibir_en_otra_red),
    ("casa-invitacion-viva", casa::invitacion_viva),
    ("casa-se-lo-llevan", casa::se_lo_llevan),
    ("casa-rezagados", casa::rezagados),
    ("carpetas-vacia", carpetas::vacia),
    ("carpetas-lista", carpetas::lista),
    ("carpetas-preparando", carpetas::preparando),
    ("carpetas-en-marcha", carpetas::en_marcha),
    ("carpetas-llevado", carpetas::llevado),
    ("carpetas-apartados", carpetas::apartados),
    ("carpetas-a-cualquiera", carpetas::a_cualquiera),
    ("carpetas-sin-vpn", carpetas::sin_vpn),
    ("carpetas-vpn-caida", carpetas::vpn_caida),
    ("carpetas-por-proxy", carpetas::por_proxy),
    ("carpetas-elegir-por-proxy", carpetas::elegir_por_proxy),
    ("carpetas-no-esta", carpetas::no_esta),
    ("carpetas-disco-fuera", carpetas::disco_fuera),
    ("carpetas-de-otro", carpetas::de_otro),
    ("carpetas-de-otro-bajando", carpetas::de_otro_bajando),
    ("carpetas-elegir", carpetas::elegir),
    (
        "carpetas-elegir-a-cualquiera",
        carpetas::elegir_a_cualquiera,
    ),
    ("carpetas-elegir-documentos", carpetas::elegir_documentos),
    ("carpetas-elegir-por-la-vpn", carpetas::elegir_por_la_vpn),
    ("carpetas-una-sola", carpetas::una_sola),
    ("carpetas-mandar", carpetas::mandar),
    ("carpetas-mandado", carpetas::mandado),
    ("carpetas-entregado", carpetas::entregado),
    ("carpetas-invitar", carpetas::invitar),
    ("carpetas-la-invitacion", carpetas::la_invitacion),
    (
        "carpetas-la-invitacion-en-qr",
        carpetas::la_invitacion_en_qr,
    ),
    ("carpetas-abrir-invitacion", carpetas::abrir_invitacion),
    ("continuar", recordar::varias),
    ("continuar-una", recordar::una),
    ("continuar-muchas", recordar::muchas),
    ("continuar-nombres", recordar::nombres_larguisimos),
    ("continuar-sin-imagen", recordar::sin_red),
    ("continuar-vaciar", recordar::vaciar),
    ("continuar-adultos", recordar::adultos),
    ("continuar-plataformas", recordar::plataformas),
    ("reproductor-llegando", recordar::llegando),
    ("reproductor-saltando", recordar::saltando),
    ("reproductor-web-fallo", recordar::la_web_no_deja),
    ("flotante-llegando", recordar::llegando_flotante),
    ("reproductor-previa", recordar::previa),
    ("reproductor-previa-tiempo", recordar::previa_solo_tiempo),
    ("reproductor-velocidad", recordar::velocidad),
    ("flotante-previa", recordar::previa_flotante),
    ("conversaciones", recordar::conversaciones),
    ("conversaciones-sin-leer", recordar::conversaciones_sin_leer),
    ("conversaciones-vacia", recordar::conversaciones_vacia),
    ("conversaciones-leyendo", recordar::conversaciones_leyendo),
    (
        "conversaciones-renombrar",
        recordar::conversaciones_renombrar,
    ),
    ("conversaciones-borrar", recordar::conversaciones_borrar),
    ("asistente-reabierta-con-pasado", recordar::reabierta),
    ("asistente-privado", recordar::en_privado),
    ("conversacion-larga", quinta::conversacion_larga),
    ("router-apagado", quinta::router_apagado),
    ("router-a-mano", quinta::router_a_mano),
    ("errores-de-mas", quinta::errores_de_mas),
    ("errores", quinta::errores),
    ("errores-uno", quinta::error_de_un_alta),
    ("error-a-la-vista", quinta::error_a_la_vista),
    ("errores-de-cada-clase", quinta::errores_de_cada_clase),
    ("errores-muchos", quinta::errores_muchos),
    ("archivo-movido", quinta::archivo_movido),
    ("desinstalar", recordar::desinstalar),
    ("desinstalar-abierto", recordar::desinstalar_abierto),
    ("desinstalar-hecho", recordar::desinstalar_hecho),
    ("despedida", recordar::despedida),
    ("despedida-router", recordar::despedida_del_router),
    ("despedida-quitando", recordar::despedida_quitando),
    ("despedida-hecha", recordar::despedida_hecha),
    ("despedida-queda", recordar::despedida_queda),
    ("soltado", biblioteca::soltado),
    ("soltado-varios", biblioteca::soltado_varios),
    ("soltado-juego", biblioteca::soltado_juego),
    ("cine-sin-subtitulos", cine::sin_subtitulos),
    ("cine-del-sonido", cine::del_sonido),
    ("cine-oyendo", cine::oyendo),
    ("cine-de-otro-archivo", cine::de_otro_archivo),
    ("cine-soltar-encima", cine::soltar_encima),
    ("ajustes-programas", recordar::ajustes_programas),
    ("compras", compras::lista),
    ("compras-elegidas", compras::elegidas),
    ("compras-ficha", compras::ficha),
    ("compras-ficha-nueva", compras::ficha_nueva),
    ("compras-sin-entrar", compras::sin_entrar),
    ("compras-entrando", compras::entrando),
    ("compras-no-entra", compras::no_entra),
    ("compras-cargando", compras::cargando),
    ("compras-nada", compras::nada),
    ("compras-caducada", compras::caducada),
    ("compras-guardar", compras::guardar),
    ("compras-guardar-sin-disco", compras::guardar_sin_disco),
    ("juegos", juegos::escaparate),
    ("juegos-cargando", juegos::cargando),
    ("juegos-vacio", juegos::vacio),
    ("juegos-sin-red", juegos::sin_red),
    ("juegos-largo", juegos::largo),
    ("juegos-bajando", juegos::escaparate_bajando),
    ("juegos-resultados", juegos::resultados),
    ("juego", juegos::ficha),
    ("juego-bajando", juegos::ficha_bajando),
    ("juego-fallo", juegos::ficha_fallo),
    ("juego-sin-permiso", juegos::sin_permiso),
    ("juego-regalo", juegos::ficha_regalo),
    ("juego-no-consta", juegos::no_consta),
    ("juego-descargado", juegos::descargado),
    ("juego-quitar", juegos::quitar),
    ("juego-quitar-abierto", juegos::quitar_abierto),
    ("windows-bajado", juegos::windows_bajado),
    ("windows-para-mac", juegos::windows_para_mac),
    ("windows-mast", juegos::windows_mast),
    ("windows-firma", juegos::windows_firma),
    ("windows-cual", juegos::windows_cual),
    ("windows-a-solas", juegos::windows_a_solas),
    ("windows-poner", juegos::windows_poner),
    ("windows-internet", juegos::windows_internet),
    ("windows-internet-vpn", juegos::windows_internet_vpn),
    ("windows-paso", juegos::windows_paso),
    ("windows-abierto", juegos::windows_abierto),
    ("windows-cerrado", juegos::windows_cerrado),
    ("windows-cerrado-vpn", juegos::windows_cerrado_vpn),
    ("windows-cerrado-proxy", juegos::windows_cerrado_proxy),
    ("windows-no-va", juegos::windows_no_va),
    ("windows-imposible", juegos::windows_imposible),
    ("windows-falta-macos", juegos::windows_falta_macos),
    ("windows-que-le-pasa", juegos::windows_que_le_pasa),
    ("windows-como-queda", juegos::windows_como_queda),
    ("windows-sin-arreglo", juegos::windows_sin_arreglo),
    ("windows-ajustes", juegos::windows_ajustes),
    ("windows-quitar", juegos::windows_quitar),
    ("recursos", material::recursos),
    ("recursos-texturas", material::recursos_texturas),
    ("recurso-ficha", material::recurso_ficha),
    ("recursos-sin-permiso", material::recursos_sin_permiso),
    ("android", material::android),
    ("descarga-con-recibo", material::descarga_con_recibo),
    ("letra-ajustes", aspecto::letra_ajustes),
    ("letra-fuentes", aspecto::letra_fuentes),
    ("letra-asistente-fuentes", aspecto::letra_asistente_fuentes),
    ("letra-ficha", aspecto::letra_ficha),
    ("letra-descargas", aspecto::letra_descargas),
    ("compacta-resultados", aspecto::compacta_resultados),
    ("compacta-descargas", aspecto::compacta_descargas),
    ("ajustes-buscar", aspecto::ajustes_buscar),
    ("ajustes-fichas", aspecto::ajustes_fichas),
    ("ajustes-buscar-nada", aspecto::ajustes_buscar_nada),
    ("ajustes-paginas", aspecto::ajustes_paginas),
    ("ajustes-explicado", aspecto::ajustes_explicado),
    ("ajustes-por-la-vpn", aspecto::ajustes_por_la_vpn),
];

/// Las escenas que piden las pruebas: todas o, con `UNDALOAD_ESCENA`, las que empiezan por alguno de sus
/// nombres, separados por comas (`noche,lote`). Uno que no es de ninguna es una errata y no un acierto.
pub fn elegidas() -> Vec<Escena> {
    let pedidas = std::env::var("UNDALOAD_ESCENA").unwrap_or_default();
    elegir(&pedidas).unwrap_or_else(|falta| panic!("UNDALOAD_ESCENA: {falta}"))
}

fn elegir(pedidas: &str) -> Result<Vec<Escena>, String> {
    let pedidas: Vec<&str> = pedidas
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let faltan: Vec<&str> = pedidas
        .iter()
        .filter(|p| !ESCENAS.iter().any(|(n, _)| n.starts_with(**p)))
        .copied()
        .collect();
    if !faltan.is_empty() {
        return Err(format!(
            "ninguna escena empieza por «{}»",
            faltan.join("», «")
        ));
    }
    Ok(ESCENAS
        .iter()
        .filter(|(n, _)| pedidas.is_empty() || pedidas.iter().any(|p| n.starts_with(p)))
        .copied()
        .collect())
}

/// Resultado de ejemplo; el título decide su infohash.
pub fn resultado(
    titulo: &str,
    source: SourceKind,
    category: Category,
    gib: u64,
    seeders: u64,
) -> Resultado {
    let semilla = titulo.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    let hex = format!("{semilla:016x}").repeat(3);
    let mut hit = SearchHit {
        title: titulo.to_owned(),
        source,
        category,
        category_code: None,
        infohash: InfoHash::from_hex(&hex[..40]),
        magnet: None,
        torrent_url: None,
        descarga_directa: None,
        idioma: undaload_sources::idioma::detectar(titulo),
        trackers: vec![],
        size: Some(gib * GIB + semilla % GIB),
        seeders: Some(seeders),
        leechers: Some(seeders / 9),
        file_count: Some(3),
        grabs: None,
        added: Some(1_790_000_000 - (semilla % 40_000_000) as i64),
        imdb_id: None,
        sha256s: vec![],
        quality: None,
        source_url: None,
        private: false,
        trusted: None,
        tambien_en: vec![],
        video: None,
        procedencia: Default::default(),
    };
    hit.ensure_magnet();
    let ficha = undaload_sources::obra::leer(&hit.title, hit.category);
    Resultado {
        hit,
        score: 0.0,
        proyecto: None,
        juego: None,
        archivos: vec![],
        ficha,
        otros_nombres: vec![],
        aviso: None,
        gente: crate::recuento::Cuenta::default(),
    }
}

fn equipo(s: &mut State) {
    s.motores = vec![EngineKind::Rqbit];
    s.disco = Some((452 * GIB, 994 * GIB));
    s.puertos = Some(Puertos {
        bien: true,
        texto: "Los torrents ya están abiertos en el router con UPnP: 42011 TCP. Ya te pueden encontrar desde fuera."
            .into(),
        guia: None,
        falta_permiso: None,
        id_alta: None,
        mudanza: None,
        filtrada: false,
        cortafuegos: false,
        delante: None,
        partes: crate::state::Partes {
            torrents: crate::state::Llegan::Si,
            ..Default::default()
        },
    });
    s.preferencias.recientes = ["Metrópolis 1927", "Nina Simone", "Blender"]
        .map(str::to_owned)
        .to_vec();
    s.preferencias.series = vec!["Silo".into(), "The Last of Us".into()];
    s.significado = EstadoSignificado::Listo;
    for c in [
        Componente::Amule,
        Componente::Antivirus,
        Componente::Firmas,
        Componente::Reproductor,
    ] {
        s.componentes.insert(c, EstadoComponente::Listo);
    }
    s.motores.push(EngineKind::Amule);
    s.modelo = Modelo::Listo;
    s.equipo = Some(MachineFacts {
        disk_free_gib: Some(452.0),
        ..MachineFacts::de_este_mac().clone()
    });
    s.abiertos = Some(quinta::abiertos());
}

fn con_busqueda(s: &mut State, texto: &str, brutos: Vec<Resultado>, respuesta: Respuesta) {
    equipo(s);
    // Estas escenas son de la lista; las de por obra están en `entera`.
    s.preferencias.por_obra = false;
    s.consulta = rune::TextEdit::new(texto);
    s.busqueda = Some(Busqueda {
        id: 1,
        texto: texto.to_owned(),
        filtros: Filtros::default(),
        fuentes: FUENTES.iter().map(|k| (*k, respuesta.clone())).collect(),
        brutos,
        ..Busqueda::default()
    });
    s.reordenar();
}

/// Una descarga con esa huella, para probar con ella.
#[cfg(test)]
pub(crate) fn bajada(id: &str, nombre: &str, progreso: f64) -> Transferencia {
    recordar::bajada(id, EngineKind::Rqbit, nombre, progreso)
}

/// Unas cuantas películas, para probar con ellas.
#[cfg(test)]
pub(crate) fn muestras_de_peliculas() -> Vec<Resultado> {
    peliculas()
}

fn peliculas() -> Vec<Resultado> {
    [
        ("Metropolis (1927) Restored 1080p BluRay x265", 6, 412),
        ("Metropolis 1927 The Complete Metropolis 2160p", 31, 96),
        ("Metropolis 1927 Castellano 720p", 2, 58),
        ("Nosferatu (1922) 1080p BluRay FLAC", 9, 203),
        ("Nosferatu 1922 Spanish Restored 1080p", 4, 31),
        ("El gabinete del doctor Caligari (1920) 4K", 18, 74),
        ("The General (1926) Buster Keaton 1080p", 7, 188),
        ("Safety Last! (1923) Harold Lloyd 1080p", 5, 47),
        ("Un perro andaluz (1929) Luis Bunuel", 0, 12),
        ("Haxan (1922) Criterion 1080p", 8, 66),
        ("A Trip to the Moon (1902) Color Restored", 0, 141),
        ("Sherlock Jr (1924) 1080p", 3, 0),
    ]
    .map(|(t, g, s)| resultado(t, SourceKind::OTRA_DE_MUESTRA, Category::Movies, g, s))
    .to_vec()
}

fn buscando(s: &mut State) {
    con_busqueda(s, "cine mudo", vec![], Respuesta::Esperando);
}

fn resultados(s: &mut State) {
    con_busqueda(s, "cine mudo", peliculas(), Respuesta::Lista(12));
    if let Some(busqueda) = &mut s.busqueda
        && let Some(ultima) = busqueda.fuentes.last_mut()
    {
        ultima.1 = Respuesta::Fallo("No se pudo conectar".into());
    }
}

/// Solo lo que consta en español.
fn resultados_en_espanol(s: &mut State) {
    resultados(s);
    s.reordenar();
    s.alternar_espanol();
}

/// Buscando en «Todo» han salido unos cuantos de adultos: se dice cuántos y se llega de una pulsación.
fn resultados_adultos_aparte(s: &mut State) {
    let todos = peliculas().into_iter().chain(metropolis_de_adultos(14));
    con_busqueda(s, "metropolis", todos.collect(), Respuesta::Lista(12));
}

fn resultados_solo_de_adultos(s: &mut State) {
    let suyos = metropolis_de_adultos(3).collect();
    con_busqueda(s, "metropolis", suyos, Respuesta::Lista(3));
}

/// Lo mismo, con lo de adultos entre lo demás.
fn resultados_con_adultos(s: &mut State) {
    resultados_adultos_aparte(s);
    crate::adultos::elegir(s, crate::adultos::Adultos::ConLoDemas);
}

fn metropolis_de_adultos(cuantos: usize) -> impl Iterator<Item = Resultado> {
    (1..=cuantos).map(|i| {
        let titulo = format!("Metropolis para mayores, vol. {i}");
        resultado(
            &titulo,
            SourceKind::OTRA_DE_MUESTRA,
            Category::Adult,
            1,
            40 - i as u64,
        )
    })
}

/// Se ha pulsado la fuente de uno: solo lo suyo, y arriba cómo volver a verlo todo.
fn resultados_una_fuente(s: &mut State) {
    resultados(s);
    let fuentes = [SourceKind::InternetArchive, SourceKind::DE_MUESTRA];
    if let Some(b) = &mut s.busqueda {
        for (r, fuente) in b.brutos.iter_mut().zip(fuentes.iter().cycle()) {
            r.hit.source = *fuente;
        }
    }
    s.soltar_orden();
    s.solo_de_fuente(fuentes[0]);
}

/// Buscando películas: detrás de ellas, lo que las fuentes dicen que es otra cosa.
fn resultados_dudosos(s: &mut State) {
    con_busqueda(
        s,
        "metropolis",
        peliculas().into_iter().take(3).collect(),
        Respuesta::Lista(12),
    );
    s.categoria = Some(Category::Movies);
    if let Some(b) = &mut s.busqueda {
        b.categoria = s.categoria;
        b.de_otra = [
            ("Metropolis Soundtrack FLAC", Category::Music),
            ("Metropolis Magazine 1927-01.pdf", Category::Libros),
            ("Dream Theater - Metropolis Pt. 2", Category::Music),
            ("Tokyo Metropolis Simulator", Category::Games),
        ]
        .into_iter()
        .map(|(titulo, clase)| resultado(titulo, SourceKind::DE_MUESTRA, clase, 1, 6))
        .collect();
    }
    s.reordenar();
}

fn resultados_dudosos_a_la_vista(s: &mut State) {
    resultados_dudosos(s);
    crate::mas::alternar_dudosos(s);
}

/// Un juego inventado en varias fuentes: una con muchas copias, lo de eD2k por cientos y una copia que dan dos.
fn mar_abierto(s: &mut State) {
    let juego = |titulo: &str, fuente, gente| resultado(titulo, fuente, Category::Games, 3, gente);
    let mut lista = vec![
        juego(
            "Mar abierto (v2.3 + 2 DLC + MULTi9)",
            SourceKind::InternetArchive,
            64,
        ),
        juego("Mar abierto [PC Game]", SourceKind::InternetArchive, 12),
        juego("Mar abierto · demo para Mac.dmg", SourceKind::ItchIo, 0),
        juego("Mar abierto (Patch 1.03)", SourceKind::DE_MUESTRA, 210),
    ];
    lista[0].hit.tambien_en = vec![SourceKind::DE_MUESTRA];
    lista.extend((1..12).map(|i| {
        let titulo = format!("Mar abierto: la isla {i} (v1.{i:02})");
        juego(&titulo, SourceKind::DE_MUESTRA, 90 - i)
    }));
    let mut de_la_red = |titulo: String, gente| {
        let mut r = resultado(&titulo, SourceKind::Ed2k, Category::Otros, 2, gente);
        r.hit.infohash = None;
        lista.push(r);
    };
    for i in 1..150 {
        de_la_red(format!("Mar abierto - partida {i}.zip"), 1 + i % 7);
    }
    de_la_red("setup_mar_abierto_2.3_(64bit)_(8362)-15.bin".to_owned(), 1);
    de_la_red(
        "[torrent sitio.org] Mar abierto (2023) - Mar abierto/bin/x64/marea.dll".to_owned(),
        297,
    );
    con_busqueda(s, "mar abierto", lista, Respuesta::Lista(12));
    s.categoria = Some(Category::Games);
    if let Some(b) = &mut s.busqueda {
        b.categoria = s.categoria;
    }
    s.reordenar();
}

/// Ordenado por fuente: cada una con su cabecera.
fn resultados_por_fuente(s: &mut State) {
    mar_abierto(s);
    s.orden = crate::state::Orden::Fuente;
    s.soltar_orden();
}

/// Muchos, de muchas fuentes, con de todo: de los que lo dicen y de los que se lo callan.
pub(crate) fn de_muchas_fuentes(cuantos: usize, fuentes: &[SourceKind]) -> Vec<Resultado> {
    const DIA: i64 = 24 * 60 * 60;
    let ahora = crate::consultor::ahora();
    let marcas = [
        "1080p Castellano",
        "720p",
        "2160p MULTi",
        "English 1080p.mkv",
        "",
    ];
    (0..cuantos)
        .map(|i| {
            let mut r = resultado(
                &format!(
                    "El maquinista de La General {i:03} (1926) {}",
                    marcas[i % 5]
                ),
                fuentes[i % fuentes.len()],
                Category::Movies,
                1 + (i * 7 % 40) as u64,
                (i * 13 % 320) as u64,
            );
            r.hit.added = (i % 4 != 3).then(|| ahora - (i as i64 * 5 % 700) * DIA);
            if i % 9 == 0 {
                r.hit.size = None;
            }
            if i % 6 == 0 {
                r.hit.tambien_en = vec![fuentes[(i + 1) % fuentes.len()]];
            }
            r
        })
        .collect()
}

/// Series con una VPN elegida: eD2k no participa y ninguna fuente las tiene.
fn sin_nadie(s: &mut State) {
    s.categoria = Some(Category::Tv);
    con_busqueda(s, "la isla del faro", Vec::new(), Respuesta::Lista(0));
    if let Some(b) = &mut s.busqueda {
        b.categoria = s.categoria;
        b.fuentes.clear();
        b.sin_preguntar = vec![(SourceKind::Ed2k, crate::state::SinPreguntar::PorLaVpn)];
    }
}

fn para_filtrar(s: &mut State) {
    const SIN_RED: SourceKind = SourceKind::Gallica;
    use SourceKind::{
        AcademicTorrents, Ed2k, InternetArchive, LibriVox, LinuxTracker, Nasa, PeerTube,
        WikimediaCommons, Zenodo,
    };
    let lista = de_muchas_fuentes(
        412,
        &[
            InternetArchive,
            WikimediaCommons,
            LinuxTracker,
            AcademicTorrents,
            LibriVox,
            SourceKind::Gutenberg,
            SourceKind::Wikisource,
            SourceKind::Incompetech,
            SourceKind::Imslp,
            Nasa,
            Zenodo,
            Ed2k,
            PeerTube,
        ],
    );
    con_busqueda(
        s,
        "el maquinista de la general",
        lista,
        Respuesta::Lista(32),
    );
    if let Some(b) = &mut s.busqueda {
        b.fuentes
            .push((SIN_RED, Respuesta::Fallo("sin red".into())));
    }
    s.reordenar();
}

/// Tres marcados con ⌘: sale la barra, y sus casillas ocupan el sitio de los dibujos.
fn resultados_marcados(s: &mut State) {
    resultados(s);
    let claves: Vec<String> = s
        .lineas
        .iter()
        .map(|&linea| s.clave_de_linea(linea))
        .take(4)
        .collect();
    for i in [0, 1, 3] {
        crate::marcados::tocar(s, &claves[i], crate::biblioteca::Toque::Suma);
    }
}

/// Con dos filtros puestos: sus fichas y cuántos quedan.
fn resultados_filtrados(s: &mut State) {
    use crate::criba::Por;
    para_filtrar(s);
    let otra = SourceKind::Nasa;
    s.cribar(Por::Fuente, |c| {
        c.fuentes = vec![SourceKind::InternetArchive, otra]
    });
    s.cribar(Por::Tamano, |c| c.tamano.hasta = Some(20_000_000_000));
}

fn filtrar_por_fuente(s: &mut State) {
    resultados_filtrados(s);
    s.abrir_filtros(Some(crate::criba::Columna::Fuente));
}

fn filtrar_por_calidad(s: &mut State) {
    para_filtrar(s);
    s.abrir_filtros(Some(crate::criba::Columna::Calidad));
}

fn filtrar_por_tamano(s: &mut State) {
    resultados_filtrados(s);
    s.abrir_filtros(Some(crate::criba::Columna::Tamano));
}

fn filtrar_por_todo(s: &mut State) {
    resultados_filtrados(s);
    s.abrir_filtros(None);
}

/// Un filtro que no deja ninguno: cuál es, y cómo quitarlo.
fn filtros_sin_nada(s: &mut State) {
    use crate::criba::Por;
    para_filtrar(s);
    s.cribar(Por::Tamano, |c| c.tamano.hasta = Some(1_000));
}

/// Con una desplegada.
fn resultados_por_fuente_entera(s: &mut State) {
    resultados_por_fuente(s);
    s.desplegar_fuente(SourceKind::DE_MUESTRA);
}

/// Lo que es un trozo o una pieza de otra cosa, a petición.
fn resultados_sueltos(s: &mut State) {
    mar_abierto(s);
    if let Some(b) = &mut s.busqueda {
        b.brutos
            .retain(|r| !r.hit.title.contains("isla") && !r.hit.title.ends_with(".zip"));
    }
    s.reordenar();
    crate::mas::alternar_dudosos(s);
}

/// Todo lo que ha llegado se ha apartado.
fn resultados_nada_claro(s: &mut State) {
    resultados_dudosos(s);
    if let Some(b) = &mut s.busqueda {
        b.brutos.clear();
    }
    s.reordenar();
}

/// eD2k: series de fotos numeradas entre vídeos y archivos que nadie ha clasificado.
fn resultados_fotos(s: &mut State) {
    let suelto = |titulo: &str, clase, gente| {
        let mut r = resultado(titulo, SourceKind::Ed2k, clase, 1, gente);
        // Cada archivo, con su huella: es lo que lo distingue de los demás.
        let huella = titulo
            .bytes()
            .fold(7_u128, |h, b| h.wrapping_mul(257) + u128::from(b));
        r.hit.magnet = Some(format!("ed2k://|file|{titulo}|1|{huella:032X}|/"));
        r.hit.infohash = None;
        r
    };
    let mut brutos: Vec<Resultado> = (1..=40)
        .map(|i| {
            let mut foto = suelto(&format!("Metropolis-{i:02}.jpg"), Category::Otros, 60);
            foto.hit.size = Some(400_000 + i * 1_000);
            foto
        })
        .collect();
    brutos.extend([
        suelto("Metropolis (1927) restaurada.avi", Category::Movies, 12),
        suelto("Metropolis extras.rar", Category::Otros, 3),
        suelto("Metropolis guion.pdf", Category::Libros, 2),
        suelto("Metropolis cartel.png", Category::Otros, 8),
        suelto("Metropolis.iso", Category::Otros, 1),
    ]);
    con_busqueda(s, "metropolis", brutos, Respuesta::Lista(45));
}

fn resultados_errata(s: &mut State) {
    con_busqueda(
        s,
        "metropolis",
        peliculas().into_iter().take(3).collect(),
        Respuesta::Lista(12),
    );
    s.consulta = rune::TextEdit::new("metropils");
    if let Some(b) = &mut s.busqueda {
        b.errata = Some(crate::state::Errata {
            escrito: "metropils".to_owned(),
            corregido: "metrópolis".to_owned(),
        });
    }
}

/// Nombres difíciles de leer: con puntos, en japonés, sin año, con varios idiomas, larguísimos, de
/// series y de música. Una obra llega ya abierta.
fn resultados_nombres(s: &mut State) {
    let lista = [
        (
            "Pans.Labyrinth.2006.MULTi.2160p.UHD.BluRay.x265.DTS-HD.MA.5.1-GRP",
            Category::Movies,
            58,
            640,
        ),
        (
            "Pan's Labyrinth (2006) 1080p Castellano",
            Category::Movies,
            9,
            212,
        ),
        ("Pans Labyrinth 2006 HDCAM", Category::Movies, 2, 40),
        ("千と千尋の神隠し (2001) 1080p", Category::Movies, 11, 18),
        (
            "Show.Name.S02E05.720p.WEB.Dual.Latino",
            Category::Tv,
            1,
            33,
        ),
        ("La Casa de Papel 3x04 [HDTV 720p][Cap.304]", Category::Tv, 1, 4),
        ("Nosferatu restaurada", Category::Movies, 3, 2),
        (
            "Kevin MacLeod - Royalty Free Music, the Complete Collection of Everything Ever Published [FLAC]",
            Category::Music,
            4,
            12,
        ),
        ("Cien años de soledad - Gabriel García Márquez.epub", Category::Libros, 0, 7),
        ("ubuntu-26.04-desktop-amd64.iso", Category::Programas, 6, 0),
        ("Qwen3.8-27B-Instruct-Q4_K_M.gguf", Category::Modelos, 16, 51),
    ]
    .map(|(t, c, g, n)| resultado(t, SourceKind::OTRA_DE_MUESTRA, c, g, n))
    .to_vec();
    con_busqueda(s, "laberinto", lista, Respuesta::Lista(12));
    let con_copias = s.grupos.iter().find(|g| g.copias.len() > 1);
    if let Some(clave) = con_copias.map(|g| g.clave.clone()) {
        programas::con_sus_copias(s, &clave);
    }
}

/// La ficha de una obra con más copias.
fn detalle_versiones(s: &mut State) {
    resultados(s);
    s.abierto = s
        .grupos
        .iter()
        .find(|g| g.copias.len() > 2)
        .map(|g| s.resultados[g.recomendada].clone());
}

/// Episodios de series: una ya se sigue y las otras se pueden seguir desde su fila.
fn resultados_serie(s: &mut State) {
    let lista = [
        ("Silo S03E04 1080p WEB h264", 3, 214),
        ("Severance S03E01 1080p WEB h264", 2, 388),
        ("The Expanse S01E01 720p", 1, 41),
    ]
    .map(|(titulo, gib, gente)| {
        resultado(
            titulo,
            SourceKind::DE_MUESTRA_CON_AVISOS,
            Category::Tv,
            gib,
            gente,
        )
    })
    .to_vec();
    con_busqueda(s, "serie", lista, Respuesta::Lista(3));
}

/// La ficha de un episodio de una serie que aún no se sigue.
fn detalle_serie(s: &mut State) {
    resultados_serie(s);
    s.abierto = s
        .resultados
        .iter()
        .find(|r| r.hit.title.starts_with("Severance"))
        .cloned();
}

/// La ficha de una serie que ya se sigue.
fn detalle_serie_seguida(s: &mut State) {
    resultados_serie(s);
    s.abierto = s
        .resultados
        .iter()
        .find(|r| r.hit.title.starts_with("Silo"))
        .cloned();
}

fn resultados_musica(s: &mut State) {
    let lista = [
        ("Nina Simone - Little Girl Blue (1958) [FLAC]", 1, 57),
        ("Kevin MacLeod - Royalty Free Music [MP3 320kbps]", 2, 112),
        ("Musopen - Chopin, obra completa [FLAC]", 5, 23),
    ]
    .map(|(titulo, gib, gente)| {
        resultado(titulo, SourceKind::DE_MUESTRA, Category::Music, gib, gente)
    })
    .to_vec();
    con_busqueda(s, "piano", lista, Respuesta::Lista(3));
    s.categoria = Some(Category::Music);
}

/// Antes de empezar algo que no cabe.
fn no_cabe(s: &mut State) {
    resultados(s);
    let libre = 3 * GIB;
    s.disco = Some((libre, 994 * GIB));
    if let Some(r) = s
        .resultados
        .iter()
        .find(|r| r.hit.size > Some(libre))
        .cloned()
    {
        let tamano = r.hit.size.unwrap_or_default();
        let titulo = r.hit.title.clone();
        let pendiente = crate::sitio::Pendiente::Resultado(Box::new(r));
        crate::sitio::preguntar(s, titulo, tamano, libre, pendiente);
    }
}

/// Las demás ya contestaron sin nada; eD2k sigue.
fn ed2k_pendiente(s: &mut State) {
    sin_resultados(s);
    if let Some(b) = &mut s.busqueda {
        b.fuentes
            .push((undaload_sources::SourceKind::Ed2k, Respuesta::Esperando));
    }
}

fn por_tamano(s: &mut State) {
    resultados(s);
    s.orden = crate::state::Orden::Tamano;
    s.reordenar();
}

fn condiciones(s: &mut State) {
    resultados(s);
    if let Some(b) = &mut s.busqueda {
        b.filtros.idioma = Some("es".into());
        b.filtros.max_bytes = Some(10_000_000_000);
    }
    s.reordenar();
}

fn detalle(s: &mut State) {
    resultados(s);
    s.abierto = s.resultados.first().cloned();
    if let Some(abierto) = &mut s.abierto {
        abierto.archivos = vec![
            Archivo {
                nombre: "Metropolis.1927.Castellano.720p.mkv".into(),
                tamano: abierto.hit.size.map(|total| total - 84_000),
                sha256: None,
            },
            Archivo {
                nombre: "Subs/Spanish.srt".into(),
                tamano: Some(84_000),
                sha256: None,
            },
        ];
    }
}

/// La lista ya fija, con algo mejor esperando debajo, y la ficha de una fila que está en varias
/// fuentes.
fn novedades(s: &mut State) {
    resultados(s);
    if let Some(b) = &mut s.busqueda {
        b.texto = "metropolis".into();
        b.asentada = true;
        if let Some(primero) = b.brutos.first_mut() {
            primero.hit.tambien_en = vec![SourceKind::DE_MUESTRA, SourceKind::TERCERA_DE_MUESTRA];
        }
    }
    s.consulta = rune::TextEdit::new("metropolis");
    s.soltar_orden();
    if let Some(b) = &mut s.busqueda {
        b.brutos.push(resultado(
            "Metropolis 1927 Criterion 2160p",
            SourceKind::DE_MUESTRA,
            Category::Movies,
            24,
            2_400,
        ));
    }
    s.reordenar();
    s.abierto = s
        .resultados
        .iter()
        .find(|r| !r.hit.tambien_en.is_empty())
        .cloned();
}

fn pregunta(s: &mut State, nombre: &str, paso: crate::personas::Paso, desde_el_chat: bool) {
    equipo(s);
    s.abrir(Dialogo::Seguir {
        texto: rune::TextEdit::new(nombre),
        paso,
        desde_el_chat,
    });
}

fn seguir_a_alguien(s: &mut State) {
    pregunta(s, "", crate::personas::Paso::Escribir, false);
}

fn seguir_mirando(s: &mut State) {
    pregunta(s, "Nirvana", crate::personas::Paso::Averiguando, false);
}

fn homonimos() -> Vec<undaload_sources::autoria::Ficha> {
    use undaload_sources::autoria::{Clase, Ficha};
    let ficha = |id: &str, dato: &str| Ficha {
        id: id.to_owned(),
        clase: Clase::Artista,
        nombre: "Nirvana".to_owned(),
        dato: dato.to_owned(),
        peso: 100,
    };
    vec![
        ficha(
            "mb:a",
            "Música · grupo · Estados Unidos · desde 1987 · grunge",
        ),
        ficha(
            "mb:b",
            "Música · grupo · Reino Unido · desde 1965 · rock psicodélico de los años sesenta",
        ),
    ]
}

fn seguir_elegir(s: &mut State) {
    let paso = crate::personas::Paso::Elegir(homonimos());
    pregunta(s, "Nirvana", paso, false);
}

fn seguir_elegir_chat(s: &mut State) {
    let paso = crate::personas::Paso::Elegir(homonimos());
    pregunta(s, "Nirvana", paso, true);
}

fn seguir_fallo(s: &mut State) {
    let paso = crate::personas::Paso::Fallo("No encuentro a nadie que se llame «Zxqv»".into());
    pregunta(s, "Zxqv", paso, false);
}

/// Series y personas en el lateral con lo que pasa con cada una, y obras nuevas en Descargas.
fn seguidos(s: &mut State) {
    use crate::motivo::Motivo;
    use crate::personas::{Estreno, Persona, Salida};
    use undaload_sources::autoria::Clase;
    descargas(s);
    s.pantalla = Pantalla::Descargas;
    s.preferencias.series = vec!["Pioneer One".into(), "Caminandes".into()];
    let persona = |id: &str, nombre: &str, dato: &str| Persona {
        id: id.to_owned(),
        nombre: nombre.to_owned(),
        dato: dato.to_owned(),
        desde: 0,
        bajar: id.starts_with("lc:"),
    };
    s.preferencias.personas = vec![
        persona("ol:a", "Cory Doctorow", "Libros"),
        persona("mb:b", "Kevin MacLeod", "Música"),
        persona("yt:c", "Blender", "Canal"),
        persona(
            "lc:https://vimeo.com/channels/a",
            "Cortos de Vimeo",
            "Canal",
        ),
        persona(
            "bq:libros|ursula k. le guin",
            "ursula k. le guin",
            "Búsqueda en Libros",
        ),
    ];
    for (clave, motivo) in [
        ("Pioneer One", Motivo::Ultimo(9)),
        ("Caminandes", Motivo::SinIdioma("español")),
        ("ol:a", Motivo::SinObrasNuevas),
        ("mb:b", Motivo::SinCopias),
    ] {
        s.motivos_seguido.insert(clave.to_owned(), motivo);
    }
    let estreno = |obra: &str, de: &str, titulo: &str, clase, salida| Estreno {
        persona: "x".into(),
        de: de.to_owned(),
        obra: obra.to_owned(),
        titulo: titulo.to_owned(),
        clase,
        salida,
    };
    s.estrenos = vec![
        estreno(
            "1",
            "Blender",
            "PAINT features + Bye 2026! | Blender Today LIVE #294",
            Clase::Canal,
            Salida::Pagina("https://video.blender.org/videos/watch/abc".into()),
        ),
        estreno(
            "2",
            "Kevin MacLeod",
            "Pixelland",
            Clase::Artista,
            Salida::Buscar("Kevin MacLeod Pixelland".into()),
        ),
    ];
}

fn seguidos_ajustes(s: &mut State) {
    seguidos(s);
    s.pantalla = Pantalla::Ajustes;
}

/// La ficha de un disco ofrece seguir a quien lo firma.
fn detalle_musica(s: &mut State) {
    resultados_musica(s);
    s.abierto = s
        .resultados
        .iter()
        .find(|r| r.hit.title.starts_with("Nina"))
        .cloned();
}

/// Un disco de un sello de Internet Archive, con su portada, su autor y su licencia.
fn detalle_musica_archive(s: &mut State) {
    const PORTADA: &str = "https://archive.org/services/img/DDN-001_de_dormitor_001";
    let mut disco = resultado_t198(
        "DDN-001_de_dormitor_001",
        SourceKind::InternetArchive,
        Category::Music,
        "https://archive.org/details/DDN-001_de_dormitor_001",
        None,
        Some("CC BY-ND 3.0"),
        Some("de dormitor"),
    );
    disco.hit.torrent_url = Some(
        "https://archive.org/download/DDN-001_de_dormitor_001/DDN-001_de_dormitor_001_archive.torrent"
            .into(),
    );
    let p = &mut disco.hit.procedencia;
    p.autor_url = Some("https://archive.org/search?query=creator%3A%22de%20dormitor%22".into());
    p.licencia_url = Some("https://creativecommons.org/licenses/by-nd/3.0/".into());
    p.miniatura = Some(PORTADA.into());
    busqueda_t198(s, "de dormitor", Category::Music, vec![disco]);
    s.abierto = s.resultados.first().cloned();
    s.caratulas
        .poner_ejemplo_de_muestra(PORTADA, &recordar::estampa(1));
}

/// Se ha descrito una película en vez de nombrarla.
fn que_sera(s: &mut State, sera: crate::que_titulo::QueSera, con_lista: bool) {
    let lista = if con_lista { peliculas() } else { Vec::new() };
    let hay = lista.len();
    con_busqueda(
        s,
        "la peli muda de la mujer robot",
        lista,
        Respuesta::Lista(hay),
    );
    if let Some(b) = &mut s.busqueda {
        b.que_sera = Some(sera);
    }
}

fn sin_resultados(s: &mut State) {
    con_busqueda(s, "zxqv 1927", vec![], Respuesta::Lista(0));
}

fn sin_resultados_en_su_categoria(s: &mut State) {
    con_busqueda(s, "el faro del norte", vec![], Respuesta::Lista(0));
    s.categoria = Some(Category::Libros);
    if let Some(b) = &mut s.busqueda {
        b.categoria = s.categoria;
    }
}

fn sin_conexion(s: &mut State) {
    let fallo = Respuesta::Fallo("No se pudo conectar".into());
    con_busqueda(s, "metropolis", vec![], fallo);
    s.sin_red = true;
}

/// Lo que explica el pie cuando la app va despacio.
fn conexion_explicada(s: &mut State) {
    modo_tranquilo(s);
    crate::conexion::explicar(s);
}

/// Los torrents abiertos en el router y eD2k no: el pie dice cada cosa, y el cuadro, por qué.
fn conexion_por_partes(s: &mut State) {
    use undaload_engines::puertos::{Diagnostico, Metodo, Protocolo};
    descargas(s);
    s.aviso = None;
    let suyos = [(42_011, Protocolo::Tcp), (42_011, Protocolo::Udp)];
    let mut p = crate::puertos::explicar(
        &Diagnostico {
            ip_externa: Some([203, 0, 113, 9].into()),
            metodo: Some(Metodo::Upnp),
            abiertos: suyos.to_vec(),
            ..Diagnostico::default()
        },
        &suyos,
    );
    crate::puertos::con_ed2k(&mut p, informe_de_ed2k(false));
    s.puertos = Some(p);
    crate::conexion::explicar(s);
}

/// El router no los abre solo y eD2k tiene ID alta: de los torrents no consta.
fn conexion_sin_comprobar(s: &mut State) {
    descargas(s);
    s.aviso = None;
    let mut p = router_cerrado();
    crate::puertos::con_ed2k(&mut p, informe_de_ed2k(true));
    s.puertos = Some(p);
    crate::conexion::explicar(s);
}

fn conexion_puerto_de_otro(s: &mut State) {
    puertos_de_otro(s);
    s.pantalla = Pantalla::Descargas;
    crate::conexion::explicar(s);
}

fn informe_de_ed2k(alta: bool) -> undaload_engines::manager::InformeIdAlta {
    undaload_engines::manager::InformeIdAlta {
        alta,
        baja: !alta,
        kad: Some(undaload_engines::amule::Kad::Abierto),
        otro_amule: None,
        pasos: Vec::new(),
        guia: None,
        permiso: undaload_engines::puertos::Permiso::Concedido,
        mudanza: None,
        los_abre: false,
        reserva: None,
        filtrada: false,
        ocupado: None,
    }
}

/// Los peores datos: títulos sin espacios, larguísimos, sin tamaño ni compartidores, y muchos.
fn extremo(s: &mut State) {
    let mut lista = vec![
        resultado(
            "Una_recopilación_larguísima_de_documentales_sobre_el_fondo_marino_con_comentarios_del_director_y_subtítulos_en_doce_idiomas_edición_definitiva_restaurada",
            SourceKind::OTRA_DE_MUESTRA,
            Category::Tv,
            1_900,
            1_234_567,
        ),
        resultado(
            "深海ドキュメンタリー 🌊 العربية",
            SourceKind::OTRA_DE_MUESTRA,
            Category::Anime,
            0,
            0,
        ),
    ];
    lista[1].hit.size = None;
    lista[1].hit.seeders = None;
    lista[1].hit.added = None;
    for i in 0..240 {
        lista.push(resultado(
            &format!("Documental del océano, episodio {i:03}"),
            SourceKind::OTRA_DE_MUESTRA,
            Category::Tv,
            i % 9,
            i * 7 % 500,
        ));
    }
    con_busqueda(s, "océano", lista, Respuesta::Lista(242));
    s.abierto = s
        .resultados
        .iter()
        .find(|r| r.hit.title.contains('_'))
        .cloned();
}

/// El asistente sin empezar, con ella en un gesto.
fn con_undine(s: &mut State, gesto: Gesto) {
    asistente_vacio(s);
    s.undine.fijar(gesto);
}

/// La portada, ese día y a esa hora en ese país.
fn dia_grande(s: &mut State, pais: &str, dia: (i64, u32, u32), hora: u32) {
    equipo(s);
    s.celebra.hoy = Some(dia);
    s.celebra.hora = Some(hora);
    s.celebra.pais = Some(pais.to_owned());
}

/// Con esa prenda, por su nombre en Ajustes.
fn con_traje(s: &mut State, id: &str) {
    asistente_vacio(s);
    s.undine.fijar_traje(id);
}

/// Y con lo que siente al oír eso.
fn con_humor(s: &mut State, texto: &str) {
    asistente_vacio(s);
    s.undine.fijar_humor(texto);
}

/// Con algo ya hablado, contesta esto último: se la ve decirlo.
fn en_mitad_de_la_charla(s: &mut State, le_dicen: &str, contesta: &str) {
    asistente_vacio(s);
    s.modelo = Modelo::Listo;
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "¿Tengo Metrópolis?"),
        Mensaje::nuevo(
            Rol::Asistente,
            "Sí, la de 1927. La bajaste en octubre y todavía no la has visto.",
        ),
        Mensaje::nuevo(Rol::Usuario, le_dicen),
        Mensaje::nuevo(Rol::Asistente, contesta),
    ]
    .into();
    crate::vista::undine::que_diga_lo_ultimo(s);
}

fn asistente_vacio(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Asistente;
    s.modelo = Modelo::EnReposo;
}

fn asistente(s: &mut State) {
    let mut propuestas = peliculas();
    propuestas.retain(|r| r.hit.title.contains("Metropolis"));
    con_busqueda(s, "Metropolis 1927", propuestas, Respuesta::Lista(3));
    if let Some(busqueda) = &mut s.busqueda {
        busqueda.filtros.max_bytes = Some(10_000_000_000);
    }
    s.pantalla = Pantalla::Asistente;
    s.mensajes = vec![
        Mensaje::nuevo(
            Rol::Usuario,
            "Quiero ver Metrópolis, la de Fritz Lang, en buena calidad pero que no pase de 10 GB",
        ),
        Mensaje {
            busqueda: Some(1),
            ..Mensaje::nuevo(Rol::Asistente, "Busco «Metropolis 1927» · hasta 10 GB.")
        },
    ]
    .into();
    s.reordenar();
}

fn asistente_ver(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Listo;
    let propuesta = |dicho: &str, que| Mensaje {
        propuesta: Some(Propuesta {
            accion: Accion::Descarga(0, que),
            sobre: Some(("aa".to_owned(), "Sintel.2010.2160p".to_owned())),
            enlace: None,
            estado: EstadoPropuesta::Pendiente,
        }),
        ..Mensaje::nuevo(Rol::Asistente, dicho)
    };
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "Ponme Sintel"),
        propuesta("Aquí tienes «Sintel (2010)».", EnDescarga::Ver),
        Mensaje::nuevo(Rol::Usuario, "Mejor en la tele del salón"),
        propuesta(
            "¿Pongo «Sintel (2010)» en la tele?",
            EnDescarga::EnviarATele,
        ),
    ]
    .into();
}

/// Una conversación de otro día, con los resultados que se enseñaron entonces.
fn asistente_reabierta(s: &mut State) {
    asistente_vacio(s);
    let mut dicho = Mensaje::nuevo(Rol::Asistente, "Busco «juego estrategia».".to_owned());
    dicho.resultados = [
        "Estrategia y táctica en los juegos de mesa.pdf",
        "Manual del buen jugador de ajedrez.pdf",
        "Museo de los juegos de Japón.pdf",
        "Ajedrez para niños, primer curso.pdf",
        "Aperturas abiertas explicadas.pdf",
        "Guía de juegos de cartas.pdf",
        "Inteligencia y azar.pdf",
        "Diseñar juegos de estrategia por turnos.pdf",
    ]
    .iter()
    .zip([58, 11, 47, 227, 226, 87, 3, 50])
    .map(|(titulo, decimas)| {
        let mut r = resultado(titulo, SourceKind::Ed2k, Category::Libros, 0, 0);
        r.hit.size = Some(decimas * 100_000);
        r
    })
    .collect();
    dicho.consulta = Some("juego estrategia".to_owned());
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "Un juego de estrategia".to_owned()),
        dicho,
    ]
    .into();
}

/// Lo que se pide ver ya está en la lista: una, varias que encajan y una que aún no se puede ver.
fn asistente_en_lista(s: &mut State) {
    use undaload_brain::acciones::Faena;
    asistente_ver(s);
    let en_lista = |busca: &str, cuales: &[(&str, &str)]| {
        Some(EnLista {
            que: vec![Faena::Ver],
            cuales: cuales
                .iter()
                .map(|(id, n)| ((*id).to_owned(), (*n).to_owned()))
                .collect(),
            busqueda: undaload_brain::assistant::plan(busca),
        })
    };
    s.mensajes.truncate(2);
    s.mensajes[1].texto = "Ya tienes «Sintel (2010)».".to_owned();
    s.mensajes[1].en_lista = en_lista("Sintel", &[]);
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "Ponme Silo"));
    s.mensajes.push(Mensaje {
        en_lista: en_lista(
            "Silo",
            &[
                ("s4", "Silo.S03E04.1080p.WEB.h264"),
                ("s5", "Silo.S03E05.1080p.WEB.h264"),
            ],
        ),
        ..Mensaje::nuevo(Rol::Asistente, "Tienes varias que encajan. ¿Cuál quieres?")
    });
    s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "Pon Metrópolis"));
    s.mensajes.push(Mensaje {
        en_lista: en_lista("Metropolis", &[]),
        ..Mensaje::nuevo(
            Rol::Asistente,
            "Ya tienes «Metropolis (1927)», al 40 %. Todavía no se puede ver: primero tiene que \
             terminar.",
        )
    });
}

/// Han llegado mejores resultados que los que se están leyendo: se ofrecen, no se cambian solos.
fn asistente_mas_nuevos(s: &mut State) {
    asistente(s);
    if let Some(mensaje) = s.mensajes.last_mut() {
        // Lo que se ofrece es para una lista: una obra ya enseña siempre lo último.
        mensaje.entera = None;
        mensaje.resultados.truncate(1);
    }
}

fn asistente_falta(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Falta(24_229_947_872);
}

/// Sin el modelo de Undaload, y con un gestor que tiene dos.
fn asistente_ya_hay(s: &mut State) {
    use undaload_brain::ajenos::Sirve;
    asistente_vacio(s);
    s.modelo = Modelo::Falta(43_800_000_000);
    s.ya_hay.hallados = [
        ("muse-glimmer-1.5-30b", "Muse Glimmer 1.5 30B", Sirve::Si),
        ("mistral-5-nano-95b", "Mistral 5 Nano 95B", Sirve::SinMirar),
    ]
    .map(|(modelo, nombre, sirve)| {
        crate::ya_hay::Hallado::en("http://127.0.0.1:8800/v1", modelo, nombre, sirve)
    })
    .to_vec();
}

/// Se eligió ese, y su programa se ha cerrado.
fn asistente_ya_hay_callado(s: &mut State) {
    asistente_ya_hay(s);
    s.asistente.motor_elegido = true;
    s.asistente.direccion_elegida = Some("http://127.0.0.1:8800/v1".to_owned());
    s.asistente.modelo_elegido = Some("muse-glimmer-1.5-30b".to_owned());
    s.ya_hay.callado = true;
}

fn asistente_ya_hay_callado_charla(s: &mut State) {
    asistente_ya_hay_callado(s);
    let dicho = crate::ya_hay::no_contesta(s).unwrap_or_default();
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "Busca Metrópolis, la de 1927"),
        Mensaje::nuevo(Rol::Fallo, dicho),
    ]
    .into();
}

/// Recién elegido, con lo que se había descargado del otro ocupando sitio.
fn asistente_ya_hay_a_medias(s: &mut State) {
    asistente_ya_hay_callado(s);
    s.ya_hay.callado = false;
    s.ya_hay.a_medias = 1_040_000_000;
}

fn asistente_ligera(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::FaltaLigera(12_400_000_000);
    s.disco = Some((18 * GIB, 994 * GIB));
}

fn asistente_no_cabe(s: &mut State) {
    asistente_falta(s);
    s.disco = Some((3 * GIB, 994 * GIB));
}

fn asistente_bajando(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Bajando(crate::modelo::Descarga {
        hechos: 10_200_000_000,
        total: 27_863_478_848,
        velocidad: 84_000_000.0,
        cual: undaload_brain::eleccion::Calidad::de("IQ3_XXS"),
    });
}

/// En un MacBook Air de 8 GB, antes de empezar y bajando.
fn asistente_falta_pequeno(s: &mut State) {
    asistente_vacio(s);
    s.equipo = Some(MachineFacts {
        ram_gib: 8.0,
        arm64: true,
        chip: Some("Apple M1".to_owned()),
        disk_free_gib: Some(120.0),
        gpu_cores: Some(7),
        macos: Some(undaload_sistema::VersionMac::nueva(27, 2, 1)),
    });
    s.modelo = Modelo::Falta(2_592_693_306);
}

fn asistente_bajando_pequeno(s: &mut State) {
    asistente_falta_pequeno(s);
    s.modelo = Modelo::Bajando(crate::modelo::Descarga {
        hechos: 910_000_000,
        total: 2_592_693_306,
        velocidad: 21_000_000.0,
        cual: Some(undaload_brain::eleccion::Calidad::PEQUENA),
    });
}

fn asistente_impedido(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Impedido(
        "El disco donde guardas los modelos no está conectado: /Volumes/Modelos".into(),
    );
}

fn asistente_falta_macos(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Impedido(
        "Undine necesita macOS 26.0 o posterior y este Mac tiene macOS 15.6.".into(),
    );
}

fn asistente_fallo(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Fallo("No se pudo descargar a Undine: la conexión se cortó.".into());
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "Busca Nosferatu"),
        Mensaje::nuevo(Rol::Fallo, "Undine aún no está instalada."),
    ]
    .into();
}

/// La lista de siempre, con un plan sobre una de ellas en la conversación.
fn con_plan(s: &mut State, dicho: &str, responde: &str, sobre: (&str, &str), obras: &[Faena]) {
    descargas(s);
    s.aviso = None;
    s.pantalla = Pantalla::Asistente;
    s.modelo = Modelo::Listo;
    let (id, nombre) = sobre;
    // La de la escena no está en el disco: basta con que figure terminada y limpia.
    s.transferencias.retain(|t| t.infohash != id);
    s.registro.retain(|d| d.infohash != id);
    s.registro.push(undaload_engines::store::Descarga {
        infohash: id.into(),
        nombre: nombre.into(),
        motor: EngineKind::Directa,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: Some(9 << 30),
        ruta: Some(format!("/tmp/{nombre}")),
    });
    let limpia = Verificacion::Hecha(undaload_engines::verificacion::Resumen {
        analizados: 1,
        motores: vec!["clamscan".into()],
        ..Default::default()
    });
    s.verificaciones.insert(id.into(), limpia);
    let pedidos: Vec<_> = obras
        .iter()
        .map(|o| ((id.to_owned(), nombre.to_owned()), o.clone()))
        .collect();
    let encargo = crate::encargo::proponer(s, &pedidos).ok();
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, dicho),
        Mensaje {
            encargo,
            ..Mensaje::nuevo(Rol::Asistente, responde)
        },
    ]
    .into();
}

const SERIE: (&str, &str) = ("plan", "The Kingdom (Riget) 1994 Complete 1080p.zip");

/// Lo de eD2k se comparte por su nombre: se ofrece una copia.
fn asistente_plan_copia(s: &mut State) {
    con_plan(
        s,
        "Llama Riget a la serie",
        "Le pongo ese nombre.",
        SERIE,
        &[Faena::Renombrar("Riget".into())],
    );
    if let Some(d) = s.registro.iter_mut().find(|d| d.infohash == SERIE.0) {
        d.motor = EngineKind::Amule;
    }
}

fn asistente_plan(s: &mut State) {
    con_plan(
        s,
        "Déjame la serie lista para la tele, y borra el zip",
        "La preparo y luego tiro lo que sobra.",
        SERIE,
        &[
            Faena::Descomprimir,
            Faena::Ordenar,
            Faena::Convertir(None),
            Faena::Papelera,
        ],
    );
}

/// Pone cada paso por donde se diga.
fn marchas(s: &mut State, estado: crate::encargo::Estado, pasos: &[(Marcha, &str)]) {
    let Some(e) = s.encargos.last_mut() else {
        return;
    };
    e.estado = estado;
    for (p, (marcha, nota)) in e.pasos.iter_mut().zip(pasos) {
        p.marcha = *marcha;
        p.nota = (*nota).to_owned();
    }
}

fn asistente_plan_marcha(s: &mut State) {
    asistente_plan(s);
    marchas(
        s,
        crate::encargo::Estado::EnMarcha,
        &[
            (
                Marcha::Hecho,
                "Queda en «The Kingdom (Riget) 1994 Complete 1080p»",
            ),
            (Marcha::Hecho, "Ya estaba ordenada"),
            (Marcha::EnMarcha, ""),
        ],
    );
    if let Some(e) = s.encargos.last_mut() {
        e.pasos[2].avance = Some(0.42);
    }
}

fn asistente_plan_bajando(s: &mut State) {
    asistente_instala(s);
    let Some(id) = s.encargos.last().map(|e| e.id) else {
        return;
    };
    s.transferencias = vec![undaload_engines::Transferencia {
        infohash: "obs".into(),
        nombre: "OBS-Studio-33.0.3-macOS-Apple.dmg".into(),
        progreso: 37.0,
        estado: EstadoDescarga::Descargando,
        tamano: Some(162_000_000),
        motor: EngineKind::Directa,
        velocidad: Some(11_400_000),
        restante: Some(9),
        ruta: None,
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }];
    let proyectos = &mut s.preferencias.proyectos;
    proyectos.insert("obs".into(), "obs-studio".into());
    crate::encargo::aceptar(s, id);
    if let Some(e) = s.encargos.last_mut() {
        for p in &mut e.pasos {
            p.id = "obs".into();
        }
        e.pasos[0].marcha = Marcha::EnMarcha;
    }
}

fn asistente_plan_pregunta(s: &mut State) {
    asistente_plan(s);
    marchas(
        s,
        crate::encargo::Estado::EnMarcha,
        &[
            (
                Marcha::Hecho,
                "Queda en «The Kingdom (Riget) 1994 Complete 1080p»",
            ),
            (
                Marcha::Hecho,
                "Queda en «The Kingdom (Riget) 1994 Complete 1080p (ordenada)»",
            ),
            (
                Marcha::Hecho,
                "8 vídeos en «The Kingdom (Riget) 1994 Complete 1080p (tele)»",
            ),
            (Marcha::Pregunta, ""),
        ],
    );
}

fn asistente_plan_fallo(s: &mut State) {
    con_plan(
        s,
        "Instala el que se acaba de descargar",
        "Lo pongo en Aplicaciones.",
        ("plan", "Editor de fotos 4.2.dmg"),
        &[Faena::Instalar, Faena::Abrir],
    );
    marchas(
        s,
        crate::encargo::Estado::Fallido,
        &[(
            Marcha::Fallido,
            "La firma de la app no corresponde a su contenido: no se instala",
        )],
    );
}

fn asistente_plan_hecho(s: &mut State) {
    con_plan(
        s,
        "Conviérteme Sintel para el móvil",
        "Hago una copia más pequeña.",
        ("plan", "Sintel.2010.2160p.mkv"),
        &[Faena::Convertir(Some(
            undaload_brain::acciones::Aparato::Movil,
        ))],
    );
    marchas(
        s,
        crate::encargo::Estado::Hecho,
        &[(Marcha::Hecho, "Queda en «Sintel.2010.2160p (móvil).mp4»")],
    );
    if let Some(e) = s.encargos.last_mut() {
        e.deja("plan", "/tmp/Sintel.2010.2160p (móvil).mp4".into());
    }
}

/// Lo bajado es un paquete del Instalador: se vuelve a preguntar, ya con quien lo firma.
fn asistente_paquete(s: &mut State) {
    con_plan(
        s,
        "Instala el controlador que se acaba de descargar",
        "Lo instalo.",
        ("plan", "Controlador de la impresora 5.1.pkg"),
        &[Faena::Instalar],
    );
    marchas(
        s,
        crate::encargo::Estado::EnMarcha,
        &[(Marcha::EnMarcha, "")],
    );
    let paquete = undaload_engines::instalar::Paquete::de_muestra("Brother Industries, Ltd.");
    crate::encargo::recibir_instalacion(
        s,
        "plan",
        &crate::programas::Instalacion::Paquete(paquete),
    );
}

fn guiado(s: &mut State, marcha: Marcha, por: Guiado) {
    asistente_paquete(s);
    if let Some(e) = s.encargos.last_mut() {
        e.guiado = Some(por);
        e.pasos[0].marcha = marcha;
    }
}

fn asistente_paquete_permiso(s: &mut State) {
    guiado(s, Marcha::Pregunta, Guiado::SinPermiso);
}

fn asistente_paquete_permiso_por_apps(s: &mut State) {
    asistente_paquete_permiso(s);
    s.agente.manos.como = Some(agente::permiso_por_apps());
}

fn asistente_paquete_negado(s: &mut State) {
    let motivo = undaload_manos::guia::Motivo::SinPermiso;
    let va = Siguiendo::de_muestra(&["Pulso Continuar"], Some(motivo));
    guiado(s, Marcha::EnMarcha, Guiado::Siguiendo(va));
}

fn asistente_paquete_siguiendo(s: &mut State) {
    let va = Siguiendo::de_muestra(
        &["Pulso Continuar", "Pulso Continuar", "Pulso Instalar"],
        None,
    );
    guiado(s, Marcha::EnMarcha, Guiado::Siguiendo(va));
}

fn asistente_paquete_te_toca(s: &mut State) {
    let motivo = undaload_manos::guia::Motivo::Clave;
    let va = Siguiendo::de_muestra(&["Pulso Continuar", "Pulso Instalar"], Some(motivo));
    guiado(s, Marcha::EnMarcha, Guiado::Siguiendo(va));
}

fn asistente_paquete_a_mano(s: &mut State) {
    guiado(s, Marcha::EnMarcha, Guiado::AMano);
}

fn asistente_sitio(s: &mut State) {
    con_plan(s, "", "", SERIE, &[Faena::Descomprimir]);
    s.encargos.clear();
    let encargo = crate::encargo::proponer_sitio(s);
    if let Some(id) = encargo {
        crate::encargo::marcar(s, id, 0);
    }
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "Me estoy quedando sin sitio"),
        Mensaje {
            encargo,
            ..Mensaje::nuevo(Rol::Asistente, "Marca lo que ya no quieras.")
        },
    ]
    .into();
}

fn asistente_recuerda(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Listo;
    s.preferencias.costumbres = undaload_brain::acciones::Costumbres {
        idioma: Some("es".into()),
        calidad: Some(1080),
        aparato: Some(undaload_brain::acciones::Aparato::Tele),
    };
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "¿Qué recuerdas de mí?"),
        Mensaje {
            costumbres: true,
            ..Mensaje::nuevo(
                Rol::Asistente,
                "Esto es todo lo que recuerdo de ti. Está guardado en este Mac.",
            )
        },
    ]
    .into();
}

/// Lo último se ha pedido desde un móvil de casa.
fn asistente_desde_el_movil(s: &mut State) {
    asistente_propone(s);
    if let Some(i) = s.mensajes.iter().rposition(|m| m.rol == Rol::Usuario)
        && let Some(m) = s.mensajes.get_mut(i)
    {
        m.desde_movil = true;
    }
}

fn asistente_propone(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Listo;
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "tengo ID baja en el aMule, ¿lo arreglas?"),
        Mensaje {
            propuesta: Some(Propuesta {
                accion: Accion::AbrirPuertos,
                sobre: None,
                enlace: None,
                estado: EstadoPropuesta::Aceptada,
            }),
            ..Mensaje::nuevo(
                Rol::Asistente,
                "Voy a abrir los puertos en el router para que te puedan encontrar.",
            )
        },
        Mensaje::nuevo(
            Rol::Asistente,
            "Los torrents ya están abiertos en el router con UPnP: 42011 TCP y UDP. Ya te pueden \
             encontrar desde fuera. eD2k tiene ID alta: otros pueden llegar a ti.",
        ),
        Mensaje::nuevo(Rol::Usuario, "perfecto, y limita la subida a 2 megas"),
        Mensaje {
            propuesta: Some(Propuesta {
                accion: Accion::Limitar {
                    bajada: None,
                    subida: Some(2048),
                },
                sobre: None,
                enlace: None,
                estado: EstadoPropuesta::Pendiente,
            }),
            ..Mensaje::nuevo(
                Rol::Asistente,
                "Aplicaré el límite a todo lo que compartes.",
            )
        },
    ]
    .into();
}

fn asistente_acciones(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Listo;
    let propuesta = |dicho: &str, accion, sobre: Option<(&str, &str)>, estado| Mensaje {
        propuesta: Some(Propuesta {
            accion,
            sobre: sobre.map(|(a, b)| (a.to_owned(), b.to_owned())),
            enlace: None,
            estado,
        }),
        ..Mensaje::nuevo(Rol::Asistente, dicho)
    };
    s.mensajes = vec![
        Mensaje::nuevo(
            Rol::Usuario,
            "Deja de compartir Sintel, limítalo y llévalo al disco grande",
        ),
        propuesta(
            "¿Dejo de compartir «Sintel (2010)»? No se borra nada.",
            Accion::Descarga(0, EnDescarga::DejarDeCompartir),
            Some(("aa", "Sintel.2010.2160p")),
            EstadoPropuesta::Aceptada,
        ),
        propuesta(
            "¿Pongo un límite de 16 KB/s de subida a «Sintel (2010)»?",
            Accion::Descarga(
                0,
                EnDescarga::Limitar {
                    bajada: None,
                    subida: Some(16),
                },
            ),
            Some(("aa", "Sintel.2010.2160p")),
            EstadoPropuesta::Descartada,
        ),
        propuesta(
            "¿Compruebo si los datos de «Sintel (2010)» están bien?",
            Accion::Descarga(0, EnDescarga::Comprobar),
            Some(("aa", "Sintel.2010.2160p")),
            EstadoPropuesta::Fallida,
        ),
        propuesta(
            "¿Muevo «Sintel (2010)»? Tú eliges a qué carpeta o disco.",
            Accion::Descarga(0, EnDescarga::Mover),
            Some(("aa", "Sintel.2010.2160p")),
            EstadoPropuesta::Pendiente,
        ),
        Mensaje::nuevo(Rol::Usuario, "y tráete lo que tengo en qBittorrent"),
        propuesta(
            "Aquí puedes elegir qué torrents te traes de otros programas.",
            Accion::TraerTorrents,
            None,
            // Lo que solo mira se hace sin preguntar.
            EstadoPropuesta::Aceptada,
        ),
        Mensaje::nuevo(Rol::Usuario, "bájame el enlace de antes"),
        propuesta(
            "Aquí tienes lo que trae ese enlace. No se descarga nada hasta que elijas.",
            Accion::AbrirEnlace,
            Some((
                "https://download.blender.org/demo.torrent",
                "Big Buck Bunny",
            )),
            EstadoPropuesta::Aceptada,
        ),
    ]
    .into();
}

fn parada(nombre: &str, estado: EstadoDescarga) -> Transferencia {
    Transferencia {
        infohash: "aa".repeat(20),
        nombre: nombre.to_owned(),
        progreso: if estado == EstadoDescarga::Completada {
            100.0
        } else {
            37.0
        },
        estado,
        tamano: Some(8 * GIB),
        motor: EngineKind::Rqbit,
        velocidad: Some(0),
        restante: None,
        ruta: None,
        subida: None,
        subido: None,
        pares: Some(0),
        comprobando: false,
    }
}

fn aviso_terminada(s: &mut State) {
    asistente_vacio(s);
    let hecha = parada("Sintel.2010.2160p", EstadoDescarga::Completada);
    let id = hecha.infohash.clone();
    s.transferencias = vec![hecha];
    let limpio = Resumen {
        analizados: 1,
        motores: vec!["ClamAV".to_owned()],
        ..Resumen::default()
    };
    s.verificaciones
        .insert(id.clone(), Verificacion::Hecha(limpio));
    s.avisos.recientes = vec![id];
}

fn aviso_sin_nadie(s: &mut State) {
    asistente(s);
    s.modelo = Modelo::Listo;
    let atascada = parada(
        "Elephants.Dream.2006.1080p.BluRay",
        EstadoDescarga::Descargando,
    );
    let id = atascada.infohash.clone();
    s.transferencias = vec![atascada];
    let otra = resultado(
        "Elephants Dream 2006 720p",
        SourceKind::DE_MUESTRA,
        Category::Movies,
        2,
        42,
    );
    s.avisos.sin_nadie.insert(
        id,
        Atasco {
            desde: std::time::Instant::now(),
            buscada: true,
            otra: Some(otra),
        },
    );
}

fn aviso_disco(s: &mut State) {
    // Sin el modelo aún: el aviso no depende de él.
    asistente_falta(s);
    s.transferencias = vec![parada("Cosmos.Laundromat", EstadoDescarga::Descargando)];
    s.disco = Some((3 * GIB, 994 * GIB));
}

/// El primer torrent de una instalación nueva: qué va a preguntar macOS.
fn aviso_primer_torrent(s: &mut State) {
    asistente_vacio(s);
    s.transferencias = vec![parada("Sintel.2010.1080p", EstadoDescarga::Descargando)];
    s.ir_a(Pantalla::Descargas);
    s.preferencias.red_por_estrenar = true;
    s.preferencias.red_local_explicada = false;
    crate::estreno::recibir(s, undaload_engines::manager::Estrena::Red);
}

fn aviso_conexiones(s: &mut State) {
    asistente_vacio(s);
    s.puertos = Some(router_cerrado());
}

/// Una búsqueda parada, con la ayuda oficial de España.
fn aviso_no_se_busca(s: &mut State) {
    s.avisar_de(
        Tono::Mal(crate::errores::Sujeto::LaApp),
        undaload_sources::veto::NO,
        &crate::runtime::con_quien_hablar("es_ES"),
    );
}

fn aviso_novedad(s: &mut State) {
    asistente_vacio(s);
    s.novedades = ["Pioneer One S01E05 720p", "Pioneer One S01E06 720p"]
        .map(|t| resultado(t, SourceKind::DE_MUESTRA_CON_SERIES, Category::Tv, 1, 30))
        .to_vec();
}

/// El aviso se anuncia en el lateral mientras se está en otra sección.
fn aviso_fuera(s: &mut State) {
    aviso_terminada(s);
    s.pantalla = Pantalla::Buscar;
}

/// Un torrent terminado al que ya se le ha quitado un archivo.
fn descarga_sin_uno(s: &mut State) {
    descarga_detalle(s);
    s.transferencias
        .retain(|t| t.estado == EstadoDescarga::Completada);
    s.descarga_abierta = s.transferencias.first().map(|t| t.infohash.clone());
    if let Some(Ok(d)) = &mut s.detalle {
        d.pares.clear();
        for a in &mut d.archivos {
            a.prioritario = false;
            a.elegido = a.indice != 2;
            a.bajado = if a.elegido { a.tamano } else { 0 };
            a.recuperable = a.elegido.then_some(a.tamano);
        }
    }
}

/// Uno va primero y otro se deja para cuando estén los demás.
fn descarga_un_archivo_al_final(s: &mut State) {
    descarga_archivos(s);
    s.filtro_archivos = rune::TextEdit::default();
    if let Some(Ok(d)) = &mut s.detalle {
        d.archivos.truncate(5);
        for a in &mut d.archivos {
            a.bajado = if a.indice == 0 { a.tamano / 3 } else { 0 };
            a.prioritario = a.indice == 1;
        }
        d.al_final = vec![3];
    }
}

/// La confirmación de quitar uno.
fn quitar_archivo(s: &mut State) {
    descarga_sin_uno(s);
    s.abrir(Dialogo::QuitarArchivo {
        id: s.descarga_abierta.clone().unwrap_or_default(),
        indice: 0,
        nombre: "Metropolis (1927) Restored 1080p BluRay x265.mkv".into(),
        libera: 6_497 << 20,
        queda: 3 << 20,
    });
}

/// Una temporada larga, con el filtro puesto.
fn descarga_archivos(s: &mut State) {
    descarga_detalle(s);
    if let Some(Ok(d)) = &mut s.detalle {
        d.archivos = (0..48)
            .map(|i| ArchivoDescarga {
                indice: i,
                ruta: format!("Temporada {}/Capítulo {:02}.mkv", i / 12 + 1, i % 12 + 1).into(),
                tamano: 900 << 20,
                prioritario: false,
                recuperable: None,
                bajado: if i < 14 { 900 << 20 } else { 0 },
                elegido: i < 24,
            })
            .collect();
    }
    s.filtro_archivos = rune::TextEdit::new("temporada 2");
}

fn descarga_detalle(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.descarga_abierta = Some("a1".into());
    let archivo = |indice, ruta: &str, mib: u64, parte: f64, elegido| ArchivoDescarga {
        indice,
        ruta: ruta.into(),
        tamano: mib << 20,
        prioritario: indice == 0,
        recuperable: None,
        bajado: ((mib << 20) as f64 * parte) as u64,
        elegido,
    };
    let par = |direccion: &str, bajada, subida| Par {
        direccion: direccion.into(),
        cliente: None,
        bajada: Some(bajada),
        subida: Some(subida),
        bajado: Some(bajada * 400),
        subido: Some(subida * 90),
        progreso: None,
        presentado: false,
    };
    s.detalle = Some(Ok(Detalle {
        archivos: vec![
            archivo(
                0,
                "Metropolis (1927) Restored 1080p BluRay x265.mkv",
                6_500,
                0.65,
                true,
            ),
            archivo(1, "Subtítulos/Metrópolis.es.srt", 0, 1.0, true),
            archivo(2, "Extras/La restauración de 2010.mkv", 1_240, 0.0, false),
            archivo(3, "Carátula.jpg", 2, 1.0, true),
        ],
        pares: vec![
            par("203.0.113.24:51413", 3_100_000, 0),
            par("198.51.100.7:6881", 1_900_000, 420_000),
            par("[2001:db8::42]:42011", 640_000, 210_000),
        ],
        rastreadores: vec![
            rastreador("tracker.opentrackr.org", EstadoRastreador::Responde, 40),
            rastreador(
                "open.stealth.si",
                EstadoRastreador::Falla(FalloRastreador::Tarda),
                190,
            ),
            rastreador("tracker.torrent.eu.org", EstadoRastreador::Esperando, 5),
        ],
        magnet: "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10".into(),
        ratio: Some(0.4),
        carpeta: Some("/Volumes/Cine/Clásicos".into()),
        ajustes: Some(AjustesTorrent {
            regla: ReglaCompartir::Propia {
                ratio: Some(2.0),
                tiempo: None,
            },
            ..AjustesTorrent::default()
        }),
        ..Detalle::default()
    }));
}

/// Dos direcciones públicas de muestra para mirar el país de los pares, sin abrir conexiones. Al segundo se
/// llegó porque os presentó otra persona.
fn detalle_pais(s: &mut State) {
    descarga_detalle(s);
    s.desplegados.insert(crate::state::Plegado::Datos);
    if let Some(Ok(detalle)) = &mut s.detalle {
        // Con un archivo, los pares quedan a la vista.
        detalle.archivos.truncate(1);
        detalle.pares = ["8.8.8.8:51413", "1.1.1.1:6881"]
            .into_iter()
            .map(|direccion| Par {
                direccion: direccion.into(),
                cliente: Some("µTorrent".into()),
                bajada: Some(1_200_000),
                subida: direccion.starts_with("8.8").then_some(240_000),
                bajado: Some(341_000_000),
                subido: Some(12_400_000),
                progreso: Some(0.64),
                presentado: direccion.starts_with("1.1"),
            })
            .collect();
    }
}

fn rastreador(servidor: &str, estado: EstadoRastreador, hace: u64) -> Rastreador {
    Rastreador {
        servidor: servidor.into(),
        estado,
        ultimo_intento: SystemTime::now().checked_sub(Duration::from_secs(hace)),
    }
}

/// El mismo detalle sin archivos ni gente, para que los controles queden a la vista.
fn torrent_control(s: &mut State) {
    descarga_detalle(s);
    if let Some(Ok(d)) = &mut s.detalle {
        d.archivos.truncate(1);
        d.pares.clear();
    }
    s.desplegados.insert(Plegado::Torrent);
}

/// Los datos técnicos, abiertos.
fn descarga_datos(s: &mut State) {
    descarga_detalle(s);
    s.desplegados.insert(Plegado::Datos);
}

fn torrent_comprobando(s: &mut State) {
    torrent_control(s);
    if let Some(Ok(d)) = &mut s.detalle {
        d.comprobando = Some(37.0);
    }
}

fn torrent_privado(s: &mut State) {
    torrent_control(s);
    if let Some(Ok(d)) = &mut s.detalle {
        d.privado = true;
        d.rastreadores.truncate(1);
    }
}

fn torrent_moviendo(s: &mut State) {
    torrent_control(s);
    s.cambiando.insert("a1".into(), "Moviendo los datos");
    let marcha = undaload_engines::descomprimir::Marcha::default();
    marcha.de_muestra(2_520_000_000, 6_000_000_000);
    s.moviendo.insert("a1".into(), marcha.into());
}

fn torrent_desplegado(s: &mut State) {
    torrent_control(s);
    s.selectores.abierto = Some("torrent-regla");
}

/// Una directa a medias cuyo enlace ha dejado de valer, junto a otra que ha fallado por otra cosa.
fn enlace_caducado(s: &mut State) {
    descargas(s);
    s.transferencias.truncate(1);
    s.altas.clear();
    for (id, nombre, progreso) in [
        ("d1", "ubuntu-26.04-desktop-arm64.iso", 71.0),
        ("d2", "Big Buck Bunny 4K 60fps.mp4", 38.0),
    ] {
        s.transferencias.insert(
            0,
            Transferencia {
                infohash: id.into(),
                nombre: nombre.into(),
                progreso,
                estado: EstadoDescarga::Error,
                tamano: Some(4 * GIB),
                motor: EngineKind::Directa,
                ruta: Some(format!("/tmp/Programas/{nombre}.parcial").into()),
                ..s.transferencias[0].clone()
            },
        );
    }
    s.motivos.insert(
        "d1".into(),
        "El servidor no deja descargar con ese enlace (error 403)".into(),
    );
    s.motivos.insert(
        "d2".into(),
        "El servidor falla ahora (error 503); seguirá sola en cuanto pueda.".into(),
    );
    s.caducadas.insert("d1".into());
}

fn enlace_caducado_ficha(s: &mut State) {
    enlace_caducado(s);
    s.descarga_abierta = Some("d1".into());
}

fn con_otro_enlace(s: &mut State, texto: &str, paso: Paso) {
    enlace_caducado(s);
    s.dialogo = Some(Dialogo::OtroEnlace {
        id: "d1".into(),
        nombre: "ubuntu-26.04-desktop-arm64.iso".into(),
        texto: rune::TextEdit::new(texto),
        paso,
    });
}

fn otro_enlace(s: &mut State) {
    con_otro_enlace(s, "", Paso::Escribir);
}

const ENLACE_NUEVO: &str =
    "https://cdimage.ubuntu.com/releases/26.04/ubuntu-26.04-desktop-arm64.iso";

fn otro_enlace_comprobando(s: &mut State) {
    con_otro_enlace(s, ENLACE_NUEVO, Paso::Comprobando(ENLACE_NUEVO.into()));
}

fn otro_enlace_fallo(s: &mut State) {
    con_otro_enlace(
        s,
        "https://ubuntu.com/download",
        Paso::Fallo(
            "Esa dirección es de una página, no del archivo. Copia el enlace de su botón de descarga"
                .into(),
        ),
    );
}

fn otro_enlace_distinto(s: &mut State) {
    con_otro_enlace(
        s,
        ENLACE_NUEVO,
        Paso::Distinto {
            url: ENLACE_NUEVO.into(),
            motivo: "Parece el mismo archivo, pero no publica con qué comprobarlo y podría ser otra versión"
                .into(),
        },
    );
}

fn asistente_otro_enlace(s: &mut State) {
    asistente_vacio(s);
    s.modelo = Modelo::Listo;
    s.mensajes = vec![
        Mensaje::nuevo(
            Rol::Usuario,
            format!("El enlace de Ubuntu ha caducado, aquí tienes otro: {ENLACE_NUEVO}"),
        ),
        Mensaje {
            propuesta: Some(Propuesta {
                accion: Accion::Descarga(0, EnDescarga::OtroEnlace),
                sobre: Some(("d1".into(), "ubuntu-26.04-desktop-arm64.iso".into())),
                enlace: Some(ENLACE_NUEVO.into()),
                estado: EstadoPropuesta::Pendiente,
            }),
            ..Mensaje::nuevo(Rol::Asistente, "Miro si es el mismo archivo y sigo con él.")
        },
    ]
    .into();
}

fn rastreadores(s: &mut State) {
    torrent_control(s);
    s.dialogo = Some(Dialogo::Rastreadores {
        id: "a1".into(),
        texto: rune::TextEdit::new("tracker.ejemplo.org"),
        fallo: Some("Ahí no hay ninguna dirección que empiece por udp, http o https".into()),
    });
}

fn velocidad_a_mano(s: &mut State) {
    torrent_control(s);
    s.dialogo = Some(Dialogo::Velocidad {
        cual: crate::velocidad::Cual::De {
            id: "a1".into(),
            bajada: true,
        },
        texto: rune::TextEdit::new("3,5 MB/s"),
    });
}

fn velocidad_de_varias(s: &mut State) {
    fondo::elegidas(s);
    crate::elegidas::hacer(s, crate::elegidas::Obra::Limitar, &mut rune::Tx::default());
}

fn velocidad_sin_entender(s: &mut State) {
    velocidad_a_mano(s);
    if let Some(Dialogo::Velocidad { cual, texto }) = &mut s.dialogo {
        *cual = crate::velocidad::Cual::LentaBajada;
        *texto = rune::TextEdit::new("despacio");
    }
}

/// Se ha quitado de la lista sin querer: se puede deshacer.
fn fuera_de_la_lista(s: &mut State) {
    descargas(s);
    s.transferencias.retain(|t| t.infohash != "a3");
    s.avisar_con_vuelta("«Nosferatu» fuera de la lista", String::new());
}

/// Lo terminado, con la imagen que ya tiene en la Biblioteca.
fn descargas_con_miniatura(s: &mut State) {
    descargas_terminadas(s);
    biblioteca::imagenes_de_las_descargas(s);
}

fn con_traida(s: &mut State, paso: Traida) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Traer(paso));
}

fn traer_mirando(s: &mut State) {
    con_traida(s, Traida::Mirando);
}

fn traer_vacio(s: &mut State) {
    descargas_vacias(s);
    s.dialogo = Some(Dialogo::Traer(Traida::Hallado(EnOtros::default())));
}

fn traer(s: &mut State) {
    let candidato = |nombre: &str, completo| Candidato {
        infohash: nombre.to_owned(),
        nombre: nombre.to_owned(),
        torrent: "/tmp/a.torrent".into(),
        carpeta: "/tmp".into(),
        rastreadores: Vec::new(),
        elegidos: None,
        en_marcha: true,
        completo,
        en_disco: GIB,
        tamano: GIB,
        subido: 0,
    };
    let descartado = |nombre: &str, motivo: &str| Descartado {
        nombre: nombre.to_owned(),
        motivo: motivo.to_owned(),
    };
    let examenes = vec![
        Examen {
            programa: Programa::Qbittorrent,
            candidatos: (0..12)
                .map(|i| candidato(&format!("q{i}"), i > 1))
                .collect(),
            descartados: vec![
                descartado(
                    "Nosferatu (1922) 1080p BluRay FLAC",
                    "su carpeta no está (¿disco sin conectar?)",
                ),
                descartado(
                    "The General (1926)",
                    "tiene archivos con el nombre cambiado",
                ),
            ],
            abierto: true,
        },
        Examen {
            programa: Programa::Transmission,
            candidatos: vec![candidato("t1", true)],
            descartados: Vec::new(),
            abierto: false,
        },
    ];
    con_traida(
        s,
        Traida::Hallado(EnOtros {
            torrents: examenes,
            ..EnOtros::default()
        }),
    );
}

fn un_amule() -> Perfil {
    let descarga =
        |nombre: &str, en_disco| undaload_engines::emule::AMedias::nueva(nombre, GIB, en_disco);
    Perfil {
        cual: Cual::Amule,
        carpeta: "/Users/yo/Library/Application Support/aMule".into(),
        descargas: (0..42)
            .map(|i| descarga(&format!("La ría en 1920, rollo {i}.avi"), GIB / 3))
            .collect(),
        descartadas: vec![Descartado {
            nombre: "017.part.met".into(),
            motivo: "su ficha está dañada, y su copia también".into(),
        }],
        conocidos: 5_312,
        personas: 794,
        identidad: true,
        carpetas: [
            "Incoming",
            "Zarzuela",
            "Fotos antiguas",
            "Partituras",
            "Mapas",
            "Cartas",
        ]
        .map(|n| std::path::PathBuf::from("/Users/yo/Música").join(n))
        .to_vec(),
        carpetas_que_faltan: 2,
        abierto: false,
    }
}

fn traer_amule(s: &mut State) {
    con_traida(
        s,
        Traida::Hallado(EnOtros {
            emule: Some(Box::new(un_amule())),
            ..EnOtros::default()
        }),
    );
}

fn traer_amule_abierto(s: &mut State) {
    let abierto = Perfil {
        abierto: true,
        ..un_amule()
    };
    con_traida(
        s,
        Traida::Hallado(EnOtros {
            emule: Some(Box::new(abierto)),
            ..EnOtros::default()
        }),
    );
}

fn traer_amule_copiando(s: &mut State) {
    con_traida(s, Traida::Trayendo(Some(38)));
}

fn traer_amule_hecho(s: &mut State) {
    let hecho = DeEmule {
        anadidas: 41,
        ya_estaban: 1,
        fallidas: vec![Descartado {
            nombre: "017.part.met".into(),
            motivo: "su ficha está dañada, y su copia también".into(),
        }],
        danados: 3,
        identidad: true,
        personas: 794,
        carpetas: 5,
        sin_compartir: vec![Descartado {
            nombre: "/Users/yo".into(),
            motivo:
                "ahí está todo lo tuyo: elige una carpeta que tenga solo lo que quieras compartir"
                    .into(),
        }],
        sin_arrancar: None,
        sin_confirmar: 0,
    };
    con_traida(
        s,
        Traida::Hecho(DeOtros {
            emule: Some(("aMule", Ok(Box::new(hecho)))),
            ..DeOtros::default()
        }),
    );
}

fn traer_otras_apps(s: &mut State) {
    let mut tuyo = crate::de_otras::de_muestra(s);
    tuyo.antes = Some((vec!["VLC".to_owned()], 1_765_000_000));
    tuyo.lotes[1].elegido = false;
    con_traida(
        s,
        Traida::Hallado(EnOtros {
            tuyo,
            ..EnOtros::default()
        }),
    );
}

fn traer_otras_apps_con_torrents(s: &mut State) {
    traer(s);
    let tuyo = crate::de_otras::de_muestra(s);
    if let Some(Dialogo::Traer(Traida::Hallado(hay))) = &mut s.dialogo {
        hay.tuyo = tuyo;
        hay.fuera.insert(Programa::Transmission.nombre());
    }
}

fn traer_apple_music(s: &mut State) {
    let tuyo = crate::de_otras::de_muestra_de_musica(s);
    con_traida(
        s,
        Traida::Hallado(EnOtros {
            tuyo,
            ..EnOtros::default()
        }),
    );
}

fn traer_otras_apps_hecho(s: &mut State) {
    let tuyo = crate::de_otras::de_muestra(s);
    let tuyo = tuyo.lotes.iter().map(|l| (l.app, l.renglones())).collect();
    con_traida(
        s,
        Traida::Hecho(DeOtros {
            tuyo,
            ..DeOtros::default()
        }),
    );
}

fn biblioteca_otras_apps(s: &mut State) {
    use undaload_engines::de_otras::App;
    obras::oferta(s);
    crate::de_otras::recibir(
        s,
        crate::de_otras::Noticia::Hay(vec![App::Iina, App::Calibre]),
    );
}

fn traer_hecho(s: &mut State) {
    let hecho = Importacion {
        anadidos: 12,
        ya_estaban: 1,
        fallidos: vec![Descartado {
            nombre: "Safety Last! (1923)".into(),
            motivo: "no se puede leer su .torrent".into(),
        }],
    };
    con_traida(
        s,
        Traida::Hecho(DeOtros {
            torrents: vec![(Programa::Qbittorrent, hecho)],
            ..DeOtros::default()
        }),
    );
}

fn traer_fallo(s: &mut State) {
    con_traida(
        s,
        Traida::Fallo("No se pudo arrancar el motor de torrents: el puerto está ocupado".into()),
    );
}

fn descarga_opiniones(s: &mut State) {
    use undaload_engines::detalle::Opinion;
    descarga_detalle(s);
    let opinion = |nota, texto: &str| Opinion {
        nota,
        texto: texto.into(),
    };
    if let Some(Ok(d)) = &mut s.detalle {
        d.rastreadores.clear();
        d.opiniones = vec![
            opinion(Some(5), "Copia restaurada completa, se ve perfecta"),
            opinion(Some(4), ""),
            opinion(Some(1), "No es la versión de 2010, es la corta"),
        ];
        d.nombres = vec![
            (
                "Metropolis (1927) Restored 1080p BluRay x265.mkv".into(),
                41,
            ),
            ("Metrópolis - Fritz Lang - versión completa.mkv".into(), 12),
            ("metropolis_1927.mkv".into(), 3),
        ];
    }
}

fn descargas_series(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.novedades = vec![
        resultado(
            "Silo S03E04 1080p WEB h264",
            SourceKind::DE_MUESTRA_CON_AVISOS,
            Category::Tv,
            2,
            812,
        ),
        resultado(
            "The Last of Us S03E01 1080p WEB",
            SourceKind::DE_MUESTRA_CON_SERIES,
            Category::Tv,
            3,
            2410,
        ),
    ];
}

fn buscar_con_descargas(s: &mut State) {
    descargas(s);
    s.aviso = None;
    let vivas = (s.transferencias.clone(), s.velocidades.clone());
    resultados(s);
    (s.transferencias, s.velocidades) = vivas;
    s.pantalla = Pantalla::Buscar;
}

fn ayuda(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Ayuda);
}

fn acerca(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::AcercaDe);
}

fn salir(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Salir);
}

fn paleta(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Ordenes {
        texto: rune::TextEdit::new(""),
        elegida: Default::default(),
    });
}

fn anadir(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new(
            "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel+4K",
        ),
        carpeta: Some("/Volumes/Cine/Animación".into()),
    });
    if let Some(Dialogo::Anadir { texto, .. }) = &s.dialogo {
        let mirado = TorrentMirado::leer(torrent_de_muestra("Sintel 4K"));
        s.nombrar = mirado
            .ok()
            .map(|m| Nombrar::de_torrent(texto.text.clone(), m));
    }
}

/// El mismo cuadro con un torrent que trae esos archivos.
pub(crate) fn anadir_con(s: &mut State, nombre: &str, archivos: &[(&str, u64)]) {
    anadir(s);
    if let Some(Dialogo::Anadir { texto, .. }) = &s.dialogo {
        let mirado = TorrentMirado::leer(torrent_con(nombre, archivos));
        s.nombrar = mirado
            .ok()
            .map(|m| Nombrar::de_torrent(texto.text.clone(), m));
    }
}

/// Recién abierto, sin nada pegado: por dónde se sigue si no se tiene el enlace.
fn anadir_vacio(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new(""),
        carpeta: None,
    });
}

fn anadir_nombres(s: &mut State) {
    anadir(s);
    crate::nombrar::alternar_mas(s);
    crate::nombrar::alternar_dentro(s);
}

fn ajustes_canal_pendiente(s: &mut State) {
    s.ir_a(Pantalla::Ajustes);
    s.aviso = None;
    s.preferencias.canales_por_terminar = vec![crate::canales::Canal {
        id: "pendiente-1".into(),
        nombre: "Novedades de Blender".into(),
        ..crate::canales::Canal::default()
    }];
}

fn guardar_copia(s: &mut State) {
    s.ir_a(Pantalla::Ajustes);
    s.aviso = None;
    crate::copia::preguntar_guardar(s);
}

fn con_copias_de_antes(s: &mut State) {
    ajustes(s);
    s.copias_de_antes = crate::copia::de_antes::de_muestra();
}

/// La copia de la Biblioteca, al día y con su disco puesto.
fn ajustes_respaldo(s: &mut State) {
    s.ir_a(Pantalla::Ajustes);
    s.aviso = None;
    s.selectores.filtro = rune::TextEdit::new(t!("Tu Biblioteca, copiada en otro disco"));
    let ahora = crate::consultor::ahora();
    s.preferencias.respaldo = Some(crate::respaldo::Respaldo {
        id: "de-muestra".to_owned(),
        donde: "/Volumes/LaCie/Copia de la Biblioteca".into(),
        disco: "LaCie".to_owned(),
        desde: ahora - 90 * 86_400,
        ultima: ahora - 5_400,
        quedo: crate::respaldo::Quedo::Entera,
        no_pasan: 2,
        ..crate::respaldo::Respaldo::default()
    });
    s.respaldo.puesta = true;
}

fn ajustes_respaldo_copiando(s: &mut State) {
    ajustes_respaldo(s);
    let marcha = undaload_engines::abridor::Marcha::default();
    marcha.de_muestra(45, 100);
    s.respaldo.marcha = Some(std::sync::Arc::new(marcha));
}

fn ajustes_respaldo_tarde(s: &mut State) {
    ajustes_respaldo(s);
    s.respaldo.puesta = false;
    if let Some(r) = &mut s.preferencias.respaldo {
        r.ultima -= 16 * 86_400;
    }
}

fn ajustes_copias_de_antes(s: &mut State) {
    con_copias_de_antes(s);
    s.selectores.filtro = rune::TextEdit::new(t!("Lo que tenías antes de traer una copia"));
}

fn copias_de_antes(s: &mut State) {
    con_copias_de_antes(s);
    s.aviso = None;
    crate::copia::de_antes::abrir(s);
    let una = s.copias_de_antes[2].ruta.clone();
    crate::copia::de_antes::elegir(s, &una);
}

fn traer_copia(s: &mut State) {
    s.ir_a(Pantalla::Ajustes);
    s.aviso = None;
    s.dialogo = Some(Dialogo::TraerCopia(Box::new(crate::copia::de_muestra())));
}

/// Cambiar los nombres de una temporada ya bajada, con los que se proponen.
fn nombres(s: &mut State) {
    descargas(s);
    s.aviso = None;
    let archivos: Vec<(usize, std::path::PathBuf)> = [
        "Temporada.1.1080p/La.Serie.S01E01.El.principio.1080p.WEB-DL.x264-GRUPO.mkv",
        "Temporada.1.1080p/La.Serie.S01E02.720p.WEB-DL.x264-GRUPO.mkv",
        "Temporada.1.1080p/La.Serie.S01E02.720p.WEB-DL.x264-GRUPO.es.srt",
        "Lee esto.txt",
    ]
    .iter()
    .enumerate()
    .map(|(i, r)| (i, r.into()))
    .collect();
    let carpeta = "La.Serie.S01.1080p.WEB-DL-GRUPO".to_owned();
    let mut arbol = crate::nombres::Arbol::nuevo(
        archivos.clone(),
        &archivos,
        Some((carpeta.clone(), carpeta)),
    );
    arbol.proponer();
    s.dialogo = Some(Dialogo::Nombres {
        id: "aa".into(),
        arbol,
        fallo: None,
    });
}

/// Un `.torrent` válido con un vídeo y sus subtítulos, sin nada detrás.
pub(crate) fn torrent_de_muestra(nombre: &str) -> Vec<u8> {
    torrent_con(nombre, &[("1.mkv", 734_003_200), ("1.srt", 91_000)])
}

/// Con esos archivos y lo que ocupan. Los que van en una carpeta la llevan delante, con una barra.
fn torrent_con(nombre: &str, archivos: &[(&str, u64)]) -> Vec<u8> {
    const PIEZA: u64 = 16 << 20;
    let en_partes = |ruta: &str| -> String {
        ruta.split('/')
            .map(|p| format!("{}:{p}", p.len()))
            .collect()
    };
    let suyos: String = archivos
        .iter()
        .map(|(ruta, mide)| format!("d6:lengthi{mide}e4:pathl{}ee", en_partes(ruta)))
        .collect();
    let ocupan: u64 = archivos.iter().map(|(_, mide)| mide).sum();
    let piezas = ocupan.div_ceil(PIEZA) as usize * 20;
    format!(
        "d4:infod5:filesl{suyos}e4:name{}:{nombre}12:piece lengthi{PIEZA}e6:pieces{piezas}:{}ee",
        nombre.len(),
        "a".repeat(piezas),
    )
    .into_bytes()
}

fn compartir(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Compartir(Reparto::Elegido {
        ruta: "/tmp/Grabaciones del concierto de otoño".into(),
        en_ed2k: Some(true),
        privado: None,
        como: Box::default(),
    }));
}

/// Con lo de cómo se hace el torrent desplegado.
fn compartir_como(s: &mut State) {
    compartir(s);
    if let Some(Dialogo::Compartir(Reparto::Elegido { como, .. })) = &mut s.dialogo {
        como.desplegado = true;
        como.formato = undaload_engines::compartir::Formato::Ambos;
        como.webs = rune::TextEdit::new("https://ejemplo.org/conciertos");
    }
}

/// Varios archivos elegidos en el Finder.
fn compartir_varios(s: &mut State) {
    descargas(s);
    s.aviso = None;
    let fotos: Vec<std::path::PathBuf> = (1..=9)
        .map(|n| format!("/yo/Documentos/Concierto de otoño {n}.wav").into())
        .collect();
    crate::servicios::compartir(s, &fotos);
}

fn compartido(s: &mut State) {
    compartir(s);
    s.dialogo = Some(Dialogo::Compartir(Reparto::Hecho {
        nombre: "Grabaciones del concierto de otoño".into(),
        magnet: "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Grabaciones%20del%20concierto%20de%20oto%C3%B1o&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce".into(),
        en_ed2k: true,
        ed2k: Some("ed2k://|file|Grabaciones.zip|734003200|31D6CFE0D16AE931B73C59D7E0C089C0|/".into()),
        aviso: None,
        privado: None,
    }));
}

/// Proyectos de código abierto de ejemplo.
fn proyectos() -> Vec<Resultado> {
    [
        (
            "obsproject",
            "obs-studio",
            "Software libre para grabar la pantalla y emitir en directo",
            65_214,
            "GPL-2.0",
            "C",
            false,
        ),
        (
            "lihaoyun6",
            "QuickRecorder",
            "Un grabador de pantalla ligero para macOS",
            8_120,
            "AGPL-3.0",
            "Swift",
            false,
        ),
        (
            "wulkano",
            "Kap",
            "An open-source screen recorder built with web technology",
            18_702,
            "MIT",
            "TypeScript",
            true,
        ),
    ]
    .map(
        |(autor, nombre, descripcion, estrellas, licencia, lenguaje, archivado)| {
            consultor::de_proyecto(Proyecto {
                forja: SourceKind::GitHub,
                id: format!("{autor}/{nombre}"),
                autor: autor.into(),
                nombre: nombre.into(),
                descripcion: descripcion.into(),
                estrellas,
                licencia: Some(licencia.into()),
                lenguaje: Some(lenguaje.into()),
                actualizado: Some(1_797_845_340),
                archivado,
                web: format!("https://github.com/{autor}/{nombre}"),
                rama: "main".into(),
            })
        },
    )
    .to_vec()
}

fn version_obs() -> Version {
    let archivo = |nombre: &str, mib: u64| Adjunto {
        nombre: nombre.into(),
        url: format!("https://github.com/obsproject/obs-studio/releases/download/33.0.3/{nombre}"),
        tamano: Some(mib << 20),
        sha256: Some("a".repeat(64)),
        git: None,
    };
    Version {
        etiqueta: "33.0.3".into(),
        fecha: Some(1_795_313_195),
        archivos: vec![
            archivo("OBS-Studio-33.0.3-macOS-Apple.dmg", 199),
            archivo("OBS-Studio-33.0.3-macOS-Intel.dmg", 211),
            archivo("OBS-Studio-33.0.3-Windows-x64-Installer.exe", 184),
            archivo("OBS-Studio-33.0.3-Sources.tar.gz", 16),
        ],
    }
}

/// Lo que no publica su autor, con su aviso.
fn programas_ajenos(s: &mut State) {
    programas(s);
    s.origen = crate::programas::Origen::P2p;
}

fn programas(s: &mut State) {
    let mut lista = proyectos();
    lista.push(resultado(
        "Screen Recorder Pro 5.2 macOS",
        SourceKind::OTRA_DE_MUESTRA,
        Category::Programas,
        0,
        14,
    ));
    con_busqueda(s, "grabar pantalla", lista, Respuesta::Lista(4));
    s.categoria = Some(Category::Programas);
}

fn programa(s: &mut State) {
    programas(s);
    s.origen = Origen::Abierto;
    s.abierto = s
        .resultados
        .iter()
        .find(|r| r.hit.title.contains("obs-studio"))
        .cloned();
    if let Some(clave) = s.abierto.as_ref().map(Resultado::clave) {
        s.versiones.insert(clave, Some(Ok(Some(version_obs()))));
    }
}

fn programa_codigo(s: &mut State) {
    programas(s);
    s.abierto = s
        .resultados
        .iter()
        .find(|r| r.hit.title.contains("Kap"))
        .cloned();
    if let Some(clave) = s.abierto.as_ref().map(Resultado::clave) {
        s.versiones.insert(clave, Some(Ok(None)));
    }
}

/// Un proyecto de un catálogo que no es una forja, con su última versión ya sabida.
fn abrir_del_catalogo(s: &mut State, proyecto: Proyecto, etiqueta: &str, archivos: Vec<Adjunto>) {
    let resultado = consultor::de_proyecto(proyecto);
    s.versiones.insert(
        resultado.clave(),
        Some(Ok(Some(Version {
            etiqueta: etiqueta.into(),
            fecha: None,
            archivos,
        }))),
    );
    s.abierto = Some(resultado.clone());
    s.resultados.insert(0, resultado);
    s.reagrupar();
}

pub(crate) fn del_catalogo(
    forja: SourceKind,
    autor: &str,
    nombre: &str,
    descripcion: &str,
) -> Proyecto {
    Proyecto {
        forja,
        id: format!("{autor}/{nombre}"),
        autor: autor.into(),
        nombre: nombre.into(),
        descripcion: descripcion.into(),
        estrellas: if forja == SourceKind::Homebrew {
            0
        } else {
            4_561
        },
        licencia: Some(
            if forja == SourceKind::Homebrew {
                "GPL-2.0-or-later"
            } else {
                "apache-2.0"
            }
            .into(),
        ),
        lenguaje: None,
        actualizado: (forja == SourceKind::HuggingFace).then_some(1_795_313_195),
        archivado: false,
        web: "https://example.org/".into(),
        rama: "a".repeat(40),
    }
}

fn adjunto(nombre: &str, mib: u64) -> Adjunto {
    Adjunto {
        nombre: nombre.into(),
        url: format!("https://example.org/{nombre}"),
        tamano: (mib > 0).then_some(mib << 20),
        sha256: Some("a".repeat(64)),
        git: None,
    }
}

fn programa_homebrew(s: &mut State) {
    programas(s);
    let vlc = del_catalogo(
        SourceKind::Homebrew,
        "videolan.org",
        "VLC",
        "Reproductor de vídeo y audio",
    );
    abrir_del_catalogo(s, vlc, "3.0.24", vec![adjunto("vlc-3.0.24-arm64.dmg", 0)]);
}

/// El mismo, ya puesto por Undaload y con lo que Homebrew dice de él.
fn homebrew_puesto(s: &mut State, version: &str) {
    programa_homebrew(s);
    let Some(suyo) = s.abierto.as_ref().and_then(|r| r.proyecto.clone()) else {
        return;
    };
    let catalogo = r#"[{"token":"vlc","name":["VLC"],"homepage":"https://www.videolan.org/","version":"3.0.24","depends_on":{"macos":{">=":["12"]}},"artifacts":[{"app":["VLC.app"]}]}]"#;
    let mut casks = undaload_sources::homebrew_casks::parse_catalogo(catalogo).unwrap_or_default();
    for cask in &mut casks {
        cask.proyecto = suyo.clone();
    }
    s.entorno.infra().con_casks(casks);
    let mut puesta = recordar::programa();
    puesta.version = Some(version.to_owned());
    s.instaladas = vec![puesta];
}

/// En la lista, sin ficha: uno que se instala, uno ya puesto y los de GitHub, que aún no se sabe qué publican.
fn programas_de_homebrew(s: &mut State) {
    homebrew_puesto(s, "3.0.24");
    let mut iina = del_catalogo(
        SourceKind::Homebrew,
        "iina.io",
        "IINA",
        "Reproductor de vídeo para macOS",
    );
    // Con la misma web que VLC serían dos copias de uno.
    iina.web = "https://iina.io/".into();
    abrir_del_catalogo(s, iina, "1.4.1", vec![adjunto("IINA.v1.4.1.dmg", 82)]);
    s.abierto = None;
}

/// En la lista, todo lo que puede hacer el botón de un programa: instalarlo, abrirlo, solo descargarlo, con lo que falta en cada
/// caso, o ir a su web. El que no sirve en este Mac, al final.
fn programas_que_hacen(s: &mut State) {
    programas_de_homebrew(s);
    let ficticios = [
        (
            "Faro",
            "Un grabador de pantalla que se instala",
            "Faro-1.0-macos-arm64.dmg",
        ),
        (
            "Ancla",
            "Graba la pantalla desde el Terminal",
            "ancla-1.0-macos-arm64.tar.gz",
        ),
        (
            "Boya",
            "Graba la pantalla y la ventana",
            "Boya-1.0-macos-x86_64.dmg",
        ),
        (
            "Quilla",
            "Graba la pantalla en Linux",
            "quilla-1.0-linux-x86_64.tar.gz",
        ),
    ];
    for (nombre, que_es, archivo) in ficticios {
        let mut p = del_catalogo(SourceKind::GitHub, "faro", nombre, que_es);
        // Con la misma web serían copias de uno.
        p.web = format!("https://{}.example/", nombre.to_lowercase());
        abrir_del_catalogo(s, p, "1.0", vec![adjunto(archivo, 40)]);
    }
    // Homebrew no dice su huella: no hay nada que se pueda comprobar.
    let mut p = del_catalogo(
        SourceKind::HomebrewCasks,
        "escota.example",
        "Escota",
        "Graba la pantalla y la voz",
    );
    p.web = "https://escota.example/".into();
    abrir_del_catalogo(s, p, "7.2", Vec::new());
    s.abierto = None;
    let sin_mac = crate::programas::visto::sin_nada_para_mac(s, s.resultados.iter());
    crate::ordenar::detras(&mut s.resultados, &sin_mac);
    s.reagrupar();
}

fn modelo_hugging_face(s: &mut State) {
    let modelo = del_catalogo(
        SourceKind::HuggingFace,
        "bartowski",
        "SmolLM2-135M-Instruct-GGUF",
        "Modelo de IA (text-generation)",
    );
    con_busqueda(s, "smollm2 gguf", Vec::new(), Respuesta::Lista(1));
    s.categoria = Some(Category::Modelos);
    abrir_del_catalogo(
        s,
        modelo,
        "09816ac",
        vec![
            adjunto("SmolLM2-135M-Instruct-Q4_K_M.gguf", 101),
            adjunto("SmolLM2-135M-Instruct-Q8_0.gguf", 138),
            adjunto("SmolLM2-135M-Instruct-f16.gguf", 260),
        ],
    );
}

/// Uno con muchos archivos, en un Mac de 24 GB: varias compresiones, lo que necesita para ver, un añadido y uno antiguo.
fn modelo_con_varios_tamanos(s: &mut State) {
    let modelo = del_catalogo(
        SourceKind::HuggingFace,
        "faro",
        "Faro-8B-GGUF",
        "Modelo de IA (image-text-to-text)",
    );
    con_busqueda(s, "faro gguf", Vec::new(), Respuesta::Lista(1));
    s.categoria = Some(Category::Modelos);
    abrir_del_catalogo(
        s,
        modelo,
        "4c1e0d2",
        vec![
            adjunto("Faro-8B-Q4_K_M.gguf", 4_795),
            adjunto("Faro-8B-Q2_K.gguf", 3_130),
            adjunto("Faro-8B-Q6_K.gguf", 6_414),
            adjunto("Faro-8B-Q8_0.gguf", 8_306),
            adjunto("Faro-8B-LoRA.gguf", 90),
            adjunto("mmproj-F16.gguf", 1_105),
            adjunto("voces.pt", 12),
        ],
    );
    if let Some(equipo) = &mut s.equipo {
        equipo.ram_gib = 24.0;
    }
}

/// Uno de vídeo que va en dos, el que empieza y el que termina.
fn modelo_en_pareja(s: &mut State) {
    let modelo = del_catalogo(
        SourceKind::HuggingFace,
        "faro",
        "Faro-Video-14B-GGUF",
        "Modelo de IA (image-to-video)",
    );
    con_busqueda(s, "faro video", Vec::new(), Respuesta::Lista(1));
    s.categoria = Some(Category::Modelos);
    let archivos = ["Q4_K_M", "Q8_0"].iter().zip([9_250, 14_700]);
    let archivos = archivos.flat_map(|(q, mib)| {
        ["high", "low"].map(|r| adjunto(&format!("faro_video_14B_{r}_noise-{q}.gguf"), mib))
    });
    abrir_del_catalogo(s, modelo, "77aa01c", archivos.collect());
    if let Some(equipo) = &mut s.equipo {
        equipo.ram_gib = 24.0;
    }
}

/// Uno en trozos, que solo sirve entero y con sus ajustes al lado.
fn modelo_en_partes(s: &mut State) {
    let modelo = del_catalogo(
        SourceKind::HuggingFace,
        "faro",
        "Faro-4B",
        "Modelo de IA (text-generation)",
    );
    con_busqueda(s, "faro 4b", Vec::new(), Respuesta::Lista(1));
    s.categoria = Some(Category::Modelos);
    let pequeno = |nombre: &str| Adjunto {
        tamano: Some(4_096),
        sha256: None,
        git: Some("b".repeat(40)),
        ..adjunto(nombre, 0)
    };
    abrir_del_catalogo(
        s,
        modelo,
        "19fe6b0",
        vec![
            adjunto("model-00001-of-00002.safetensors", 4_740),
            adjunto("model-00002-of-00002.safetensors", 3_100),
            pequeno("config.json"),
            pequeno("model.safetensors.index.json"),
            pequeno("tokenizer_config.json"),
        ],
    );
    if let Some(equipo) = &mut s.equipo {
        equipo.ram_gib = 24.0;
    }
}

fn sistemas(s: &mut State) {
    let lista = [
        "debian-13.8.0-amd64-netinst.iso",
        "debian-13.8.0-arm64-netinst.iso",
        "debian-13.8.0-amd64-DVD-1.iso",
    ]
    .map(|titulo| {
        let mut r = resultado(titulo, SourceKind::Sistemas, Category::Programas, 0, 0);
        r.hit.seeders = None;
        r.hit.leechers = None;
        r.hit.size = None;
        r.hit.added = None;
        r.hit.infohash = None;
        r.hit.magnet = None;
        r.hit.torrent_url = Some(format!("https://cdimage.debian.org/{titulo}.torrent"));
        r
    });
    con_busqueda(s, "debian", lista.to_vec(), Respuesta::Lista(3));
    s.abierto = s.resultados.first().cloned();
}

fn programa_intel(s: &mut State) {
    programa(s);
    if let Some(Some(Ok(Some(version)))) = s.versiones.values_mut().next() {
        version.archivos.retain(|a| !a.nombre.contains("Apple"));
    }
}

fn programas_p2p(s: &mut State) {
    programas(s);
    s.origen = Origen::P2p;
    s.resultados.retain(|r| r.proyecto.is_none());
    s.reagrupar();
}

fn instalar_con(s: &mut State, paso: Preparada) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Instalar {
        id: "a5".into(),
        nombre: "OBS-Studio-33.0.3-macOS-Apple.dmg".into(),
        paso: Instalacion::Lista(Box::new(paso)),
    });
}

/// El router no coopera: lo que da `explicar`, con los puertos de aMule.
fn router_cerrado() -> Puertos {
    sin_id_alta(undaload_engines::puertos::Permiso::Concedido)
}

/// Los puertos se abrieron a mano y este Mac tiene ahora otra dirección.
fn mudado(causa: Causa) -> Puertos {
    let mut p = router_cerrado();
    let (antes, ahora) = ([192, 168, 1, 23].into(), [192, 168, 1, 20].into());
    let reserva = matches!(causa, Causa::OtraDireccion { .. }).then(|| reserva(antes));
    let mudanza = Mudanza {
        antes: Some(antes),
        ahora,
        causa,
    };
    crate::puertos::con_direccion(&mut p, Some(mudanza), reserva);
    p
}

fn reserva(ip: std::net::Ipv4Addr) -> Reserva {
    Reserva {
        tarjeta: "00:00:5e:00:53:17".into(),
        ip,
    }
}

fn puertos_con(s: &mut State, causa: Causa) {
    ajustes(s);
    s.puertos = Some(mudado(causa));
    s.dialogo = Some(Dialogo::Puertos { comprobado: true });
}

/// El router le ha dado otra dirección.
fn puertos_mudanza(s: &mut State) {
    puertos_con(s, Causa::OtraDireccion { intruso: None });
}

/// Lo mismo cuando cambia porque otro aparato reparte direcciones.
fn puertos_dos_reparten(s: &mut State) {
    let intruso = Some([192, 168, 1, 15].into());
    puertos_con(s, Causa::OtraDireccion { intruso });
}

/// El Mac ha saltado a la red del repetidor.
fn puertos_repetidor(s: &mut State) {
    puertos_con(s, Causa::OtraRed { en_casa: true });
}

/// Un enlace de eD2k con otra carpeta: dice dónde irá de verdad.
fn anadir_ed2k(s: &mut State) {
    descargas(s);
    s.aviso = None;
    let enlace = format!("ed2k://|file|Sintel.mkv|1153433600|{}|/", "a".repeat(32));
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new(enlace),
        carpeta: Some("/Volumes/Cine/Películas".into()),
    });
}

/// Un magnet y uno de eD2k a la vez, cada uno a su sitio.
fn anadir_mezcla(s: &mut State) {
    anadir_ed2k(s);
    if let Some(Dialogo::Anadir { texto, .. }) = &mut s.dialogo {
        let magnet = format!("magnet:?xt=urn:btih:{}&dn=Sintel", "b".repeat(40));
        *texto = rune::TextEdit::new(format!("{magnet} {}", texto.text));
    }
}

/// Todo lo que puede pasarle a una de eD2k.
fn ed2k_descargas(s: &mut State) {
    use undaload_engines::amule::{DeEd2k, FaseEd2k};
    use undaload_engines::manager::EnDisco;
    descargas(s);
    s.aviso = None;
    s.motores = vec![EngineKind::Rqbit, EngineKind::Amule];
    s.preferencias.ed2k = true;
    s.registro.clear();
    s.cola.clear();
    s.motivos.clear();
    s.subida_aparte = 240_000;
    let base = s.transferencias[0].clone();
    let fila = |id: &str, nombre: &str, estado, progreso| Transferencia {
        infohash: id.into(),
        nombre: nombre.into(),
        estado,
        progreso,
        motor: EngineKind::Amule,
        velocidad: None,
        restante: None,
        ruta: None,
        subida: None,
        ..base.clone()
    };
    let (baja, hecha) = (EstadoDescarga::Descargando, EstadoDescarga::Completada);
    s.transferencias = vec![
        Transferencia {
            comprobando: true,
            ..fila("e1", "Sherlock Jr (1924).avi", baja, 40.0)
        },
        fila("e2", "The Kid (1921).avi", baja, 100.0),
        fila("e3", "Safety Last (1923).avi", EstadoDescarga::Error, 12.0),
        fila("e4", "Nosferatu (1922).avi", hecha, 100.0),
        fila("e5", "Metropolis (1927).avi", hecha, 100.0),
        fila("e6", "The General (1926).avi", hecha, 100.0),
    ];
    let sin_espacio = undaload_engines::salud::CausaFallo::DiscoLleno.mensaje_usuario(None);
    s.motivos.insert("e3".into(), sin_espacio);
    let hace = |fase| DeEd2k {
        fase: Some(fase),
        enviando: None,
    };
    s.ed2k.insert("e2".into(), hace(FaseEd2k::Terminando));
    s.registro.push(Descarga {
        infohash: "e7".into(),
        nombre: "Un perro andaluz (1929).avi".into(),
        motor: EngineKind::Amule,
        estado: baja,
        progreso: 99.0,
        tamano: base.tamano,
        ruta: None,
    });
    s.en_disco = [
        ("e4", EnDisco::Falta),
        ("e5", EnDisco::Buscando),
        (
            "e6",
            EnDisco::SinPoderMirar("El disco «Cine» no está conectado".into()),
        ),
        ("e7", EnDisco::Falta),
    ]
    .map(|(id, e)| (id.to_owned(), e))
    .into();
}

/// Lo que queda a medias con eD2k apagado en Ajustes.
fn ed2k_apagado(s: &mut State) {
    ed2k_descargas(s);
    s.motores = vec![EngineKind::Rqbit];
    s.preferencias.ed2k = false;
    s.transferencias.clear();
    s.ed2k.clear();
    s.en_disco.clear();
    s.subida_aparte = 0;
}

/// La web va y el P2P no: lo que cuenta el pie al pulsarlo.
fn red_con_filtro(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.puertos = Some(Puertos {
        bien: false,
        texto: format!("{}.", undaload_engines::manager::RED_FILTRADA),
        guia: None,
        falta_permiso: None,
        id_alta: None,
        mudanza: None,
        filtrada: true,
        cortafuegos: false,
        delante: None,
        partes: crate::state::Partes {
            torrents: crate::state::Llegan::No,
            ..Default::default()
        },
    });
    s.dialogo = Some(Dialogo::Conexion);
}

/// La app nota que el Mac ha saltado de red y lo dice.
fn aviso_repetidor(s: &mut State) {
    descargas(s);
    s.dialogo = None;
    let p = mudado(Causa::OtraRed { en_casa: true });
    crate::runtime::aplicar(s, crate::runtime::Evento::Puertos(p, false));
}

/// Lo que da eD2k: un archivo con muchos nombres, abierto, y los que no son de fiar, al final.
fn ed2k_nombres(s: &mut State) {
    use undaload_engines::amule::ResultadoEd2k;
    use undaload_engines::ed2k::Aviso;
    let archivo = |letra: &str, nombre: &str, mib: u64, fuentes, otros: &[&str], aviso| {
        let (hash, tamano) = (letra.repeat(32), mib << 20);
        ResultadoEd2k {
            enlace: format!("ed2k://|file|{nombre}|{tamano}|{hash}|/"),
            hash,
            nombre: nombre.into(),
            tamano,
            fuentes,
            completas: 0,
            otros_nombres: otros.iter().map(|o| (*o).into()).collect(),
            aviso,
        }
    };
    let dados = vec![
        archivo(
            "a",
            "Sintel (2010) 1080p Castellano.mkv",
            1_100,
            Some(84),
            &[
                "sintel.mkv",
                "Blender Foundation - Sintel [1080p].mkv",
                "Sintel - Corto de animación.mkv",
                "[Durian] Sintel 2010.mkv",
            ],
            None,
        ),
        archivo("b", "Sintel 2010 720p.mp4", 640, Some(31), &[], None),
        archivo("c", "Sintel - Banda sonora.zip", 92, Some(12), &[], None),
        archivo(
            "d",
            "Sintel 4K.avi.exe",
            3,
            Some(950),
            &[],
            Some(Aviso::Disfrazado),
        ),
        archivo(
            "e",
            "Sintel 2 completa.avi",
            700,
            Some(410),
            &[],
            Some(Aviso::Falso),
        ),
        archivo("f", "Sintel - Guion.pdf", 2, None, &[], None),
        archivo("1", "Sintel - Carteles.rar", 40, Some(0), &[], None),
    ];
    let mas = crate::consultor::preparar_ed2k(dados, "sintel", None, &Filtros::default()).mas;
    con_busqueda(s, "sintel", mas, Respuesta::Lista(5));
    s.abierto = s.resultados.first().cloned();
}

/// macOS pregunta si deja entrar conexiones y nadie ha contestado.
fn permiso_pendiente(s: &mut State) {
    ajustes(s);
    s.puertos = Some(sin_id_alta(undaload_engines::puertos::Permiso::Pendiente));
}

/// macOS corta todo lo que entra: el cuadro lleva a su sitio en los Ajustes del Sistema.
fn puertos_firewall(s: &mut State) {
    use undaload_engines::puertos::{Diagnostico, Problema, Protocolo};
    ajustes(s);
    s.puertos = Some(crate::puertos::explicar(
        &Diagnostico {
            ip_local: Some([192, 168, 1, 20].into()),
            ip_router: Some([192, 168, 1, 1].into()),
            ip_externa: None,
            metodo: None,
            abiertos: Vec::new(),
            problema: Some(Problema::CortafuegosMac),
        },
        &[(42_011, Protocolo::Tcp)],
    ));
    s.dialogo = Some(Dialogo::Puertos { comprobado: false });
}

/// En el router ese puerto es de otro aparato, y no ha dado ninguno de los que se han probado en su lugar.
fn puertos_de_otro(s: &mut State) {
    use undaload_engines::puertos::{Diagnostico, Problema, Protocolo};
    ajustes(s);
    s.puertos = Some(crate::puertos::explicar(
        &Diagnostico {
            problema: Some(Problema::Ocupado { consta: true }),
            ..Diagnostico::default()
        },
        &[(42_011, Protocolo::Tcp), (42_011, Protocolo::Udp)],
    ));
    s.dialogo = Some(Dialogo::Puertos { comprobado: true });
}

fn sin_id_alta(permiso: undaload_engines::puertos::Permiso) -> Puertos {
    use undaload_engines::puertos::{Diagnostico, Problema, Protocolo};
    let mut p = crate::puertos::explicar(
        &Diagnostico {
            ip_local: Some([192, 168, 1, 20].into()),
            ip_router: Some([192, 168, 1, 1].into()),
            ip_externa: None,
            metodo: None,
            abiertos: Vec::new(),
            problema: Some(Problema::RouterNoAdmite),
        },
        &[(42_011, Protocolo::Tcp), (42_011, Protocolo::Udp)],
    );
    crate::puertos::con_ed2k(
        &mut p,
        undaload_engines::manager::InformeIdAlta {
            alta: false,
            baja: true,
            kad: Some(undaload_engines::amule::Kad::Cortafuegos),
            otro_amule: None,
            pasos: Vec::new(),
            guia: Some(undaload_engines::manager::Guia {
                ip_router: Some([192, 168, 1, 1].into()),
                ip_local: Some([192, 168, 1, 20].into()),
                puertos: vec![
                    (24_662, Protocolo::Tcp),
                    (24_672, Protocolo::Udp),
                    (24_665, Protocolo::Udp),
                ],
            }),
            permiso,
            mudanza: None,
            los_abre: false,
            reserva: Some(reserva([192, 168, 1, 20].into())),
            filtrada: false,
            ocupado: None,
        },
    );
    p
}

/// El diálogo de añadir con una página ya mirada.
fn con_pagina(s: &mut State, que: Option<Result<crate::paginas::QueHay, String>>) {
    descargas(s);
    s.aviso = None;
    let url = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new(url),
        carpeta: None,
    });
    if let Some(Ok(que)) = &que {
        crate::nombrar::de_pagina(s, url, que);
    }
    s.pagina = Some(crate::paginas::Pagina::nueva(url.to_owned(), que));
}

/// Lo pegado, como lo recibe la app de verdad.
fn pegado(s: &mut State, texto: &str) {
    con_pagina(s, None);
    s.dialogo = None;
    s.poner(Dialogo::Anadir {
        texto: rune::TextEdit::new(texto),
        carpeta: None,
    });
}

fn enlaces_en_lineas(s: &mut State) {
    pegado(
        s,
        "https://www.gutenberg.org/ebooks/11.epub3.images\n\
         https://www.gutenberg.org/cache/epub/1342/pg1342.txt\n\
         https://www.gutenberg.org/ebooks/2000.epub3.images",
    );
}

fn enlaces_varios(s: &mut State) {
    pegado(
        s,
        "https://archive.org/download/a/Nosferatu.torrent https://www.gutenberg.org/ebooks/1513.epub \
         https://vimeo.com/1084537 \
         magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel \
         https://archive.org/details/BigBuckBunny_124",
    );
}

/// Dos enlaces, y al segundo le falta un trozo.
fn enlace_y_cortado(s: &mut State) {
    pegado(
        s,
        "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel\n\
         magnet:?xt=urn:btih:08ada5a7a6183aae1e0",
    );
}

/// Las versiones de verdad de un corto de Blender en YouTube.
pub(crate) fn formatos_de_muestra() -> undaload_engines::video::Formatos {
    let video = |id: &str, alto: u32, codec: &str, bytes: u64| {
        serde_json::json!({
            "format_id": id, "height": alto, "width": alto * 16 / 9, "vcodec": codec,
            "acodec": "none", "filesize": bytes, "fps": if alto >= 720 { 60 } else { 30 },
        })
    };
    let sonido = |id: &str, idioma: &str, preferencia: i64| {
        serde_json::json!({
            "format_id": id, "vcodec": "none", "acodec": "mp4a.40.2", "filesize": 10_271_496,
            "language": idioma, "language_preference": preferencia,
        })
    };
    undaload_engines::video::Formatos::leer(&serde_json::json!({"duration": 635, "formats": [
        sonido("140", "en", 10),
        sonido("140-1", "es", -1),
        video("133", 240, "avc1", 9_826_041),
        video("134", 360, "avc1", 19_844_234),
        video("135", 480, "avc1", 32_178_329),
        video("298", 720, "avc1", 159_981_757),
        video("299", 1080, "avc1", 282_209_171),
        video("399", 1080, "av01", 135_906_768),
        video("308", 1440, "vp9", 521_880_793),
        video("315", 2160, "vp9", 1_468_852_876),
        video("401", 2160, "av01", 701_544_095),
    ]}))
}

fn video(s: &mut State) {
    use undaload_engines::video::{Origen, Subtitulo};
    let subtitulo = |codigo: &str, origen| Subtitulo {
        codigo: codigo.to_owned(),
        origen,
    };
    con_pagina(
        s,
        Some(Ok(crate::paginas::QueHay::Video(
            undaload_engines::video::Ficha {
                url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ".into(),
                titulo: std::env::var("UNDALOAD_TITULO").unwrap_or_else(|_| {
                    "Big Buck Bunny 60fps 4K - Official Blender Foundation Short Film".into()
                }),
                autor: Some("Blender".into()),
                duracion: Some(std::time::Duration::from_secs(635)),
                miniatura: Some(MINIATURA_DE_MUESTRA.into()),
                formatos: formatos_de_muestra(),
                subtitulos: vec![
                    subtitulo("en", Origen::Autor),
                    subtitulo("es", Origen::Automaticos),
                ],
                capitulos: (0..6)
                    .map(|i| undaload_engines::video::Trozo {
                        desde: i * 100,
                        hasta: None,
                    })
                    .collect(),
                idiomas: vec!["es-ES".into()],
                ..Default::default()
            },
        ))),
    );
}

/// La de un vídeo que se está añadiendo. En una captura no hay red: se ve su sitio.
const MINIATURA_DE_MUESTRA: &str = "https://i.ytimg.com/vi/aqz-KE-bpKQ/maxresdefault.jpg";

fn video_opciones(s: &mut State) {
    video(s);
    if let Some(p) = &mut s.pagina {
        p.mas = true;
    }
}

fn video_trozo(s: &mut State) {
    video_opciones(s);
    if let Some(p) = &mut s.pagina {
        p.trozo = Some(crate::paginas::CamposTrozo {
            desde: rune::TextEdit::new("1:05"),
            hasta: rune::TextEdit::new("2:30"),
        });
    }
}

/// Lo que se está emitiendo desde hace dos horas.
fn directo(s: &mut State) {
    use undaload_engines::video::{Emision, Formatos};
    let formato = |id: &str, alto: u32, tasa: u32| {
        serde_json::json!({
            "format_id": id, "height": alto, "width": alto * 16 / 9, "vcodec": "avc1",
            "acodec": "mp4a.40.2", "tbr": tasa, "fps": 30,
        })
    };
    con_pagina(
        s,
        Some(Ok(crate::paginas::QueHay::Video(
            undaload_engines::video::Ficha {
                url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ".into(),
                titulo: "Paseo espacial desde la Estación Espacial Internacional".into(),
                autor: Some("NASA".into()),
                emision: Some(Emision {
                    empieza: Some(crate::consultor::ahora() - 7_300),
                    por_empezar: false,
                    desde_el_principio: true,
                }),
                formatos: Formatos::leer(&serde_json::json!({"formats": [
                    formato("300", 720, 2_922),
                    formato("94", 480, 1_282),
                    formato("93", 360, 962),
                ]})),
                ..Default::default()
            },
        ))),
    );
}

fn reproductor_perfil_5(s: &mut State) {
    reproductor(s);
    crate::reproduccion::decir_los_colores(s);
}

fn video_calidades(s: &mut State) {
    video(s);
    s.selectores.abierto = Some("pagina-calidad");
}

fn video_falta(s: &mut State) {
    con_pagina(s, Some(Ok(crate::paginas::QueHay::FaltanVideos)));
}

fn video_falta_galeria(s: &mut State) {
    con_pagina(s, Some(Ok(crate::paginas::QueHay::FaltanGalerias)));
}

fn video_galeria(s: &mut State) {
    // La última aún no ha llegado.
    for i in 0..6 {
        s.caratulas.poner_ejemplo_de_muestra(
            &format!("https://upload.wikimedia.org/thumb/faro-{i}.jpg"),
            &recordar::estampa(i),
        );
    }
    let faros = [
        "Faro de Kjeungskjær, Noruega",
        "Faro de Chipiona al anochecer",
        "Torre de Hércules, La Coruña",
        "Faro de Finisterre",
        "Faro de Ar-Men con temporal",
        "Faro de Bell Rock",
        "Faro del cabo de Gata",
    ];
    let elementos = (0..42)
        .map(|i| undaload_engines::video::ElementoLista {
            url: format!("https://upload.wikimedia.org/faro-{i}.jpg"),
            titulo: match i / faros.len() {
                0 => faros[i].to_owned(),
                vuelta => format!("{} ({vuelta})", faros[i % faros.len()]),
            },
            extension: Some("jpg".into()),
            miniatura: Some(format!("https://upload.wikimedia.org/thumb/faro-{i}.jpg")),
            ..Default::default()
        })
        .collect();
    let lista = undaload_engines::video::Lista {
        url: "https://commons.wikimedia.org/wiki/Category:Featured_pictures_of_lighthouses".into(),
        titulo: "Featured pictures of lighthouses".into(),
        completa: true,
        imagenes: true,
        elementos,
        ..Default::default()
    };
    con_pagina(s, Some(Ok(crate::paginas::QueHay::Lista(lista))));
}

fn video_con_cuenta(s: &mut State) {
    con_pagina(s, Some(Err("Esa página pide entrar con una cuenta".into())));
}

fn video_entrar(s: &mut State) {
    video_con_cuenta(s);
    if let Some(p) = &mut s.pagina {
        p.url = "https://www.youtube.com/watch?v=aqz-KE-bpKQ".into();
    }
    crate::cuentas_web::desde_anadir(s);
}

fn video_entrando(s: &mut State) {
    video_con_cuenta(s);
    if let Some(p) = &mut s.pagina {
        p.url = "https://vimeo.com/1084537".into();
    }
    crate::cuentas_web::desde_anadir(s);
    if let Some(Dialogo::CuentaWeb { ventana, .. }) = &mut s.dialogo {
        *ventana = Some(crate::cuentas_web::Ventana::nueva().0);
    }
}

fn archivo_directo(s: &mut State) {
    con_pagina(
        s,
        Some(Ok(crate::paginas::QueHay::Archivo {
            nombre: Some("ubuntu-26.04.1-desktop-arm64.iso".into()),
            tamano: Some(3_812_345_856),
            sha256: None,
            google_sin_analizar: false,
        })),
    );
    if let Some(campo) = s.nombrar.as_mut().and_then(|n| n.campo.as_mut()) {
        campo.texto = rune::TextEdit::new("Ubuntu para el portátil viejo");
    }
}

fn emisora(s: &mut State) {
    con_pagina(
        s,
        Some(Ok(crate::paginas::QueHay::Emision(
            crate::paginas::Emitida {
                directo: crate::reproduccion::Directo::Radio,
                nombre: Some("Radio Marejada".into()),
                genero: Some("Jazz y bossa nova".into()),
                kbps: Some(128),
                url: None,
            },
        ))),
    );
    let url = "https://radio.example/jazz";
    if let Some(pagina) = &mut s.pagina {
        pagina.url = url.to_owned();
    }
    if let Some(Dialogo::Anadir { texto, .. }) = &mut s.dialogo {
        *texto = rune::TextEdit::new(url);
    }
}

fn drive_archivo_grande(s: &mut State) {
    con_pagina(
        s,
        Some(Ok(crate::paginas::QueHay::Archivo {
            nombre: Some("paquete de texturas libres.zip".into()),
            tamano: Some(262_144_000),
            sha256: None,
            google_sin_analizar: true,
        })),
    );
    let url = "https://drive.google.com/file/d/archivo-publico-de-prueba/view";
    if let Some(pagina) = &mut s.pagina {
        pagina.url = url.to_owned();
    }
    if let Some(Dialogo::Anadir { texto, .. }) = &mut s.dialogo {
        *texto = rune::TextEdit::new(url);
    }
}

fn mega_archivo(s: &mut State) {
    let url = "https://mega.nz/file/archivo_de_muestra";
    con_pagina(
        s,
        Some(Ok(crate::paginas::QueHay::Archivo {
            nombre: Some("recursos de pintura libres.zip".into()),
            tamano: Some(84_934_656),
            sha256: None,
            google_sin_analizar: false,
        })),
    );
    if let Some(pagina) = &mut s.pagina {
        pagina.url = url.to_owned();
    }
    if let Some(Dialogo::Anadir { texto, .. }) = &mut s.dialogo {
        *texto = rune::TextEdit::new(url);
    }
}

fn mega_carpeta(s: &mut State) {
    use undaload_engines::video::{ElementoLista, Lista};
    let url = "https://mega.nz/folder/carpeta_de_muestra";
    let lista = Lista {
        url: url.to_owned(),
        titulo: "Recursos de pintura libres".to_owned(),
        autor: Some("MEGA".to_owned()),
        total: Some(3),
        completa: true,
        archivos_directos: true,
        elementos: vec![
            ElementoLista {
                url: "https://mega.nz/file/referencias".to_owned(),
                titulo: "referencias.pdf".to_owned(),
                tamano: Some(24_117_248),
                ..ElementoLista::default()
            },
            ElementoLista {
                url: "https://mega.nz/file/paletas".to_owned(),
                titulo: "paletas.png".to_owned(),
                tamano: Some(8_388_608),
                ..ElementoLista::default()
            },
            ElementoLista {
                url: "https://mega.nz/file/notas".to_owned(),
                titulo: "notas.txt".to_owned(),
                tamano: Some(2_048),
                ..ElementoLista::default()
            },
        ],
        ..Lista::default()
    };
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new(url),
        carpeta: None,
    });
    s.pagina = Some(crate::paginas::Pagina::nueva(
        url.to_owned(),
        Some(Ok(crate::paginas::QueHay::Lista(lista))),
    ));
}

/// Una carpeta con nombres que no caben, uno sin tamaño y muchos archivos.
fn mega_carpeta_larga(s: &mut State) {
    use undaload_engines::video::{ElementoLista, Lista};
    mega_carpeta(s);
    let url = "https://mega.nz/folder/carpeta_de_muestra";
    let elementos = (0..180_u32)
        .map(|i| ElementoLista {
            url: format!("https://mega.nz/file/lamina{i}"),
            titulo: match i {
                0 => "Lámina_náutica_del_Atlántico_norte_escaneada_a_1200_ppp_sin_comprimir_v2.tif"
                    .to_owned(),
                1 => "a".to_owned(),
                2 => "深海の地図 🌊 العربية.pdf".to_owned(),
                _ => format!("lámina {i:03}.tif"),
            },
            tamano: (i != 1).then_some(987_654_321_012_u64 >> (i % 30)),
            ..ElementoLista::default()
        })
        .collect();
    let lista = Lista {
        url: url.to_owned(),
        titulo: "Copia_de_seguridad_de_todas_las_láminas_escaneadas_a_máxima_resolución_2026"
            .to_owned(),
        autor: Some("MEGA".to_owned()),
        total: Some(180),
        completa: true,
        archivos_directos: true,
        elementos,
        ..Lista::default()
    };
    s.pagina = Some(crate::paginas::Pagina::nueva(
        url.to_owned(),
        Some(Ok(crate::paginas::QueHay::Lista(lista))),
    ));
}

fn anadir_mirando(s: &mut State) {
    anadir(s);
    if let Some(n) = &mut s.nombrar {
        n.torrent = None;
        n.campo = None;
    }
}

fn lista_de_muestra(cuantos: usize, canal: bool) -> undaload_engines::video::Lista {
    use undaload_engines::video::{ElementoLista, Lista};
    const CORTOS: [(&str, u64); 8] = [
        ("Sintel", 888),
        ("Tears of Steel", 734),
        ("Cosmos Laundromat: First Cycle", 730),
        ("Spring", 464),
        ("Agent 327: Operation Barbershop", 231),
        ("Coffee Run", 184),
        ("[Private video]", 0),
        ("Charge", 287),
    ];
    Lista {
        imagenes: false,
        url: "https://www.youtube.com/playlist?list=PL6B3937A5D230E335".into(),
        titulo: if canal {
            "Blender"
        } else {
            "Cortos abiertos de Blender"
        }
        .into(),
        autor: Some("Blender".into()),
        total: None,
        canal,
        completa: true,
        archivos_directos: false,
        elementos: (0..cuantos)
            .map(|i| {
                let (titulo, segundos) = CORTOS[i % CORTOS.len()];
                ElementoLista {
                    url: format!("https://www.youtube.com/watch?v={i:011}"),
                    titulo: match i / CORTOS.len() {
                        0 => titulo.to_owned(),
                        _ if titulo.starts_with('[') => titulo.to_owned(),
                        n => format!("{titulo}, cómo se hizo ({n})"),
                    },
                    duracion: (segundos > 0).then(|| std::time::Duration::from_secs(segundos)),
                    seccion: canal.then(|| {
                        let parte = if i % 5 == 4 { "Shorts" } else { "Videos" };
                        format!("Blender - {parte}")
                    }),
                    cerrado: segundos == 0,
                    ..ElementoLista::default()
                }
            })
            .collect(),
    }
}

fn video_lista(s: &mut State) {
    let lista = lista_de_muestra(18, false);
    con_pagina(s, Some(Ok(crate::paginas::QueHay::Lista(lista))));
    crate::lista_web::alternar(s, 1);
}

fn carpeta_pixeldrain(s: &mut State) {
    use undaload_engines::video::{ElementoLista, Lista};
    let url = "https://pixeldrain.com/l/lista_publica";
    let lista = Lista {
        url: url.to_owned(),
        titulo: "Recursos de dibujo abiertos".to_owned(),
        autor: Some("Pixeldrain".to_owned()),
        total: Some(3),
        completa: true,
        archivos_directos: true,
        elementos: vec![
            ElementoLista {
                url: "https://pixeldrain.com/u/archivo1".to_owned(),
                titulo: "guía de color.pdf".to_owned(),
                tamano: Some(18_874_368),
                sha256: Some("a".repeat(64)),
                ..ElementoLista::default()
            },
            ElementoLista {
                url: "https://pixeldrain.com/u/archivo2".to_owned(),
                titulo: "muestras.png".to_owned(),
                tamano: Some(5_242_880),
                sha256: None,
                ..ElementoLista::default()
            },
            ElementoLista {
                url: "https://pixeldrain.com/u/archivo3".to_owned(),
                titulo: "paleta.txt".to_owned(),
                tamano: Some(2_048),
                sha256: None,
                ..ElementoLista::default()
            },
        ],
        ..Lista::default()
    };
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new(url),
        carpeta: None,
    });
    s.pagina = Some(crate::paginas::Pagina::nueva(
        url.to_owned(),
        Some(Ok(crate::paginas::QueHay::Lista(lista))),
    ));
}

fn enlace_requiere_web(s: &mut State) {
    let url = "https://www.mediafire.com/file/ejemplo/archivo.zip/file";
    con_pagina(
        s,
        Some(Err(
            "MediaFire pide abrir su página para continuar con este enlace".to_owned(),
        )),
    );
    if let Some(pagina) = &mut s.pagina {
        pagina.url = url.to_owned();
    }
    if let Some(Dialogo::Anadir { texto, .. }) = &mut s.dialogo {
        *texto = rune::TextEdit::new(url);
    }
}

fn video_canal(s: &mut State) {
    let lista = lista_de_muestra(1_217, true);
    con_pagina(s, Some(Ok(crate::paginas::QueHay::Lista(lista))));
    if let Some(p) = &mut s.pagina {
        p.llegando = true;
    }
}

fn video_preparando(s: &mut State) {
    use undaload_engines::componentes::Componente;
    con_pagina(s, None);
    s.componentes
        .insert(Componente::Conversor, EstadoComponente::Listo);
    s.componentes.insert(
        Componente::Javascript,
        EstadoComponente::Preparando {
            que: "Descargando".into(),
            progreso: 0.4,
        },
    );
}

fn red_ed2k(s: &mut State) {
    use undaload_engines::amule::{Conexion, Id, Kad, RedEd2k, Servidor};
    ajustes(s);
    let servidores = [
        ("eMule Security", 61_420, 9_800_412),
        ("eMule Sunrise", 32_118, 5_204_377),
        ("GrupoTS Server", 18_902, 3_118_009),
        ("Sharing-Devils No.1", 7_344, 1_020_556),
        ("203.0.113.77:4232", 312, 40_118),
    ];
    s.dialogo = Some(Dialogo::Ed2k {
        direccion: rune::TextEdit::new(""),
        red: Some(Ok(RedEd2k {
            conexion: Conexion {
                ed2k: Some(Id::Alta),
                kad: Some(Kad::Abierto),
                servidor: Some("eMule Security".into()),
                servidor_ip: None,
                ip_publica: None,
                kad_llega: Some(true),
                desde: None,
            },
            servidores: servidores
                .iter()
                .zip(1..)
                .map(|((nombre, usuarios, archivos), id)| Servidor {
                    id,
                    nombre: (*nombre).into(),
                    direccion: String::new(),
                    usuarios: *usuarios,
                    archivos: *archivos,
                })
                .collect(),
        })),
        ocupado: false,
    });
}

fn puertos_a_mano(s: &mut State) {
    ajustes(s);
    s.puertos = Some(router_cerrado());
    s.dialogo = Some(Dialogo::Puertos { comprobado: true });
}

fn asistente_puertos(s: &mut State) {
    asistente_propone(s);
    let p = router_cerrado();
    s.mensajes.truncate(2);
    s.mensajes.push(Mensaje {
        guia: true,
        ..Mensaje::nuevo(Rol::Asistente, p.texto.clone())
    });
    s.puertos = Some(p);
}

fn instalar(s: &mut State) {
    let firma = Firma::Notarizada("Ada Ejemplo".into());
    instalar_con(
        s,
        Preparada::de_muestra("OBS", "33.0.3", firma, Some("32.1.0")),
    );
}

fn instalado(s: &mut State) {
    instalar(s);
    if let Some(Dialogo::Instalar { paso, .. }) = &mut s.dialogo {
        *paso = Instalacion::Hecha("/Applications/OBS.app".into());
    }
}

fn instalar_anonimo(s: &mut State) {
    instalar_con(
        s,
        Preparada::de_muestra("QuickRecorder", "1.7.2", Firma::Anonima, Some("1.6.0")),
    );
}

fn asistente_instala(s: &mut State) {
    programa(s);
    let obs = s.abierto.take();
    s.pantalla = Pantalla::Asistente;
    let Some(obs) = obs else { return };
    let encargo = crate::encargo::proponer_bajar(s, &obs, &[Faena::Instalar]);
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "Instálame algo libre para grabar la pantalla"),
        Mensaje {
            resultados: vec![obs],
            encargo,
            ..Mensaje::nuevo(
                Rol::Asistente,
                "Este es el que mejor encaja. Pulsa el botón y lo hago todo seguido.",
            )
        },
    ]
    .into();
}

fn sin_garantias(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::SinGarantias {
        id: "a5".into(),
        nombre: "Haxan (1922) Criterion 1080p".into(),
        repetir: true,
        luego: Luego::Finder,
    });
}

/// Con lo que se ha visto en él, que es lo que ayuda a decidir.
fn sin_garantias_por_que(s: &mut State) {
    use undaload_engines::explicacion::{Hallazgo, Suerte};
    sin_garantias(s);
    if let Some(Dialogo::SinGarantias { repetir, .. }) = &mut s.dialogo {
        *repetir = false;
    }
    let archivo = "Extras/Abrir para ver.terminal".to_owned();
    s.verificaciones.insert(
        "a5".into(),
        Verificacion::Hecha(Resumen {
            analizados: 4,
            dudosos: vec![archivo.clone()],
            hallazgos: vec![Hallazgo {
                archivo,
                suerte: Suerte::Dudoso,
                por_que: vec!["Al abrirlo ejecuta órdenes en tu Mac".into()],
            }],
            ..Resumen::default()
        }),
    );
}

fn ver_sin_garantias(s: &mut State) {
    sin_garantias(s);
    if let Some(Dialogo::SinGarantias { luego, .. }) = &mut s.dialogo {
        *luego = Luego::Ver {
            indice: 0,
            ruta: "Haxan.mkv".into(),
            archivos: Vec::new(),
            en_tele: false,
        };
    }
}

fn opinion_encaja(s: &mut State) {
    use undaload_brain::opinar::{Opinion, Veredicto};
    solo(s, &["a3", "a4", "a5"]);
    if let Some(t) = s.transferencias.iter_mut().find(|t| t.infohash == "a4") {
        t.estado = EstadoDescarga::Completada;
        t.progreso = 100.0;
    }
    s.verificaciones.insert(
        "a4".into(),
        Verificacion::Hecha(Resumen {
            analizados: 1,
            motores: vec!["clamscan".into()],
            ..Resumen::default()
        }),
    );
    s.opiniones.insert(
        "a4".into(),
        Opinion {
            veredicto: Veredicto::Cuadra,
            motivo: "Todo encaja: es un vídeo MKV de tamaño normal y sin señales raras.".into(),
            hecho: "tipo_real".into(),
        },
    );
    s.descarga_abierta = Some("a4".into());
    s.detalle = Some(Ok(Detalle::default()));
}

fn opinion_dudosa(s: &mut State) {
    use undaload_brain::opinar::{Opinion, Veredicto};
    solo(s, &["a3", "a4", "a5"]);
    if let Some(t) = s.transferencias.iter_mut().find(|t| t.infohash == "a4") {
        t.estado = EstadoDescarga::Completada;
        t.progreso = 100.0;
    }
    s.verificaciones.insert(
        "a4".into(),
        Verificacion::Hecha(Resumen {
            analizados: 1,
            motores: vec!["clamscan".into()],
            ..Resumen::default()
        }),
    );
    s.opiniones.insert(
        "a4".into(),
        Opinion {
            veredicto: Veredicto::Sospechoso,
            motivo: "Pediste una película y dentro hay un programa de Windows.".into(),
            hecho: "contenido".into(),
        },
    );
    s.descarga_abierta = Some("a4".into());
    s.detalle = Some(Ok(Detalle::default()));
}

fn opinion_cuadro(s: &mut State) {
    opinion_dudosa(s);
    let nombre = s
        .transferencias
        .iter()
        .find(|t| t.infohash == "a4")
        .map_or_else(
            || "A Trip to the Moon (1902)".to_owned(),
            |t| t.nombre.clone(),
        );
    s.dialogo = Some(Dialogo::SinGarantias {
        id: "a4".into(),
        nombre,
        repetir: false,
        luego: Luego::Finder,
    });
}

/// La lista con unas pocas, para que quepan enteras.
fn solo(s: &mut State, ids: &[&str]) {
    descargas(s);
    s.aviso = None;
    s.altas.clear();
    s.registro.clear();
    s.transferencias
        .retain(|t| ids.contains(&t.infohash.as_str()));
}

/// Un torrent que terminó con malware y otro cuyo archivo no se pudo apartar: la app los detuvo.
fn con_malware(s: &mut State) {
    solo(s, &["a1", "a3", "a5"]);
    let peor = Resumen {
        sin_aislar: vec!["Haxan.mkv.exe: el disco es de solo lectura".into()],
        ..Resumen::default()
    };
    let malo = Resumen {
        aislados: vec!["Nosferatu.mkv.exe".into()],
        ..Resumen::default()
    };
    for (id, resumen) in [("a3", malo), ("a5", peor)] {
        if let Some(t) = s.transferencias.iter_mut().find(|t| t.infohash == id) {
            t.estado = EstadoDescarga::Pausada;
            t.progreso = 100.0;
        }
        s.verificaciones
            .insert(id.into(), Verificacion::Hecha(resumen));
    }
}

fn con_malware_abierta(s: &mut State) {
    con_malware(s);
    s.apartados = Some(apartados());
    s.descarga_abierta = Some("a3".into());
    s.detalle = Some(Ok(Detalle {
        magnet: "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10".into(),
        ..Detalle::default()
    }));
}

/// Lo que la persona comparte suyo: uno en marcha y otro parado.
fn propias(s: &mut State) {
    solo(s, &["a1", "a3", "a4"]);
    for (id, nombre, estado) in [
        ("a3", "Fotos del verano", EstadoDescarga::Pausada),
        ("a4", "Mi documental.mov", EstadoDescarga::Completada),
    ] {
        if let Some(t) = s.transferencias.iter_mut().find(|t| t.infohash == id) {
            t.nombre = nombre.into();
            t.estado = estado;
            t.progreso = 100.0;
        }
        s.verificaciones.remove(id);
        s.propias.insert(id.into());
    }
}

/// Uno suyo que ha seguido editando desde que lo comparte, con su ficha.
fn propia_cambiada(s: &mut State) {
    propias(s);
    if let Some(t) = s.transferencias.iter_mut().find(|t| t.infohash == "a4") {
        t.estado = EstadoDescarga::Error;
        t.progreso = 82.0;
    }
    s.motivos.insert(
        "a4".into(),
        "Ha cambiado desde que lo compartes y ya no se comparte. Tu archivo está como lo dejaste: para \
         compartir el de ahora, deja de compartir este y vuelve a compartirlo"
            .into(),
    );
    s.descarga_abierta = Some("a4".into());
    s.detalle = Some(Ok(Detalle {
        ajustes: Some(undaload_engines::store::AjustesTorrent::default()),
        ..Detalle::default()
    }));
    s.desplegados.insert(crate::state::Plegado::Torrent);
}

/// Terminadas cuyo archivo se ha borrado o está en un disco desconectado.
fn faltan(s: &mut State) {
    use undaload_engines::manager::EnDisco;
    descargas_terminadas(s);
    let ids: Vec<String> = s
        .filas()
        .into_iter()
        .filter(|f| f.terminada())
        .map(|f| f.id)
        .collect();
    let motivos = [
        EnDisco::Falta,
        EnDisco::SinDisco("Cine".into()),
        EnDisco::SinPoderMirar("no hay permiso para leer la carpeta".into()),
    ];
    s.en_disco = ids.into_iter().zip(motivos).collect();
}

/// Torrents enteros que se dejaron de compartir: siguen siendo terminados.
fn terminadas_paradas(s: &mut State) {
    descargas_terminadas(s);
    for t in &mut s.transferencias {
        if t.motor == EngineKind::Rqbit {
            t.estado = EstadoDescarga::Pausada;
            t.subida = None;
        }
    }
}

fn terminada_parada_abierta(s: &mut State) {
    terminadas_paradas(s);
    let suya = s
        .filas()
        .into_iter()
        .find(|f| f.motor == EngineKind::Rqbit && f.viva);
    s.descarga_abierta = suya.map(|f| f.id);
    s.detalle = Some(Ok(Detalle {
        magnet: "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10".into(),
        ..Detalle::default()
    }));
}

/// Lo que se pide desde el menú de una descarga se sigue en su ficha.
fn trabajo_en_la_ficha(s: &mut State) {
    con_plan(s, "", "", SERIE, &[Faena::Convertir(None)]);
    marchas(
        s,
        crate::encargo::Estado::EnMarcha,
        &[(Marcha::EnMarcha, "")],
    );
    if let Some(e) = s.encargos.last_mut() {
        e.pasos[0].avance = Some(0.42);
    }
    s.mensajes.clear();
    s.pantalla = Pantalla::Descargas;
    s.descarga_abierta = s.encargos.last().map(|e| e.pasos[0].id.clone());
    s.detalle = Some(Ok(Detalle::default()));
}

fn apartados() -> Vec<undaload_engines::manager::Apartado> {
    use undaload_engines::manager::{Apartado, DeDonde};
    let de = |infohash: &str, titulo: &str, archivo: &str, motivo: &str| DeDonde {
        ficha: 0,
        infohash: infohash.into(),
        titulo: titulo.into(),
        archivo: archivo.into(),
        motivo: motivo.into(),
        origen: format!("/tmp/{archivo}").into(),
        sha256: String::new(),
    };
    let uno = |de: Option<DeDonde>, nombre: &str, tamano, fecha| Apartado {
        de,
        nombre: nombre.into(),
        sitio: format!("/tmp/Cuarentena/{nombre}").into(),
        tamano,
        fecha,
    };
    vec![
        uno(
            Some(de(
                "a3",
                "Nosferatu (1922)",
                "Nosferatu.mkv.exe",
                "Se hace pasar por un vídeo y es un programa",
            )),
            "Nosferatu.mkv.exe",
            4_300_000,
            1_798_000_000,
        ),
        uno(
            Some(de(
                "b9",
                "Colección de fuentes tipográficas con un nombre muy largo que no cabe en una línea",
                "herramientas/instalador-de-fuentes-tipograficas-version-definitiva-2024.zip",
                "El antivirus lo reconoce: Win.Trojan.Agent-7376538-0",
            )),
            "instalador-de-fuentes-tipograficas-version-definitiva-2024.zip",
            812_000_000,
            1_797_400_000,
        ),
        uno(None, "crack.exe", 91_000, 1_790_000_000),
    ]
}

/// Lo que se apartó: con su descarga, de una que ya se quitó y de antes de que se apuntara.
fn cuarentena(s: &mut State) {
    con_malware(s);
    s.apartados = Some(apartados());
    s.dialogo = Some(Dialogo::Cuarentena { devolver: None });
}

fn cuarentena_vacia(s: &mut State) {
    descargas(s);
    s.apartados = Some(Vec::new());
    s.dialogo = Some(Dialogo::Cuarentena { devolver: None });
}

fn cuarentena_devolver(s: &mut State) {
    cuarentena(s);
    s.dialogo = Some(Dialogo::Cuarentena {
        devolver: apartados().into_iter().next(),
    });
}

fn ajustes_cuarentena(s: &mut State) {
    ajustes(s);
    s.apartados = Some(apartados());
}

fn dejar_de_compartir(s: &mut State) {
    propias(s);
    s.dialogo = s.fila_por_id("a4").map(|f| crate::entregar::quitar(s, &f));
}

fn percance(s: &mut State, que: impl FnOnce(&mut State)) {
    descargas(s);
    s.aviso = None;
    que(s);
    crate::percances::ensenar(s);
}

fn base_reparada(s: &mut State) {
    use undaload_engines::{rescate::Rescate, store::Apertura};
    percance(s, |s| {
        let rescate = Rescate {
            copia: Some("/tmp/undaload.danada-1797935748.db".into()),
            filas: 812,
            de_la_copia: 41,
            entera: false,
        };
        crate::percances::de_la_base(s, Apertura::Reparada(rescate));
    });
}

fn base_de_cero(s: &mut State) {
    use undaload_engines::store::Apertura;
    s.pantalla = Pantalla::Descargas;
    let copia = Some("/tmp/undaload.danada-1797935748.db".into());
    crate::percances::de_la_base(s, Apertura::DeCero(copia));
    crate::percances::ensenar(s);
}

fn sin_datos(s: &mut State) {
    s.pantalla = Pantalla::Descargas;
    crate::percances::sin_datos(
        s,
        "No se puede abrir el registro de descargas: disk I/O error",
    );
    crate::percances::ensenar(s);
}

fn datos_posteriores(s: &mut State) {
    s.pantalla = Pantalla::Descargas;
    crate::percances::de_una_posterior(s);
    crate::percances::ensenar(s);
}

fn datos_posteriores_bajando(s: &mut State) {
    datos_posteriores(s);
    s.al_dia.estado = Some(undaload_actualizar::Estado::Bajando("0.2.0".into(), 0.42));
    crate::percances::contar_la_busqueda(s);
}

fn arreglando_datos(s: &mut State) {
    s.percances.push(crate::abriendo::percance(true));
    crate::percances::ensenar(s);
}

fn ajustes_danados(s: &mut State) {
    percance(s, |s| {
        crate::percances::de_los_ajustes(s, crate::percances::Ajustes::DeAntes);
    });
}

fn red_por_elegir(s: &mut State) {
    percance(s, |s| {
        s.preferencias.interfaz = undaload_engines::rqbit::RED_POR_ELEGIR.into();
        for t in &mut s.transferencias {
            t.velocidad = None;
        }
        crate::percances::de_los_ajustes(s, crate::percances::Ajustes::DeFabrica);
    });
}

fn red_por_elegir_ajustes(s: &mut State) {
    ajustes(s);
    s.aviso = None;
    s.preferencias.interfaz = undaload_engines::rqbit::RED_POR_ELEGIR.into();
    s.selectores.tuneles = vec![crate::la_vpn::de_muestra("utun7", "Proton VPN")];
    s.selectores.abierto = Some("red");
}

/// Los ajustes del asistente en un Mac con esa memoria y esas calidades en el disco.
fn calidades(s: &mut State, chip: &str, gpu: u32, ram: f64, en_disco: &[&str]) {
    use crate::modelo::{Fila, Panorama};
    use undaload_brain::eleccion::{self, Calidad};

    ajustes(s);
    let mac = MachineFacts {
        ram_gib: ram,
        arm64: true,
        chip: Some(chip.to_owned()),
        disk_free_gib: Some(120.0),
        gpu_cores: Some(gpu),
        macos: Some(undaload_sistema::VersionMac::nueva(27, 2, 1)),
    };
    let motor = eleccion::motor(&mac).expect("motor");
    let vigente = eleccion::recomendado(&mac, motor);
    let tiene = |c: Calidad| en_disco.contains(&c.datos().sigla.as_str());
    let filas = eleccion::calidades(&mac, motor, vigente.contexto)
        .into_iter()
        .map(|opcion| {
            let q = opcion.ajuste.calidad;
            let ocupa: u64 = q.datos().trozos.iter().map(|t| t.bytes).sum();
            Fila {
                en_disco: tiene(q),
                por_bajar: if tiene(q) { 0 } else { ocupa },
                impide: opcion.motivo.map(|m| m.mensaje().to_owned()),
                borrable: (tiene(q) && q != vigente.calidad).then_some(ocupa),
                medida: (tiene(q) && q == vigente.calidad).then_some(41.0),
                opcion,
            }
        })
        .collect();
    let panorama = Panorama {
        filas,
        contextos: eleccion::contextos(&mac, motor, vigente.calidad),
        vigente,
        automatico: true,
        rebajado: false,
        ajeno: false,
        contesta: crate::modelo::Contesta::Nadie,
    };
    s.equipo = Some(mac);
    s.dialogo = Some(Dialogo::Asistente {
        panorama: Some(panorama),
        todo: false,
        borrar: None,
    });
}

fn calidad(s: &mut State) {
    calidades(s, "Apple M5 Pro", 16, 24.0, &["Q2_K_XL", "IQ3_XXS"]);
}

/// Uno de los que leen despacio: se recomienda menos conversación, y se dice por qué.
fn calidad_m2(s: &mut State) {
    calidades(s, "Apple M2", 10, 24.0, &["IQ2_S"]);
}

/// Uno de 8 GB, con el modelo pequeño.
fn calidad_ocho(s: &mut State) {
    let suyo = undaload_brain::eleccion::Calidad::PEQUENA.datos();
    calidades(s, "Apple M1", 7, 8.0, &[&suyo.sigla]);
}

fn calidad_todas(s: &mut State) {
    calidad(s);
    if let Some(Dialogo::Asistente {
        panorama: Some(p),
        todo,
        borrar,
    }) = &mut s.dialogo
    {
        (p.rebajado, p.automatico, *todo) = (true, false, true);
        s.preferencias.calidad_asistente = p.vigente.calidad.datos().sigla.clone();
        *borrar = Some(p.filas[0].opcion.ajuste.calidad);
    }
}

/// Al gestor no le cabe y lo sirve la app con lo que queda.
fn calidad_en_su_lugar(s: &mut State) {
    calidad(s);
    if let Some(Dialogo::Asistente {
        panorama: Some(p), ..
    }) = &mut s.dialogo
    {
        p.ajeno = true;
        p.contesta = crate::modelo::Contesta::Propio {
            ajuste: p.vigente,
            memoria: 12_800,
            en_su_lugar: true,
        };
    }
}

fn calidad_pequeno(s: &mut State) {
    calidades(s, "Apple M4", 10, 16.0, &[]);
}

fn calidad_mirando(s: &mut State) {
    ajustes(s);
    s.dialogo = Some(Dialogo::Asistente {
        panorama: None,
        todo: false,
        borrar: None,
    });
}

fn licencias(s: &mut State) {
    ajustes(s);
    s.aviso = None;
    crate::vista::abrir_licencias(s);
}

fn licencias_filtradas(s: &mut State) {
    licencias(s);
    if let Some(Dialogo::Licencias { filtro, .. }) = &mut s.dialogo {
        *filtro = rune::TextEdit::new("mpl");
    }
}

fn licencia_abierta(s: &mut State) {
    licencias(s);
    if let Some(Dialogo::Licencias {
        fichas, abierta, ..
    }) = &mut s.dialogo
    {
        *abierta = fichas.iter().position(|f| f.pieza.nombre == "librqbit");
    }
}

fn licencia_dbip(s: &mut State) {
    licencias(s);
    if let Some(Dialogo::Licencias {
        fichas, abierta, ..
    }) = &mut s.dialogo
    {
        *abierta = fichas
            .iter()
            .position(|f| f.pieza.nombre == "DB-IP Lite (país)");
    }
}

fn demasiado_grande(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.verificaciones.insert(
        "a4".into(),
        Verificacion::Hecha(Resumen {
            analizados: 1,
            parcial: true,
            dudosos: vec!["Windows 11 25H2 (x64).iso".into()],
            grandes: vec!["Windows 11 25H2 (x64).iso".into()],
            ..Resumen::default()
        }),
    );
}

fn demasiado_grande_abrir(s: &mut State) {
    demasiado_grande(s);
    s.dialogo = Some(Dialogo::SinGarantias {
        id: "a4".into(),
        nombre: "Windows 11 25H2 (x64).iso".into(),
        repetir: false,
        luego: Luego::Finder,
    });
}

/// Lo que el Llavero no ha dejado leer: un buscador, un canal y la lista de bloqueo.
fn fuentes_sin_clave(s: &mut State) {
    canales(s);
    s.preferencias.indexadores = vec![crate::preferencias::Indexador {
        id: "i1".into(),
        nombre: "Jackett de casa".into(),
        base: "http://192.168.1.20:9117".into(),
        apagado: false,
    }];
    let motivo = "macOS no ha dado permiso para leerla en el Llavero";
    s.sin_clave = ["i1", "c1"].map(|id| (id.to_owned(), motivo)).into();
}

/// La lista lleva un rato sin poder leerse: sigue ahí, sin velocidades.
fn descargas_sin_leer(s: &mut State) {
    descargas(s);
    crate::runtime::aplicar(
        s,
        crate::runtime::Evento::Motores(Err(
            "No se pudo leer o guardar la lista de descargas".to_owned()
        )),
    );
    s.aviso = None;
}

fn canales(s: &mut State) {
    equipo(s);
    s.motivos_seguido
        .insert("c1".into(), crate::motivo::Motivo::CanalPreparado(42));
    s.pantalla = Pantalla::Fuentes;
    let canal = |id: &str, nombre: &str, contiene: &str, excluye: &str, bajar| Canal {
        id: id.into(),
        nombre: nombre.into(),
        regla: Regla {
            contiene: contiene.into(),
            excluye: excluye.into(),
        },
        bajar,
        ..Canal::default()
    };
    s.preferencias.canales = vec![
        canal("c1", "Distribuciones de Linux", "amd64", "beta", true),
        canal("c2", "Conferencias de la Filmoteca", "", "", false),
    ];
    s.fallos_canal = [("c2".to_owned(), "No se pudo conectar".to_owned())].into();
}

/// El mismo, que ya se sigue: se cambia sin enseñar su dirección.
fn canal_cambiar(s: &mut State) {
    canal(s);
    if let Some(Dialogo::Canal { url, suyo, .. }) = &mut s.dialogo {
        *suyo = Some(("c1".into(), std::mem::take(&mut url.text)));
        *url = rune::TextEdit::new("");
    }
}

/// Uno en pausa entre los demás.
fn canales_en_pausa(s: &mut State) {
    canales(s);
    s.motivos_seguido.clear();
    s.preferencias.canales[0].en_pausa = true;
}

fn canal(s: &mut State) {
    canales(s);
    let url = "https://ejemplo.org/rss";
    s.dialogo = Some(Dialogo::Canal {
        url: rune::TextEdit::new(url),
        contiene: rune::TextEdit::new("debian amd64"),
        excluye: rune::TextEdit::new("beta"),
        bajar: true,
        pendiente: None,
        suyo: None,
        prueba: PruebaCanal::Leido {
            url: url.into(),
            nombre: "Distribuciones de Linux".into(),
            titulos: [
                "debian-14.1.0-amd64-netinst.iso",
                "debian-14.1.0-amd64-DVD-1.iso",
                "debian-14.1.0-arm64-netinst.iso",
                "ubuntu-26.04-desktop-amd64.iso",
            ]
            .map(str::to_owned)
            .to_vec(),
        },
    });
}

fn indexador(s: &mut State) {
    fuentes(s);
    s.preferencias.indexadores = vec![Indexador {
        id: "i1".into(),
        nombre: "Prowlarr de casa".into(),
        base: "http://127.0.0.1:9696/1/api".into(),
        apagado: false,
    }];
    s.dialogo = Some(Dialogo::Indexador {
        base: rune::TextEdit::new("http://127.0.0.1:9117/api/v2.0/indexers/all/results/torznab"),
        clave: rune::TextEdit::new("0123456789"),
        probando: false,
        fallo: Some("Clave de API incorrecta o no válida".into()),
    });
}

fn arrastrar(s: &mut State) {
    descargas(s);
    s.aviso = None;
    s.arrastrando = true;
}

/// Recién abierta: los motores aún no han dicho qué hay.
fn descargas_leyendo(s: &mut State) {
    descargas_vacias(s);
    s.sin_listar = true;
}

fn descargas_vacias(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Descargas;
}

/// Acaba de terminar la última: está arriba, y ya no baja nada aunque el motor aún dé su media.
fn descargas_recien(s: &mut State) {
    descargas_terminadas(s);
    let mut nueva = s.transferencias[0].clone();
    nueva.infohash = "recien".into();
    nueva.nombre = "www.UIndex.org    -    Sintel.2010.1080p.WEB.H264-CLASSiCALHD".into();
    nueva.tamano = Some(584_000_000);
    nueva.velocidad = Some(7_400_000);
    nueva.ruta = Some("/Descargas/Películas/Sintel (2010)".into());
    s.verificaciones
        .insert(nueva.infohash.clone(), Verificacion::Analizando);
    s.terminaron.insert(nueva.infohash.clone(), 1);
    s.velocidades.clear();
    s.transferencias.push(nueva);
}

/// Solo lo terminado: limpio, con dudas y con malware.
fn descargas_terminadas(s: &mut State) {
    descargas(s);
    s.transferencias
        .retain(|t| t.estado == EstadoDescarga::Completada);
    s.altas.clear();
    s.aviso = None;
}

/// Recogido, y con el puntero en el borde.
fn lateral_asomado(s: &mut State) {
    descargas(s);
    s.lateral.set_open(false);
    s.asomado = true;
    s.asomo_puesto = Some(f64::INFINITY);
}

fn descargas(s: &mut State) {
    equipo(s);
    let hoy = undaload_engines::estadisticas::dia_de_aqui(crate::consultor::ahora());
    let gibs = [0, 3, 12, 0, 7, 21, 4, 0, 0, 9, 16, 2, 11, 6];
    let puntos = (0..)
        .zip(gibs)
        .map(|(i, gib)| Punto {
            inicio: hoy - (13 - i) * 86_400,
            bajado: gib * GIB,
            subido: gib * GIB / 2,
        })
        .collect();
    s.historial = Some((
        puntos,
        Totales {
            bajado: 412 * GIB,
            subido: 266 * GIB,
            ratio: 0.65,
            terminadas: 58,
        },
    ));
    s.pantalla = Pantalla::Descargas;
    let fila = |id: &str, nombre: &str, progreso, estado, gib: u64, velocidad: u64| Transferencia {
        infohash: id.into(),
        nombre: nombre.into(),
        progreso,
        estado,
        tamano: Some(gib * GIB),
        motor: EngineKind::Rqbit,
        velocidad: (velocidad > 0).then_some(velocidad),
        restante: (velocidad > 0)
            .then(|| ((100.0 - progreso) / 100.0 * (gib * GIB) as f64) as u64 / velocidad.max(1)),
        ruta: Some(format!("/tmp/Películas/{nombre}").into()),
        subida: (velocidad > 0).then_some(velocidad / 9),
        subido: Some(gib * GIB / 3),
        pares: (velocidad > 0).then_some(38),
        comprobando: false,
    };
    s.transferencias = vec![
        fila(
            "a1",
            "Metropolis (1927) Restored 1080p BluRay x265",
            64.2,
            EstadoDescarga::Descargando,
            6,
            8_600_000,
        ),
        fila(
            "a2",
            "The General (1926) Buster Keaton 1080p",
            8.0,
            EstadoDescarga::Descargando,
            7,
            1_250_000,
        ),
        fila(
            "a3",
            "Nosferatu (1922) 1080p BluRay FLAC",
            31.5,
            EstadoDescarga::Pausada,
            9,
            0,
        ),
        fila(
            "a4",
            "A Trip to the Moon (1902) Color Restored",
            100.0,
            EstadoDescarga::Completada,
            1,
            0,
        ),
        fila(
            "a5",
            "Haxan (1922) Criterion 1080p",
            100.0,
            EstadoDescarga::Completada,
            8,
            0,
        ),
        fila(
            "a6",
            "Reproductor gratis.exe",
            100.0,
            EstadoDescarga::Completada,
            1,
            0,
        ),
        fila(
            "a7",
            "Safety Last! (1923) Harold Lloyd 1080p",
            12.0,
            EstadoDescarga::Error,
            5,
            0,
        ),
    ];
    s.velocidades = (0..58)
        .map(|i| {
            let t = i as f32;
            (6.2 + 2.4 * (t / 7.0).sin() + 1.1 * (t / 2.6).sin() + t / 40.0) * 1_048_576.0
        })
        .collect();
    s.registro = vec![Descarga {
        infohash: "a8".into(),
        nombre: "Ubuntu 26.04 Desktop (arm64).iso".into(),
        motor: EngineKind::Amule,
        estado: EstadoDescarga::Pausada,
        progreso: 47.0,
        tamano: Some(5 * GIB),
        ruta: None,
    }];
    s.verificaciones.insert(
        "a4".into(),
        Verificacion::Hecha(Resumen {
            analizados: 3,
            ..Resumen::default()
        }),
    );
    s.verificaciones
        .insert("a5".into(), Verificacion::Analizando);
    s.verificaciones.insert(
        "a6".into(),
        Verificacion::Hecha(Resumen {
            analizados: 1,
            aislados: vec!["Reproductor gratis.exe".into()],
            ..Resumen::default()
        }),
    );
    s.altas.insert(
        "x".into(),
        Alta {
            titulo: "Sherlock Jr (1924)".into(),
            fallo: None,
            de_la_web: false,
            consulta: Some("Sherlock Jr 1924".into()),
            ..Alta::default()
        },
    );
    s.altas.insert(
        "y".into(),
        Alta {
            titulo: "Un perro andaluz (1929)".into(),
            fallo: Some("Nadie comparte este torrent".into()),
            de_la_web: false,
            consulta: Some("Un perro andaluz 1929".into()),
            ..Alta::default()
        },
    );
    s.para_ver = s
        .transferencias
        .iter()
        .filter(|t| t.infohash != "a6")
        .map(|t| (t.infohash.clone(), Clase::Video))
        .collect();
}

fn fuentes(s: &mut State) {
    resultados(s);
    if let Some(r) = s.busqueda.as_mut().and_then(|b| b.fuentes.first_mut()) {
        r.1 = Respuesta::Fallo("Pide ir a su web".into());
    }
    s.pantalla = Pantalla::Fuentes;
    s.avisar_de(Tono::Bien, "Buscador añadido", "Jackett de casa");
}

fn web_tuya(id: &str, nombre: &str, apagado: bool) -> undaload_sources::propio::Buscador {
    undaload_sources::propio::Buscador {
        id: id.into(),
        nombre: nombre.into(),
        apagado,
        ..undaload_sources::propio::Buscador::de(
            format!("https://{id}.ejemplo.org/buscar?q={{palabras+}}"),
            undaload_sources::propio::Forma::Canal,
        )
    }
}

/// Tres webs de la persona: una con resultados, otra que no contesta y otra apagada.
fn fuentes_webs(s: &mut State) {
    fuentes(s);
    s.aviso = None;
    s.preferencias.webs = vec![
        web_tuya("faros", "Archivo de faros", false),
        web_tuya(
            "mapas",
            "Mapas antiguos de la costa atlántica y otras cartas náuticas",
            false,
        ),
        web_tuya("partituras", "Partituras", true),
    ];
    if let Some(b) = &mut s.busqueda {
        b.buscadores.push(("faros".into(), Respuesta::Lista(14)));
        b.buscadores.push((
            "mapas".into(),
            Respuesta::Fallo(t!("Esa web pide demostrar que eres una persona. Eso no se rodea: búscalo en su página").into()),
        ));
    }
}

fn web_nueva(s: &mut State) {
    fuentes(s);
    s.aviso = None;
    crate::webs::abrir(s);
}

fn web_en_el_cuadro(s: &mut State, prueba: crate::webs::Prueba) {
    web_nueva(s);
    if let Some(Dialogo::Web(c)) = &mut s.dialogo {
        c.direccion = rune::TextEdit::new("https://faros.ejemplo.org/buscar?q=faros&orden=fecha");
        c.palabra = rune::TextEdit::new("faros");
        c.prueba = prueba;
    }
}

fn web_probando(s: &mut State) {
    web_en_el_cuadro(s, crate::webs::Prueba::Probando);
}

fn web_hallada(s: &mut State) {
    let hallazgo = crate::webs::Hallazgo {
        buscador: web_tuya("faros", "Archivo de faros", false),
        muestra: [
            ("Faros del Atlántico: planos y fotografías, 1880-1935", "archivo"),
            ("El faro de Finisterre", "torrent"),
            ("Cuaderno de un farero", "en su página"),
            ("Guía de faros de la península ibérica con todas las luces, sus alcances y sus señales", "archivo"),
            ("Luces de costa", "torrent"),
        ]
        .map(|(titulo, que)| {
            let que = match que {
                "archivo" => t!("archivo"; "lo que se baja"),
                "torrent" => t!("torrent"; "lo que se baja"),
                _ => t!("en su página"),
            };
            (titulo.to_owned(), que)
        })
        .to_vec(),
        cuantos: 23,
        ojo: None,
        indexador: None,
        acceso: None,
    };
    let con = (
        "https://faros.ejemplo.org/buscar?q=faros&orden=fecha",
        "faros",
    );
    web_en_el_cuadro(
        s,
        crate::webs::Prueba::Hallada {
            hallazgo: Box::new(hallazgo),
            con: (con.0.into(), con.1.into()),
        },
    );
    if let Some(Dialogo::Web(c)) = &mut s.dialogo {
        c.nombre = rune::TextEdit::new("Archivo de faros");
        c.categoria = Some(Category::Libros);
    }
}

fn web_prohibe(s: &mut State) {
    let motivo = t!("Esa web pide que los programas no busquen en ella, y se le hace caso");
    web_en_el_cuadro(s, crate::webs::Prueba::Fallo(motivo.into()));
}

/// Uno con cuenta y encendido, sin tocar por dónde sale nada.
fn con_proxy(s: &mut State) {
    s.preferencias.proxy = crate::proxy::Proxy {
        encendido: true,
        socks: true,
        servidor: "proxy.ejemplo.com".into(),
        puerto: 1080,
        usuario: "ana".into(),
        torrents: false,
    };
}

fn proxy(s: &mut State) {
    ajustes_red(s);
    crate::proxy::abrir(s);
}

fn proxy_fallo(s: &mut State) {
    ajustes_red(s);
    con_proxy(s);
    crate::proxy::abrir(s);
    if let Some(Dialogo::Proxy(c)) = &mut s.dialogo {
        c.torrents = true;
        c.fallo = Some("El proxy no acepta ese usuario o esa contraseña".into());
    }
}

fn privada(s: &mut State, como: undaload_sources::EstadoTor) {
    ajustes(s);
    s.preferencias.privada = true;
    s.tor = como;
    crate::vista::ajustes::abrir_por(s, crate::vista::ajustes::Apartado::Privacidad);
}

/// I2P puesto, al lado de la búsqueda privada.
fn con_i2p(s: &mut State, como: undaload_engines::i2p::EstadoI2p) {
    privada(s, undaload_sources::EstadoTor::Lista);
    s.preferencias.i2p = true;
    s.i2p.como = Some(como);
}

/// Los resultados, con la búsqueda privada puesta y Tor sin poder.
fn sin_tor(s: &mut State, via: Via) {
    resultados(s);
    s.preferencias.privada = true;
    s.tor = undaload_sources::EstadoTor::Volviendo;
    crate::si_tor_falla::al_cambiar(s, via);
}

fn ajustes_proxy(s: &mut State) {
    ajustes(s);
    con_proxy(s);
    s.selectores.filtro = rune::TextEdit::new("proxy");
}

fn ajustes_voz(s: &mut State) {
    ajustes(s);
    s.selectores.filtro = rune::TextEdit::new(t!("Sonidos"));
}

fn fuentes_pausa(s: &mut State) {
    fuentes(s);
    s.aviso = None;
    if let Some(busqueda) = &mut s.busqueda
        && let Some((kind, respuesta)) = busqueda.fuentes.get_mut(1)
    {
        let kind = *kind;
        *respuesta = Respuesta::Fallo("Ahora mismo no da abasto; vuelve en 45 s".into());
        busqueda.rendidas.remove(&kind);
    }
    if let Some(busqueda) = &mut s.busqueda
        && let Some((_, respuesta)) = busqueda.fuentes.get_mut(2)
    {
        *respuesta = Respuesta::Fallo("La fuente respondió algo que no se entiende".into());
    }
}

fn fuentes_pausa_final(s: &mut State) {
    fuentes_pausa(s);
    if let Some(busqueda) = &mut s.busqueda
        && let Some((kind, _)) = busqueda.fuentes.get(1)
    {
        busqueda.rendidas.insert(*kind);
    }
}

fn fuentes_t198(s: &mut State) {
    con_busqueda(s, "material de muestra", vec![], Respuesta::Lista(0));
    s.pantalla = Pantalla::Fuentes;
}

fn resultado_t198(
    titulo: &str,
    fuente: SourceKind,
    categoria: Category,
    pagina: &str,
    detalle: Option<&str>,
    licencia: Option<&str>,
    autor: Option<&str>,
) -> Resultado {
    let mut resultado = resultado(titulo, fuente, categoria, 0, 0);
    resultado.hit.infohash = None;
    resultado.hit.magnet = None;
    resultado.hit.torrent_url = None;
    resultado.hit.descarga_directa = None;
    resultado.hit.size = None;
    resultado.hit.seeders = None;
    resultado.hit.leechers = None;
    resultado.hit.file_count = None;
    resultado.hit.source_url = Some(pagina.to_owned());
    resultado.hit.category_code = detalle.map(str::to_owned);
    resultado.hit.procedencia.licencia = licencia.map(str::to_owned);
    resultado.hit.procedencia.autor = autor.map(str::to_owned);
    resultado
}

fn busqueda_t198(s: &mut State, texto: &str, categoria: Category, resultados: Vec<Resultado>) {
    let mut recuentos = std::collections::HashMap::new();
    for resultado in &resultados {
        *recuentos.entry(resultado.hit.source).or_insert(0) += 1;
    }
    con_busqueda(s, texto, resultados, Respuesta::Lista(0));
    s.categoria = Some(categoria);
    if let Some(busqueda) = &mut s.busqueda {
        busqueda.categoria = s.categoria;
        for (fuente, respuesta) in &mut busqueda.fuentes {
            *respuesta = Respuesta::Lista(recuentos.get(fuente).copied().unwrap_or_default());
        }
    }
    s.reordenar();
}

fn busqueda_libros_t198(s: &mut State) {
    let resultados = vec![
        resultado_t198(
            "Python · libros y cursos gratuitos",
            SourceKind::FreeProgrammingBooks,
            Category::Libros,
            "https://github.com/EbookFoundation/free-programming-books",
            Some("Libro o curso · licencia según la obra"),
            None,
            None,
        ),
        resultado_t198(
            "Python Programming",
            SourceKind::FreeTechBooks,
            Category::Libros,
            "https://freetechbooks.org/python-programming",
            Some("Libro de informática"),
            Some("La licencia de la ficha"),
            Some("Autor declarado por la ficha"),
        ),
        resultado_t198(
            "Computer Science",
            SourceKind::OpenStax,
            Category::Libros,
            "https://openstax.org/details/books/computer-science",
            Some("Libro universitario"),
            Some("Licencia abierta; el índice no da el identificador"),
            None,
        ),
    ];
    busqueda_t198(
        s,
        "Python y ciencia computacional",
        Category::Libros,
        resultados,
    );
}

fn busqueda_material_t198(s: &mut State) {
    let resultados = vec![
        resultado_t198(
            "OpenGameArt · Wizard",
            SourceKind::OpenGameArt,
            Category::Recursos,
            "https://opengameart.org/content/wizard-0",
            Some("Material para crear · licencia en la ficha del autor"),
            None,
            None,
        ),
        resultado_t198(
            "itch.io · Wizard Pack",
            SourceKind::LoopLoop,
            Category::Recursos,
            "https://luizmelo.itch.io/wizard-pack",
            Some("Sprites"),
            None,
            Some("Luiz Melo"),
        ),
    ];
    busqueda_t198(s, "Wizard", Category::Recursos, resultados);
}

/// Una que contesta y no se la entiende, y otra que siempre daba algo y lleva días sin dar nada.
fn fuentes_rotas(s: &mut State) {
    resultados(s);
    s.pantalla = Pantalla::Fuentes;
    let (rota, seca) = (SourceKind::LinuxTracker, SourceKind::AcademicTorrents);
    s.chequeo = crate::chequeo::Chequeo::de_muestra(&[rota], &[seca]);
    if let Some(b) = &mut s.busqueda {
        for (kind, r) in &mut b.fuentes {
            if [rota, seca].contains(kind) {
                *r = Respuesta::Lista(0);
            }
        }
    }
}

/// Una suelta y una familia entera en las que la persona no quiere buscar.
fn fuentes_apagadas(s: &mut State) {
    s.pantalla = Pantalla::Fuentes;
    let suyas = [
        SourceKind::Gutenberg,
        SourceKind::Fdroid,
        SourceKind::IzzyOnDroid,
    ];
    s.preferencias.fuentes_apagadas = suyas.iter().map(|k| k.id().to_owned()).collect();
}

fn fuentes_sin_acceso(s: &mut State) {
    s.pantalla = Pantalla::Fuentes;
    s.ver_sin_acceso = true;
}

/// Enciclopedias para leer sin conexión: la fila dice con qué se abren.
fn kiwix(s: &mut State) {
    let fila = |titulo: &str, pagina: &str, bytes: u64| {
        let mut r = resultado(titulo, SourceKind::Kiwix, Category::Libros, 0, 0);
        r.hit.category_code = Some("ZIM · se lee aquí".into());
        r.hit.magnet = None;
        r.hit.infohash = None;
        r.hit.size = Some(bytes);
        r.hit.seeders = None;
        r.hit.leechers = None;
        r.hit.file_count = None;
        r.hit.torrent_url = Some(format!(
            "https://lb.download.kiwix.org/zim/{pagina}.zim.torrent"
        ));
        r.hit.source_url = Some(format!("https://browse.library.kiwix.org/content/{pagina}"));
        r
    };
    con_busqueda(
        s,
        "wikipedia",
        vec![
            fila(
                "Wikipedia (sin imágenes)",
                "wikipedia_es_all_nopic",
                11_800_000_000,
            ),
            fila(
                "Wikipedia Médica (completa)",
                "wikipedia_es_medicine_maxi",
                468_000_000,
            ),
        ],
        Respuesta::Lista(2),
    );
}

/// Lo que se ve de una fuente de datos: uno con licencia y otro que solo se abre en su web.
fn datos_abiertos(s: &mut State) {
    let fila = |titulo: &str, condiciones: &str, fuente, descarga: bool| {
        let mut r = resultado(titulo, fuente, Category::Otros, 0, 0);
        r.hit.category_code = Some(condiciones.into());
        r.hit.infohash = None;
        r.hit.magnet = None;
        r.hit.size = descarga.then_some(1_400_000);
        r.hit.seeders = None;
        r.hit.leechers = None;
        r.hit.file_count = None;
        r.hit.source_url = Some("https://datos.gob.es/catalogo/ejemplo".into());
        r.hit.descarga_directa = descarga.then(|| "https://ejemplo.org/datos.csv".into());
        r
    };
    con_busqueda(
        s,
        "calidad del aire",
        vec![
            fila(
                "Calidad del aire",
                "CSV · CC BY",
                SourceKind::DatosGob,
                true,
            ),
            fila(
                "Calidad del aire. Datos diarios de las estaciones de Madrid desde 2001",
                "en su web",
                SourceKind::DatosGob,
                false,
            ),
            fila(
                "La calidad del aire urbano y la salud respiratoria en la población infantil (2023)",
                "acceso abierto, en su web",
                SourceKind::OpenAlex,
                false,
            ),
        ],
        Respuesta::Lista(3),
    );
}

fn descargas_cola(s: &mut State) {
    descargas(s);
    for fila in &mut s.transferencias[1..3] {
        fila.estado = EstadoDescarga::EnCola;
        fila.velocidad = None;
        fila.restante = None;
    }
    s.cola = vec!["a2".into(), "a3".into()];
}

/// Se ha llenado el disco: lo que bajaba dice por qué se ha parado y la cola no arranca nada.
fn descargas_sin_sitio(s: &mut State) {
    descargas_cola(s);
    s.disco = Some((300 << 20, 994 * GIB));
    let lleno = undaload_engines::salud::CausaFallo::DiscoLleno.mensaje_usuario(None);
    for fila in &mut s.transferencias {
        if fila.estado == EstadoDescarga::Descargando {
            fila.estado = EstadoDescarga::Error;
            fila.velocidad = None;
            fila.restante = None;
            s.motivos.insert(fila.infohash.clone(), lleno.clone());
        }
    }
}

fn descarga_sin_sitio(s: &mut State) {
    descargas_sin_sitio(s);
    let parada = |t: &&Transferencia| t.estado == EstadoDescarga::Error;
    s.descarga_abierta = s
        .transferencias
        .iter()
        .find(parada)
        .map(|t| t.infohash.clone());
}

fn torrent_rastreadores(s: &mut State) {
    torrent_control(s);
    if let Some(Ok(d)) = &mut s.detalle {
        d.archivos.clear();
        d.ajustes = None;
        d.carpeta = None;
    }
}

/// Con el modo tranquilo puesto, el lateral dice a cuánto baja.
fn modo_tranquilo(s: &mut State) {
    equipo(s);
    s.tranquilo = true;
    s.tope_tranquilo = std::num::NonZeroU32::new(1 << 20);
}

/// macOS no deja enviar avisos: Ajustes lo dice y ofrece arreglarlo.
fn ajustes_sin_permiso(s: &mut State) {
    ajustes(s);
    s.permiso_avisos = Some(rune_notify::Permission::Denied);
}

fn ajustes(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Ajustes;
}

/// Lo que Undine hace sola, con tres encargos: uno por semana, uno al día y uno al mes, y uno de ellos largo.
fn undine_sola(s: &mut State) {
    use crate::citas::{Cada, Cita};
    undine_sola_nada(s);
    let una = |id, que: &str, cada, minuto| Cita {
        id,
        que: que.to_owned(),
        cada,
        minuto,
        hecha: 20_000,
        leido: Vec::new(),
    };
    s.preferencias.citas = vec![
        una(1, t!("Ordena Descargas"), Cada::Semana(4), 18 * 60),
        una(
            2,
            t!(
                "Mira si hay episodios nuevos de mis series y dime cuáles tengo sin ver, de la más corta a la más larga"
            ),
            Cada::Dia,
            8 * 60 + 30,
        ),
        una(3, t!("Dime cuánto disco me queda"), Cada::Mes(31), 10 * 60),
    ];
}

fn undine_sola_nada(s: &mut State) {
    ajustes(s);
    s.selectores.pedido = Some(crate::vista::ajustes::Apartado::Privacidad);
    s.selectores.filtro = rune::TextEdit::new(t!("encargos"));
}

/// La ayuda de Firecrawl, apagada como viene y con todo lo que se cuenta de ella.
fn undine_con_firecrawl(s: &mut State) {
    ajustes(s);
    s.selectores.pedido = Some(crate::vista::ajustes::Apartado::Privacidad);
    s.selectores.filtro = rune::TextEdit::new("firecrawl");
    s.selectores
        .explicados
        .insert(t!("Ayuda de Firecrawl").to_owned());
}

/// Lo que Undine ha ido apuntando, abierto en Ajustes.
fn recuerda(s: &mut State) {
    ajustes(s);
    s.selectores.pedido = Some(crate::vista::ajustes::Apartado::Privacidad);
    s.selectores.filtro = rune::TextEdit::new("recuerda");
    let apuntes = [
        (
            "cine de terror",
            "Le gusta el terror de los setenta. No soporta los sustos baratos.",
        ),
        (
            "idioma de las películas",
            "Las quiere en versión original, con subtítulos en español.",
        ),
        ("lectura", "Lee en un Kobo: los libros, en EPUB."),
    ];
    let apuntes = (1..)
        .zip(apuntes)
        .map(|(id, (tema, dice))| undaload_engines::apuntes::Apunte {
            id,
            tema: tema.to_owned(),
            dice: dice.to_owned(),
            cuando: "2026-12-29 04:49:42".to_owned(),
            de: undaload_engines::apuntes::Origen {
                donde: vec![undaload_engines::apuntes::Sitio {
                    charla: "1798000000-1-0".to_owned(),
                    cuando: 1_798_000_000,
                    dicho: "el de los setenta sí, pero los sustos baratos no los soporto"
                        .to_owned(),
                }],
                delicado: false,
            },
        });
    s.recuerda.lista = Some(apuntes.collect());
}

fn recuerda_nada(s: &mut State) {
    recuerda(s);
    s.recuerda.lista = Some(Vec::new());
}

fn recuerda_borrar(s: &mut State) {
    recuerda(s);
    s.recuerda.por_borrar = true;
}

fn recuerda_borrar_uno(s: &mut State) {
    recuerda(s);
    s.recuerda.borrando = Some(1);
}

fn recuerda_cambiar(s: &mut State) {
    recuerda(s);
    let primero = s.recuerda.lista.iter().flatten().next().cloned();
    if let Some(primero) = primero {
        crate::apuntes::pedir_cambio(s, &primero);
    }
}

fn ajustes_red(s: &mut State) {
    ajustes(s);
    s.selectores.pedido = Some(crate::vista::ajustes::Apartado::Avanzado);
    s.selectores.avanzado = Some(true);
}

/// Se elige «Cualquier conexión» con una VPN puesta.
fn dejar_vpn(s: &mut State, conectada: bool, se_ve: SeVe) {
    ajustes(s);
    s.selectores.pedido = Some(crate::vista::ajustes::Apartado::Conexion);
    crate::la_vpn::con_una_de_muestra(s, conectada);
    s.abrir(Dialogo::SinVpn(se_ve));
}

/// Con una VPN elegida: por qué no se abre nada en el router.
fn ajustes_puertos_con_vpn(s: &mut State) {
    ajustes(s);
    crate::la_vpn::con_una_de_muestra(s, true);
    s.puertos = Some(crate::puertos::por_otro_lado());
    // Con ella no hay ninguno abierto en casa.
    s.abiertos = Some(Vec::new());
    s.selectores.filtro = rune::TextEdit::new("puertos");
}

/// Un router que no deja que las apps abran puertos.
fn ajustes_puertos(s: &mut State) {
    ajustes(s);
    s.puertos = Some(router_cerrado());
    s.abiertos = Some(Vec::new());
    s.selectores.filtro = rune::TextEdit::new("puertos");
}

fn ajustes_adultos(s: &mut State) {
    ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("adultos");
}

fn ajustes_api_qb(s: &mut State) {
    use undaload_casa::pagina::VisitaApi;

    ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("Sonarr");
    s.casa.recuerdo.api_qb_local = true;
    s.casa.recuerdo.api_qb_casa = true;
    s.casa.web.direcciones = vec![
        ("127.0.0.1".parse().expect("IPv4 local"), 53_380),
        ("192.168.1.40".parse().expect("IPv4 de casa"), 53_380),
    ];
    s.casa.api_usuario = "undaload-demo".to_owned();
    s.casa.api_clave = "clave-de-prueba".to_owned();
    let cuando = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("reloj")
        .as_secs();
    s.casa.web.api_visitas = vec![VisitaApi {
        programa: "Sonarr/4".to_owned(),
        ip: "192.168.1.24".to_owned(),
        cuando,
    }];
}

fn ajustes_api_qb_apagada(s: &mut State) {
    ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("Sonarr");
}

fn ajustes_api_qb_vacio(s: &mut State) {
    ajustes_api_qb(s);
    s.casa.web.api_visitas.clear();
}

fn ajustes_api_qb_puerto(s: &mut State) {
    ajustes_api_qb(s);
    s.casa.web.direcciones.clear();
    s.casa.web.fallo = Some("Ahora no hay ningún puerto libre en este Mac".to_owned());
}

fn ajustes_motor_casa(s: &mut State) {
    ajustes(s);
    s.preferencias.motor_asistente_elegido = true;
    s.preferencias.direccion_asistente = "http://192.168.1.8:1234/v1".to_owned();
    s.preferencias.modelo_asistente = "modelo-de-casa".to_owned();
    s.direccion_asistente = rune::TextEdit::new(&s.preferencias.direccion_asistente);
    s.modelo_asistente = rune::TextEdit::new(&s.preferencias.modelo_asistente);
    s.asistente.motor_elegido = true;
    s.asistente.direccion_elegida = Some(s.preferencias.direccion_asistente.clone());
    s.asistente.modelo_elegido = Some(s.preferencias.modelo_asistente.clone());
    s.dialogo = Some(Dialogo::Asistente {
        panorama: None,
        todo: false,
        borrar: None,
    });
}

/// Con un navegador conectado, otro sin conectar y cosas de antes que no salen.
fn ajustes_fuera(s: &mut State) {
    use crate::fuera::navegadores::{CONOCIDOS, Navegador};
    ajustes(s);
    s.fuera.dudosos = 12;
    s.fuera.navegadores = CONOCIDOS
        .iter()
        .filter(|c| ["safari", "chrome", "brave", "firefox"].contains(&c.id))
        .map(|cual| Navegador {
            cual,
            conectado: cual.id == "brave",
        })
        .collect();
}

fn pasos_del_navegador(s: &mut State, id: &'static str) {
    ajustes_fuera(s);
    s.dialogo = Some(Dialogo::Navegador { id });
}

const SIN_VPN: &str =
    "la VPN elegida («Proton VPN») no está conectada, y los torrents no salen por otro sitio";

/// La VPN elegida se ha caído y en la carpeta vigilada hay algo que no vale: Ajustes dice qué pasa.
fn ajustes_parado(s: &mut State) {
    ajustes(s);
    crate::la_vpn::con_una_de_muestra(s, false);
    s.motores = vec![EngineKind::Rqbit, EngineKind::Directa];
    s.fallos_motor = vec![(EngineKind::Rqbit, SIN_VPN.into())];
    s.entorno.descargas = Some("/Volumes/Archivo/Undaload".into());
    s.preferencias.vigilar = true;
    s.sin_recoger = vec!["/tmp/a medias.torrent".into()];
}

fn descargas_sin_vpn(s: &mut State) {
    descargas(s);
    crate::la_vpn::con_una_de_muestra(s, false);
    s.fallos_motor = vec![(EngineKind::Rqbit, SIN_VPN.into())];
}

/// Se cambia la carpeta de descargas y en la de antes hay cosas.
fn mudar_carpeta(s: &mut State) {
    ajustes(s);
    s.entorno.descargas = Some("/Volumes/Archivo/Undaload".into());
    s.abrir(Dialogo::Mudar {
        nueva: "/Volumes/Disco externo/Undaload".into(),
        cuantas: 23,
        ocupan: 214_000_000_000,
        no_caben: None,
    });
}

fn mudar_carpeta_sin_sitio(s: &mut State) {
    mudar_carpeta(s);
    if let Some(Dialogo::Mudar { no_caben, .. }) = &mut s.dialogo {
        *no_caben = Some(80_000_000_000);
    }
}

/// Se está llevando todo a la carpeta nueva, que está en otro disco.
fn mudando_carpeta(s: &mut State) {
    ajustes(s);
    s.selectores.pedido = Some(crate::vista::ajustes::Apartado::Descargas);
    s.entorno.descargas = Some("/Volumes/Disco externo/Undaload".into());
    let marcha = undaload_engines::descomprimir::Marcha::default();
    marcha.de_muestra(2_520_000_000, 6_000_000_000);
    s.mudando = Some(crate::torrents::Mudando {
        van: 2,
        son: 23,
        marcha: marcha.into(),
    });
}

fn mudada_a_medias(s: &mut State) {
    ajustes(s);
    let queda = |nombre: &str, motivo: &str| (nombre.to_owned(), motivo.to_owned());
    s.abrir(Dialogo::Mudado {
        movidas: 21,
        total: 23,
        quedan: vec![
            queda(
                "Metropolis.1927.2160p.BluRay.x265",
                "no hay sitio suficiente en el disco de destino",
            ),
            queda(
                "ubuntu-26.04-desktop-arm64.iso",
                "aún se está descargando: acabará donde empezó",
            ),
        ],
    });
}

/// No ha llegado nada, pero casi nadie ha contestado.
fn sin_resultados_caidas(s: &mut State) {
    sin_resultados(s);
    if let Some(b) = &mut s.busqueda {
        let quedan = b.fuentes.len().saturating_sub(4);
        for (_, r) in b.fuentes.iter_mut().take(quedan) {
            *r = Respuesta::Fallo("No se pudo conectar".into());
        }
        b.sin_preguntar
            .push((SourceKind::Ed2k, SinPreguntar::Arrancando));
    }
}

/// Dos buscadores de la persona, uno caído, y eD2k sin preguntar.
fn fuentes_motivos(s: &mut State) {
    fuentes(s);
    s.aviso = None;
    let propio = |id: &str, nombre: &str| crate::preferencias::Indexador {
        id: id.into(),
        nombre: nombre.into(),
        base: "http://127.0.0.1:9117".into(),
        apagado: false,
    };
    s.preferencias.indexadores = vec![
        propio("a", "Jackett de casa"),
        propio("b", "Prowlarr del trabajo"),
    ];
    if let Some(b) = &mut s.busqueda {
        // Lo que se mira está al final de la lista.
        b.fuentes.truncate(6);
        b.fuentes.push((SourceKind::Torznab, Respuesta::Lista(12)));
        b.buscadores = vec![
            ("a".into(), Respuesta::Lista(12)),
            ("b".into(), Respuesta::Fallo("Clave incorrecta".into())),
        ];
        b.sin_preguntar
            .push((SourceKind::Ed2k, SinPreguntar::PorLaVpn));
    }
}

/// Una búsqueda privada con pocos resultados: al final, que Kad no puede ir por Tor.
fn kad_aparte(s: &mut State) {
    resultados(s);
    s.preferencias.privada = true;
    s.tor = undaload_sources::red_privada::EstadoTor::Lista;
    s.aviso = None;
    if let Some(b) = &mut s.busqueda {
        b.privada = true;
        b.brutos.truncate(4);
        b.kad = crate::state::KadAparte::Falta;
    }
    s.reordenar();
}

fn kad_aparte_hecho(s: &mut State) {
    kad_aparte(s);
    if let Some(b) = &mut s.busqueda {
        b.kad = crate::state::KadAparte::Hecho;
    }
}

fn kad_aparte_sin_nada(s: &mut State) {
    sin_resultados(s);
    s.preferencias.privada = true;
    s.tor = undaload_sources::red_privada::EstadoTor::Lista;
    if let Some(b) = &mut s.busqueda {
        b.privada = true;
        b.kad = crate::state::KadAparte::Falta;
    }
}

/// La ficha de un resultado que ya se tiene, en pausa: dice lo mismo que Descargas.
fn ya_en_descargas(s: &mut State) {
    detalle(s);
    let Some(id) = s
        .abierto
        .as_ref()
        .and_then(|r| r.hit.infohash.as_ref())
        .map(undaload_sources::hash::InfoHash::to_hex)
    else {
        return;
    };
    s.transferencias = vec![Transferencia {
        infohash: id,
        ..parada("Metropolis (1927)", EstadoDescarga::Pausada)
    }];
}

/// Lo nuevo, la primera vez que se abre una versión.
fn estreno(s: &mut State) {
    equipo(s);
    crate::al_dia::abrir_novedades(s);
}

fn con_lo_guardado(s: &mut State) {
    ajustes(s);
    s.lo_guardado = Some(crate::herencia::LoGuardado {
        ocupa: 186_400_000,
        yendo: false,
    });
}

fn sin_traspaso(s: &mut State, fallo: undaload_engines::herencia::Fallo) {
    s.percances.push(crate::herencia::percance(&fallo));
    crate::percances::ensenar(s);
}

/// La versión nueva no arrancó y ha vuelto la de antes.
fn vuelta(s: &mut State) {
    percance(s, |s| crate::al_dia::vuelta_de_muestra(s, "0.2.0"));
}

/// En Ajustes, con la app al principio de «Undaload se encarga»: se mira con la ventana alta.
fn version(s: &mut State, estado: undaload_actualizar::Estado) {
    ajustes(s);
    // Su fila, que está en el último apartado y no se veía.
    s.selectores.filtro = rune::TextEdit::new(crate::al_dia::version_entera());
    s.al_dia.estado = Some(estado);
}

fn version_lista(s: &mut State) {
    version(s, undaload_actualizar::Estado::Lista("0.2.0".into()));
}

fn version_bajando(s: &mut State) {
    version(
        s,
        undaload_actualizar::Estado::Bajando("0.2.0".into(), 0.42),
    );
}

fn version_por_colocar(s: &mut State) {
    version(
        s,
        undaload_actualizar::Estado::NoPuede(None, undaload_actualizar::Estorbo::SinColocar),
    );
}

fn version_descartada(s: &mut State) {
    version(s, undaload_actualizar::Estado::Descartada("0.2.0".into()));
}

fn version_no_se_deja(s: &mut State) {
    version(s, undaload_actualizar::Estado::NoSeDeja("0.2.0".into()));
}

fn version_pide_macos(s: &mut State) {
    version(
        s,
        undaload_actualizar::Estado::PideMacos("0.2.0".into(), "28.0".into()),
    );
}

fn version_no_contesta(s: &mut State) {
    version(
        s,
        undaload_actualizar::Estado::Fallo(undaload_actualizar::Fallo::NoContesta),
    );
}

fn ajustes_bloqueo(s: &mut State) {
    ajustes(s);
    s.preferencias.bloqueo = crate::bloqueo::Lista::Direccion;
    s.bloqueo = Some(EstadoBloqueo {
        entradas: 247_318,
        fecha: Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_797_850_000)),
        fallo: Some("Su servidor respondió con el error 503".into()),
    });
}

fn lista_bloqueo(s: &mut State) {
    ajustes(s);
    crate::bloqueo::abrir(s);
}

fn lista_bloqueo_fallo(s: &mut State) {
    ajustes_bloqueo(s);
    s.dialogo = Some(Dialogo::ListaBloqueo {
        direccion: rune::TextEdit::new("https://listas.ejemplo.org/bloqueo.p2p.gz"),
        leyendo: false,
        fallo: Some("Ahí no hay una lista de direcciones IP".into()),
    });
}

fn resistencia_descargas(s: &mut State) {
    use std::path::Path;
    use undaload_engines::salud::{Arreglo, Averia, CausaFallo};

    equipo(s);
    s.motores.push(EngineKind::Directa);
    s.motores.push(EngineKind::Video);
    s.pantalla = Pantalla::Descargas;
    s.disco = Some((180 * 1024 * 1024, 994 * GIB));
    if let Some(equipo) = s.equipo.as_mut() {
        equipo.disk_free_gib = Some(0.18);
    }
    let disco_ext = Path::new("/Volumes/Respaldo/Descargas");
    s.averias = vec![Averia {
        que: CausaFallo::VolumenDesconectado.mensaje_usuario(Some(disco_ext)),
        arreglada: false,
        accion: Some(Arreglo::EsperarVolumen("Respaldo".into())),
    }];
    let fila = |id: &str, nombre: &str, progreso, estado, gib: u64, motor| Transferencia {
        infohash: id.into(),
        nombre: nombre.into(),
        progreso,
        estado,
        tamano: Some(gib * GIB),
        motor,
        velocidad: None,
        restante: None,
        ruta: Some(disco_ext.join(nombre)),
        subida: None,
        subido: None,
        pares: (estado == EstadoDescarga::Descargando).then_some(0),
        comprobando: false,
    };
    s.transferencias = vec![
        fila(
            "r1",
            "Metropolis (1927) Restored 1080p",
            99.8,
            EstadoDescarga::Descargando,
            6,
            EngineKind::Rqbit,
        ),
        fila(
            "r2",
            "Ubuntu 26.04 Desktop (arm64).iso",
            42.0,
            EstadoDescarga::Error,
            5,
            EngineKind::Directa,
        ),
        fila(
            "r3",
            "Blender 4.4 Keynote.mp4",
            68.5,
            EstadoDescarga::Error,
            2,
            EngineKind::Video,
        ),
        fila(
            "r4",
            "Nosferatu (1922) 1080p BluRay FLAC",
            31.5,
            EstadoDescarga::Error,
            9,
            EngineKind::Rqbit,
        ),
        fila(
            "r5",
            "Project Gutenberg — Don Quijote.epub",
            15.0,
            EstadoDescarga::Error,
            1,
            EngineKind::Directa,
        ),
        fila(
            "r6",
            "El gabinete del doctor Caligari (1920)",
            84.0,
            EstadoDescarga::Error,
            4,
            EngineKind::Amule,
        ),
    ];
    s.motivos.insert(
        "r1".into(),
        CausaFallo::AtascadoUltimoTrozo.mensaje_usuario(None),
    );
    s.motivos.insert(
        "r2".into(),
        CausaFallo::VolumenDesconectado.mensaje_usuario(Some(disco_ext)),
    );
    s.motivos
        .insert("r3".into(), CausaFallo::RedCaida.mensaje_usuario(None));
    s.motivos.insert(
        "r4".into(),
        CausaFallo::DiscoLleno.mensaje_usuario(Some(disco_ext)),
    );
    s.motivos.insert(
        "r5".into(),
        CausaFallo::CarpetaSoloLectura.mensaje_usuario(Some(disco_ext)),
    );
    s.motivos
        .insert("r6".into(), CausaFallo::DiscoLleno.mensaje_usuario(None));
}

fn resistencia_ajustes(s: &mut State) {
    use std::path::Path;
    use undaload_engines::salud::{Arreglo, Averia, CausaFallo};

    equipo(s);
    s.pantalla = Pantalla::Ajustes;
    let disco_ext = Path::new("/Volumes/Respaldo/Descargas");
    let averia = |que: String, accion| Averia {
        que,
        arreglada: false,
        accion: Some(accion),
    };
    s.averias = vec![
        averia(
            CausaFallo::VolumenDesconectado.mensaje_usuario(Some(disco_ext)),
            Arreglo::EsperarVolumen("Respaldo".into()),
        ),
        averia(
            CausaFallo::CarpetaSoloLectura.mensaje_usuario(Some(disco_ext)),
            Arreglo::RevisarPermisos(disco_ext.to_string_lossy().into_owned()),
        ),
        averia(
            CausaFallo::DiscoLleno.mensaje_usuario(None),
            Arreglo::PausarPorDiscoLleno,
        ),
        averia(
            "No va el antivirus: no hay conexión con ese equipo".into(),
            Arreglo::RepararComponente(Componente::Antivirus),
        ),
    ];
    s.componentes.insert(
        Componente::Antivirus,
        EstadoComponente::Fallo {
            motivo: "no hay conexión con ese equipo".into(),
            reintento_en: std::time::Duration::from_secs(60),
        },
    );
}

fn carga_resultados(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Buscar;
    s.consulta = rune::TextEdit::new("pelicula prueba");
    let resultados: Vec<Resultado> = (0..5_000)
        .map(|i| {
            let mut r = resultado(
                &format!("Pelicula de prueba {i:04} (2025) 1080p Castellano"),
                FUENTES[i % FUENTES.len()],
                Category::Movies,
                1 + (i as u64 % 20),
                (i * 37 % 500) as u64,
            );
            r.hit.infohash = InfoHash::from_hex(&format!("{i:040x}"));
            r.hit.magnet = None;
            r.hit.ensure_magnet();
            r
        })
        .collect();
    s.busqueda = Some(Busqueda {
        id: 1,
        texto: "pelicula prueba".to_owned(),
        filtros: Filtros::default(),
        fuentes: FUENTES
            .iter()
            .map(|k| (*k, Respuesta::Lista(200)))
            .collect(),
        ..Busqueda::default()
    });
    s.resultados = resultados;
    s.reagrupar();
    // 2.000 descargas para medir `descarga_de` sobre filas visibles.
    s.transferencias = (0..1_000)
        .map(|i| Transferencia {
            infohash: format!("{i:040x}"),
            nombre: format!("Descarga {i:04}"),
            progreso: (i % 100) as f64,
            estado: if i % 5 == 0 {
                EstadoDescarga::Descargando
            } else {
                EstadoDescarga::Completada
            },
            tamano: Some(GIB),
            motor: EngineKind::Rqbit,
            velocidad: (i % 5 == 0).then_some(500_000),
            restante: (i % 5 == 0).then_some(120),
            ruta: Some(format!("/tmp/carga/{i:04}.mkv").into()),
            subida: None,
            subido: None,
            pares: Some(12),
            comprobando: false,
        })
        .collect();
    s.registro = (0..2_000)
        .map(|i| Descarga {
            infohash: format!("{i:040x}"),
            nombre: format!("Descarga {i:04}"),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(GIB),
            ruta: Some(format!("/tmp/carga/{i:04}.mkv")),
        })
        .collect();
}

fn carga_descargas(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Descargas;
    s.transferencias = (0..1_000)
        .map(|i| Transferencia {
            infohash: format!("{i:040x}"),
            nombre: format!("Descarga {i:04} 1080p BluRay x265"),
            progreso: (i % 100) as f64,
            estado: match i % 10 {
                0 | 1 => EstadoDescarga::Descargando,
                2 => EstadoDescarga::EnCola,
                3 => EstadoDescarga::Pausada,
                4 => EstadoDescarga::Error,
                _ => EstadoDescarga::Completada,
            },
            tamano: Some(GIB + i as u64 * 1024),
            motor: EngineKind::Rqbit,
            velocidad: (i % 10 < 2).then_some(400_000),
            restante: (i % 10 < 2).then_some(90),
            ruta: Some(format!("/tmp/carga/{i:04}.mkv").into()),
            subida: None,
            subido: None,
            pares: Some(10),
            comprobando: false,
        })
        .collect();
    s.registro = (0..2_000)
        .map(|i| Descarga {
            infohash: format!("{i:040x}"),
            nombre: format!("Descarga {i:04} 1080p BluRay x265"),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(GIB + i as u64 * 1024),
            ruta: Some(format!("/tmp/carga/{i:04}.mkv")),
        })
        .collect();
    let limpio = Verificacion::Hecha(Resumen {
        analizados: 1,
        ..Resumen::default()
    });
    s.verificaciones = s
        .registro
        .iter()
        .map(|d| (d.infohash.clone(), limpio.clone()))
        .collect();
}

/// De todas esas, solo lo terminado.
fn carga_terminadas(s: &mut State) {
    carga_descargas(s);
    s.grupo = Some(Grupo::Terminadas);
}

fn carga_detalle(s: &mut State) {
    descarga_detalle(s);
    let archivos: Vec<ArchivoDescarga> = (0..500)
        .map(|i| ArchivoDescarga {
            indice: i,
            ruta: format!("carpeta-{}/episodio-{i:03}.mkv", i / 25).into(),
            tamano: 100 * 1_048_576,
            bajado: if i % 3 == 0 { 100 * 1_048_576 } else { 0 },
            elegido: i % 5 != 0,
            prioritario: i == 0,
            recuperable: None,
        })
        .collect();
    if let Some(Ok(detalle)) = s.detalle.as_mut() {
        detalle.archivos = archivos;
    }
}

/// Un paisaje claro inventado: lo que se pinta encima tiene que leerse también sobre algo así.
fn paisaje() -> rune::NativeSurface {
    use rune::native_surface::{ByteFrame, Format};
    const ANCHO: u32 = 640;
    const ALTO: u32 = 360;
    let mut puntos = Vec::with_capacity((ANCHO * ALTO * 4) as usize);
    for y in 0..ALTO {
        for x in 0..ANCHO {
            let (u, v) = (x as f32 / ANCHO as f32, y as f32 / ALTO as f32);
            let sol = (-((u - 0.68).powi(2) * 3.2 + (v - 0.42).powi(2)) * 26.0).exp();
            let monte = 0.56 + 0.07 * (u * 9.0).sin() - 0.05 * (u * 23.0 + 1.0).sin();
            let [r, g, b] = if v < monte {
                [
                    0.98 - 0.42 * (1.0 - v),
                    0.62 + 0.18 * v + 0.3 * sol,
                    0.55 + 0.35 * (1.0 - v),
                ]
            } else {
                let ola = 0.05 * ((v * 90.0).sin() * (u * 14.0 + v * 40.0).sin());
                [0.10 + 0.5 * sol + ola, 0.34 + 0.2 * sol + ola, 0.42 + ola]
            };
            puntos.extend([b, g, r, 1.0].map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
        }
    }
    let cuadro = rune::NativeSurface::new();
    let puesto = cuadro.push_bytes(
        ByteFrame {
            width: ANCHO,
            height: ALTO,
            format: Format::Bgra,
            color: rune::ColorInfo::default(),
            planes: [puntos, Vec::new()],
        },
        1,
    );
    debug_assert_eq!(puesto, Ok(()));
    cuadro
}

pub(crate) fn pista(id: i64, tipo: Tipo, idioma: &str, titulo: &str, puesta: bool) -> Pista {
    let texto = |t: &str| (!t.is_empty()).then(|| t.to_owned());
    Pista {
        id,
        tipo,
        titulo: texto(titulo),
        idioma: texto(idioma),
        codec: None,
        perfil: None,
        flujo: None,
        canales: (tipo == Tipo::Audio).then_some(if id == 1 { 6 } else { 2 }),
        origen: None,
        puesta,
        segunda: false,
        forzada: false,
        para_sordos: false,
        para_ciegos: false,
        medida: None,
    }
}

/// Viendo la descarga que aún está bajando.
fn viendo(s: &mut State, ruta: &str) -> Viendo {
    descarga_detalle(s);
    Viendo::nuevo(1, "a1", 0, std::path::Path::new(ruta))
}

pub(crate) fn reproductor(s: &mut State) {
    let mut v = viendo(s, "Metropolis (1927) Restored 1080p BluRay x265.mkv");
    v.muestra = Some(paisaje());
    v.mostrar(2_536.0, 8_954.0, 0.38);
    v.pistas = vec![
        pista(1, Tipo::Imagen, "", "", true),
        pista(1, Tipo::Audio, "ger", "Orquesta", true),
        pista(2, Tipo::Audio, "spa", "Comentarios", false),
        pista(1, Tipo::Subtitulos, "spa", "", true),
        pista(2, Tipo::Subtitulos, "eng", "SDH", false),
        pista(3, Tipo::Subtitulos, "", "", false),
    ];
    s.viendo = Some(v);
}

fn reproductor_subtitulos(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.lista = Some(Lista::Subtitulos);
        v.pausa = true;
        v.retraso = -0.4;
        v.decir("Subtítulos: salen 0,4 s antes");
    }
}

fn reproductor_seguir(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.ofrece = Some(2_536.0);
        v.pausa = true;
    }
}

/// Los dos Mac habían avanzado sin saberlo.
fn reproductor_seguir_de_otro_mac(s: &mut State) {
    reproductor_seguir(s);
    if let Some(v) = &mut s.viendo {
        v.de_otro = Some(crate::mios::DeOtro {
            nombre: "MacBook Pro de Marta".to_owned(),
            segundo: 2_536.0,
            duracion: v.duracion,
            aqui: Some(750.0),
            comprobado: true,
        });
    }
}

fn reproductor_siguiente(s: &mut State) {
    let mut v = viendo(s, "Pioneros.del.cine.S01E03.1080p.WEB.x265.mkv");
    v.muestra = Some(paisaje());
    v.mostrar(3_118.0, 3_118.0, 1.0);
    v.pistas = vec![pista(1, Tipo::Imagen, "", "", true)];
    v.acabado = true;
    v.siguiente = Some(Siguiente {
        indice: 3,
        titulo: crate::obra::titulo("Pioneros del cine S01E04 1080p WEB x265"),
        en_otra: None,
        de_la_cola: None,
    });
    v.archivos = vec![ArchivoDescarga {
        indice: 3,
        ruta: "Pioneros.del.cine.S01E04.1080p.WEB.x265.mkv".into(),
        tamano: 900 << 20,
        bajado: 900 << 20,
        elegido: true,
        prioritario: false,
        recuperable: None,
    }];
    s.viendo = Some(v);
}

fn reproductor_audio(s: &mut State) {
    let mut v = viendo(s, "Nina Simone - Sinnerman.flac");
    v.mostrar(128.0, 622.0, 0.6);
    v.pistas = vec![pista(1, Tipo::Audio, "", "", true)];
    s.viendo = Some(v);
}

/// Un vídeo que ha resultado no traer imagen: se queda en el reproductor, con la ola.
fn reproductor_solo_suena(s: &mut State) {
    reproductor_audio(s);
    if let Some(v) = &mut s.viendo {
        v.de_audio = false;
    }
}

/// El archivo que diga `UNDALOAD_ABRIR`, leído por el taller: para mirar de cerca uno real.
fn visor_de_verdad(s: &mut State) {
    descargas(s);
    if let Some(ruta) = std::env::var_os("UNDALOAD_ABRIR") {
        crate::visor::abrir_suelto(s, std::path::Path::new(&ruta));
    }
}

fn visor_comic(s: &mut State, escena: muestras::Escena) {
    descargas(s);
    muestras::comic(s, escena);
}

fn visor_imagen(s: &mut State, escena: muestras::EscenaImagen) {
    descargas(s);
    muestras::imagen(s, escena);
}

fn visor_comprimido(s: &mut State) {
    let largo = "Fotos/Costa/Una carpeta con un nombre bastante largo para ver cómo se corta/";
    let hay = (1..=60)
        .map(|n| {
            (
                format!("Fotos/Faros/{n:02} faro.jpg"),
                4_200_000 + n * 1_337,
            )
        })
        .chain([
            (
                format!("{largo}Vídeo del faro de Finisterre al amanecer.mp4"),
                812_000_000,
            ),
            ("instalar.command".to_owned(), 812),
            ("léeme.txt".to_owned(), 1_204),
        ]);
    descargas(s);
    crate::visor::de_muestra(s, Some(Ok(hay.collect())));
}

fn visor_comprimido_esperando(s: &mut State) {
    descargas(s);
    crate::visor::de_muestra(s, None);
}

fn visor_comprimido_fallo(s: &mut State) {
    descargas(s);
    let motivo = "El comprimido está dañado o lleva contraseña";
    crate::visor::de_muestra(s, Some(Err(motivo.to_owned())));
}

fn reproductor_espera(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.esperando = true;
        v.mostrar(5_210.0, 8_954.0, 0.58);
    }
}

fn reproductor_instalando(s: &mut State) {
    let mut v = viendo(s, "Metropolis (1927) Restored 1080p BluRay x265.mkv");
    v.fase = Fase::Instalando;
    s.viendo = Some(v);
}

fn reproductor_revisando(s: &mut State) {
    reproductor_instalando(s);
    if let Some(v) = &mut s.viendo {
        v.fase = Fase::Revisando(0.62);
    }
}

/// El proceso ha arrancado y no dice nada.
fn reproductor_no_contesta(s: &mut State) {
    reproductor_fallo(s);
    if let Some(v) = &mut s.viendo {
        v.fase = Fase::Abriendo;
        let numero = v.numero();
        crate::reproduccion::no_contesta(s, numero, crate::reproduccion::Quien::Reproductor);
    }
}

fn reproductor_fallo(s: &mut State) {
    let mut v = viendo(
        s,
        "Una_recopilación_larguísima_de_documentales_sobre_el_fondo_marino_edición_definitiva.mkv",
    );
    v.fase = Fase::Fallo("No se puede leer: el archivo está dañado o le falta el principio".into());
    v.archivos = vec![ArchivoDescarga {
        indice: 0,
        ruta: v.ruta.clone(),
        tamano: 2 << 30,
        bajado: 2 << 30,
        elegido: true,
        prioritario: false,
        recuperable: None,
    }];
    s.viendo = Some(v);
}

fn reproductor_arreglando(s: &mut State) {
    use crate::reproduccion::arreglar::{Arreglando, Arreglo};
    reproductor_fallo(s);
    if let Some(v) = &mut s.viendo {
        v.arreglo = Arreglo::Va(Arreglando::de_muestra(0.42));
    }
}

fn reproductor_sin_arreglo(s: &mut State) {
    reproductor_fallo(s);
    if let Some(v) = &mut s.viendo {
        v.arreglo = crate::reproduccion::arreglar::Arreglo::Imposible;
        v.fase = Fase::Fallo(
            "No se puede arreglar: está cortado y le falta la parte que dice cómo leerlo, que en un MP4 se escribe al acabar"
                .into(),
        );
    }
}

fn con_tele(s: &mut State, fase: FaseTele, panel: bool) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.tele = Some(EnTele::de_muestra(fase));
        v.panel_tele = panel;
    }
}

fn reproductor_tele(s: &mut State) {
    con_tele(s, FaseTele::Eligiendo, true);
}

fn reproductor_tele_prepara(s: &mut State) {
    con_tele(s, FaseTele::Preparando, true);
}

fn reproductor_en_la_tele(s: &mut State) {
    con_tele(s, FaseTele::Viendose, false);
}

fn una_tele(nombre: &str, modelo: &str) -> Tele {
    Tele::de_muestra(nombre, nombre, modelo, ClaseDeTele::Tele)
}

/// El reproductor con la lista de teles abierta.
fn con_lista(s: &mut State, hallazgo: Hallazgo) {
    reproductor(s);
    s.preferencias.red_local_explicada = true;
    if let Some(v) = &mut s.viendo {
        v.panel_tele = true;
        v.busca = Some(Buscando::de_muestra(hallazgo, false));
    }
}

fn halladas(teles: Vec<Tele>, de_apple: &[&str]) -> Hallazgo {
    Hallazgo {
        teles,
        de_apple: de_apple.iter().map(|n| (*n).to_owned()).collect(),
        asentada: true,
        traba: None,
    }
}

fn tele_explica(s: &mut State) {
    con_lista(s, Hallazgo::default());
    if let Some(v) = &mut s.viendo {
        v.busca = Some(Buscando::de_muestra(Hallazgo::default(), true));
    }
}

fn tele_buscando(s: &mut State) {
    con_lista(s, Hallazgo::default());
}

fn tele_ninguna(s: &mut State) {
    con_lista(s, halladas(Vec::new(), &[]));
}

fn tele_ninguna_con_vpn(s: &mut State) {
    tele_ninguna(s);
    s.preferencias.interfaz = "utun4".into();
}

fn tele_sin_permiso(s: &mut State) {
    let hallazgo = Hallazgo {
        traba: Some(Traba::SinPermiso),
        ..halladas(Vec::new(), &[])
    };
    con_lista(s, hallazgo);
}

fn tele_una(s: &mut State) {
    let lg = una_tele("LG webOS TV OLED65B9", "LG Electronics LG TV");
    con_lista(s, halladas(vec![lg], &[]));
}

fn tele_muchas(s: &mut State) {
    let teles = [
        ("Salón", "Chromecast con Google TV"),
        ("LG webOS TV OLED65B9", "LG Electronics LG TV"),
        ("Dormitorio", "BRAVIA 4K VH21"),
        ("Cocina", "Google Nest Hub"),
        (
            "Samsung Q80 Series (55) de la casa de la playa de los abuelos",
            "Samsung Electronics QE55Q80T",
        ),
        ("Despacho", ""),
        ("Philips 50PUS7805", "TP Vision"),
        ("Living Room TV", "Chromecast"),
    ];
    let teles = teles.iter().map(|(n, m)| una_tele(n, m)).collect();
    con_lista(s, halladas(teles, &["Apple TV del salón", "Buhardilla"]));
}

fn con_aparato(s: &mut State, fase: FaseTele, estado: Estado, convierte: bool) {
    con_tele(s, fase, fase == FaseTele::Preparando);
    if let Some(t) = s.viendo.as_mut().and_then(|v| v.tele.as_mut()) {
        let tele = una_tele("Salón", "Chromecast con Google TV");
        t.aparato = Some(Aparato::de_muestra(tele, estado, convierte));
    }
}

fn tele_conectando(s: &mut State) {
    con_aparato(s, FaseTele::Preparando, Estado::default(), false);
}

fn tele_convirtiendo(s: &mut State) {
    let estado = Estado {
        fase: FaseDeTele::NoAdmite,
        ..Estado::default()
    };
    con_aparato(s, FaseTele::Preparando, estado, true);
}

fn viendose_alli() -> Estado {
    Estado {
        fase: FaseDeTele::Viendose,
        volumen: Some(35.0),
        ..Estado::default()
    }
}

fn tele_puesta(s: &mut State) {
    con_aparato(s, FaseTele::Viendose, viendose_alli(), false);
}

fn tele_puesta_panel(s: &mut State) {
    tele_puesta(s);
    if let Some(v) = &mut s.viendo {
        v.panel_tele = true;
        let teles = vec![
            una_tele("Salón", "Chromecast con Google TV"),
            una_tele("LG webOS TV OLED65B9", "LG Electronics LG TV"),
        ];
        v.busca = Some(Buscando::de_muestra(halladas(teles, &[]), false));
    }
}

fn tele_musica(s: &mut State) {
    reproductor_audio(s);
    if let Some(v) = &mut s.viendo {
        v.tele = Some(EnTele::de_muestra(FaseTele::Viendose));
        let altavoz = Tele::de_muestra("c", "Cocina", "Google Nest Mini", ClaseDeTele::Altavoz);
        if let Some(t) = &mut v.tele {
            t.aparato = Some(Aparato::de_muestra(altavoz, viendose_alli(), false));
        }
    }
}

fn con_corte(s: &mut State, que: &str, detalle: &str) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.pausa = true;
        v.corte = Some(Corte {
            que: que.to_owned(),
            detalle: detalle.to_owned(),
            tele: una_tele("Salón", "Chromecast con Google TV"),
        });
    }
}

fn tele_apagada(s: &mut State) {
    con_corte(
        s,
        "La tele del salón ha dejado de contestar",
        "Puede que se haya apagado o que haya perdido la wifi.",
    );
}

fn tele_no_puede(s: &mut State) {
    con_corte(
        s,
        "La tele del salón no puede con este archivo",
        "Ni siquiera convertido. Puedes seguir viéndolo aquí.",
    );
}

fn reproductor_sonido(s: &mut State) {
    reproductor(s);
    s.salidas.actual = Some(Salida {
        id: "auriculares".into(),
        nombre: "AirPods Pro de Marina".into(),
    });
    s.preferencias.desfases.insert("auriculares".into(), -0.15);
    if let Some(v) = &mut s.viendo {
        v.lista = Some(Lista::Audio);
        v.pausa = true;
    }
}

/// El vídeo en su ventana pequeña: `--window flotante`. En la de la app se sigue buscando.
fn flotante(s: &mut State) {
    reproductor(s);
    sacar_de_muestra(s);
}

fn flotante_quieta(s: &mut State) {
    flotante(s);
    sin_puntero(s);
}

fn sin_puntero(s: &mut State) {
    if let Some(f) = &mut s.flotante {
        f.controles = false;
    }
    apuntar_a(s, false);
}

fn flotante_siguiente(s: &mut State) {
    reproductor_siguiente(s);
    sacar_de_muestra(s);
}

fn flotante_espera(s: &mut State) {
    reproductor_espera(s);
    sacar_de_muestra(s);
    sin_puntero(s);
}

fn flotante_fallo(s: &mut State) {
    reproductor_fallo(s);
    sacar_de_muestra(s);
}

/// Grabado con el móvil de pie.
fn flotante_vertical(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.proporcion = Some(9.0 / 16.0);
    }
    sacar_de_muestra(s);
}

/// La lista de los comprimidos con cada atasco, para las pruebas de otros módulos.
#[cfg(test)]
pub(crate) fn comprimidos_de_prueba(s: &mut State) {
    comprimidos::lista(s);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nombres(pedidas: &str) -> Vec<&'static str> {
        let elegidas = elegir(pedidas).expect("existen");
        elegidas.into_iter().map(|(n, _)| n).collect()
    }

    #[test]
    fn se_piden_varias_escenas_y_una_errata_no_pasa_por_buena() {
        assert_eq!(nombres("").len(), ESCENAS.len());
        let varias = nombres("noche, lote,");
        for prefijo in ["noche", "lote"] {
            assert!(varias.iter().any(|n| n.starts_with(prefijo)), "{varias:?}");
        }
        assert!(
            varias
                .iter()
                .all(|n| n.starts_with("noche") || n.starts_with("lote")),
            "{varias:?}"
        );
        let falta = elegir("noche,lotte,nohce").expect_err("no existen");
        assert!(falta.contains("«lotte», «nohce»"), "{falta}");
    }
}
