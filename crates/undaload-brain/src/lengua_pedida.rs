//! En qué idioma se quiere algo, dicho en español, en inglés o en chino. De español e inglés sabe el resto de la app; de los demás
//! aquí se sabe cómo se llaman y cómo lo escriben los títulos. Si se pide uno, tiene que constar: que no lo diga no vale.

use crate::assistant::strip_accents;

/// Cómo se llama cada uno, sin tildes, en español y en inglés; en chino, sin el 语 o el 文 de detrás; y cómo lo dicen los títulos.
const LENGUAS: &[(&[&str], &[&str], &[&str])] = &[
    (
        &["italiano", "italian"],
        &["意大利", "意"],
        &["ita", "italian", "italiano"],
    ),
    (
        &["frances", "french"],
        &["法"],
        &[
            "french",
            "truefrench",
            "vff",
            "vfq",
            "vf2",
            "francais",
            "fra",
        ],
    ),
    (
        &["aleman", "german"],
        &["德"],
        &["german", "deutsch", "ger"],
    ),
    (
        &["portugues", "portuguese", "brasileno", "brazilian"],
        &["葡萄牙", "葡"],
        &["portuguese", "portugues", "dublado", "ptbr", "por"],
    ),
    (
        &["japones", "japanese"],
        &["日", "日本"],
        &["japanese", "jpn", "jap", "日语"],
    ),
    (
        &["coreano", "korean"],
        &["韩", "朝鲜"],
        &["korean", "kor", "韩语"],
    ),
    (
        &["chino", "mandarin", "cantones", "chinese", "cantonese"],
        &["中", "国", "普通", "粤", "汉"],
        &[
            "chinese",
            "chi",
            "mandarin",
            "cantonese",
            "国语",
            "中文",
            "粤语",
            "中字",
        ],
    ),
    (&["ruso", "russian"], &["俄", "俄罗斯"], &["rus", "russian"]),
    (
        &["ucraniano", "ukrainian"],
        &["乌克兰"],
        &["ukr", "ukrainian"],
    ),
    (
        &["catalan"],
        &["加泰罗尼亚", "加泰"],
        &["catalan", "catala"],
    ),
    (
        &["gallego", "galician"],
        &["加利西亚"],
        &["galego", "gallego", "galician"],
    ),
    (
        &["euskera", "vasco", "basque"],
        &["巴斯克"],
        &["euskera", "euskara", "basque"],
    ),
    (
        &["valenciano", "valencian"],
        &["瓦伦西亚"],
        &["valencia", "valenciano"],
    ),
    (&["arabe", "arabic"], &["阿拉伯"], &["arabic", "ara"]),
    (&["hindi"], &["印地"], &["hindi", "hin"]),
    (&["tamil"], &["泰米尔"], &["tamil"]),
    (&["telugu"], &["泰卢固"], &["telugu"]),
    (&["bengali"], &["孟加拉"], &["bengali"]),
    (&["urdu"], &["乌尔都"], &["urdu"]),
    (
        &["turco", "turkish"],
        &["土耳其"],
        &["turkish", "tur", "turkce"],
    ),
    (
        &["polaco", "polish"],
        &["波兰"],
        &["polish", "lektor", "pol"],
    ),
    (
        &["neerlandes", "holandes", "dutch", "flamenco", "flemish"],
        &["荷兰"],
        &["dutch", "flemish", "nld"],
    ),
    (&["sueco", "swedish"], &["瑞典"], &["swedish", "swe"]),
    (&["danes", "danish"], &["丹麦"], &["danish", "dansk"]),
    (
        &["noruego", "norwegian"],
        &["挪威"],
        &["norwegian", "norsk"],
    ),
    (
        &["finlandes", "fines", "finnish"],
        &["芬兰"],
        &["finnish", "suomi"],
    ),
    (&["islandes", "icelandic"], &["冰岛"], &["icelandic"]),
    (&["griego", "greek"], &["希腊"], &["greek", "gre"]),
    (&["checo", "czech"], &["捷克"], &["czech", "cz"]),
    (&["eslovaco", "slovak"], &["斯洛伐克"], &["slovak"]),
    (
        &["hungaro", "hungarian"],
        &["匈牙利"],
        &["hungarian", "hun"],
    ),
    (&["rumano", "romanian"], &["罗马尼亚"], &["romanian", "rum"]),
    (&["bulgaro", "bulgarian"], &["保加利亚"], &["bulgarian"]),
    (&["serbio", "serbian"], &["塞尔维亚"], &["serbian"]),
    (&["croata", "croatian"], &["克罗地亚"], &["croatian"]),
    (&["esloveno", "slovenian"], &["斯洛文尼亚"], &["slovenian"]),
    (&["lituano", "lithuanian"], &["立陶宛"], &["lithuanian"]),
    (&["leton", "latvian"], &["拉脱维亚"], &["latvian"]),
    (&["estonio", "estonian"], &["爱沙尼亚"], &["estonian"]),
    (&["hebreo", "hebrew"], &["希伯来"], &["hebrew", "heb"]),
    (
        &["persa", "farsi", "persian"],
        &["波斯"],
        &["persian", "farsi"],
    ),
    (&["tailandes", "thai"], &["泰", "泰国"], &["thai"]),
    (
        &["vietnamita", "vietnamese"],
        &["越南", "越"],
        &["vietnamese", "vie"],
    ),
    (
        &["indonesio", "indonesian"],
        &["印尼", "印度尼西亚"],
        &["indonesian"],
    ),
    (&["malayo", "malay"], &["马来"], &["malay"]),
    (
        &["filipino", "tagalo", "tagalog"],
        &["菲律宾", "他加禄"],
        &["tagalog", "filipino"],
    ),
    (
        &["irlandes", "irish", "gaelico", "gaelic"],
        &["爱尔兰"],
        &["irish", "gaelic"],
    ),
    (&["gales", "welsh"], &["威尔士"], &["welsh"]),
    (&["albanes", "albanian"], &["阿尔巴尼亚"], &["albanian"]),
    (&["armenio", "armenian"], &["亚美尼亚"], &["armenian"]),
    (&["georgiano", "georgian"], &["格鲁吉亚"], &["georgian"]),
    (&["suajili", "swahili"], &["斯瓦希里"], &["swahili"]),
    (&["latin"], &["拉丁"], &["latin"]),
    (&["esperanto"], &["世界"], &["esperanto"]),
];

/// Cómo lo diría el título si estuviera en el idioma que se ha pedido, que no es español ni inglés. Vacío, si el idioma no se
/// conoce: entonces no hay título que valga. Nada si no se ha pedido ninguno de esos.
#[must_use]
pub fn otra(dicho: &str) -> Option<&'static [&'static str]> {
    let llana = strip_accents(&dicho.to_lowercase());
    let palabras: Vec<&str> = llana
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    // «En italiano», «in Italian», «doblada al francés», «Italian version», «la versión italiana» no: esa no dice que se oiga así.
    const DELANTE: &[&str] = &[
        "en", "in", "al", "audio", "idioma", "language", "doblada", "doblado", "dubbed", "version",
    ];
    const DETRAS: &[&str] = &[
        "version",
        "audio",
        "dub",
        "dubbed",
        "language",
        "subtitles",
        "subs",
    ];
    for (i, p) in palabras.iter().enumerate() {
        let Some((_, _, titulos)) = LENGUAS.iter().find(|(suyos, _, _)| suyos.contains(p)) else {
            continue;
        };
        let antes = i
            .checked_sub(1)
            .is_some_and(|n| DELANTE.contains(&palabras[n]));
        if antes || palabras.get(i + 1).is_some_and(|x| DETRAS.contains(x)) {
            return Some(titulos);
        }
    }
    en_chino(dicho)
}

/// El código del idioma que pide, si es otro que el español o el inglés: «it», «fr»…
#[must_use]
pub fn codigo(dicho: &str) -> Option<&'static str> {
    const CODIGOS: [(&str, &str); 9] = [
        ("french", "fr"),
        ("italian", "it"),
        ("german", "de"),
        ("portuguese", "pt"),
        ("japanese", "ja"),
        ("korean", "ko"),
        ("chinese", "zh"),
        ("russian", "ru"),
        ("catalan", "ca"),
    ];
    let suyos = otra(dicho)?;
    CODIGOS
        .iter()
        .find(|(n, _)| suyos.contains(n))
        .map(|(_, c)| *c)
}

fn en_chino(dicho: &str) -> Option<&'static [&'static str]> {
    // «意大利语的…», «法语版», «日语配音», «用德语».
    for (i, c) in dicho
        .char_indices()
        .filter(|(_, c)| ['语', '文'].contains(c))
    {
        let detras = &dicho[i + c.len_utf8()..];
        let cierra = ["的", "版", "配音", "字幕", "音轨", "对白", "，", "。"]
            .iter()
            .any(|d| detras.trim_start().starts_with(d))
            || detras.trim().is_empty();
        if !cierra {
            continue;
        }
        let delante: Vec<char> = dicho[..i].chars().rev().take(5).collect();
        let delante: String = delante.into_iter().rev().collect();
        if ["西班牙", "西", "英", "语"]
            .iter()
            .any(|p| delante.ends_with(p))
            && !delante.ends_with("巴西")
        {
            return None;
        }
        // El nombre más largo que encaje: «印度尼西亚» antes que «西亚».
        let suya = LENGUAS
            .iter()
            .flat_map(|(_, chinos, t)| chinos.iter().map(move |n| (n, t)))
            .filter(|(n, _)| delante.ends_with(**n))
            .max_by_key(|(n, _)| n.len());
        return Some(suya.map_or(&[], |(_, t)| *t));
    }
    None
}

/// ¿Dice ese título que está en ese idioma?
#[must_use]
pub fn lo_dice(titulo: &str, como: &[&str]) -> bool {
    let llano = strip_accents(&titulo.to_lowercase());
    let palabras: Vec<&str> = llano.split(|c: char| !c.is_alphanumeric()).collect();
    como.iter()
        .any(|c| palabras.contains(c) || !c.is_ascii() && llano.contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Todos los que se conocen, en las tres lenguas en que se habla con ella.
    #[test]
    fn se_entiende_cada_idioma_en_los_tres() {
        for (nombres, chinos, titulos) in LENGUAS {
            for n in *nombres {
                assert_eq!(
                    otra(&format!("descárgame El Muelle en {n}")),
                    Some(*titulos),
                    "{n}"
                );
                assert_eq!(
                    otra(&format!("Download El Muelle in {n}")),
                    Some(*titulos),
                    "{n}"
                );
            }
            for c in *chinos {
                let fin = if ["中", "日", "泰", "越", "德", "法", "俄", "韩"].contains(c) {
                    ["语", "文"]
                } else {
                    ["语", "语"]
                };
                for f in fin {
                    assert_eq!(
                        otra(&format!("下载{c}{f}的 El Muelle")),
                        Some(*titulos),
                        "{c}{f}"
                    );
                }
            }
        }
        for no in [
            "Descárgame El Muelle en español",
            "Download El Muelle in English",
            "下载西班牙语的 El Muelle",
            "下载英语版 Dune",
            "El paciente inglés",
            "The Italian Job",
            "un trabajo en Italia",
            "下载 El Muelle",
        ] {
            assert_eq!(otra(no), None, "{no}");
        }
        // Uno que no se conoce no es no haber dicho ninguno.
        assert_eq!(otra("下载克林贡语的 Dune"), Some(&[][..]));
    }

    #[test]
    fn el_titulo_tiene_que_decirlo() {
        let ita = otra("en italiano").expect("italiano");
        assert!(lo_dice("El Muelle 1960 ITA 1080p", ita));
        assert!(
            !lo_dice("El Muelle 1960 1080p BluRay Castellano", ita)
                && !lo_dice("El Muelle 1960 1080p", ita)
        );
    }
}
