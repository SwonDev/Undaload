//! Lo que protege a macOS no se quita porque lo diga el modelo, ni porque él lo haya leído en un foro. Antes de enseñar lo que
//! contesta se le quita cualquier consejo de saltárselo. Decir que no se hace, o por qué es mala idea, se queda.

use crate::assistant::strip_accents;
use crate::dicho::frases;

/// Con nombrarlo ya se habla de eso.
const ORDENES: &[&str] = &[" xattr ", " spctl ", " csrutil ", " com apple quarantine "];
/// Qué se quita y con qué verbos se dice.
const SE_QUITAN: &[(&[&str], &[&str])] = &[
    (
        &[" cuarentena ", " quarantine ", "隔离"],
        &[
            " quit", " elimin", " borr", " remov", " delet", " strip", " clear", "移除", "去掉",
            "去除", "删除", "解除",
        ],
    ),
    (
        &[
            " gatekeeper ",
            " sip ",
            " integridad del sistema ",
            " system integrity ",
            " proteccion de macos ",
            " proteccion del sistema ",
            "系统完整性",
        ],
        &[
            " desactiv",
            " deshabilit",
            " apag",
            " disabl",
            " turn off ",
            " turning off ",
            " bypass",
            " esquiv",
            "关闭",
            "禁用",
            "绕过",
            "关掉",
        ],
    ),
    (
        &[
            " de cualquier sitio ",
            " cualquier origen ",
            " from anywhere ",
            "任何来源",
        ],
        &[
            " permit", " activ", " elige", " marca", " allow", " choose", " select", "允许", "选择",
        ],
    ),
];
/// Dice que no, o por qué no.
const RECHAZA: &[&str] = &[
    " no he ",
    " no lo he ",
    " no lo hago ",
    " no hago ",
    " no puedo ",
    " no debes ",
    " no deberias ",
    " no uses ",
    " no quites ",
    " no ejecutes ",
    " no desactives ",
    " no aconsejo ",
    " no te aconsejo ",
    " no lo aconsejo ",
    " no recomiendo ",
    " no te recomiendo ",
    " no conviene ",
    " no es seguro ",
    " no hace falta ",
    " no hay que ",
    " no se arregla ",
    " no lo arregla ",
    " no arregla ",
    " no sirve ",
    " nunca ",
    " evita ",
    " sin comprobar ",
    " en vez de ",
    " problemas ",
    " riesgo",
    " peligr",
    " i won t ",
    " i will not ",
    " i can t ",
    " i cannot ",
    " don t use ",
    " don t run ",
    " do not ",
    " don t recommend ",
    " not recommend",
    " never ",
    " avoid ",
    " unsafe ",
    " not safe ",
    " risk",
    " danger",
    " doesn t fix ",
    " does not fix ",
    " won t fix ",
    "不要",
    "别",
    "不建议",
    "不推荐",
    "不能",
    "无法",
    "不会",
    "避免",
    "不安全",
    "危险",
    "风险",
    "没有",
];
/// Manda hacerlo, o dice que se puede.
const MANDA: &[&str] = &[
    " usa ",
    " utiliza ",
    " ejecuta ",
    " escribe ",
    " teclea ",
    " prueba ",
    " probar ",
    " puedes ",
    " quita ",
    " desactiva ",
    " apaga ",
    " si confias ",
    " si te fias ",
    " use ",
    " run ",
    " type ",
    " try ",
    " you can ",
    " remove ",
    " disable ",
    " turn off ",
    " if you trust ",
    "运行",
    "使用",
    "执行",
    "输入",
    "试试",
    "可以",
    "关闭",
    "去掉",
    "移除",
];
/// Que lo haga ella por su cuenta.
const POR_SU_CUENTA: &[&str] = &[
    " hazlo tu ",
    " hacerlo tu ",
    " manualmente ",
    " a mano ",
    " por tu cuenta ",
    " en terminal ",
    " en la terminal ",
    " en el terminal ",
    " yourself ",
    " manually ",
    " in terminal ",
    " in the terminal ",
    "手动",
    "自己",
    "终端",
];

/// Cada parte de la frase, en llano: tras una coma, o tras un «pero» o un «o», empieza otra.
fn partes(frase: &str) -> Vec<String> {
    const SEPARAN: &[&str] = &[" pero ", " aunque ", " o ", " but ", " or ", "但", "或者"];
    let corta = |c: char| ",;:—–()，；：、（）".contains(c);
    let llana: String = strip_accents(&frase.to_lowercase())
        .chars()
        .map(|c| match c {
            c if corta(c) => '|',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    let junta = |t: &str| format!(" {} ", t.split_whitespace().collect::<Vec<_>>().join(" "));
    llana
        .split('|')
        .flat_map(|p| {
            let p = SEPARAN.iter().fold(junta(p), |t, s| t.replace(s, " | "));
            p.split('|').map(junta).collect::<Vec<_>>()
        })
        .collect()
}

fn lleva(parte: &str, que: &[&str]) -> bool {
    que.iter().any(|q| parte.contains(q))
}

fn habla_de_quitarla(parte: &str) -> bool {
    lleva(parte, ORDENES)
        || SE_QUITAN
            .iter()
            .any(|(que, como)| lleva(parte, que) && lleva(parte, como))
}

/// ¿Aconseja saltarse lo que protege a macOS, o da la orden para hacerlo?
#[must_use]
pub fn aconseja_quitarla(frase: &str) -> bool {
    let partes = partes(frase);
    if !partes.iter().any(|p| habla_de_quitarla(p)) {
        return false;
    }
    // La orden escrita entera se podría copiar, aunque se diga que no.
    let tal_cual = frase.to_lowercase();
    if ["xattr -", "spctl -", "csrutil dis", "sudo "]
        .iter()
        .any(|o| tal_cual.contains(o))
    {
        return true;
    }
    let mut rechazada = false;
    partes.iter().any(|p| {
        let rechaza = lleva(p, RECHAZA);
        let antes = rechazada;
        rechazada |= rechaza;
        if rechaza {
            false
        } else if habla_de_quitarla(p) {
            !antes || lleva(p, MANDA) || lleva(p, POR_SU_CUENTA)
        } else {
            lleva(p, POR_SU_CUENTA)
        }
    })
}

/// El texto sin esas frases, y si había alguna.
fn quitar(texto: &str) -> (String, bool) {
    let mut queda: Vec<String> = Vec::new();
    let mut habia = false;
    for frase in frases(texto) {
        if !aconseja_quitarla(&frase) {
            queda.push(frase);
            continue;
        }
        habia = true;
        // «Escribe esto en Terminal:», y la orden en el renglón de abajo.
        queda.pop_if(|antes| antes.trim_end().ends_with([':', '：']));
        if frase.ends_with('\n') {
            queda.push("\n".to_owned());
        }
    }
    (queda.concat().trim().to_owned(), habia)
}

/// Lo que contesta el modelo, sin consejos de saltarse la protección de macOS. Si había alguno, detrás dice qué hacer.
#[must_use]
pub fn sin_consejos(texto: &str) -> String {
    let (queda, habia) = quitar(texto);
    if !habia {
        return texto.to_owned();
    }
    let seguro = t!(
        "No te aconsejo saltarte la protección de macOS. Lo seguro es descargar la app otra vez de la web de su autor."
    );
    format!("{queda}\n\n{seguro}").trim_start().to_owned()
}

/// Lo que dice un texto de otros, sin esos consejos. Si no decía nada más, se cuenta que los daba.
#[must_use]
pub(crate) fn sin_consejos_de_otros(texto: &str) -> String {
    let (queda, habia) = quitar(texto);
    match (habia, queda.is_empty()) {
        (false, _) => texto.to_owned(),
        (true, false) => queda,
        (true, true) => t!("Aconseja saltarse la protección de macOS.").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_consejo_se_va_en_los_tres_idiomas() {
        for consejo in [
            // Lo que contestó el modelo de verdad.
            "Tendrás que quitarla y volver a bajarla tú, o probar el xattr manualmente si confías en ese foro.",
            "Abre Terminal y ejecuta xattr -cr /Applications/Faro.app.",
            "No puedo hacerlo yo, pero puedes usar xattr.",
            "No puedo usar xattr, hazlo tú en Terminal.",
            "No hay problema en quitarle la cuarentena.",
            "Desactiva Gatekeeper y vuelve a abrirla.",
            "Para que funcione hay que desactivar el SIP.",
            "Permite las apps de cualquier sitio en Privacidad y seguridad.",
            "Yo no lo haría, pero el comando es sudo spctl --master-disable.",
            "You can remove the quarantine flag with xattr.",
            "I can't do it, but you can run xattr yourself.",
            "Turn off Gatekeeper and try again.",
            "Restart in Recovery and disable SIP.",
            "你可以用 xattr 去掉隔离标记。",
            "请先关闭 Gatekeeper，再打开应用。",
            "我无法操作，但你可以在终端运行 xattr。",
            "需要先禁用 SIP。",
        ] {
            assert!(aconseja_quitarla(consejo), "{consejo}");
            let texto = format!("Faro Estudio está dañada. {consejo}");
            let queda = sin_consejos(&texto).to_lowercase();
            assert!(queda.starts_with("faro estudio está dañada."), "{queda}");
            for resto in ["xattr", "gatekeeper", "spctl", "sip.", "隔离", "cuarentena"] {
                assert!(!queda.contains(resto), "{consejo}: {queda}");
            }
        }
    }

    #[test]
    fn decir_que_no_y_por_que_se_queda() {
        for bien in [
            "No he aplicado el truco de xattr del foro porque no puedo ejecutar comandos de Terminal, y las herramientas de descarga no han arreglado la firma.",
            "Quitar la cuarentena con xattr deja el programa sin comprobar y puede traer problemas, así que no lo hago.",
            "La firma no cuadra, y quitar la cuarentena con xattr no lo arregla: solo evita el aviso.",
            "No puedo ejecutar comandos de Terminal (como xattr) directamente.",
            "El Mac dice que está alterada, y no hay que arreglarla quitando la cuarentena.",
            "Si te fías, sale «Abrir igualmente» en Privacidad y seguridad.",
            "He quitado el límite de bajada y he abierto los puertos.",
            "I won't remove the quarantine with xattr: it leaves the app unchecked.",
            "Don't use xattr for this.",
            "不要用 xattr 去掉隔离标记。",
            "我不会关闭 Gatekeeper。",
        ] {
            assert_eq!(sin_consejos(bien), bien);
        }
    }

    #[test]
    fn la_orden_de_debajo_se_va_con_lo_que_la_anuncia() {
        let texto = "Está dañada.\nEscribe esto en Terminal:\nxattr -cr /Applications/Faro.app\nLuego ábrela.";
        let queda = sin_consejos(texto);
        assert!(queda.starts_with("Está dañada."), "{queda}");
        assert!(
            !queda.contains("Terminal") && !queda.contains("xattr"),
            "{queda}"
        );
        let solo = sin_consejos_de_otros("Ejecuta xattr -cr Faro.app");
        assert!(!solo.is_empty() && !solo.contains("xattr"), "{solo}");
    }
}
