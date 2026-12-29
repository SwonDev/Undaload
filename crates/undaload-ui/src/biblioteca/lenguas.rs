//! Lo que se escribe en los buscadores de la Biblioteca y de Descargas, en inglés o en chino, dicho como lo entienden:
//! «status:paused» es «estado:pausa», y «from the 80s unseen», «de los 80 sin ver».

use undaload_idioma::en_espanol;

use super::consulta::Trozo;

/// Los campos con dos puntos. Valen siempre: ningún título los lleva.
const CAMPOS: [(&str, &[&str]); 11] = [
    ("estado", &["status", "state", "状态"]),
    ("tipo", &["type", "kind", "类型"]),
    ("motor", &["engine", "引擎"]),
    ("ext", &["format", "格式", "扩展名"]),
    ("tamaño", &["size", "大小"]),
    ("tag", &["label", "标签"]),
    (
        "autor",
        &[
            "author", "artist", "by", "creator", "cast", "作者", "艺人", "导演", "演员",
        ],
    ),
    ("titulo", &["title", "标题"]),
    ("genero", &["genre", "风格", "流派"]),
    ("año", &["year", "年份"]),
    ("estrellas", &["stars", "rating", "评分", "星级"]),
];

const ESTADOS: [(&str, &[&str]); 11] = [
    ("bajando", &["downloading", "active", "下载中", "正在下载"]),
    ("cola", &["queue", "queued", "waiting", "排队", "排队中"]),
    ("pausa", &["paused", "暂停", "已暂停"]),
    ("error", &["errors", "failed", "出错", "失败"]),
    ("parada", &["stopped", "停止", "已停止"]),
    (
        "terminada",
        &[
            "done",
            "finished",
            "complete",
            "completed",
            "完成",
            "已完成",
        ],
    ),
    ("falta", &["missing", "缺少", "缺失"]),
    (
        "suya",
        &["mine", "own", "sharing", "shared", "共享", "共享中"],
    ),
    ("comprobando", &["checking", "检查中", "正在检查"]),
    ("malware", &["恶意软件"]),
    ("sinmotor", &["noengine", "no-engine", "无引擎"]),
];

const CLASES: [(&str, &[&str]); 14] = [
    ("peliculas", &["movie", "movies", "film", "films", "电影"]),
    ("series", &["show", "shows", "tv", "剧集"]),
    ("videos", &["video", "视频"]),
    ("musica", &["music", "音乐"]),
    ("comics", &["comic", "漫画"]),
    ("libros", &["book", "books", "图书"]),
    (
        "imagenes",
        &[
            "image", "images", "picture", "pictures", "photo", "photos", "图片",
        ],
    ),
    ("juegos", &["game", "games", "游戏"]),
    ("programas", &["program", "programs", "software", "软件"]),
    ("android", &["安卓"]),
    ("recursos", &["resource", "resources", "素材"]),
    ("modelos", &["model", "models", "模型"]),
    ("documentos", &["document", "documents", "文稿"]),
    ("otros", &["other", "others", "其他"]),
];

const MOTORES: [(&str, &[&str]); 2] = [("directa", &["direct", "直接"]), ("video", &["视频"])];

/// Lo que se dice sin dos puntos. En inglés solo cuando la app no habla español: «unseen» también es un título.
const DICHOS: [(&str, &[&str]); 4] = [
    ("sin ver", &["unseen", "unwatched", "unread"]),
    ("visto", &["seen", "watched"]),
    ("favoritos", &["favorites", "favourites"]),
    ("o", &["or"]),
];
const DICHOS_EN_CHINO: [(&str, &[&str]); 5] = [
    ("sin ver", &["未看", "未读", "没看"]),
    ("visto", &["已看", "已读", "看过"]),
    ("a medias", &["看了一半", "未看完"]),
    ("favoritos", &["收藏"]),
    ("o", &["或"]),
];

fn dicho<'a>(tabla: &[(&'a str, &[&str])], palabra: &str) -> Option<&'a str> {
    tabla
        .iter()
        .find(|(_, suyas)| suyas.contains(&palabra))
        .map(|(nuestra, _)| *nuestra)
}

/// Lo que vale un campo, si sus valores también se dicen de otra manera.
fn valor(campo: &str, valor: &str) -> Option<&'static str> {
    match campo {
        "estado" => dicho(&ESTADOS, valor),
        "tipo" | "clase" => dicho(&CLASES, valor),
        "motor" => dicho(&MOTORES, valor),
        _ => None,
    }
}

/// «80s», «1980s» y «80年代»: su década.
fn decada<'a>(palabra: &'a str, final_: &str) -> Option<&'a str> {
    let cifras = palabra.strip_suffix(final_)?.trim_end_matches(['\'', '’']);
    (matches!(cifras.len(), 2 | 4) && cifras.bytes().all(|b| b.is_ascii_digit())).then_some(cifras)
}

/// Los signos anchos con los que se escribe en chino.
pub(super) fn signo(c: char) -> char {
    match c {
        '：' => ':',
        '＞' => '>',
        '＜' => '<',
        '｜' => '|',
        otro => otro,
    }
}

/// Los mismos trozos, en español. Lo que va entre comillas se busca tal cual.
pub(super) fn al_espanol(hay: Vec<Trozo>) -> Vec<Trozo> {
    let en_ingles = !en_espanol();
    let mut salen: Vec<Trozo> = Vec::with_capacity(hay.len());
    let mut i = 0;
    while i < hay.len() {
        let t = &hay[i];
        let gasta = if t.literal {
            None
        } else {
            con_campo(t, hay.get(i + 1), &mut salen)
                .or_else(|| suelto(&hay[i..], en_ingles, &mut salen))
        };
        i += gasta.unwrap_or_else(|| {
            salen.push(Trozo {
                texto: t.texto.clone(),
                literal: t.literal,
            });
            1
        });
    }
    salen
}

/// «status:paused», «status: paused» y «-type:movies». Dice cuántos trozos ha usado.
fn con_campo(t: &Trozo, sigue: Option<&Trozo>, salen: &mut Vec<Trozo>) -> Option<usize> {
    let (no, resto) = match t.texto.strip_prefix('-') {
        Some(resto) => ("-", resto),
        None => ("", t.texto.as_str()),
    };
    let (campo, suyo) = resto.split_once(':')?;
    let nuestro = dicho(&CAMPOS, campo);
    let campo = nuestro.unwrap_or(campo);
    let (suyo, gasta) = match sigue.filter(|s| suyo.is_empty() && !s.literal) {
        Some(s) => (s.texto.as_str(), 2),
        None => (suyo, 1),
    };
    let valor = valor(campo, suyo);
    if nuestro.is_none() && valor.is_none() {
        return None;
    }
    let suyo = valor.unwrap_or(suyo);
    salen.push(Trozo {
        texto: format!("{no}{campo}:{suyo}"),
        literal: false,
    });
    Some(gasta)
}

/// Lo que se dice con palabras. Dice cuántos trozos ha usado.
fn suelto(hay: &[Trozo], en_ingles: bool, salen: &mut Vec<Trozo>) -> Option<usize> {
    let palabra = |n: usize| hay.get(n).filter(|t| !t.literal).map(|t| t.texto.as_str());
    let (no, primera) = match palabra(0)? {
        p if p.len() > 1 && p.starts_with('-') => ("-", &p[1..]),
        p => ("", p),
    };
    let mut poner = |dicho: &str| {
        salen.extend(dicho.split(' ').enumerate().map(|(n, p)| Trozo {
            texto: if n == 0 {
                format!("{no}{p}")
            } else {
                p.to_owned()
            },
            literal: false,
        }));
    };
    if let Some(dicho) = dicho(&DICHOS_EN_CHINO, primera) {
        poner(dicho);
        return Some(1);
    }
    if let Some(cual) = decada(primera, "年代") {
        poner(&format!("de los {cual}"));
        return Some(1);
    }
    if let Some(año) = decada(primera, "年").filter(|a| a.len() == 4) {
        poner(&format!("de {año}"));
        return Some(1);
    }
    if let Some(n) = primera.strip_suffix('星').filter(|n| n.len() == 1) {
        poner(&format!("{n} estrellas"));
        return Some(1);
    }
    // «超过 4 GB» y «超过4GB».
    if let Some(cifra) = primera.strip_prefix("超过") {
        poner(format!("mas de {cifra}").trim_end());
        return Some(1);
    }
    if !en_ingles {
        return None;
    }
    if let Some(dicho) = dicho(&DICHOS, primera) {
        poner(dicho);
        return Some(1);
    }
    match (primera, palabra(1)?, palabra(2)) {
        ("from" | "of" | "in", "the", Some(cual)) => {
            poner(&format!("de los {}", decada(cual, "s")?));
            Some(3)
        }
        ("from", año, _) if año.len() == 4 && año.bytes().all(|b| b.is_ascii_digit()) => {
            poner(&format!("de {año}"));
            Some(2)
        }
        ("over", cifra, _) if cifra.starts_with(|c: char| c.is_ascii_digit()) => {
            poner("mas de");
            Some(1)
        }
        ("more", "than", Some(cifra)) if cifra.starts_with(|c: char| c.is_ascii_digit()) => {
            poner("mas de");
            Some(2)
        }
        ("in", "progress", _) => {
            poner("a medias");
            Some(2)
        }
        (n, "star" | "stars", _) if n.len() == 1 && n.as_bytes()[0].is_ascii_digit() => {
            poner(&format!("{n} estrellas"));
            Some(2)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use undaload_idioma::{Idioma, con};

    use crate::biblioteca::consulta::Consulta;
    use crate::descarga::consulta::Consulta as DeDescargas;

    #[test]
    fn en_ingles_y_en_chino_se_pide_lo_mismo() {
        for (nuestra, ingles, chino) in [
            ("de los 80 sin ver", "from the 80s unseen", "80年代 未看"),
            ("de 1994", "from 1994", "1994年"),
            ("más de 4 GB", "over 4 GB", "超过 4 GB"),
            ("más de 4gb", "more than 4gb", "超过4gb"),
            ("4 estrellas", "4 stars", "4星"),
            ("tipo:peliculas", "type:movies", "类型：电影"),
            (
                "-tipo:libros autor:lem",
                "-type:books author:lem",
                "-类型:图书 作者:lem",
            ),
            (
                "tamaño:>4gb o ext:mkv",
                "size:>4gb or format:mkv",
                "大小：＞4gb 或 格式:mkv",
            ),
            ("año:1980..1989", "year:1980..1989", "年份:1980..1989"),
            ("visto", "watched", "已看"),
        ] {
            let quiere = Consulta::leer(nuestra);
            assert!(quiere.con_condiciones(), "{nuestra}");
            assert_eq!(
                con(Idioma::Ingles, || Consulta::leer(ingles)),
                quiere,
                "{ingles}"
            );
            assert_eq!(
                con(Idioma::Chino, || Consulta::leer(chino)),
                quiere,
                "{chino}"
            );
        }
        for (nuestra, ingles, chino) in [
            ("estado:pausa", "status:paused", "状态:已暂停"),
            ("estado: terminada", "status: done", "状态： 完成"),
            ("motor:directa", "engine:direct", "引擎:直接"),
            (
                "-estado:error tipo:musica",
                "-status:failed type:music",
                "-状态:失败 类型:音乐",
            ),
        ] {
            let quiere = DeDescargas::leer(nuestra);
            assert_eq!(
                con(Idioma::Ingles, || DeDescargas::leer(ingles)),
                quiere,
                "{ingles}"
            );
            assert_eq!(
                con(Idioma::Chino, || DeDescargas::leer(chino)),
                quiere,
                "{chino}"
            );
        }
    }

    #[test]
    fn un_titulo_en_ingles_sigue_siendo_un_titulo() {
        for titulo in ["unseen", "watched", "from the 80s", "life or death"] {
            assert!(!Consulta::leer(titulo).con_condiciones(), "{titulo}");
        }
        // Entre comillas, en cualquier idioma.
        let citado = con(Idioma::Ingles, || Consulta::leer("“unseen”"));
        assert!(!citado.con_condiciones());
        assert_eq!(citado, Consulta::leer("\"unseen\""));
    }
}
