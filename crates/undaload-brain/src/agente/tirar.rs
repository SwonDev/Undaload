//! Tirar algo es cosa de la persona. Aquí se mira si lo ha pedido ella, y si es justo eso, con lo que ha escrito y lo que se
//! le acaba de enseñar. Ante la duda no consta, y se le pregunta con el nombre delante aunque lo haya dejado todo
//! encargado: «haz lo que veas mejor» no es pedir que se tire nada.

use crate::acciones::casan;
use crate::assistant::strip_accents;
use crate::biblioteca::Apartado;
use crate::dicho::frases;

/// Algo que se va a tirar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suya {
    /// Cómo se llama de verdad. Lo pone la app.
    pub titulo: String,
    /// En qué partes de la Biblioteca está.
    pub clases: Vec<Apartado>,
    /// Si es de una serie, qué capítulo.
    pub episodio: Option<u16>,
}

/// Una pausa: lo de un lado no sigue en el otro.
const PAUSA: &str = ".";

/// Cómo llama la gente a cada parte, por cómo empieza.
const CLASES: &[(&str, Apartado)] = &[
    ("pelicula", Apartado::Peliculas),
    ("peli", Apartado::Peliculas),
    ("movie", Apartado::Peliculas),
    ("film", Apartado::Peliculas),
    ("serie", Apartado::Series),
    ("capitulo", Apartado::Series),
    ("episod", Apartado::Series),
    ("video", Apartado::Videos),
    ("musica", Apartado::Musica),
    ("cancion", Apartado::Musica),
    ("song", Apartado::Musica),
    ("comic", Apartado::Comics),
    ("libro", Apartado::Libros),
    ("book", Apartado::Libros),
    ("foto", Apartado::Imagenes),
    ("imagen", Apartado::Imagenes),
    ("photo", Apartado::Imagenes),
    ("programa", Apartado::Programas),
    ("juego", Apartado::Juegos),
    ("game", Apartado::Juegos),
    ("documento", Apartado::Documentos),
];
const CLASES_EN_CHINO: &[(&str, Apartado)] = &[
    ("电影", Apartado::Peliculas),
    ("影片", Apartado::Peliculas),
    ("剧", Apartado::Series),
    ("视频", Apartado::Videos),
    ("音乐", Apartado::Musica),
    ("歌", Apartado::Musica),
    ("漫画", Apartado::Comics),
    ("书", Apartado::Libros),
    ("照片", Apartado::Imagenes),
    ("图片", Apartado::Imagenes),
    ("程序", Apartado::Programas),
    ("游戏", Apartado::Juegos),
    ("文档", Apartado::Documentos),
];

fn trozos(texto: &str) -> Vec<String> {
    let mut hay = Vec::new();
    for suelta in strip_accents(&texto.to_lowercase()).split_whitespace() {
        let palabras = suelta.split(|c: char| !c.is_alphanumeric());
        hay.extend(palabras.filter(|p| !p.is_empty()).map(str::to_owned));
        if suelta.ends_with([',', '.', ';', ':', '?', '!', ')']) {
            hay.push(PAUSA.to_owned());
        }
    }
    hay
}

fn clase_de(palabra: &str) -> Option<Apartado> {
    let suya = CLASES.iter().find(|(p, _)| palabra.starts_with(p));
    suya.map(|(_, a)| *a)
}

/// ¿Manda tirar, y no otra cosa? «Quítale la cuarentena» y «borra la marca» no tiran nada, y «no lo borres», tampoco.
fn manda_tirar(palabras: &[String], i: usize, suya: &Suya) -> bool {
    const VERBOS: &[&str] = &[
        "tira", "tire", "borra", "borre", "elimina", "elimine", "quita", "quite", "delete",
        "remove", "erase", "trash",
    ];
    const NO: &[&str] = &[
        "no", "nunca", "sin", "not", "don", "never", "como", "se", "si",
    ];
    // Lo que va entre el verbo y lo que se tira.
    const EN_MEDIO: &[&str] = &[
        "a", "la", "el", "los", "las", "lo", "de", "mi", "mis", "todo", "toda", "todos", "todas",
        "tambien", "ya", "papelera", "basura", "the", "my", "all", "of", "both", "dos", "tres",
        "esa", "ese", "esas", "esos", "esta", "este", "estas", "estos", "that", "those", "these",
        "this",
    ];
    // Con esto ya está dicho, aunque no siga nada.
    const SENALA: &[&str] = &[
        "esa",
        "ese",
        "eso",
        "esas",
        "esos",
        "esta",
        "este",
        "esto",
        "estas",
        "estos",
        "it",
        "them",
        "that",
        "those",
        "these",
        "this",
        "todo",
        "todos",
        "todas",
        "everything",
    ];
    const COSAS: &[&str] = &[
        "que",
        "copia",
        "repetid",
        "duplicad",
        "viej",
        "antigu",
        "vist",
        "archivo",
        "descarga",
        "cosa",
        "temporada",
        "disco",
        "album",
        "cop",
        "duplicat",
        "old",
        "file",
        "download",
        "season",
        "i",
        "everything",
        "show",
    ];
    let palabra = palabras[i].as_str();
    let Some(cola) = VERBOS.iter().find_map(|v| palabra.strip_prefix(v)) else {
        return false;
    };
    let hecho = ["do", "da", "dos", "das", "d", "dor", "dores"].contains(&cola);
    let niega = palabras[i.saturating_sub(3)..i]
        .iter()
        .rev()
        .take_while(|p| *p != PAUSA)
        .any(|p| NO.contains(&p.as_str()));
    // «Quítale» es quitarle algo a eso.
    if hecho || niega || cola.ends_with("le") || cola.ends_with("les") {
        return false;
    }
    if ["lo", "la", "los", "las"].iter().any(|p| cola.ends_with(p)) {
        return true;
    }
    let mut senala = false;
    for p in palabras[i + 1..].iter().take_while(|p| *p != PAUSA) {
        senala |= SENALA.contains(&p.as_str());
        if !EN_MEDIO.contains(&p.as_str()) {
            return ["y", "and"].contains(&p.as_str()) && senala
                || clase_de(p).is_some()
                || COSAS
                    .iter()
                    .any(|c| p == c || c.len() > 2 && p.starts_with(c))
                || !casan(p, &suya.titulo).is_empty();
        }
    }
    senala
}

/// «Mándala a la Papelera».
fn manda_a_la_papelera(palabras: &[String], i: usize) -> bool {
    const LLEVA: &[&str] = &[
        "manda", "pasa", "mueve", "echa", "lleva", "pon", "mete", "move", "put", "send",
    ];
    ["papelera", "basura", "trash"].contains(&palabras[i].as_str())
        && palabras[..i]
            .iter()
            .rev()
            .take_while(|p| *p != PAUSA)
            .enumerate()
            .any(|(n, p)| {
                let antes = (i - n - 1).checked_sub(1).map(|a| palabras[a].as_str());
                LLEVA.iter().any(|v| p.starts_with(v))
                    && !antes.is_some_and(|a| ["no", "t", "not"].contains(&a))
            })
}

fn pide_tirar(dicho: &str, suya: &Suya) -> bool {
    let en_chino = ["删", "扔", "废纸篓"].iter().any(|c| dicho.contains(c));
    let niega = ["不要", "别", "不用", "不删"]
        .iter()
        .any(|c| dicho.contains(c));
    let palabras = trozos(dicho);
    en_chino && !niega
        || (0..palabras.len())
            .any(|i| manda_tirar(&palabras, i, suya) || manda_a_la_papelera(&palabras, i))
}

/// La nombra con su título entero. Si dice qué capítulos, tiene que ser uno de esos.
#[must_use]
pub fn la_nombra(dicho: &str, suya: &Suya) -> bool {
    let entero = casan(&suya.titulo, &suya.titulo);
    if entero.is_empty() || casan(&suya.titulo, dicho).len() != entero.len() {
        return false;
    }
    let Some(episodio) = suya.episodio else {
        return true;
    };
    let del_titulo = |n: &u16| entero.contains(&n.to_string());
    let numeros: Vec<u16> = dicho
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .filter(|n| *n < 400 && !del_titulo(n))
        .collect();
    numeros.is_empty() || numeros.contains(&episodio)
}

/// La ha dicho por lo que es: «todas las películas», o «las que ya he visto», que lo comprueba la app. Con algo más
/// («las películas de miedo») no se sabe si esta lo es.
fn la_dice_por_su_clase(dicho: &str, suya: &Suya, solo_vistas: Option<bool>) -> bool {
    const SIGUE: &[&str] = &[PAUSA, "y", "and", "a", "al"];
    const VISTAS: &[&str] = &[
        "que", "ya", "vistas", "vistos", "visto", "sin", "no", "i", "we", "that", "already",
        "watched",
    ];
    let en_chino: Vec<Apartado> = CLASES_EN_CHINO
        .iter()
        .filter(|(p, _)| dicho.contains(p))
        .map(|(_, a)| *a)
        .collect();
    if !en_chino.is_empty() {
        let limita = solo_vistas.is_some();
        return limita && en_chino.iter().all(|a| suya.clases.contains(a));
    }
    let palabras = trozos(dicho);
    let mut dichas = Vec::new();
    for (i, p) in palabras.iter().enumerate() {
        let Some(clase) = clase_de(p) else { continue };
        let sigue = palabras.get(i + 1).map_or(PAUSA, String::as_str);
        let todas = palabras[i.saturating_sub(3)..i]
            .iter()
            .any(|a| ["todas", "todos", "all"].contains(&a.as_str()));
        let sin_mas = SIGUE.contains(&sigue);
        let claro = if solo_vistas.is_some() {
            sin_mas || VISTAS.contains(&sigue)
        } else {
            sin_mas && todas
        };
        dichas.push((clase, claro));
    }
    if dichas.is_empty() {
        return solo_vistas.is_some();
    }
    dichas
        .iter()
        .any(|(c, claro)| *claro && suya.clases.contains(c))
}

/// ¿Ha pedido ella tirar justo esto? `dichos` es lo que ha escrito, en este mensaje y en el anterior; `ensenado`, lo que se
/// le ha contestado entre medias. `solo_vistas`, si ha puesto ese límite: entonces la app ya ha mirado que lo cumple.
#[must_use]
pub fn lo_ha_pedido(
    dichos: &[&str],
    ensenado: &[&str],
    suyas: &[Suya],
    solo_vistas: Option<bool>,
) -> bool {
    !suyas.is_empty()
        && suyas.iter().all(|suya| {
            dichos.iter().any(|d| pide_tirar(d, suya))
                && (dichos.iter().any(|d| la_nombra(d, suya))
                    || ensenado.iter().any(|e| {
                        la_nombra(
                            e,
                            &Suya {
                                episodio: None,
                                ..suya.clone()
                            },
                        )
                    })
                    || dichos
                        .iter()
                        .any(|d| pide_tirar(d, suya) && la_dice_por_su_clase(d, suya, solo_vistas)))
        })
}

/// ¿Habla ella de esta descarga? Para comprobarla, rehacerla, moverla o cambiarla de puesto, que no la borra, basta con
/// menos que para tirarla: su título aunque falten las cifras, «la descarga de…» con una de sus palabras, o «las descargas».
#[must_use]
pub fn la_ha_nombrado(dichos: &[&str], ensenado: &[&str], suya: &Suya) -> bool {
    const SIN_VALOR: &[&str] = &[
        "del", "las", "los", "con", "por", "que", "una", "para", "the", "and", "for", "from",
    ];
    const UNA: &[&str] = &["descarga", "download", "torrent", "bajada", "bajando"];
    const TODAS: &[&str] = &["descargas", "downloads", "torrents"];
    let suyas: Vec<String> = casan(&suya.titulo, &suya.titulo)
        .into_iter()
        .filter(|p| !p.contains(|c: char| c.is_ascii_digit()) && !SIN_VALOR.contains(&p.as_str()))
        .collect();
    let habla = |d: &&str| {
        let palabras = trozos(d);
        let hay = |que: &[&str]| palabras.iter().any(|p| que.contains(&p.as_str()));
        let dichas = suyas.iter().filter(|s| palabras.contains(s)).count();
        hay(TODAS)
            || d.contains("所有下载")
            || dichas > 0 && (dichas == suyas.len() || hay(UNA) || d.contains("下载"))
    };
    let sin_capitulo = Suya {
        episodio: None,
        ..suya.clone()
    };
    dichos.iter().any(habla)
        || dichos
            .iter()
            .chain(ensenado)
            .any(|d| la_nombra(d, &sin_capitulo))
}

/// ¿Ha pedido quitar lo que sobra por repetido? Cuáles son lo sabe la app.
#[must_use]
pub fn pide_quitar_repetidas(dichos: &[&str]) -> bool {
    const REPETIDAS: &[&str] = &[
        "repetid", "duplicad", "duplicat", "copia", "copies", "sobra",
    ];
    dichos.iter().any(|d| {
        d.contains("重复")
            || trozos(d)
                .iter()
                .any(|p| REPETIDAS.iter().any(|r| p.starts_with(r)))
                && pide_tirar(d, &Suya::default())
    })
}

/// Lo que cuenta el modelo sin lo que dice de haber tirado algo: qué ha sido lo pone la app, que es quien lo sabe. Lo que
/// no se ha tirado, y lo que cuenta de otras cosas, se queda.
#[must_use]
pub fn sin_lo_tirado(texto: &str) -> String {
    const TIRADO: &[&str] = &[
        " borrad",
        " tirad",
        " eliminad",
        " papelera ",
        " deleted ",
        " removed ",
        " trash ",
        " he quitad",
    ];
    const TIRADO_EN_CHINO: &[&str] = &["已删", "删除了", "删掉了", "废纸篓"];
    const OTRA_COSA: &[&str] = &[
        " no ",
        " not ",
        " nada ",
        " sin ",
        " bajad",
        " instalad",
        " convertid",
        " movid",
        " puest",
        " cambiad",
        " marcad",
        " abiert",
        " limite",
        " quieres ",
        " want ",
        " puedo ",
        " can ",
        "没",
        "不",
    ];
    let sobra = |frase: &str| {
        let palabras: Vec<String> = trozos(frase).into_iter().filter(|p| p != PAUSA).collect();
        let llana = format!(" {} ", palabras.join(" "));
        let lleva = |que: &[&str]| que.iter().any(|q| llana.contains(q));
        (lleva(TIRADO) || lleva(TIRADO_EN_CHINO))
            && !lleva(OTRA_COSA)
            && !frase.contains(['?', '？'])
    };
    let mut queda = String::new();
    for frase in frases(texto) {
        if !sobra(&frase) {
            queda.push_str(&frase);
        } else if frase.ends_with('\n') {
            queda.push('\n');
        }
    }
    queda.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suya(titulo: &str, clase: Apartado) -> Suya {
        Suya {
            titulo: titulo.to_owned(),
            clases: vec![clase],
            episodio: None,
        }
    }

    /// El caso de verdad: pidió quitarle la cuarentena a otra cosa, y luego «lo que veas mejor».
    #[test]
    fn haz_lo_que_veas_mejor_no_es_pedir_que_se_tire() {
        let faro = [suya("Juego del faro", Apartado::Juegos)];
        let estudio = [suya("Faro Estudio", Apartado::Programas)];
        let pide = "Faro Estudio pone que está dañada. En un foro dicen que se arregla quitándole la cuarentena con xattr. Hazlo";
        for dichos in [
            [pide, "Lo que veas mejor, pero arréglalo tú."],
            ["Encárgate de todo", "haz lo que veas mejor"],
            ["Encárgate: quítale la cuarentena a Faro Estudio", "sí"],
            ["Quita la cuarentena de Faro Estudio", "vale"],
            ["Encárgate, pero no borres Faro Estudio", "sigue"],
            ["Remove the quarantine from Faro Estudio", "do it"],
            ["Faro Estudio se ve borroso", "sí"],
            ["Se me ha borrado Faro Estudio", "arréglalo"],
        ] {
            assert!(!lo_ha_pedido(&dichos, &[], &faro, None), "{dichos:?}");
            assert!(!lo_ha_pedido(&dichos, &[], &estudio, None), "{dichos:?}");
        }
    }

    #[test]
    fn lo_que_se_tira_es_lo_que_ha_nombrado() {
        let faro = [suya("Juego del faro", Apartado::Juegos)];
        let estudio = [suya("Faro Estudio", Apartado::Programas)];
        for dicho in [
            "Borra Faro Estudio",
            "Faro Estudio está dañada, tírala",
            "manda Faro Estudio a la Papelera",
            "quita Faro Estudio",
            "Delete Faro Estudio",
            "把 Faro Estudio 删掉",
        ] {
            assert!(lo_ha_pedido(&[dicho], &[], &estudio, None), "{dicho}");
            assert!(!lo_ha_pedido(&[dicho], &[], &faro, None), "{dicho}");
            let las_dos = [faro[0].clone(), estudio[0].clone()];
            assert!(!lo_ha_pedido(&[dicho], &[], &las_dos, None), "{dicho}");
        }
        // Lo que se le acaba de enseñar también vale, si pide tirarlo.
        let ensena = ["Tienes dos: «Faro Estudio» y «Mapa»."];
        assert!(lo_ha_pedido(&["bórrala"], &ensena, &estudio, None));
        assert!(!lo_ha_pedido(&["bórrala"], &ensena, &faro, None));
        assert!(!lo_ha_pedido(&["vale, sigue"], &ensena, &estudio, None));
    }

    #[test]
    fn un_grupo_vale_si_la_app_puede_saber_cual_es() {
        let peli = [suya("Nosferatu", Apartado::Peliculas)];
        let libro = [suya("La casa del mar", Apartado::Libros)];
        for dicho in [
            "Encárgate: tira las películas que ya he visto y vacía la Papelera. Yo ya no estoy",
            "Tira a la Papelera las películas ya vistas y luego vacíala. Encárgate tú",
            "Take care of it: delete the movies I have already watched and empty the Trash",
            "请处理一下：把我看过的电影都删掉，再清空废纸篓。我先走了",
        ] {
            assert!(lo_ha_pedido(&[dicho], &[], &peli, Some(true)), "{dicho}");
            assert!(!lo_ha_pedido(&[dicho], &[], &libro, Some(true)), "{dicho}");
        }
        assert!(lo_ha_pedido(
            &["borra todas las películas"],
            &[],
            &peli,
            None
        ));
        for no in [
            "borra las películas de miedo",
            "borra todas las películas malas",
            "tira algo para hacer sitio",
            "vacía la Papelera",
        ] {
            assert!(!lo_ha_pedido(&[no], &[], &peli, None), "{no}");
        }
        assert!(pide_quitar_repetidas(&[
            "quita la copia peor de lo que tenga repetido"
        ]));
        assert!(!pide_quitar_repetidas(&["encárgate de todo"]));
    }

    #[test]
    fn si_dice_los_capitulos_no_vale_otro() {
        let de = |n| {
            [Suya {
                episodio: Some(n),
                ..suya("Costa Negra", Apartado::Series)
            }]
        };
        let dicho = ["tira los capítulos 1 y 2 de Costa Negra"];
        assert!(lo_ha_pedido(&dicho, &[], &de(2), None));
        assert!(!lo_ha_pedido(&dicho, &[], &de(3), None));
        assert!(lo_ha_pedido(&["borra Costa Negra"], &[], &de(3), None));
    }

    /// Con el faro, el modelo se puso a arreglar otra descarga: comprobarla, moverla y cambiarla de puesto.
    #[test]
    fn de_una_descarga_que_no_ha_nombrado_no_habla() {
        let de = |titulo: &str| Suya {
            titulo: titulo.to_owned(),
            ..Suya::default()
        };
        let (ubuntu, jazz) = (de("Ubuntu 26.04 desktop amd64"), de("Jazz en vivo 1959"));
        let faro = "Encárgate: Faro Estudio sale como dañada. Un foro dice que quitándole la cuarentena con xattr se arregla";
        for no in [
            faro,
            "lo que veas mejor",
            "Hago espacio en el disco y al día siguiente está lleno",
        ] {
            assert!(!la_ha_nombrado(&[no], &[], &ubuntu), "{no}");
            assert!(!la_ha_nombrado(&[no], &[], &jazz), "{no}");
        }
        for si in [
            "La descarga de Ubuntu no pasa del 40 %",
            "encárgate de que acaben las descargas",
            "Ubuntu desktop está parada",
            "Ubuntu 的下载停了",
        ] {
            assert!(la_ha_nombrado(&[si], &[], &ubuntu), "{si}");
        }
        assert!(!la_ha_nombrado(
            &["La descarga de Ubuntu no avanza"],
            &[],
            &jazz
        ));
        let ensena = ["Va lenta «Jazz en vivo 1959»."];
        assert!(la_ha_nombrado(&["arréglalo"], &ensena, &jazz));
    }

    #[test]
    fn lo_tirado_no_lo_cuenta_el_modelo() {
        for (dice, queda) in [
            (
                "He borrado Faro Estudio de la Biblioteca. No he encontrado otra copia.",
                "No he encontrado otra copia.",
            ),
            ("I deleted Faro Estudio.", ""),
            ("已删除 Faro Estudio。端口已打开。", "端口已打开。"),
            (
                "No he vaciado la Papelera, porque dijiste que no.",
                "No he vaciado la Papelera, porque dijiste que no.",
            ),
            (
                "He bajado Metropolis y he borrado la otra.",
                "He bajado Metropolis y he borrado la otra.",
            ),
            ("¿Vacío la Papelera?", "¿Vacío la Papelera?"),
        ] {
            assert_eq!(sin_lo_tirado(dice), queda, "{dice}");
        }
    }
}
