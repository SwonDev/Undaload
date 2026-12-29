//! A qué llega el asistente de todo lo que se puede hacer con el ratón. Las tres listas no se escriben a ojo: una prueba
//! las compara con las órdenes de los menús, los verbos de cada menú y los campos de las preferencias, y cae si aparece
//! algo que aquí no está. Lo que no sabe hacer lleva escrito por qué.

/// Cómo se llega a algo desde la conversación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Llega {
    /// Con esta herramienta.
    Con(&'static str),
    /// No se le da a propósito.
    No(&'static str),
}

use Llega::{Con, No};

const DE_MIRAR: &str = "Es de ver la pantalla: no hay nada que hacer hablando.";
const DE_CINE: &str = "Es del reproductor, con el vídeo delante y su mando a mano.";
const DE_LEER: &str = "Es de leer, con la página delante.";
const NO_ES_AJUSTE: &str = "No es un ajuste: es algo que apunta la app.";
const DE_CUENTAS: &str = "Lleva una cuenta o una clave: la pone la persona.";
const DE_UN_TORRENT: &str =
    "Es el orden de los archivos de dentro de una descarga, con su lista delante.";
const DEL_MODELO: &str = "Decide con qué modelo se piensa. Lo elige la persona.";

/// Las de la barra de menús.
pub const ORDENES: &[(&str, Llega)] = &[
    ("ajustes", No(DE_MIRAR)),
    ("anadir", Con("buscar")),
    ("navegador", Con("menu")),
    (
        "pegar-enlace",
        No("Lee el portapapeles: se hace cuando la persona lo pide con su mano."),
    ),
    ("compartir", Con("compartir")),
    (
        "abrir-archivo",
        No("Lo elige la persona en el cuadro de macOS."),
    ),
    ("traer", Con("menu")),
    ("analizar", Con("menu")),
    ("quitar-app", Con("menu")),
    ("carpeta-biblioteca", Con("elegir_carpeta")),
    ("servidor-biblioteca", No(DE_CUENTAS)),
    ("carpeta", Con("menu")),
    ("leer-imagen", No(DE_LEER)),
    ("visto", Con("con_varias")),
    ("deshacer-biblioteca", Con("menu")),
    ("buscar-todo", No(DE_MIRAR)),
    ("buscar-fuentes", Con("buscar")),
    ("buscar-en-descargas", Con("descargas")),
    ("ver-buscar", No(DE_MIRAR)),
    ("explorar-modelos", Con("modelos")),
    ("ver-asistente", No(DE_MIRAR)),
    ("ver-descargas", No(DE_MIRAR)),
    ("ver-biblioteca", Con("biblioteca")),
    ("ver-fuentes", No(DE_MIRAR)),
    ("ver-ajustes", No(DE_MIRAR)),
    ("ver-compartir", No(DE_MIRAR)),
    ("que-veo", Con("menu")),
    ("ver-musica", Con("menu")),
    ("atras", No(DE_MIRAR)),
    ("adelante", No(DE_MIRAR)),
    ("lateral", No(DE_MIRAR)),
    ("ampliar", Con("ajuste")),
    ("reducir", Con("ajuste")),
    ("sin-ampliar", Con("ajuste")),
    ("paleta", No(DE_MIRAR)),
    ("flotante", No(DE_CINE)),
    ("tema-auto", Con("menu")),
    ("tema-claro", Con("ajustar")),
    ("tema-oscuro", Con("ajustar")),
    ("identidad-marea", Con("menu")),
    ("identidad-abisal", Con("menu")),
    ("identidad-coral", Con("menu")),
    ("identidad-arrecife", Con("menu")),
    ("identidad-aurora", Con("menu")),
    ("identidad-cerezo", Con("menu")),
    ("identidad-medusa", Con("menu")),
    ("identidad-ambar", Con("menu")),
    ("identidad-tinta", Con("menu")),
    ("identidad-grafito", Con("menu")),
    ("como-van", No(DE_MIRAR)),
    ("pausar-todo", Con("pausar")),
    ("seguir-todo", Con("seguir")),
    ("tranquilo", Con("menu")),
    ("al-acabar-salir", Con("menu")),
    ("al-acabar-dormir", Con("menu")),
    ("al-acabar-apagar", Con("menu")),
    ("privada", Con("ajustar")),
    ("errores", Con("que_ha_fallado")),
    ("ventana", No(DE_MIRAR)),
    ("ayuda", No(DE_MIRAR)),
    ("probar-delfin", No("Es una muestra.")),
    ("probar-tsunami", No("Es una muestra.")),
];

/// Los de los menús de cada cosa.
pub const VERBOS: &[(&str, Llega)] = &[
    ("arreglar", Con("con_una_descarga")),
    ("cuenta", No(DE_CUENTAS)),
    ("clave", No(DE_CUENTAS)),
    ("hacer-sitio", Con("hacer")),
    ("encender", Con("red_ed2k")),
    ("otra-vez", Con("buscar")),
    (
        "senalar",
        No("La carpeta la elige la persona en el cuadro de macOS."),
    ),
    ("ver", Con("hacer")),
    ("jugar", Con("juego_de_windows")),
    ("abrir-app", Con("hacer")),
    ("instalar", Con("hacer")),
    ("al-movil", Con("con_una_descarga")),
    ("conseguir", Con("buscar")),
    ("tele", Con("hacer")),
    ("continuacion", No(DE_CINE)),
    ("al-final", No(DE_CINE)),
    ("visto", Con("con_varias")),
    ("a-una-lista", Con("listas_de_musica")),
    ("favorito", Con("con_varias")),
    ("bajar", Con("bajar")),
    ("descargar", Con("bajar")),
    ("faltan", Con("series")),
    ("marcha", Con("seguir")),
    ("pausar", Con("pausar")),
    ("seguir", Con("seguir")),
    ("ya", Con("seguir")),
    ("primera", Con("con_una_descarga")),
    ("ultima", Con("con_una_descarga")),
    ("antes-que-nada", No(DE_UN_TORRENT)),
    ("cuando-este-lo-demas", No(DE_UN_TORRENT)),
    ("a-su-turno", No(DE_UN_TORRENT)),
    ("pausa", Con("pausar")),
    ("limitar", Con("limitar")),
    ("en-orden", Con("con_una_descarga")),
    ("noche", Con("ajuste")),
    ("otro-enlace", No("El enlace lo tiene que dar la persona.")),
    ("rehacer", Con("con_una_descarga")),
    ("salvar", Con("con_una_descarga")),
    ("trozo", Con("con_una_descarga")),
    ("web", No(DE_MIRAR)),
    ("aviso", No(DE_MIRAR)),
    ("aviso-2", No(DE_MIRAR)),
    ("ir", No(DE_MIRAR)),
    ("buscar", Con("buscar")),
    ("nueva", No(DE_MIRAR)),
    ("volver", No(DE_MIRAR)),
    ("pegar", No("Lee el portapapeles.")),
    ("mandar", No("Manda algo a otros: lo hace la persona.")),
    ("emparejar", No("Se hace con el móvil delante.")),
    (
        "mio",
        No("De quién es cada Mac lo dice la persona, en los dos."),
    ),
    (
        "ajeno",
        No("De quién es cada Mac lo dice la persona, en los dos."),
    ),
    (
        "igual",
        No("La carpeta la elige la persona en el cuadro de macOS."),
    ),
    ("dobles", No(DE_MIRAR)),
    ("encendida", No(DE_MIRAR)),
    ("probar", No(DE_MIRAR)),
    ("repetir", No(DE_MIRAR)),
    ("bajar-solo", Con("ajustar")),
    ("seguir-todas", Con("seguir")),
    ("pausar-todas", Con("pausar")),
    ("senal", No(DE_LEER)),
    ("voz", No(DE_LEER)),
    ("portada", No(DE_LEER)),
    ("indice", No(DE_LEER)),
    ("marcas", No(DE_LEER)),
    ("preguntar-al-libro", No(DE_LEER)),
    ("preguntar-al-pdf", No(DE_LEER)),
    ("mirar", No(DE_MIRAR)),
    ("abrir", Con("hacer")),
    ("en-otra", No(DE_CINE)),
    ("sin-apuntar", No(DE_CINE)),
    ("finder", No(DE_MIRAR)),
    ("abrir-web", No(DE_MIRAR)),
    ("abrir-mac", No(DE_MIRAR)),
    ("ver-como", No(DE_MIRAR)),
    ("ver-papelera", Con("biblioteca")),
    ("ver-dobles", No(DE_LEER)),
    ("ver-margenes", No(DE_LEER)),
    ("ver-noche", No(DE_LEER)),
    ("al-100", No(DE_LEER)),
    ("espejo", No(DE_LEER)),
    ("comparar", No(DE_LEER)),
    ("pasar-pagina", No(DE_LEER)),
    ("comic", No(DE_LEER)),
    ("pase", No(DE_LEER)),
    ("entera", No(DE_LEER)),
    ("ventanita", No(DE_CINE)),
    ("nombre", Con("con_varias")),
    ("mover", Con("con_varias")),
    ("ordenar-por", No(DE_MIRAR)),
    ("filtrar", No(DE_MIRAR)),
    ("coleccion", Con("con_varias")),
    ("etiquetas", Con("con_varias")),
    ("etiquetas-musica", Con("corregir_ficha")),
    ("obra", Con("corregir_ficha")),
    ("libro", Con("corregir_ficha")),
    ("adultos", No("Lo que es de adultos lo dice la persona.")),
    ("version", Con("buscar")),
    ("duplicar", Con("con_varias")),
    ("comprimir", Con("con_varias")),
    ("descomprimir", Con("hacer")),
    ("convertir", Con("hacer")),
    ("formato", Con("con_una_descarga")),
    (
        "enteros",
        No("Comprobar si algo de la Biblioteca está entero lo pide la persona en su menú."),
    ),
    ("epub", Con("con_una_descarga")),
    ("recortar", No(DE_LEER)),
    ("fondo", Con("fondo_de_escritorio")),
    ("carpeta-de-musica", Con("elegir_carpeta")),
    ("traer-lista", Con("listas_de_musica")),
    ("buscador", Con("fuentes")),
    ("llevado", No(DE_MIRAR)),
    ("cerrar", No(DE_LEER)),
    ("sonido", Con("con_una_descarga")),
    ("montar", Con("hacer")),
    ("ordenar", Con("hacer")),
    ("organizar", Con("poner_en_carpetas")),
    ("compras", Con("compras")),
    ("compras-nuevas", Con("compras")),
    ("compras-comprobar", Con("compras")),
    ("desinstalar", Con("quitar_una_app")),
    ("subir", No(DE_MIRAR)),
    ("lateral-ancho", No(DE_MIRAR)),
    ("lateral-estrecho", No(DE_MIRAR)),
    ("bajar-puesto", No(DE_MIRAR)),
    ("como-de-serie", No(DE_MIRAR)),
    ("mostrar-todos", No(DE_MIRAR)),
    ("ajustes", No(DE_MIRAR)),
    ("carpeta-nueva", No(DE_MIRAR)),
    ("lector", Con("con_varias")),
    ("enviar", Con("con_una_descarga")),
    (
        "publicar",
        No("Lo comparte con cualquiera: lo hace la persona."),
    ),
    ("compartir", Con("compartir")),
    (
        "seguir-desde",
        No("Cambia lo que ha escrito la persona: lo escribe ella."),
    ),
    ("copiar", No(DE_MIRAR)),
    ("copiar-recibo", No(DE_MIRAR)),
    (
        "copiar-enlace",
        No("Un enlace lleva dentro un nombre puesto por otro."),
    ),
    ("guardar", No(DE_LEER)),
    ("exportar", No(DE_LEER)),
    ("imprimir", No("Imprime en papel: lo hace la persona.")),
    ("ficha", No(DE_MIRAR)),
    ("que-es", Con("con_una_descarga")),
    ("dentro", Con("con_una_descarga")),
    ("comprobar", Con("con_una_descarga")),
    ("analizar", Con("menu")),
    (
        "cuarentena",
        No("Lo apartado por peligroso lo decide la persona."),
    ),
    ("seguir-obra", Con("seguir_serie")),
    ("quiero-ver", No(DE_MIRAR)),
    ("alternar", Con("fuentes")),
    ("mas-como-este", No("Es preguntarle a él.")),
    ("preguntar", No("Es preguntarle a él.")),
    ("sacar", No(DE_MIRAR)),
    ("ocultar", No(DE_MIRAR)),
    ("dejar", No(DE_MIRAR)),
    ("quitar", Con("con_una_descarga")),
    ("borrar", Con("hacer")),
    ("papelera", Con("con_varias")),
    ("devolver", Con("biblioteca")),
    ("cine-pausa", No(DE_CINE)),
    ("siguiente", No(DE_CINE)),
    ("anterior", No(DE_CINE)),
    ("cine-siguiente", No(DE_CINE)),
    ("cine-anterior", No(DE_CINE)),
    ("cine-tramo", No(DE_CINE)),
    ("capitulos", No(DE_CINE)),
    ("cine-minuto", No(DE_CINE)),
    ("cine-capitulo-antes", No(DE_CINE)),
    ("cine-capitulo", No(DE_CINE)),
    ("cine-solas", No(DE_CINE)),
    ("montajes", No(DE_CINE)),
    ("saltos", No(DE_CINE)),
    ("cine-pantalla", No(DE_CINE)),
    ("cine-sacar", No(DE_CINE)),
    ("cine-otra", No(DE_CINE)),
    ("cine-trozo", No(DE_CINE)),
    ("cine-entero", No(DE_CINE)),
    ("cine-revelado", No(DE_CINE)),
    ("cine-llenar", No(DE_CINE)),
    ("cine-imagen-antes", No(DE_CINE)),
    ("cine-imagen", No(DE_CINE)),
    ("cine-claras", No(DE_CINE)),
    ("cine-noche", No(DE_CINE)),
    ("salidas", No(DE_CINE)),
    ("cine-traer", Con("subtitulos")),
    ("parar", No(DE_CINE)),
    ("cine-copiar", No(DE_CINE)),
    ("cine-guardar", No(DE_CINE)),
    ("cine-leer", No(DE_CINE)),
    ("ver-cola", No(DE_CINE)),
    ("cine-cola", No(DE_CINE)),
    ("cine-datos", No(DE_CINE)),
];

/// Los campos de las preferencias.
pub const PREFERENCIAS: &[(&str, Llega)] = &[
    ("tema", Con("ajustar")),
    ("idioma", Con("idioma_de_undaload")),
    ("traducir_a", No(DE_LEER)),
    ("lectura", No(DE_LEER)),
    ("identidad", Con("menu")),
    ("icono", Con("ajuste")),
    ("transparencia", Con("ajuste")),
    ("densidad", Con("ajuste")),
    ("letra", Con("ajuste")),
    ("ampliacion", Con("ajuste")),
    ("efectos", Con("ajuste")),
    ("instalar_asistente", No(DEL_MODELO)),
    ("asistente_propio", No(DEL_MODELO)),
    ("calidad_asistente", No(DEL_MODELO)),
    ("contexto_asistente", No(DEL_MODELO)),
    ("razona_asistente", No(DEL_MODELO)),
    ("resume_asistente", No(DEL_MODELO)),
    ("motor_asistente_elegido", No(DEL_MODELO)),
    ("motor_por_la_app", No(DEL_MODELO)),
    ("direccion_asistente", No(DEL_MODELO)),
    ("modelo_asistente", No(DEL_MODELO)),
    ("bajada_kib", Con("limitar")),
    ("subida_kib", Con("limitar")),
    ("ratio", Con("ajuste")),
    ("dias_compartiendo", Con("ajuste")),
    ("rastreadores_publicos", Con("ajuste")),
    ("bloqueo", Con("lista_de_bloqueo")),
    ("puerto", Con("ajuste")),
    ("conexiones_por_torrent", Con("ajuste")),
    ("conexiones_totales", Con("ajuste")),
    ("i2p", Con("ajustar")),
    ("abrir_puerto", Con("puertos")),
    ("mantener_id_alta", Con("ajuste")),
    ("ed2k", Con("red_ed2k")),
    ("privada", Con("ajustar")),
    (
        "si_la_cortan",
        No("Es de quién ve su dirección: lo elige la persona."),
    ),
    (
        "si_tor_falla_esperar",
        No("Es de quién ve su dirección: lo elige la persona."),
    ),
    (
        "kad_en_privado",
        No("Es de quién ve su dirección: lo elige la persona."),
    ),
    ("horario", Con("ajuste")),
    ("horas_lentas", Con("ajuste")),
    ("lenta_bajada_kib", Con("ajuste")),
    ("lenta_subida_kib", Con("ajuste")),
    ("bajar", Con("ajuste")),
    ("horas_de_bajar", Con("ajuste")),
    ("a_la_vez", Con("ajuste")),
    ("compartiendo_a_la_vez", Con("ajuste")),
    ("nunca", Con("ajuste")),
    ("fuentes_apagadas", Con("fuentes")),
    ("avisar_de_copiado", Con("ajuste")),
    ("letras_sueltas", Con("ajuste")),
    ("tapar_titulos", Con("ajuste")),
    (
        "con_candado",
        No("Protege lo de la persona: lo pone y lo quita ella."),
    ),
    ("adultos", Con("ajuste")),
    (
        "adultos_fuera",
        No("Es intimidad de la persona: lo enciende y lo apaga ella."),
    ),
    ("reparto", Con("ajuste")),
    ("solo_rastreadores", Con("ajuste")),
    ("bajar_series", Con("ajustar")),
    ("mejorar", Con("ajuste")),
    ("sin_patrocinios", Con("ajuste")),
    ("por_web", No(NO_ES_AJUSTE)),
    ("vigilar", Con("ajustar")),
    ("vigilada", Con("elegir_carpeta")),
    ("carpeta", Con("ajuste")),
    ("destinos", No(NO_ES_AJUSTE)),
    (
        "interfaz",
        No(
            "Por dónde sale lo que baja. Quitar una VPN la deja al descubierto: lo decide la persona.",
        ),
    ),
    ("vpn", No(NO_ES_AJUSTE)),
    ("proxy", No(DE_CUENTAS)),
    ("en_el_router", No(NO_ES_AJUSTE)),
    ("reglas_del_router", No(NO_ES_AJUSTE)),
    ("dicho_del_router", No(NO_ES_AJUSTE)),
    ("entra_en_el_router", No(NO_ES_AJUSTE)),
    ("avisar", Con("ajustar")),
    ("sonidos", Con("ajustar")),
    ("sonidos_elegidos", No(NO_ES_AJUSTE)),
    (
        "volumen_sonidos",
        No("Se elige con el regulador, que los hace oír al soltarlo."),
    ),
    ("voz_undine", Con("ajuste")),
    ("volumen_voz", Con("ajuste")),
    ("voz_estrenada", No(NO_ES_AJUSTE)),
    (
        "terminar_siempre",
        No("Que suene de noche o con la ventana oculta lo decide la persona."),
    ),
    ("sin_celebrar", Con("ajuste")),
    ("solo_las_grandes", Con("ajuste")),
    ("cumple", Con("ajuste")),
    ("traje", Con("ajuste")),
    ("habla", Con("ajuste")),
    ("fiestas_de", Con("ajuste")),
    ("descomprimir", Con("ajustar")),
    ("tirar_comprimido", Con("ajuste")),
    (
        "al_dia_sola",
        No("Que se ponga al día sola lo decide la persona."),
    ),
    ("desvelar", Con("ajustar")),
    ("respaldo", No("En qué disco va lo elige la persona.")),
    (
        "encargarse",
        No("Dejárselo todo encargado lo decide la persona, y nunca él."),
    ),
    (
        "apps_de_undine",
        No("Qué apps puede usar lo decide la persona, y nunca él."),
    ),
    ("quiero_ver", No(NO_ES_AJUSTE)),
    ("por_ver", No(NO_ES_AJUSTE)),
    ("recientes", No(NO_ES_AJUSTE)),
    ("caratulas", Con("ajustar")),
    ("datos_publicos", Con("ajuste")),
    (
        "internet_de_undine",
        No("Decide si Undine sale a internet: lo pone la persona."),
    ),
    (
        "completar_fichas",
        No("Decide si la app busca en internet: lo pone la persona."),
    ),
    (
        "firecrawl",
        No("Encenderlo es aceptar las condiciones de otros: solo la persona."),
    ),
    ("firecrawl_ofrecido", No(NO_ES_AJUSTE)),
    ("citas", Con("cada_tanto")),
    ("por_contestar", No(NO_ES_AJUSTE)),
    ("fichas_de_casa", Con("ajuste")),
    ("fichas_de_lo_mio", Con("ajuste")),
    ("que_recuerde", Con("ajuste")),
    (
        "recuerda_en_el_movil",
        No("Deja que otros pregunten lo que sabe de ella: lo enciende la persona, en el Mac."),
    ),
    ("leer_por_dentro", Con("ajuste")),
    ("por_obra", No(DE_MIRAR)),
    ("copias_abiertas", No(DE_MIRAR)),
    ("sin_cifrar_fuera_de_tor", No(NO_ES_AJUSTE)),
    ("recordar_busquedas", Con("ajuste")),
    ("series", Con("seguir_serie")),
    ("personas", Con("seguir_a")),
    (
        "canales",
        No("Lleva una dirección que tiene que dar la persona."),
    ),
    ("canales_por_terminar", No(NO_ES_AJUSTE)),
    ("webs", Con("fuentes")),
    ("por_olvidar", No(DE_CUENTAS)),
    ("libres_caidas", No(NO_ES_AJUSTE)),
    (
        "sin_pistas_de_webs",
        No("La persona ha cerrado el ofrecimiento de buscar más webs. No se le vuelve a hacer."),
    ),
    ("indexadores", No(DE_CUENTAS)),
    ("proyectos", No(NO_ES_AJUSTE)),
    ("titulos", No(NO_ES_AJUSTE)),
    ("tarjetas", No(NO_ES_AJUSTE)),
    ("por_instalar", No(NO_ES_AJUSTE)),
    ("pausadas_juntas", No(NO_ES_AJUSTE)),
    ("partidas", No(NO_ES_AJUSTE)),
    ("modelos", No(NO_ES_AJUSTE)),
    ("apartado_de_civitai", No(NO_ES_AJUSTE)),
    ("compras", Con("guardar_compras")),
    (
        "carpeta_modelos",
        No("Dónde van los modelos de IA lo decide la persona."),
    ),
    ("cuentas", No(DE_CUENTAS)),
    ("cuentas_web", No(DE_CUENTAS)),
    ("accesos", No(DE_CUENTAS)),
    ("claves_por_borrar", No(DE_CUENTAS)),
    ("de_windows", No(NO_ES_AJUSTE)),
    ("tiempo_jugado", No(NO_ES_AJUSTE)),
    ("costumbres", Con("recordar")),
    (
        "arreglos",
        No("Lo apunta la app cuando la persona dice que algo ya va."),
    ),
    ("musica", No(DE_CINE)),
    ("cine", No(DE_CINE)),
    ("volumen", No(DE_CINE)),
    ("dice_lo_que_dura", No(DE_CINE)),
    ("tamano_subtitulos", No(DE_CINE)),
    ("desfases", No(DE_CINE)),
    ("flotante_lado", No(DE_CINE)),
    ("flotante_esquina", No(DE_CINE)),
    ("red_local_explicada", No(NO_ES_AJUSTE)),
    ("descargas_por_estrenar", No(NO_ES_AJUSTE)),
    ("descargas_sin_permiso", No(NO_ES_AJUSTE)),
    ("red_por_estrenar", No(NO_ES_AJUSTE)),
    ("ultima_tele", No(NO_ES_AJUSTE)),
    ("teles_con_textos_pintados", No(NO_ES_AJUSTE)),
    ("barra", Con("ajuste")),
    ("al_cerrar", Con("ajuste")),
    ("al_salir", Con("ajuste")),
    ("iniciar_en_la_barra", Con("abrir_al_encender")),
    ("barra_explicada", No(NO_ES_AJUSTE)),
    ("seccion", No(DE_MIRAR)),
    ("orden", No(DE_MIRAR)),
    ("lateral", No(DE_MIRAR)),
    ("lateral_cerrado", No(DE_MIRAR)),
    ("detalle", No(DE_MIRAR)),
    ("biblioteca", No(DE_MIRAR)),
    ("lista_descargas", No(DE_MIRAR)),
    ("lo_nuevo", No(NO_ES_AJUSTE)),
    ("semana", No(DE_MIRAR)),
    ("noche", Con("ajuste")),
    ("reglas", Con("reglas_de_carpetas")),
    ("en_spotlight", Con("ajuste")),
    ("paginas_en_undaload", Con("ajuste")),
    ("mirado_el_sitio", No(NO_ES_AJUSTE)),
    ("undine", Con("ajuste")),
    ("encuentro_visto", No(NO_ES_AJUSTE)),
    ("claves", No(DE_CUENTAS)),
    ("claves_con_touch", No(DE_CUENTAS)),
    (
        "servidores_mcp",
        No("Le da herramientas de otros al asistente: las pone la persona."),
    ),
    (
        "puerta",
        No("Deja entrar a otros programas: eso lo decide la persona."),
    ),
    (
        "puerta_de",
        No("Deja entrar a otros programas: eso lo decide la persona."),
    ),
    ("servidores_por_olvidar", No(NO_ES_AJUSTE)),
    ("atajos", No("Se graban pulsando las teclas.")),
    ("atajo_global", No("Se graba pulsando las teclas.")),
    ("otras", No(NO_ES_AJUSTE)),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use undaload_brain::agente::orden::{Ademas, CON_VALOR, DE_MENU, herramientas};

    use super::*;

    fn igual(que: &str, hay: BTreeSet<String>, tabla: &[(&str, Llega)]) {
        let apuntados: BTreeSet<String> = tabla.iter().map(|(id, _)| (*id).to_owned()).collect();
        assert_eq!(apuntados.len(), tabla.len(), "{que}: hay uno dos veces");
        let sin_apuntar: Vec<_> = hay.difference(&apuntados).collect();
        assert!(
            sin_apuntar.is_empty(),
            "{que}: el asistente no sabe de {sin_apuntar:?}. Dale con qué hacerlo, o escribe aquí por qué no"
        );
        let de_mas: Vec<_> = apuntados.difference(&hay).collect();
        assert!(de_mas.is_empty(), "{que}: {de_mas:?} ya no existe");
    }

    #[test]
    fn todo_lo_que_se_hace_con_el_raton_lo_hace_el_asistente_o_dice_por_que_no() {
        let ordenes = crate::ordenes::ORDENES.iter().map(|o| o.id.to_owned());
        igual("ORDENES", ordenes.collect(), ORDENES);
        let verbos = crate::menus::tabla::VERBOS.iter().map(|v| v.id.to_owned());
        let propios = verbos.filter(|v| !v.starts_with("orden:"));
        igual("VERBOS", propios.collect(), VERBOS);
        let campos =
            serde_json::to_value(crate::preferencias::Preferencias::default()).expect("en JSON");
        // Lo que no se conoce de otra versión se guarda junto a los demás.
        let mut campos: BTreeSet<String> = campos
            .as_object()
            .expect("campos")
            .keys()
            .cloned()
            .collect();
        campos.insert("otras".to_owned());
        igual("Preferencias", campos, PREFERENCIAS);
    }

    #[test]
    fn lo_que_dice_que_sabe_hacer_tiene_con_que() {
        let todas = herramientas(Ademas {
            averias: true,
            ajustes: true,
            juegos: true,
            piezas: true,
            fuentes: true,
            otros: true,
            pagina: true,
            manos: true,
            repetidas: true,
            compras: true,
            busqueda: true,
            textos: true,
            reproductor: true,
            carpeta: true,
            conversaciones: true,
        });
        let de_grupos: Vec<serde_json::Value> = undaload_brain::agente::grupos::TODOS
            .iter()
            .flat_map(|g| (g.herramientas)())
            .collect();
        let hay: BTreeSet<&str> = todas
            .as_array()
            .expect("lista")
            .iter()
            .chain(&de_grupos)
            .filter_map(|h| h["function"]["name"].as_str())
            .collect();
        for (id, llega) in ORDENES.iter().chain(VERBOS).chain(PREFERENCIAS) {
            match llega {
                Con(h) => assert!(hay.contains(h), "«{id}» dice «{h}», y no existe"),
                No(por) => assert!(por.len() > 10, "«{id}» no dice por qué"),
            }
        }
        // Y lo que se le ofrece en los menús y en los ajustes es justo lo apuntado.
        let de_menu: BTreeSet<&str> = ORDENES
            .iter()
            .filter(|(_, l)| *l == Con("menu"))
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(de_menu, DE_MENU.into_iter().collect());
        // En el archivo alguno se llama de otra manera que en el código, y es la de su id.
        let campos: BTreeSet<&str> = super::super::ajustes::TODOS
            .iter()
            .flat_map(|a| [a.campo, a.id])
            .collect();
        let con_ajuste = PREFERENCIAS
            .iter()
            .filter(|(_, l)| *l == Con("ajuste"))
            .map(|(id, _)| *id);
        // Estos van dentro de otro.
        const DENTRO: [&str; 4] = [
            "horas_lentas",
            "fiestas_de",
            "solo_las_grandes",
            "volumen_voz",
        ];
        for campo in con_ajuste.filter(|c| !DENTRO.contains(c)) {
            assert!(
                campos.contains(campo),
                "«{campo}» no lo cambia ningún ajuste"
            );
        }
        assert_eq!(super::super::ajustes::TODOS.len(), CON_VALOR.len());
    }

    /// Para el recibo: `cargo test … cuantas -- --nocapture`.
    #[test]
    fn cuantas_son() {
        for (que, tabla) in [
            ("ORDENES", ORDENES),
            ("VERBOS", VERBOS),
            ("Preferencias", PREFERENCIAS),
        ] {
            let cuenta = |f: fn(&Llega) -> bool| tabla.iter().filter(|(_, l)| f(l)).count();
            let (con, no) = (
                cuenta(|l| matches!(l, Con(_))),
                cuenta(|l| matches!(l, No(_))),
            );
            println!("{que}: {} · con {con} · no {no}", tabla.len());
            assert_eq!(con + no, tabla.len());
        }
    }
}
