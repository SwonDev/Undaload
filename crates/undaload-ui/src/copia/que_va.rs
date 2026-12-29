//! Qué va en una copia y qué no, cosa por cosa: cada tabla de la base, cada archivo de datos y cada ajuste. Lo que no
//! esté aquí no pasa las pruebas: quien guarde algo nuevo decide si va o por qué no. De esta lista salen también las
//! frases del cuadro.

use serde_json::{Map, Value};

use super::Parte;
use crate::preferencias::Preferencias;

/// Por qué se queda algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Queda {
    /// Son los archivos, o lo que se está bajando.
    Archivos,
    /// Claves, y con qué cuenta se ha entrado.
    Claves,
    /// Lo que se comparte con otros.
    Compartido,
    /// Lo instalado y lo que guarda cada juego.
    Instalado,
    /// Solo dice algo en este Mac.
    DeEsteMac,
    /// La app lo vuelve a hacer sola.
    SeRehace,
}

impl Queda {
    pub const TODAS: [Self; 6] = [
        Self::Archivos,
        Self::Claves,
        Self::Compartido,
        Self::Instalado,
        Self::DeEsteMac,
        Self::SeRehace,
    ];

    /// Dicho a la persona.
    #[must_use]
    pub fn dicho(self) -> &'static str {
        match self {
            Self::Archivos => t!(
                "Tus archivos: pásalos aparte, y al llegar se reconocen. Tampoco van las descargas directas, los vídeos ni lo de eD2k"
            ),
            Self::Claves => t!(
                "Las claves y las cuentas: en el otro Mac habrá que volver a entrar en cada web, indexador, canal y servidor de casa"
            ),
            Self::Compartido => {
                t!("Las carpetas que compartes y las que te han compartido, con sus invitaciones")
            }
            Self::Instalado => t!("Los programas y los juegos, con sus partidas guardadas"),
            Self::DeEsteMac => t!(
                "Lo que es de este Mac: el candado, la conexión, el modelo de Undine, los altavoces, la tele y lo que aún se podía deshacer"
            ),
            Self::SeRehace => t!(
                "Lo que Undaload vuelve a hacer solo: el análisis, las fichas, las carátulas y las cuentas de lo descargado y lo subido"
            ),
        }
    }
}

/// Qué se hace con algo.
#[derive(Clone, Copy, Debug)]
pub enum Viaja {
    /// Va, y con qué parte.
    Va(Parte),
    /// Va, y se pone tal cual entre los ajustes: cómo se junta, y cómo se dice al cambiar.
    Ajuste(Parte, Junta, fn() -> &'static str),
    No(Queda),
}
use Junta::{Cambia, Mayor, SoloApaga, Suma};
use Queda::{Archivos, Claves, Compartido, DeEsteMac, Instalado, SeRehace};
use Viaja::{Ajuste, No, Va};

/// Cómo se junta un ajuste de la copia con el de aquí.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Junta {
    /// Manda el de la copia, menos los campos de `deja`; de los de `suma` no se quita nada de aquí.
    Cambia {
        deja: &'static [&'static str],
        suma: &'static [&'static str],
    },
    /// Se añade lo que aquí no esté.
    Suma,
    /// De cada cosa, el que más tiempo lleve.
    Mayor,
    /// Puede apagarlo, y encenderlo no: enseña cosas fuera de la app.
    SoloApaga,
}

const ENTERO: Junta = Cambia {
    deja: &[],
    suma: &[],
};

/// Las tablas de `undaload.db`.
pub const TABLAS: &[(&str, Viaja)] = &[
    ("downloads", Va(Parte::Torrents)),
    ("ajustes_torrent", Va(Parte::Torrents)),
    ("selecciones", Va(Parte::Torrents)),
    ("veredictos", No(SeRehace)),
    ("cache_veredictos", No(SeRehace)),
    ("analisis", No(SeRehace)),
    ("resultados", No(SeRehace)),
    ("cuarentena", No(Archivos)),
    ("recuperados", No(DeEsteMac)),
    ("por_quitar", No(DeEsteMac)),
    ("cambios_a_medias", No(DeEsteMac)),
    ("sin_sitio", No(DeEsteMac)),
    ("turnos", No(Archivos)),
    ("esperan_turno", No(DeEsteMac)),
    ("enteras", No(Archivos)),
    ("completadas", No(Archivos)),
    ("compartidas", No(DeEsteMac)),
    ("webseeds", No(SeRehace)),
    ("prioridad_archivo", No(Archivos)),
    ("archivos_al_final", No(Archivos)),
    ("compartidos_propios", No(Compartido)),
    ("ed2k_en_disco", No(Archivos)),
    ("identidades_v2", No(SeRehace)),
    ("recibos", No(DeEsteMac)),
    ("trafico", No(SeRehace)),
    ("trafico_cursores", No(SeRehace)),
    ("vistas", Va(Parte::Posiciones)),
    ("miradas", Va(Parte::Posiciones)),
    ("vistos", Va(Parte::Posiciones)),
    ("como_se_ve", Va(Parte::Posiciones)),
    ("lecturas", Va(Parte::Posiciones)),
    ("apuntes", Va(Parte::Lectura)),
    // Solo qué notas se escribieron en privado, que allí lo siguen siendo. De lo demás, allí no consta.
    ("salidas", Va(Parte::Lectura)),
    ("obras", Va(Parte::Biblioteca)),
    // Van los archivos de los que hay algo apuntado; el índice se vuelve a hacer.
    ("elementos", Va(Parte::Biblioteca)),
    ("favoritos", Va(Parte::Biblioteca)),
    ("colecciones", Va(Parte::Biblioteca)),
    ("en_coleccion", Va(Parte::Biblioteca)),
    ("carpetas_biblioteca", Va(Parte::Biblioteca)),
    // Lo que aún no ha aparecido tampoco se pierde al pasar por un tercer Mac.
    ("por_aparecer", Va(Parte::Biblioteca)),
    ("de_adultos", Va(Parte::Biblioteca)),
    ("privadas", Va(Parte::Biblioteca)),
    // De lo que se ha quitado; lo que sigue lo lleva su archivo.
    ("no_de_adultos", No(DeEsteMac)),
    ("diario", No(DeEsteMac)),
    ("diario_pasos", No(DeEsteMac)),
    ("instaladas", No(Instalado)),
    ("programas_mirados", No(SeRehace)),
    ("programas_pedidas", No(Claves)),
    ("programas_categorias", No(Claves)),
    // De la canción va lo que se le ha cambiado.
    ("musica", Va(Parte::Musica)),
    ("musica_oida", Va(Parte::Musica)),
    ("musica_lista", Va(Parte::Musica)),
    ("musica_en_lista", Va(Parte::Musica)),
    ("musica_onda", No(SeRehace)),
    ("musica_letra", No(SeRehace)),
    // Lo que sonaba en ese momento, y lo que se podía deshacer.
    ("musica_estado", No(DeEsteMac)),
    ("carpetas", No(Compartido)),
    ("carpetas_admitido", No(Compartido)),
    ("carpetas_invitacion", No(Compartido)),
    ("carpetas_bajado", No(Compartido)),
    ("carpetas_recibida", No(Compartido)),
    ("servidores", No(Claves)),
    ("piezas_de_servidor", No(SeRehace)),
    ("por_contar", No(Claves)),
    // Lo que cuentan sus otros Mac se lo volverán a contar a este.
    ("mios", No(DeEsteMac)),
    ("mios_llegado", No(DeEsteMac)),
    ("mios_sabido", No(DeEsteMac)),
    ("mios_mio", No(DeEsteMac)),
    ("mios_cuenta", No(DeEsteMac)),
    // En el Mac nuevo se eligen otra vez: apuntan a carpetas de este disco.
    ("iguales", No(DeEsteMac)),
    ("iguales_mia", No(DeEsteMac)),
    ("iguales_suya", No(DeEsteMac)),
    ("iguales_tengo", No(DeEsteMac)),
    ("iguales_no", No(DeEsteMac)),
];

/// Los archivos y las carpetas que hay junto a los ajustes.
pub const ARCHIVOS: &[(&str, Viaja)] = &[
    ("undaload.db", Va(Parte::Biblioteca)),
    ("ajustes.json", Va(Parte::Ajustes)),
    ("avisos.json", Va(Parte::Series)),
    ("lectura.json", Va(Parte::Lectura)),
    ("podcast.json", Va(Parte::Musica)),
    ("conversaciones", Va(Parte::Conversaciones)),
    ("cuaderno-de-undine", Va(Parte::Conversaciones)),
    // Engram se rehace con el cuaderno.
    ("apuntes-de-undine", No(SeRehace)),
    ("temas", Va(Parte::Aspecto)),
    // Lo que se dejó a medias se hacía en este Mac.
    ("conversaciones/tareas", No(DeEsteMac)),
    ("altas.json", No(Archivos)),
    ("sesion", No(Archivos)),
    ("directas", No(Archivos)),
    ("video", No(Archivos)),
    ("amule", No(Archivos)),
    ("Cuarentena", No(Archivos)),
    ("habilidades", No(Archivos)),
    // Van apagadas: son programas, y en el otro Mac hay que mirar qué piden y aceptarlas otra vez.
    ("extensiones", Va(Parte::Aspecto)),
    ("episodios.json", No(SeRehace)),
    ("seguidos.json", No(SeRehace)),
    ("novedades.json", No(SeRehace)),
    ("series.json", No(SeRehace)),
    ("fichas.json", No(SeRehace)),
    ("argumentos.json", No(SeRehace)),
    ("fuentes.json", No(SeRehace)),
    ("recuerdos.db", No(SeRehace)),
    ("textos.db", No(SeRehace)),
    ("significado", No(SeRehace)),
    ("estampas", No(SeRehace)),
    ("caratulas", No(SeRehace)),
    ("momentos", No(SeRehace)),
    ("android", No(SeRehace)),
    ("sin-ver.json", No(DeEsteMac)),
    ("momentos.json", No(DeEsteMac)),
    ("undine.json", No(DeEsteMac)),
    ("ventana.json", No(DeEsteMac)),
    ("altos-de-ajustes.json", No(DeEsteMac)),
    ("uso.json", No(DeEsteMac)),
    ("arranque.json", No(DeEsteMac)),
    ("analisis.json", No(DeEsteMac)),
    ("abrir-con.json", No(DeEsteMac)),
    ("trayendo.json", No(DeEsteMac)),
    ("router.json", No(DeEsteMac)),
    ("puerta.sock", No(DeEsteMac)),
    ("antes-de-traer-", No(DeEsteMac)),
    ("de-otras.json", No(DeEsteMac)),
    ("fondo", No(DeEsteMac)),
    ("musica-originales", No(DeEsteMac)),
    ("manos-en-uso", No(DeEsteMac)),
    ("en-uso/por-abrir.json", No(DeEsteMac)),
    ("piezas.json", No(SeRehace)),
    ("navegador", No(DeEsteMac)),
    ("fuera", No(DeEsteMac)),
    ("tor", No(DeEsteMac)),
    ("tor/estado", No(DeEsteMac)),
    ("instalando", No(DeEsteMac)),
    ("actualizaciones", No(DeEsteMac)),
    ("actualizaciones/arranque.json", No(DeEsteMac)),
    ("Aplicaciones", No(Instalado)),
    ("juegos", No(Instalado)),
    ("windows", No(Instalado)),
    ("amule/aMule.app", No(SeRehace)),
    ("compras.json", No(Claves)),
    ("mcp", No(Claves)),
    ("casa.json", No(Claves)),
    ("carpetas", No(Compartido)),
];

/// Los campos de los ajustes, como se llaman en su archivo.
pub const AJUSTES: &[(&str, Viaja)] = &[
    ("tema", Va(Parte::Aspecto)),
    ("idioma", Va(Parte::Aspecto)),
    ("identidad", Va(Parte::Aspecto)),
    ("icono", Va(Parte::Aspecto)),
    ("transparencia", Va(Parte::Aspecto)),
    ("densidad", Va(Parte::Aspecto)),
    ("letra", Va(Parte::Aspecto)),
    ("ampliacion", Va(Parte::Aspecto)),
    ("efectos", Va(Parte::Aspecto)),
    ("volumen", Va(Parte::Aspecto)),
    ("tamano_subtitulos", Va(Parte::Aspecto)),
    ("traducir_a", Ajuste(Parte::Aspecto, ENTERO, sin_nombre)),
    ("lectura", Ajuste(Parte::Aspecto, ENTERO, sin_nombre)),
    (
        "dice_lo_que_dura",
        Ajuste(Parte::Aspecto, ENTERO, sin_nombre),
    ),
    ("flotante_lado", Ajuste(Parte::Aspecto, ENTERO, sin_nombre)),
    (
        "flotante_esquina",
        Ajuste(Parte::Aspecto, ENTERO, sin_nombre),
    ),
    ("orden", Ajuste(Parte::Aspecto, ENTERO, sin_nombre)),
    ("por_obra", Ajuste(Parte::Aspecto, ENTERO, sin_nombre)),
    (
        "copias_abiertas",
        Ajuste(Parte::Aspecto, ENTERO, sin_nombre),
    ),
    ("undine", Ajuste(Parte::Aspecto, ENTERO, sin_nombre)),
    (
        "cine",
        Ajuste(
            Parte::Aspecto,
            Cambia {
                deja: &["salida"],
                suma: &[],
            },
            sin_nombre,
        ),
    ),
    (
        "musica",
        Ajuste(
            Parte::Aspecto,
            Cambia {
                deja: &["sitio", "panel"],
                suma: &["curvas"],
            },
            sin_nombre,
        ),
    ),
    ("bajada_kib", Va(Parte::Ajustes)),
    ("subida_kib", Va(Parte::Ajustes)),
    ("ratio", Va(Parte::Ajustes)),
    ("dias_compartiendo", Va(Parte::Ajustes)),
    ("rastreadores_publicos", Va(Parte::Ajustes)),
    ("puerto", Va(Parte::Ajustes)),
    ("abrir_puerto", Va(Parte::Ajustes)),
    ("mantener_id_alta", Va(Parte::Ajustes)),
    ("ed2k", Va(Parte::Ajustes)),
    ("privada", Va(Parte::Ajustes)),
    ("si_tor_falla_esperar", Va(Parte::Ajustes)),
    ("sin_cifrar_fuera_de_tor", No(DeEsteMac)),
    ("si_la_cortan", Va(Parte::Ajustes)),
    ("kad_en_privado", Va(Parte::Ajustes)),
    ("horario", Va(Parte::Ajustes)),
    ("horas_lentas", Va(Parte::Ajustes)),
    ("lenta_bajada_kib", Va(Parte::Ajustes)),
    ("lenta_subida_kib", Va(Parte::Ajustes)),
    ("bajar", Va(Parte::Ajustes)),
    ("horas_de_bajar", Va(Parte::Ajustes)),
    ("a_la_vez", Va(Parte::Ajustes)),
    ("nunca", Va(Parte::Ajustes)),
    (
        "fuentes_apagadas",
        Ajuste(Parte::Ajustes, ENTERO, || t!("Fuentes apagadas")),
    ),
    ("avisar_de_copiado", Va(Parte::Ajustes)),
    ("letras_sueltas", Va(Parte::Ajustes)),
    ("tapar_titulos", Va(Parte::Ajustes)),
    ("adultos", Va(Parte::Ajustes)),
    ("reparto", Va(Parte::Ajustes)),
    ("compartiendo_a_la_vez", Va(Parte::Ajustes)),
    ("solo_rastreadores", Va(Parte::Ajustes)),
    ("bajar_series", Va(Parte::Ajustes)),
    ("mejorar", Va(Parte::Ajustes)),
    ("vigilar", Va(Parte::Ajustes)),
    ("vigilada", Va(Parte::Ajustes)),
    ("destinos", Va(Parte::Ajustes)),
    ("interfaz", Va(Parte::Ajustes)),
    ("vpn", Va(Parte::Ajustes)),
    ("avisar", Va(Parte::Ajustes)),
    ("sonidos", Va(Parte::Ajustes)),
    ("sonidos_elegidos", Va(Parte::Ajustes)),
    ("volumen_sonidos", Va(Parte::Ajustes)),
    ("voz_undine", Va(Parte::Ajustes)),
    ("volumen_voz", Va(Parte::Ajustes)),
    ("terminar_siempre", Va(Parte::Ajustes)),
    // Si la voz ya se estrenó lo sabe cada Mac.
    ("voz_estrenada", No(DeEsteMac)),
    ("descomprimir", Va(Parte::Ajustes)),
    ("tirar_comprimido", Va(Parte::Ajustes)),
    ("desvelar", Va(Parte::Ajustes)),
    ("recordar_busquedas", Va(Parte::Ajustes)),
    ("caratulas", Va(Parte::Ajustes)),
    ("datos_publicos", Va(Parte::Ajustes)),
    ("internet_de_undine", Va(Parte::Ajustes)),
    ("completar_fichas", Va(Parte::Ajustes)),
    ("fichas_de_casa", Va(Parte::Ajustes)),
    ("fichas_de_lo_mio", Va(Parte::Ajustes)),
    ("costumbres", Va(Parte::Ajustes)),
    ("barra", Va(Parte::Ajustes)),
    ("al_cerrar", Va(Parte::Ajustes)),
    ("al_salir", Va(Parte::Ajustes)),
    ("iniciar_en_la_barra", Va(Parte::Ajustes)),
    ("semana", Va(Parte::Ajustes)),
    ("noche", Va(Parte::Ajustes)),
    ("reglas", Va(Parte::Ajustes)),
    (
        "conexiones_por_torrent",
        Ajuste(Parte::Ajustes, ENTERO, || t!("Conexiones por torrent")),
    ),
    (
        "conexiones_totales",
        Ajuste(Parte::Ajustes, ENTERO, || t!("Conexiones en total")),
    ),
    (
        "i2p",
        Ajuste(Parte::Ajustes, ENTERO, || t!("Torrents por I2P")),
    ),
    (
        "sin_celebrar",
        Ajuste(Parte::Ajustes, ENTERO, || {
            t!("No celebrar los días grandes")
        }),
    ),
    (
        "solo_las_grandes",
        Ajuste(Parte::Ajustes, ENTERO, || {
            t!("Celebrar solo los días más grandes")
        }),
    ),
    (
        "cumple",
        Ajuste(Parte::Ajustes, ENTERO, || t!("Tu cumpleaños")),
    ),
    (
        "traje",
        Ajuste(Parte::Ajustes, ENTERO, || t!("La ropa de Undine")),
    ),
    (
        "habla",
        Ajuste(Parte::Ajustes, ENTERO, || t!("Cuánto habla Undine")),
    ),
    (
        "fiestas_de",
        Ajuste(Parte::Ajustes, ENTERO, || t!("De qué país son las fiestas")),
    ),
    (
        "sin_patrocinios",
        Ajuste(Parte::Ajustes, ENTERO, || t!("Quitar los patrocinios")),
    ),
    (
        "al_dia_sola",
        Ajuste(Parte::Ajustes, ENTERO, || t!("Ponerse al día sola")),
    ),
    // Lo apuntado tampoco viaja con la copia.
    ("que_recuerde", No(DeEsteMac)),
    ("recuerda_en_el_movil", No(DeEsteMac)),
    (
        "leer_por_dentro",
        Ajuste(Parte::Ajustes, ENTERO, || {
            t!("Buscar dentro de tus archivos")
        }),
    ),
    (
        "paginas_en_undaload",
        Ajuste(Parte::Ajustes, ENTERO, || {
            t!("Abrir las páginas en Undaload")
        }),
    ),
    (
        "en_spotlight",
        Ajuste(Parte::Ajustes, SoloApaga, || {
            t!("Tu Biblioteca en Spotlight")
        }),
    ),
    (
        "atajos",
        Ajuste(Parte::Ajustes, ENTERO, || t!("Tus atajos de teclado")),
    ),
    (
        "atajo_global",
        Ajuste(Parte::Ajustes, ENTERO, || {
            t!("El atajo para llamar a Undaload desde cualquier app")
        }),
    ),
    (
        "biblioteca",
        Ajuste(
            Parte::Ajustes,
            Cambia {
                // Las carpetas de este Mac, y lo que ya se le ofreció en él.
                deja: &["no_ofrecer", "otras_ofrecidas", "solo_aqui"],
                suma: &["hechas_no"],
            },
            || t!("Cómo se ve y se ordena la Biblioteca"),
        ),
    ),
    (
        "lista_descargas",
        Ajuste(Parte::Ajustes, ENTERO, || {
            t!("Cómo se ve y se ordena la lista de Descargas")
        }),
    ),
    ("series", Va(Parte::Series)),
    ("personas", Va(Parte::Series)),
    ("canales", Va(Parte::Series)),
    ("canales_por_terminar", Va(Parte::Series)),
    ("webs", Va(Parte::Series)),
    ("por_olvidar", No(DeEsteMac)),
    ("sin_pistas_de_webs", No(DeEsteMac)),
    ("libres_caidas", No(DeEsteMac)),
    ("encuentro_visto", No(DeEsteMac)),
    ("indexadores", Va(Parte::Series)),
    (
        "lo_nuevo",
        Ajuste(Parte::Series, Suma, || {
            t!("Qué se hace con lo nuevo de cada serie")
        }),
    ),
    ("recientes", Va(Parte::Busquedas)),
    // Es el número de una colección: va con ella.
    ("quiero_ver", Va(Parte::Biblioteca)),
    (
        "por_ver",
        Ajuste(Parte::Biblioteca, Suma, || {
            t!("Lo que quieres ver y aún no tienes")
        }),
    ),
    (
        "tiempo_jugado",
        Ajuste(Parte::Biblioteca, Mayor, || {
            t!("El tiempo que llevas jugado")
        }),
    ),
    ("carpeta", No(DeEsteMac)),
    ("proxy", No(DeEsteMac)),
    ("respaldo", No(DeEsteMac)),
    ("en_el_router", No(DeEsteMac)),
    ("reglas_del_router", No(DeEsteMac)),
    ("dicho_del_router", No(DeEsteMac)),
    ("entra_en_el_router", No(DeEsteMac)),
    ("con_candado", No(DeEsteMac)),
    ("adultos_fuera", No(DeEsteMac)),
    ("encargarse", No(DeEsteMac)),
    ("apps_de_undine", No(DeEsteMac)),
    // Encenderlo es aceptar las condiciones de otros: no lo hace un archivo.
    ("firecrawl", No(DeEsteMac)),
    ("firecrawl_ofrecido", No(DeEsteMac)),
    // En los dos Mac se harían dos veces.
    ("citas", No(DeEsteMac)),
    // Lo que se le escribió mientras llegaba su modelo: se contesta en el Mac donde se preguntó.
    ("por_contestar", No(DeEsteMac)),
    ("instalar_asistente", No(DeEsteMac)),
    ("asistente_propio", No(DeEsteMac)),
    ("calidad_asistente", No(DeEsteMac)),
    ("contexto_asistente", No(DeEsteMac)),
    ("razona_asistente", No(DeEsteMac)),
    ("resume_asistente", No(DeEsteMac)),
    ("motor_asistente_elegido", No(DeEsteMac)),
    ("motor_por_la_app", No(DeEsteMac)),
    ("direccion_asistente", No(DeEsteMac)),
    ("modelo_asistente", No(DeEsteMac)),
    ("desfases", No(DeEsteMac)),
    ("ultima_tele", No(DeEsteMac)),
    ("teles_con_textos_pintados", No(DeEsteMac)),
    ("red_local_explicada", No(DeEsteMac)),
    ("descargas_por_estrenar", No(DeEsteMac)),
    ("descargas_sin_permiso", No(DeEsteMac)),
    ("red_por_estrenar", No(DeEsteMac)),
    ("barra_explicada", No(DeEsteMac)),
    ("mirado_el_sitio", No(DeEsteMac)),
    ("seccion", No(DeEsteMac)),
    ("lateral", No(DeEsteMac)),
    ("lateral_cerrado", No(DeEsteMac)),
    ("detalle", No(DeEsteMac)),
    ("pausadas_juntas", No(Archivos)),
    ("proyectos", No(Archivos)),
    ("titulos", No(Archivos)),
    ("tarjetas", No(Archivos)),
    ("modelos", No(Archivos)),
    ("apartado_de_civitai", No(DeEsteMac)),
    ("carpeta_modelos", No(DeEsteMac)),
    ("por_instalar", No(Instalado)),
    ("partidas", No(Instalado)),
    ("de_windows", No(Instalado)),
    ("compras", No(Claves)),
    ("bloqueo", No(Claves)),
    ("cuentas", No(Claves)),
    ("cuentas_web", No(Claves)),
    ("accesos", No(Claves)),
    ("claves_por_borrar", No(Claves)),
    ("claves", No(Claves)),
    ("claves_con_touch", No(Claves)),
    // Son programas que se ponen en marcha: los de un archivo de fuera, no.
    ("servidores_mcp", No(Claves)),
    // A quién se le deja en este Mac no vale para otro.
    ("puerta", No(DeEsteMac)),
    ("puerta_de", No(DeEsteMac)),
    ("servidores_por_olvidar", No(DeEsteMac)),
    // Se aprenden solos.
    ("por_web", No(SeRehace)),
    ("arreglos", No(SeRehace)),
    // Lo de otra versión no se sabe qué es.
    ("otras", No(DeEsteMac)),
];

/// Los del aspecto se dicen todos juntos.
fn sin_nombre() -> &'static str {
    ""
}

fn en_json(p: &Preferencias) -> Map<String, Value> {
    match serde_json::to_value(p) {
        Ok(Value::Object(campos)) => campos,
        _ => Map::new(),
    }
}

fn tal_cual() -> impl Iterator<Item = (&'static str, Parte, Junta, fn() -> &'static str)> {
    AJUSTES.iter().filter_map(|(campo, viaja)| match viaja {
        Ajuste(parte, junta, dicho) => Some((*campo, *parte, *junta, *dicho)),
        _ => None,
    })
}

/// Los ajustes que van tal cual.
pub(super) fn sacar(p: &Preferencias) -> Map<String, Value> {
    let mut campos = en_json(p);
    tal_cual()
        .filter_map(|(campo, ..)| Some((campo.to_owned(), campos.remove(campo)?)))
        .collect()
}

/// Pone en `p` los de la copia que vayan con lo marcado. Uno que no se entienda se queda como estaba.
pub(super) fn poner(
    p: &mut Preferencias,
    suyos: &Map<String, Value>,
    lleva: impl Fn(Parte) -> bool,
) {
    let antes = en_json(p);
    let juntos: Vec<(&str, Value)> = tal_cual()
        .filter(|(_, parte, ..)| lleva(*parte))
        .filter_map(|(campo, _, junta, _)| {
            let aqui = antes.get(campo).cloned().unwrap_or(Value::Null);
            Some((campo, juntar(junta, aqui, suyos.get(campo)?.clone())))
        })
        .collect();
    let con = |cuales: &[(&str, Value)]| {
        let mut campos = antes.clone();
        campos.extend(cuales.iter().map(|(c, v)| ((*c).to_owned(), v.clone())));
        serde_json::from_value::<Preferencias>(Value::Object(campos))
    };
    // Todos de una vez. Solo si alguno no se entiende hay que saber cuál es.
    let nuevas = con(&juntos).or_else(|_| {
        let buenos: Vec<(&str, Value)> = juntos
            .into_iter()
            .filter(|uno| {
                con(std::slice::from_ref(uno))
                    .inspect_err(|e| undaload_sistema::diario::anotar("copia", e))
                    .is_ok()
            })
            .collect();
        con(&buenos)
    });
    if let Ok(nuevas) = nuevas {
        *p = nuevas;
    }
    p.musica.arreglar();
    p.cine.arreglar();
    p.por_ver.truncate(crate::por_ver::MAX);
}

/// ¿Trae alguno de una parte que no lleva otra cosa?
pub(super) fn trae(suyos: &Map<String, Value>, de: Parte) -> bool {
    tal_cual().any(|(campo, parte, ..)| {
        let lleno = |v: &Value| match v {
            Value::Object(m) => !m.is_empty(),
            Value::Array(l) => !l.is_empty(),
            _ => false,
        };
        parte == de && suyos.get(campo).is_some_and(lleno)
    })
}

/// Los que cambian de una vez a otra y cómo se llama cada uno.
pub(super) fn cambian(
    antes: &Preferencias,
    ahora: &Preferencias,
) -> Vec<(Parte, &'static str, Value, Value)> {
    let (mut antes, mut ahora) = (en_json(antes), en_json(ahora));
    tal_cual()
        .filter_map(|(campo, parte, _, dicho)| {
            let (de, a) = (antes.remove(campo)?, ahora.remove(campo)?);
            (de != a).then(|| (parte, dicho(), de, a))
        })
        .collect()
}

fn juntar(junta: Junta, aqui: Value, suyo: Value) -> Value {
    match (junta, aqui, suyo) {
        (Cambia { deja, suma }, Value::Object(mut aqui), Value::Object(mut suyo)) => {
            for campo in deja {
                match aqui.remove(*campo) {
                    Some(v) => suyo.insert((*campo).to_owned(), v),
                    None => suyo.remove(*campo),
                };
            }
            for campo in suma {
                if let (Some(a), Some(s)) = (aqui.remove(*campo), suyo.remove(*campo)) {
                    suyo.insert((*campo).to_owned(), juntar(Suma, a, s));
                }
            }
            // Una copia de antes no trae lo que entonces no había: se queda lo de aquí.
            for (campo, v) in aqui {
                suyo.entry(campo).or_insert(v);
            }
            Value::Object(suyo)
        }
        (Cambia { .. }, _, suyo) => suyo,
        (Suma, Value::Object(mut aqui), Value::Object(suyo)) => {
            for (que, v) in suyo {
                aqui.entry(que).or_insert(v);
            }
            Value::Object(aqui)
        }
        (Suma, Value::Array(mut aqui), Value::Array(suyo)) => {
            for v in suyo {
                if !aqui.contains(&v) {
                    aqui.push(v);
                }
            }
            Value::Array(aqui)
        }
        (Mayor, Value::Object(mut aqui), Value::Object(suyo)) => {
            let tiempo = |v: &Value| v["segundos"].as_u64().unwrap_or_default();
            for (que, v) in suyo {
                if aqui.get(&que).is_none_or(|hay| tiempo(hay) < tiempo(&v)) {
                    aqui.insert(que, v);
                }
            }
            Value::Object(aqui)
        }
        (SoloApaga, Value::Bool(aqui), Value::Bool(suyo)) => Value::Bool(aqui && suyo),
        // De otra clase que la de aquí: no se toca.
        (_, aqui, _) => aqui,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use super::*;

    fn igual(que: &str, hay: &BTreeSet<String>, tabla: &[(&str, Viaja)]) {
        let apuntados: BTreeSet<String> = tabla.iter().map(|(n, _)| (*n).to_owned()).collect();
        assert_eq!(apuntados.len(), tabla.len(), "{que}: hay uno dos veces");
        let sin_decidir: Vec<_> = hay.difference(&apuntados).collect();
        assert!(
            sin_decidir.is_empty(),
            "{que}: la copia para otro Mac no sabe qué hacer con {sin_decidir:?}. Llévalo, o di aquí por qué no"
        );
        let de_mas: Vec<_> = apuntados.difference(hay).collect();
        assert!(de_mas.is_empty(), "{que}: {de_mas:?} ya no existe");
    }

    #[test]
    fn de_cada_tabla_se_ha_decidido_si_va() {
        let base = std::env::temp_dir().join(format!("undaload-que-va-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&base);
        let store = undaload_engines::store::Store::abrir(&base).expect("base");
        igual("Tablas", &store.tablas().expect("tablas"), TABLAS);
        drop(store);
        let _ = std::fs::remove_file(&base);
    }

    #[test]
    fn de_cada_ajuste_se_ha_decidido_si_va() {
        let mut campos: BTreeSet<String> =
            en_json(&Preferencias::default()).keys().cloned().collect();
        campos.insert("otras".to_owned());
        igual("Ajustes", &campos, AJUSTES);
        // Lo que va aparte tiene que estar de verdad en la copia, y lo del aspecto no se nombra.
        for (campo, parte, _, dicho) in tal_cual() {
            assert_eq!(dicho().is_empty(), parte == Parte::Aspecto, "{campo}");
        }
    }

    fn fuentes(carpeta: &Path, hay: &mut Vec<String>) {
        for e in std::fs::read_dir(carpeta).expect("fuentes").flatten() {
            let (ruta, nombre) = (e.path(), e.file_name().to_string_lossy().into_owned());
            if ruta.is_dir() {
                if !["pruebas", "tests", "recorridos", "medida"].contains(&nombre.as_str()) {
                    fuentes(&ruta, hay);
                }
            } else if nombre.ends_with(".rs")
                && !["pruebas.rs", "tests.rs", "recorridos.rs"].contains(&nombre.as_str())
            {
                let texto = std::fs::read_to_string(&ruta).expect("fuente");
                // Lo de detrás son sus pruebas.
                let suyo = texto.split("\nmod tests {").next().unwrap_or_default();
                hay.push(suyo.to_owned());
            }
        }
    }

    /// Lo que se escribe junto a los ajustes se nombra siempre de una de estas maneras.
    #[test]
    fn de_cada_archivo_de_datos_se_ha_decidido_si_va() {
        let mut textos = Vec::new();
        fuentes(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut textos,
        );
        let todas: BTreeMap<&str, Vec<&str>> = textos
            .iter()
            .flat_map(|t| t.split("const ").skip(1))
            .filter_map(|c| {
                let (nombre, resto) = c.split_once(": &str = \"")?;
                Some((nombre, resto.split_once('"')?.0))
            })
            .fold(BTreeMap::new(), |mut hay, (n, v)| {
                hay.entry(n).or_default().push(v);
                hay
            });
        let mut hay = BTreeSet::new();
        for texto in &textos {
            for antes in [
                "junto_a_ajustes(",
                "datos.join(",
                "trabajo.with_file_name(",
                "trabajo()?.with_file_name(",
                "a.with_file_name(",
                "seguidos.map(|r| r.with_file_name(",
            ] {
                for trozo in texto.split(antes).skip(1) {
                    let dentro = trozo.trim_start().trim_start_matches('&');
                    if let Some(literal) = dentro.strip_prefix('"') {
                        hay.extend(literal.split('"').next().map(str::to_owned));
                        continue;
                    }
                    let nombre: String = dentro
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | ':'))
                        .collect();
                    let suyo = nombre.rsplit("::").next().unwrap_or_default();
                    if !suyo.chars().all(|c| c.is_uppercase() || c == '_') || suyo.is_empty() {
                        continue;
                    }
                    // La de su propio archivo; si viene de otro, la que se llame así y sea un nombre de archivo.
                    let propia = format!("const {suyo}: &str = \"");
                    let valor = match texto.split_once(&propia) {
                        Some((_, v)) if !nombre.contains("::") => v.split('"').next(),
                        _ => todas
                            .get(suyo)
                            .into_iter()
                            .flatten()
                            .copied()
                            .find(|v| ARCHIVOS.iter().any(|(a, _)| a == v)),
                    };
                    hay.extend(valor.map(str::to_owned));
                }
            }
        }
        // Un dato que se une a otro texto, como en «título · autor», no es un archivo.
        hay.retain(|n| !n.contains(' '));
        igual("Archivos", &hay, ARCHIVOS);
    }

    #[test]
    fn juntar_ajustes_no_quita_nada_de_lo_puesto_a_mano() {
        use serde_json::json;
        let cambia = Cambia {
            deja: &["salida"],
            suma: &["curvas"],
        };
        let aqui = json!({ "salida": "aquí", "salto": 5, "curvas": { "a": 1 }, "nuevo": true });
        let alli = json!({ "salida": "allí", "salto": 10, "curvas": { "a": 2, "b": 3 } });
        assert_eq!(
            juntar(cambia, aqui, alli),
            json!({ "salida": "aquí", "salto": 10, "curvas": { "a": 1, "b": 3 }, "nuevo": true })
        );
        assert_eq!(
            juntar(Suma, json!(["a"]), json!(["a", "b"])),
            json!(["a", "b"])
        );
        let jugado = |s: u64| json!({ "x": { "segundos": s } });
        assert_eq!(juntar(Mayor, jugado(5), jugado(3)), jugado(5));
        assert_eq!(juntar(Mayor, jugado(3), jugado(5)), jugado(5));
        assert_eq!(juntar(SoloApaga, json!(false), json!(true)), json!(false));
        assert_eq!(juntar(SoloApaga, json!(true), json!(false)), json!(false));
        assert_eq!(juntar(Suma, json!({}), json!("raro")), json!({}));
        // Uno que no se entiende no arrastra a los demás.
        let mut p = Preferencias::default();
        let suyos = json!({ "por_ver": ["Dune"], "lectura": 7, "undine": !p.undine });
        let antes = p.clone();
        poner(&mut p, suyos.as_object().expect("campos"), |_| true);
        assert_eq!((p.por_ver.len(), p.undine), (1, !antes.undine));
        assert_eq!(p.lectura, antes.lectura);
    }
}
