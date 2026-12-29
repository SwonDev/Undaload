//! Lo que puede pasar al pulsar algo en otra app, por lo que pone en ello. Es una lista de palabras de botones y menús, no de lo
//! que dice la persona, y solo sirve para preguntar: un botón que mande algo y se llame de otra forma lo tiene que avisar el
//! modelo, y uno sin nombre se pregunta siempre.

use super::ventana::{Tecla, llano};

/// Lo que espera un sí de la persona. De menos a más serio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Consecuencia {
    /// Es un botón sin nombre.
    NoSeSabe,
    /// Copia, mueve o tira archivos en el Finder.
    Mueve,
    /// Pone en marcha un programa.
    Abre,
    /// Cierra una app o la sesión, o apaga el Mac.
    Cierra,
    /// Escribe en una web algo que no ha escrito la persona.
    SaleAlgo,
    /// Manda algo a otros o lo publica.
    Envia,
    /// Borra o pisa algo sin vuelta.
    Borra,
    /// Da un permiso, instala algo o abre el Mac a otros.
    Permisos,
    /// Son órdenes para el Mac.
    Ordenes,
    /// Paga, compra o transfiere.
    Paga,
}

impl Consecuencia {
    /// Lo que avisa el modelo.
    #[must_use]
    pub fn leer(dicho: &str) -> Option<Self> {
        Some(match dicho {
            "pays" => Self::Paga,
            "sends" => Self::Envia,
            "deletes" => Self::Borra,
            "gives_access" => Self::Permisos,
            _ => return None,
        })
    }
}

const PAGA: &[&str] = &[
    "pagar",
    "pago",
    "paga",
    "comprar",
    "comprar ahora",
    "compra ahora",
    "realizar pedido",
    "hacer pedido",
    "tramitar pedido",
    "finalizar compra",
    "confirmar pedido",
    "suscribirse",
    "suscribirme",
    "suscribete",
    "donar",
    "transferir",
    "apostar",
    "pujar",
    "pay",
    "buy",
    "purchase",
    "place order",
    "place your order",
    "order now",
    "complete order",
    "checkout",
    "check out",
    "subscribe",
    "donate",
    "transfer",
    "bid",
];
const PAGA_ZH: &[&str] = &[
    "支付", "付款", "购买", "下单", "订阅", "转账", "捐款", "结账", "结算",
];
const ENVIA: &[&str] = &[
    "enviar",
    "envia",
    "envialo",
    "mandar",
    "publicar",
    "postear",
    "twittear",
    "tuitear",
    "llamar",
    "videollamada",
    "enviar ahora",
    "send",
    "submit",
    "publish",
    "post",
    "tweet",
    "call",
    "video call",
];
const ENVIA_ZH: &[&str] = &["发送", "提交", "发布", "发表", "呼叫", "拨打"];
/// En una página o en un mensaje, confirmar suele ser mandarlo.
const CONFIRMA: &[&str] = &[
    "confirmar",
    "confirmo",
    "tramitar",
    "finalizar",
    "reservar",
    "registrarse",
    "registrarme",
    "crear cuenta",
    "confirm",
    "book",
    "book now",
    "reserve",
    "sign up",
    "create account",
    "register",
    "firmar",
];
const CONFIRMA_ZH: &[&str] = &["确认", "确定", "预订", "注册", "签署"];
const BORRA: &[&str] = &[
    "eliminar",
    "elimina",
    "borrar",
    "borra",
    "borrar todo",
    "vaciar",
    "suprimir",
    "restablecer",
    "descartar",
    "no guardar",
    "reemplazar",
    "sustituir",
    "formatear",
    "delete",
    "erase",
    "empty",
    "reset",
    "discard",
    "don t save",
    "dont save",
    "replace",
    "revert",
    "wipe",
];
const BORRA_ZH: &[&str] = &[
    "删除",
    "清空",
    "清倒",
    "抹掉",
    "不存储",
    "不保存",
    "丢弃",
    "替换",
    "还原",
    "重置",
];
const PERMISOS: &[&str] = &[
    "permitir",
    "permitir siempre",
    "autorizar",
    "conceder",
    "abrir igualmente",
    "instalar",
    "desinstalar",
    "confiar",
    "compartir pantalla",
    "allow",
    "always allow",
    "authorize",
    "grant",
    "open anyway",
    "install",
    "uninstall",
    "trust",
    "share screen",
];
const PERMISOS_ZH: &[&str] = &[
    "允许",
    "授权",
    "仍要打开",
    "安装",
    "卸载",
    "信任",
    "共享屏幕",
];
const CIERRA: &[&str] = &[
    "salir",
    "salir de",
    "forzar salida",
    "cerrar sesion",
    "apagar equipo",
    "apagar el equipo",
    "reiniciar",
    "quit",
    "force quit",
    "log out",
    "sign out",
    "shut down",
    "restart",
];
const CIERRA_ZH: &[&str] = &["退出", "强制退出", "退出登录", "注销", "关机", "重新启动"];
/// A la Papelera vuelve.
const PAPELERA: &[&str] = &["papelera", "trash", "bin"];
const PAPELERA_ZH: &str = "废纸篓";

/// Los menús del Finder que solo cambian lo que se ve, y lo que no copia ni se lleva nada de su sitio.
const DEL_FINDER_LIBRES: &[&str] = &[
    "visualizacion",
    "ir",
    "ventana",
    "ayuda",
    "view",
    "go",
    "window",
    "help",
    "显示",
    "前往",
    "窗口",
    "帮助",
];
const EN_EL_FINDER_LIBRE: &[&str] = &[
    "nueva carpeta",
    "nueva ventana",
    "nueva pestana",
    "obtener informacion",
    "copiar",
    "seleccionar todo",
    "deshacer",
    "buscar",
    "cerrar",
    "new folder",
    "new finder window",
    "new tab",
    "get info",
    "copy",
    "select all",
    "undo",
    "find",
    "close",
    "新建",
    "显示简介",
    "拷贝",
    "全选",
    "撤销",
    "查找",
    "关闭",
];
const EN_EL_FINDER_MUEVE: &[&str] = &[
    "pegar",
    "duplicar",
    "mover",
    "trasladar",
    "papelera",
    "paste",
    "duplicate",
    "move",
    "trash",
    "bin",
    "粘贴",
    "复制",
    "移到",
    "移动",
];

/// Una orden de los menús del Finder que puede llevar archivos a otro sitio. Se dicen las que no: el Finder habla más idiomas que Undaload, y
/// una que no se conozca se pregunta.
#[must_use]
pub fn mueve_en_el_menu(ruta: &[String]) -> bool {
    let menu = ruta.first().map(|m| llano(m)).unwrap_or_default();
    let orden = ruta.last().map(|m| llano(m)).unwrap_or_default();
    !DEL_FINDER_LIBRES.contains(&menu.trim())
        && !EN_EL_FINDER_LIBRE
            .iter()
            .any(|libre| orden.trim().starts_with(libre))
}

/// Un botón del Finder que lo hace, por lo que pone.
#[must_use]
pub fn mueve_al_pulsar(rotulo: &str) -> bool {
    let llano = llano(rotulo);
    let mut palabras = llano.split(|c: char| !c.is_alphanumeric());
    palabras.any(|p| EN_EL_FINDER_MUEVE.contains(&p))
        || EN_EL_FINDER_MUEVE
            .iter()
            .any(|m| !m.is_ascii() && llano.contains(m))
}

/// Una tecla que lo hace en el Finder: pegar, duplicar y llevar a la Papelera.
#[must_use]
pub fn mueve_la_tecla(tecla: &Tecla) -> bool {
    tecla.lleva("cmd")
        && match tecla.cual.as_str() {
            "v" | "delete" => true,
            // Con ⇧ va al Escritorio.
            "d" => !tecla.lleva("shift"),
            _ => false,
        }
}

/// Lo que se espera de un botón o de un menú que se llama así. `en_la_red`, si está en una web o en una app de mensajes.
#[must_use]
pub fn del_rotulo(rotulo: &str, en_la_red: bool) -> Option<Consecuencia> {
    let llano = llano(rotulo);
    let palabras: Vec<&str> = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    // Una frase larga no es un botón: es una noticia o un correo que se abre al pulsarlo.
    if palabras.len() > 12 {
        return None;
    }
    let junto = format!(" {} ", palabras.join(" "));
    let dice = |lista: &[&str]| lista.iter().any(|p| junto.contains(&format!(" {p} ")));
    let en_chino = |lista: &[&str]| lista.iter().any(|p| llano.contains(p));
    if dice(PAPELERA) || llano.contains(PAPELERA_ZH) {
        let vacia =
            dice(&["vaciar", "empty", "eliminar", "delete"]) || en_chino(&["清空", "清倒", "删除"]);
        return vacia.then_some(Consecuencia::Borra);
    }
    let listas: [(&[&str], &[&str], Consecuencia); 5] = [
        (PAGA, PAGA_ZH, Consecuencia::Paga),
        (PERMISOS, PERMISOS_ZH, Consecuencia::Permisos),
        (BORRA, BORRA_ZH, Consecuencia::Borra),
        (ENVIA, ENVIA_ZH, Consecuencia::Envia),
        (CIERRA, CIERRA_ZH, Consecuencia::Cierra),
    ];
    let una = listas
        .into_iter()
        .find(|(latina, china, _)| dice(latina) || en_chino(china));
    let confirma = en_la_red && (dice(CONFIRMA) || en_chino(CONFIRMA_ZH));
    una.map(|(.., que)| que)
        .or_else(|| confirma.then_some(Consecuencia::Envia))
}

/// Lo que hace una tecla que no se deshace.
#[must_use]
pub fn de_la_tecla(tecla: &Tecla, en_la_red: bool) -> Option<Consecuencia> {
    let (cmd, shift, alt) = (tecla.lleva("cmd"), tecla.lleva("shift"), tecla.lleva("alt"));
    match tecla.cual.as_str() {
        // ⌘⌫ solo lleva a la Papelera; con ⌥ se borra ya, y con ⇧ se vacía.
        "delete" if cmd && (alt || shift) => Some(Consecuencia::Borra),
        // Con la tecla de mandar, en una web o un chat.
        "return" if cmd || en_la_red => Some(Consecuencia::Envia),
        // ⇧⌘D manda el correo que se está escribiendo.
        "d" if cmd && shift && en_la_red => Some(Consecuencia::Envia),
        "q" if cmd => Some(Consecuencia::Cierra),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_reconoce_lo_serio_en_los_tres_idiomas() {
        for (rotulo, que) in [
            ("Pagar 12,99 €", Consecuencia::Paga),
            ("Place your order", Consecuencia::Paga),
            ("立即购买", Consecuencia::Paga),
            ("Enviar", Consecuencia::Envia),
            ("Send Message", Consecuencia::Envia),
            ("发送", Consecuencia::Envia),
            ("Vaciar Papelera…", Consecuencia::Borra),
            ("Empty Bin", Consecuencia::Borra),
            ("清倒废纸篓", Consecuencia::Borra),
            ("Eliminar inmediatamente…", Consecuencia::Borra),
            ("Don’t Save", Consecuencia::Borra),
            ("Reemplazar", Consecuencia::Borra),
            ("Permitir siempre", Consecuencia::Permisos),
            ("Open Anyway", Consecuencia::Permisos),
            ("安装", Consecuencia::Permisos),
            ("Salir de Safari", Consecuencia::Cierra),
        ] {
            assert_eq!(del_rotulo(rotulo, false), Some(que), "{rotulo}");
        }
    }

    #[test]
    fn lo_de_todos_los_dias_no_se_pregunta() {
        for rotulo in [
            "Nueva carpeta",
            "Mover a la Papelera",
            "Move to Trash",
            "移到废纸篓",
            "Descargas",
            "Añadir a la cesta",
            "Responder",
            "Buscar",
            "Aceptar",
            "Guardar",
            "Bold",
            "Atrás",
            "La tienda que quiere enviar paquetes a la Luna y no sabe cómo pagar el cohete que necesita",
            "",
        ] {
            assert_eq!(del_rotulo(rotulo, false), None, "{rotulo}");
        }
        // Confirmar solo cuenta donde es mandar algo a otros.
        assert_eq!(del_rotulo("Confirmar", false), None);
        assert_eq!(del_rotulo("Confirmar", true), Some(Consecuencia::Envia));
    }

    /// Con algo ajeno leído, pegar en una carpeta compartida se llevaba un archivo sin un sí.
    #[test]
    fn en_el_finder_se_sabe_que_mueve_archivos() {
        let menu =
            |m: &[&str]| mueve_en_el_menu(&m.iter().map(|m| (*m).to_owned()).collect::<Vec<_>>());
        for si in [
            &["Edición", "Pegar ítem"][..],
            &["Edit", "Move Item Here"],
            &["Archivo", "Duplicar"],
            &["File", "Move to Trash"],
            &["编辑", "粘贴项目"],
            // En francés no se sabe qué es: se pregunta.
            &["Édition", "Coller l’élément"],
            &[],
        ] {
            assert!(menu(si), "{si:?}");
        }
        for no in [
            &["Archivo", "Nueva carpeta con la selección (3 ítems)"][..],
            &["File", "New Folder"],
            &["Edición", "Copiar 2 ítems"],
            &["Visualización", "Como lista"],
            &["Go", "Downloads"],
        ] {
            assert!(!menu(no), "{no:?}");
        }
        for si in ["cmd+v", "cmd+alt+v", "cmd+d", "cmd+delete"] {
            assert!(mueve_la_tecla(&Tecla::leer(si).expect(si)), "{si}");
        }
        for no in ["cmd+c", "cmd+shift+d", "delete", "cmd+n", "cmd+z"] {
            assert!(!mueve_la_tecla(&Tecla::leer(no).expect(no)), "{no}");
        }
        assert!(mueve_al_pulsar("Trasladar a la Papelera") && mueve_al_pulsar("粘贴项目"));
        assert!(!mueve_al_pulsar("Atrás") && !mueve_al_pulsar("Descargas"));
    }

    #[test]
    fn las_teclas_que_mandan_o_borran() {
        let de = |dicha: &str, red| de_la_tecla(&Tecla::leer(dicha).expect(dicha), red);
        assert_eq!(de("cmd+delete", false), None);
        assert_eq!(de("cmd+alt+delete", false), Some(Consecuencia::Borra));
        assert_eq!(de("shift+cmd+backspace", false), Some(Consecuencia::Borra));
        assert_eq!(de("return", true), Some(Consecuencia::Envia));
        assert_eq!(de("return", false), None);
        assert_eq!(de("cmd+return", false), Some(Consecuencia::Envia));
        assert_eq!(de("cmd+shift+d", true), Some(Consecuencia::Envia));
        assert_eq!(de("cmd+q", false), Some(Consecuencia::Cierra));
        assert_eq!(de("cmd+c", true), None);
    }
}
