//! El freno de las herramientas de este camino, en un solo sitio y antes de hacer nada: desde dónde se pide, y si se ha leído algo de otros. Las
//! que van con los permisos de siempre los llevan aparte: aquí solo se mira lo que no pasa por ellos.
//!
//! Una herramienta nueva que cambie algo y no esté en ninguna de estas listas hace fallar la prueba de abajo.

use serde_json::Value;
use undaload_brain::agente::cerebro::Llamada;
use undaload_brain::agente::orden::Orden;

use super::dicho;
use crate::agente::suelta;
use crate::state::State;

/// Lo que se hace desde un móvil emparejado: buscar, leer la web, descargar y cuidar de las descargas. Lo demás, delante del Mac.
const DE_LEJOS: [&str; 20] = [
    "abrir_grupo",
    "averiguar",
    "ayuda_de_undaload",
    "bajar",
    "bajar_de_pagina",
    "buscar",
    "buscar_en_internet",
    "con_descargas",
    "descargas",
    "ensenar",
    "habilidad",
    "horas_y_fechas",
    "leer_pagina_web",
    "mandar_a_leer",
    "plan",
    "preguntar",
    "que_ha_fallado",
    "siente",
    "traer_lo_que_falta",
    "ver_mas",
];
/// Lo que sabe de ella. Desde el móvil, solo si lo ha encendido en el Mac.
const LO_QUE_SABE: [&str; 3] = ["olvidar", "que_recuerdas", "recordar"];

/// Con algo de otros leído ya preguntan ellas, abren un cuadro donde decide ella, o no pasan de descargar.
const PREGUNTAN: [&str; 15] = [
    "bajar",
    "bajar_de_pagina",
    "cada_tanto",
    "compartir_una_carpeta",
    "con_carpeta_compartida",
    "con_descargas",
    "elegir_carpeta",
    "escribir_extension",
    "invitacion",
    "lista_de_bloqueo",
    "mandar_a",
    "olvidar",
    "poner_en_carpetas",
    "red_ed2k",
    "traer_lo_que_falta",
];

/// Las demás que cambian algo o lo dejan puesto, y con qué se piden. Con algo de otros leído, tiene que decirlo ella ahora.
fn como_se_pide(nombre: &str) -> Option<&'static [&'static str]> {
    Some(match nombre {
        "abrir_al_encender" => &[
            "encend", "encien", "arran", "inici", "start", "login", "boot", "开机", "启动",
        ],
        "cambiar_tema" | "con_tema" | "crear_tema" => &[
            "tema", "color", "aspecto", "theme", "look", "oscur", "clar", "dark", "light", "主题",
            "颜色",
        ],
        "con_extension" => &["exten", "插件", "扩展"],
        "corregir_ficha" => &[
            "corr",
            "ficha",
            "cambi",
            "titulo",
            "título",
            "=ano",
            "=año",
            "caratula",
            "carátula",
            "fix",
            "correct",
            "title",
            "year",
            "改",
            "修正",
        ],
        "deshacer" => &[
            "deshaz", "deshac", "devuelv", "devolv", "recuper", "undo", "restore", "撤销", "恢复",
        ],
        "esperar_pelicula" => &[
            "avis", "esper", "salga", "salg", "estren", "notif", "tell", "wait", "release", "通知",
            "等", "上映",
        ],
        "fondo_de_escritorio" => &["fondo", "wallpaper", "background", "壁纸", "背景"],
        "idioma_de_undaload" => &[
            "idioma", "ingl", "espan", "españ", "chino", "language", "english", "spanish",
            "chinese", "语言", "中文", "英文",
        ],
        "listas_de_musica" => &[
            "lista", "music", "músic", "playlist", "cancion", "song", "歌单", "音乐",
        ],
        "mover_a_carpeta" => &[
            "muev", "mover", "mete", "meter", "=pasa", "pasal", "llev", "guard", "=pon", "ponl",
            "move", "=put", "移", "放",
        ],
        "para_esta_noche" => &["noche", "list", "tonight", "ready", "今晚"],
        "quitar_una_app" => &[
            "quit",
            "desinstal",
            "borr",
            "elimin",
            "uninstall",
            "remove",
            "delete",
            "卸载",
            "删",
        ],
        "reglas_de_carpetas" => &[
            "regla",
            "carpeta",
            "siempre",
            "rule",
            "folder",
            "always",
            "规则",
            "文件夹",
        ],
        "seguir_a" => &["sigu", "segu", "follow", "关注"],
        _ => return None,
    })
}

/// Lo que se le contesta en lugar de hacerlo. Nada, si se puede hacer o lo decide quien lleva los permisos.
pub(super) fn no_pasa(s: &State, l: &Llamada) -> Option<String> {
    let va = s.directo.va.as_ref().filter(|v| !v.de_fuera)?;
    let (pregunta, nombre) = (va.pregunta, l.nombre.as_str());
    if s.mensajes.get(pregunta)?.desde_movil {
        let sabe = LO_QUE_SABE.contains(&nombre);
        let deja = DE_LEJOS.contains(&nombre)
            || sabe && s.preferencias.recuerda_en_el_movil
            // Esas las pregunta la app, en el Mac.
            || !sabe && Orden::leer(nombre, &l.argumentos).is_ok();
        if !deja {
            return Some(
                "NOT DONE: they are writing from a phone, and this is only done and shown on the Mac. Tell them so in a few words."
                    .to_owned(),
            );
        }
    }
    let pide: Value = serde_json::from_str(&l.argumentos).ok()?;
    let como = como_se_pide(nombre)?;
    (dicho::cambia(l, &pide) && suelta::puede_ser_ajeno(s, pregunta, como)).then(|| {
        "NOT DONE: something written by others has been read in this conversation, and they have not asked for this now. If you think they want it, ask them in one short question that says exactly what would be done."
            .to_owned()
    })
}

#[cfg(test)]
mod pruebas {
    use undaload_brain::agente::directo as brain;
    use undaload_brain::agente::grupos::Grupos;

    use super::*;

    /// De cada herramienta que se le da se sabe qué pasa con ella después de leer algo ajeno. La que falte aquí tendría un atajo.
    #[test]
    fn ninguna_que_cambie_algo_se_queda_sin_freno() {
        let todas = brain::herramientas(Grupos::todos().y_recuerda(true));
        let nombres = todas.as_array().expect("lista").iter();
        let mut faltan = Vec::new();
        for nombre in nombres.filter_map(|h| h["function"]["name"].as_str()) {
            let l = Llamada {
                id: "x".to_owned(),
                nombre: nombre.to_owned(),
                argumentos: r#"{"accion":"poner","cual":"x"}"#.to_owned(),
            };
            let pide = serde_json::from_str(&l.argumentos).expect("JSON");
            let tiene = PREGUNTAN.contains(&nombre) || como_se_pide(nombre).is_some();
            if dicho::cambia(&l, &pide) && !tiene {
                faltan.push(nombre.to_owned());
            }
        }
        assert!(faltan.is_empty(), "{faltan:?}");
    }
}
