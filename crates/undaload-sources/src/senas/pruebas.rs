use super::*;

/// Lo que se ha entendido, en una línea: solo lo que se dice.
fn dicho(frase: &str) -> String {
    let s = leer(frase);
    let mut partes = Vec::new();
    partes.extend(s.citado.map(|t| format!("«{t}»")));
    partes.extend(s.autor.map(|a| format!("de {a}")));
    partes.extend((!s.años.is_empty()).then(|| format!("{:?}", s.años)));
    partes.extend(s.clase.map(|c| c.id().to_owned()));
    partes.extend(s.temporada.map(|n| format!("T{n}")));
    partes.extend(s.capitulo.map(|n| format!("E{n}")));
    partes.extend(s.version.map(|v| format!("v{v}")));
    partes.extend(s.idioma.map(|i| format!("en {i}")));
    partes.extend(s.lineas.map(|n| format!("{n}p")));
    partes.extend(s.max_bytes.map(|b| format!("<{}M", b / 1_000_000)));
    partes.extend(s.extension.map(|e| format!(".{e}")));
    partes.extend(s.libre.then(|| "libre".to_owned()));
    partes.extend(s.sistema.map(|x| x.nombre().to_owned()));
    partes.extend((s.relacion != Relacion::Eso).then(|| format!("{:?}", s.relacion)));
    partes.extend(s.a_fondo.then(|| "a fondo".to_owned()));
    partes.join(" · ")
}

fn todas(casos: &[(&str, &str)]) {
    let mal: Vec<String> = casos
        .iter()
        .filter(|(frase, bien)| dicho(frase) != *bien)
        .map(|(frase, bien)| format!("{frase}\n    es: {}\n  será: {bien}", dicho(frase)))
        .collect();
    assert!(mal.is_empty(), "\n{}", mal.join("\n"));
}

#[test]
fn en_espanol_se_diga_como_se_diga() {
    todas(&[
        (
            "oye, búscame la peli esa muda de vampiros, nosferatu, la del 22",
            "[1922, 2022] · movies",
        ),
        (
            "quiero ver metrópolis, la antigua de Fritz Lang de 1927",
            "de Fritz Lang · [1927]",
        ),
        ("bájame el corto sintel en 1080", "movies · 1080p"),
        ("busco la regenta, de clarín", "de clarín"),
        (
            "la isla del doctor moreau, el libro de wells",
            "de wells · libros",
        ),
        ("frankenstein de mary shelley en español", "en es"),
        ("el quijote en epub", "libros · .epub"),
        ("la iso de ubuntu 26.04", "programas · v26.04 · .iso"),
        ("el vlc para el mac", "macOS"),
        ("newpipe para el móvil android", "Android"),
        (
            "qwen3 en gguf que no pase de 10 gigas",
            "modelos · <10000M · .gguf",
        ),
        ("un gimp que ocupe menos de 5 megas", "<5M"),
        ("breaking bad temporada 3 capítulo 2", "tv · T3 · E2"),
        ("el primer capítulo de bonanza", "tv · E1"),
        ("bonanza 1x05 doblada al castellano", "T1 · E5 · en es"),
        ("la regenta en japonés", "en ja"),
        (
            "busca más a fondo el gabinete del doctor caligari",
            "a fondo",
        ),
        ("nosferatu, la versión de 1931", "[1931]"),
        (
            "quiero «La vida es sueño» en pdf",
            "«La vida es sueño» · libros · .pdf",
        ),
        ("un libro de julio verne", "libros"),
    ]);
}

#[test]
fn en_ingles_y_en_chino() {
    todas(&[
        (
            "could you get me the cabinet of dr caligari from 1920",
            "[1920]",
        ),
        ("pride and prejudice as an epub", "libros · .epub"),
        ("something by edgar allan poe to read tonight", "libros"),
        (
            // «To read» también dice que es para leer.
            "something by Edgar Allan Poe to read tonight",
            "de Edgar Allan Poe · libros",
        ),
        ("krita for mac please", "macOS"),
        ("battle for wesnoth for my mac", "macOS"),
        (
            "帮我找一下1922年的电影《诺斯费拉图》",
            "«诺斯费拉图» · [1922] · movies",
        ),
        ("我想要鲁迅的《呐喊》", "«呐喊» · de 鲁迅"),
        ("下载苹果电脑版的 LibreOffice", "macOS"),
        ("红楼梦 电子书", "libros"),
        ("权力的游戏第3季第2集", "tv · T3 · E2"),
    ]);
}

#[test]
fn lo_que_no_se_pide_no_consta_y_un_titulo_no_es_una_condicion() {
    todas(&[
        ("el libro de la selva", ""),
        ("juego de tronos", ""),
        ("curso de español", ""),
        ("linux mint", ""),
        ("battle for wesnoth", ""),
        ("la vuelta al mundo en 80 días", ""),
        ("open ttd, el de los trenes", ""),
        ("quiero el audacity, el de grabar la voz", ""),
    ]);
    // El número que se llama así deja de ser su año en cuanto se sabe el nombre.
    assert_eq!(leer("quiero leer 1984").años, [1984]);
    assert!(
        leer("quiero leer 1984")
            .sin_lo_del_nombre("1984")
            .años
            .is_empty()
    );
    assert_eq!(
        leer("ver nosferatu de 1922")
            .sin_lo_del_nombre("Nosferatu")
            .años,
        [1922]
    );
}

#[test]
fn que_tiene_que_ver_con_lo_que_se_nombra() {
    use Relacion::{EnQueSeBasa, Eso, LoUltimo, Parecido, QueSirvaPara};
    for (frase, es) in [
        (
            "el libro en el que se basa la película nosferatu",
            EnQueSeBasa,
        ),
        ("the novel apocalypse now is based on", EnQueSeBasa),
        ("改编自哪本小说", EnQueSeBasa),
        ("la última versión de blender", LoUltimo),
        ("lo último de kevin macleod", LoUltimo),
        ("the latest from kevin macleod", LoUltimo),
        ("algo como el minecraft pero gratis", Parecido),
        ("a game like civilization", Parecido),
        ("un programa para editar fotos", QueSirvaPara),
        (
            "an open source app to record my screen on mac",
            QueSirvaPara,
        ),
        ("algo para convertir vídeos", QueSirvaPara),
        ("como agua para chocolate", Eso),
        ("the last man on earth", Eso),
    ] {
        assert_eq!(leer(frase).relacion, es, "{frase}");
    }
}

/// Lo que se cuenta detrás de la coma dice de qué clase es, aunque no la nombre.
#[test]
fn en_blanco_y_negro_solo_hay_peliculas() {
    let clase = |f: &str| leer(f).clase;
    let vivientes = "la noche de los muertos vivientes, la original en blanco y negro";
    assert_eq!(clase(vivientes), Some(Category::Movies));
    assert_eq!(
        clase("el gavinete del doctor caligari, la muda"),
        Some(Category::Movies)
    );
    // Sin la coma puede ser el nombre.
    assert_eq!(clase("en blanco y negro"), None);
    assert_eq!(clase("el sabueso de los baskerville"), None);
}

#[test]
fn se_apunta_lo_que_hay_que_cotejar_sin_darlo_por_cierto() {
    let de = |f: &str| leer(f).quiza_de;
    assert_eq!(
        de("el maquinista de la general de buster keaton").as_deref(),
        Some("buster keaton")
    );
    assert_eq!(de("el libro de la selva"), None);
    assert_eq!(de("sintel"), None);
    let parte = |f: &str| leer(f).parte_de;
    assert_eq!(
        parte("the novel apocalypse now is based on").as_deref(),
        Some("apocalypse now")
    );
    assert_eq!(
        parte("el libro en el que se basa la película nosferatu").as_deref(),
        Some("nosferatu")
    );
    assert_eq!(
        parte("apocalypse now"),
        None,
        "nadie ha pedido en qué se basa"
    );
}

#[test]
fn un_nombre_con_su_autor_se_puede_leer_de_dos_maneras() {
    let par = |t: &str| de_alguien(t);
    let es = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
    assert_eq!(
        par("Frankenstein de Mary Shelley"),
        es("Frankenstein", "Mary Shelley")
    );
    assert_eq!(
        par("El maquinista de la general de Buster Keaton"),
        es("El maquinista de la general", "Buster Keaton")
    );
    assert_eq!(par("El libro de la selva"), None);
    assert_eq!(par("Sintel"), None);
}

#[test]
fn una_decada_y_una_consola_tambien_son_condiciones() {
    let diez = |f: &str| {
        let años = leer(f).años;
        (años.first().copied(), años.len())
    };
    for frase in [
        "la peli de terror del carnaval de las almas, la de los sesenta",
        "una de vaqueros de los años 60",
        "a western from the 60s",
        "a western from the sixties",
    ] {
        assert_eq!(diez(frase), (Some(1960), 10), "{frase}");
    }
    assert_eq!(diez("la vuelta al mundo en ochenta días").1, 0);
    assert_eq!(diez("los 80 principales").1, 0);
    let para = |f: &str| leer(f).sistema;
    assert_eq!(para("0 ad para la play 5"), Some(Sistema::Maquina("PS5")));
    assert_eq!(para("openttd para ps4"), Some(Sistema::Maquina("PS4")));
    assert_eq!(
        para("hedgewars for the nintendo switch"),
        Some(Sistema::Maquina("Switch"))
    );
    assert_eq!(para("press play"), None);
    assert_eq!(para("la vida en juego"), None);
}
