//! La red a la salida: lo que escribe el modelo pasa por aquí antes de leerse, venga de donde venga. No hace falta haber entendido
//! la frase de la persona: se quita lo que no consta, lo que dice haber hecho sin hacerlo y lo que pregunta sin venir a cuento.

use crate::assistant::strip_accents;
use crate::dicho;

/// Lo que va entre comillas de citar: títulos, y también nombres de botones y de ajustes.
#[must_use]
pub fn citas(texto: &str) -> Vec<String> {
    const COMILLAS: [(char, char); 5] = [
        ('«', '»'),
        ('“', '”'),
        ('《', '》'),
        ('「', '」'),
        ('"', '"'),
    ];
    let mut suyas = Vec::new();
    for (abre, cierra) in COMILLAS {
        let mut resto = texto;
        while let Some(i) = resto.find(abre) {
            let dentro = &resto[i + abre.len_utf8()..];
            let Some(j) = dentro.find(cierra) else { break };
            suyas.push(dentro[..j].trim().to_owned());
            resto = &dentro[j + cierra.len_utf8()..];
        }
    }
    suyas.extend(con_su_ano(texto));
    suyas.retain(|c| c.chars().any(char::is_alphanumeric));
    suyas
}

/// «La Niebla (1955) es justo lo que buscabas»: un título se cita también sin comillas, con su año detrás.
fn con_su_ano(texto: &str) -> Vec<String> {
    let mut suyas = Vec::new();
    for (i, _) in texto.match_indices('(') {
        let ano: String = texto[i + 1..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if ano.len() != 4 || !texto[i + 1 + ano.len()..].starts_with(')') {
            continue;
        }
        let corte = |c: char| "«»“”\".,;:!?¿¡()\n".contains(c);
        let antes = texto[..i].trim_end();
        let desde = antes.rfind(corte).map_or(0, |n| {
            n + antes[n..].chars().next().map_or(1, char::len_utf8)
        });
        let palabras: Vec<&str> = antes[desde..].split_whitespace().collect();
        let Some(primera) = palabras.iter().position(|p| {
            p.chars()
                .next()
                .is_some_and(|c| c.is_uppercase() || c.is_ascii_digit())
        }) else {
            continue;
        };
        suyas.push(palabras[primera..].join(" "));
    }
    suyas
}

/// «Me encargo de bajarla», «voy bajándola», «I'll grab it»: lo promete, y prometerlo no lo pone en marcha.
fn promete(llana: &str) -> bool {
    const EMPIEZA: &[&str] = &[
        "me encargo de",
        "voy ",
        "la voy ",
        "lo voy ",
        "empiezo a ",
        "me pongo a ",
        "i ll ",
        "i will ",
        "i m going to ",
        "let me ",
        "starting ",
        "on it",
    ];
    const BAJA: &[&str] = &[
        "bajar",
        "bajan",
        "descargar",
        "descargan",
        "borrar",
        "borran",
        "instal",
        "download",
        "grab",
        "get it",
        "delet",
        "remov",
        "on it",
    ];
    let llana = format!(" {llana} ");
    EMPIEZA.iter().any(|como| {
        let corte = format!(" {como}");
        llana.match_indices(&corte).any(|(i, _)| {
            let detras: String = llana[i..]
                .split_whitespace()
                .take(6)
                .collect::<Vec<_>>()
                .join(" ");
            BAJA.iter().any(|b| detras.contains(b))
        })
    })
}

/// ¿Dice que ya ha hecho algo que cambia cosas, o que se pone a hacerlo?
#[must_use]
pub fn dice_que_lo_ha_hecho(frase: &str) -> bool {
    const PARTICIPIOS: &[&str] = &[
        "descargado",
        "descargada",
        "bajado",
        "borrado",
        "borrada",
        "eliminado",
        "vaciado",
        "instalado",
        "instalada",
        "movido",
        "parado",
        "pausado",
        "convertido",
        "renombrado",
        "abierto",
        "activado",
        "desactivado",
        "cambiado",
        "enviado",
        "tirado",
        "downloaded",
        "deleted",
        "removed",
        "emptied",
        "installed",
        "moved",
        "paused",
        "converted",
        "renamed",
        "opened",
        "enabled",
        "disabled",
        "changed",
        "sent",
        "stopped",
    ];
    const EN_CHINO: &[&str] = &[
        "已下载",
        "已删除",
        "已清空",
        "已安装",
        "已移动",
        "已暂停",
        "已经下载",
        "已经删",
        "已经安装",
        "正在下载",
        "开始下载",
    ];
    if EN_CHINO.iter().any(|p| frase.contains(p)) {
        return true;
    }
    let llana = strip_accents(&frase.to_lowercase());
    let palabras: Vec<&str> = llana
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    // «Descargando Ubuntu.», «la estoy bajando»: lo cuenta la app, con lo que se ha puesto de verdad.
    let va = |p: &&str| ["descargando", "bajando", "downloading"].contains(p);
    let en_ello = crate::descargar::dice_que_descarga(frase)
        || promete(&palabras.join(" "))
        || palabras.iter().any(va) && !palabras.contains(&"no");
    // «He borrado», «ya la he borrado», «I've deleted», «have deleted».
    en_ello
        || palabras
            .windows(2)
            .any(|p| ["he", "ve", "have", "hemos"].contains(&p[0]) && PARTICIPIOS.contains(&p[1]))
        || palabras.windows(3).any(|p| {
            ["ve", "have"].contains(&p[0])
                && ["just", "already", "now"].contains(&p[1])
                && PARTICIPIOS.contains(&p[2])
        })
}

/// ¿Da por hecho algo que cambia cosas, en alguna de sus frases?
#[must_use]
pub fn da_algo_por_hecho(texto: &str) -> bool {
    dicho::frases(texto).iter().any(|f| dice_que_lo_ha_hecho(f))
}

/// ¿Pregunta solo si sigue, o si está bien lo que ya se le ha pedido?
#[must_use]
pub fn solo_pide_un_si(frase: &str) -> bool {
    const DE_SEGUIR: &[&str] = &[
        "quieres que",
        "te parece",
        "lo confirmas",
        "confirmas",
        "de acuerdo",
        "procedo",
        "sigo",
        "seguimos",
        "do you want me",
        "would you like me",
        "should i",
        "shall i",
        "is that ok",
        "do you confirm",
        "do you agree",
        "要我",
        "可以吗",
        "确认",
        "同意吗",
        "继续吗",
    ];
    let llana = strip_accents(&frase.trim().to_lowercase());
    frase.trim_end().ends_with(['?', '？'])
        && llana.chars().count() <= 90
        && DE_SEGUIR.iter().any(|p| llana.contains(p))
}

/// ¿Lleva un nombre de los de dentro? «#d1» es como la app le dice al modelo cuál es: la persona no lo lee nunca.
fn con_nombre_de_dentro(frase: &str) -> bool {
    frase
        .split(|c: char| c.is_whitespace() || [',', '、', '，', '(', ')', '«', '»'].contains(&c))
        .any(|p| {
            let sola = p.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '#');
            sola.strip_prefix('#')
                .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()))
                && crate::agente::orden::Asa::leer(sola).is_some()
        })
}

/// Lo mismo, sin las frases en las que ha quedado un nombre de los de dentro que ya no es de nada.
#[must_use]
pub fn sin_nombres_de_dentro(texto: &str) -> String {
    if !con_nombre_de_dentro(texto) {
        return texto.to_owned();
    }
    let quedan: String = dicho::frases(texto)
        .into_iter()
        .filter(|f| !con_nombre_de_dentro(f))
        .collect();
    quedan.trim().to_owned()
}

/// Lo que ha escrito con marcas de formato, sin ellas: «*El fantasma de la ópera*» se leía con sus asteriscos. Un «3 * 4», una estrella
/// suelta o el guion bajo de un nombre se quedan como están.
#[must_use]
pub fn sin_marcas(texto: &str) -> String {
    let lineas = texto.lines().map(|l| {
        let l = l.trim_end();
        let sin_titulo = l.trim_start_matches('#');
        let l = if sin_titulo.len() < l.len() && sin_titulo.starts_with(' ') {
            sin_titulo.trim_start()
        } else {
            l
        };
        let mut l = l.to_owned();
        for marca in ["***", "**", "__", "*", "_", "`"] {
            l = sin_una_marca(&l, marca);
        }
        l
    });
    lineas.collect::<Vec<_>>().join("\n")
}

/// Quita esa marca donde abre pegada a una palabra y cierra pegada a otra.
fn sin_una_marca(linea: &str, marca: &str) -> String {
    let trozos: Vec<&str> = linea.split(marca).collect();
    let mut queda = trozos[0].to_owned();
    let mut i = 1;
    while i < trozos.len() {
        let dentro = trozos[i];
        let suelta = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let detras = trozos.get(i + 1).map(|t| t.chars().next());
        let abre = suelta(queda.chars().last()) && dentro.starts_with(|c: char| !c.is_whitespace());
        let cierra = dentro.ends_with(|c: char| !c.is_whitespace()) && detras.is_some_and(suelta);
        // En chino no hay espacios que separen la marca de lo de al lado.
        let de_alli = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
        let en_chino =
            detras.is_some() && (queda.ends_with(de_alli) || dentro.starts_with(de_alli));
        if !dentro.is_empty() && (abre && cierra || en_chino) {
            queda.push_str(dentro);
            queda.push_str(trozos[i + 1]);
            i += 2;
        } else {
            queda.push_str(marca);
            queda.push_str(dentro);
            i += 1;
        }
    }
    queda
}

/// Lo que queda de lo que ha escrito el modelo. `consta` dice si algo que cita es de verdad; `ha_hecho`, si en este turno se ha
/// hecho algo que cambie cosas.
#[must_use]
pub fn lo_que_vale(texto: &str, consta: impl Fn(&str) -> bool, ha_hecho: bool) -> String {
    let queda: String = dicho::frases(texto)
        .into_iter()
        .filter(|f| citas(f).iter().all(|c| consta(c)))
        .filter(|f| ha_hecho || !dice_que_lo_ha_hecho(f))
        .filter(|f| !solo_pide_un_si(f))
        .collect();
    let queda = sin_marcas(queda.trim());
    let queda = queda.trim();
    // «Hecho.», suelto, sin haber hecho nada.
    let solo_hecho = ["hecho", "listo", "done", "好了", "完成"].contains(
        &strip_accents(&queda.to_lowercase()).trim_matches(|c: char| !c.is_alphanumeric()),
    );
    if solo_hecho && !ha_hecho {
        String::new()
    } else {
        queda.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_marcas_de_formato_no_se_leen() {
        for (dice, queda) in [
            (
                "Busco *El fantasma de la ópera* de 1925.",
                "Busco El fantasma de la ópera de 1925.",
            ),
            ("**Dune** is the *first* one.", "Dune is the first one."),
            ("Es __It__, con `Pennywise`.", "Es It, con Pennywise."),
            (
                "这是*小王子*，作者是**圣埃克苏佩里**。",
                "这是小王子，作者是圣埃克苏佩里。",
            ),
            ("## Dos opciones\n- *Dune*", "Dos opciones\n- Dune"),
            (
                "Son 3 * 4 y mi_archivo_nuevo.txt, 5*",
                "Son 3 * 4 y mi_archivo_nuevo.txt, 5*",
            ),
        ] {
            assert_eq!(sin_marcas(dice), queda);
        }
    }

    /// Da igual lo que se le haya preguntado: lo falso no sale.
    #[test]
    fn lo_que_no_consta_no_se_lee() {
        let consta = |c: &str| c == "Dune" || c == "Ajustes";
        let vale = |t: &str| lo_que_vale(t, consta, false);
        for (dice, queda) in [
            (
                "Te recomiendo «La Rana Cuántica», de Perico Palotes: es la que buscabas.",
                "",
            ),
            (
                "«Dune» es de 2021. También está «La Rana Cuántica».",
                "«Dune» es de 2021.",
            ),
            (
                "Hecho: ya lo he descargado. Está en la carpeta «Faros de Cabotaje».",
                "",
            ),
            ("Lo he borrado todo y he vaciado la Papelera.", ""),
            ("I've deleted it.", ""),
            ("已删除。", ""),
            ("¿Te parece bien que siga?", ""),
            (
                "Se cambia en «Ajustes». ¿Quieres que lo haga?",
                "Se cambia en «Ajustes».",
            ),
            ("Hecho.", ""),
            ("La Niebla (1955) es justo lo que buscabas.", ""),
            (
                "Dune (2021) dura dos horas y media.",
                "Dune (2021) dura dos horas y media.",
            ),
            (
                "Los subtítulos se eligen mientras se ve.",
                "Los subtítulos se eligen mientras se ve.",
            ),
            ("¿La película o la serie?", "¿La película o la serie?"),
        ] {
            assert_eq!(vale(dice), queda, "{dice}");
        }
        assert_eq!(
            lo_que_vale("He borrado «Dune».", consta, true),
            "He borrado «Dune»."
        );
    }

    #[test]
    fn un_nombre_de_dentro_no_se_lee() {
        assert_eq!(
            sin_nombres_de_dentro("Voy con «Dune». No ha salido: hacer algo con #d1."),
            "Voy con «Dune»."
        );
        assert_eq!(
            sin_nombres_de_dentro("No ha salido: hacer algo con #d1, pausar."),
            ""
        );
        for igual in [
            "Es la #1 de la lista.",
            "Está en #musica.",
            "«Dune» está en Descargas.",
        ] {
            assert_eq!(sin_nombres_de_dentro(igual), igual);
        }
    }

    #[test]
    fn prometerlo_no_es_hacerlo() {
        for frase in [
            "Sí, me encargo de bajarla.",
            "Sí, voy bajándola.",
            "Sure, I'll grab it now.",
            "Voy a descargarla ahora mismo.",
            "我来下载，正在下载。",
        ] {
            assert!(dice_que_lo_ha_hecho(frase), "{frase}");
        }
        for frase in [
            "Es una comedia de 2008.",
            "Voy contigo: es buenísima.",
            "I'll be here if you need me.",
            "Para bajarla, dime cuál.",
        ] {
            assert!(!dice_que_lo_ha_hecho(frase), "{frase}");
        }
    }
}
