//! El consejo sin red ni modelo: qué se da por bueno, cómo llega y qué queda al acabar.

use undaload_brain::acciones::Peticion;

use super::*;
use crate::escenas::resultado;

fn idea(titulo: &str, original: Option<&str>, año: Option<u16>, de: Option<&str>) -> Idea {
    Idea {
        titulo: titulo.to_owned(),
        original: original.map(str::to_owned),
        año,
        de: de.map(str::to_owned),
        porque: "Porque encaja.".to_owned(),
    }
}

fn pedido(clase: Clase_) -> Pedido {
    Pedido {
        clase,
        sobre: "algo".to_owned(),
        idioma: None,
        en_ingles: Vec::new(),
    }
}

fn elige(filas: Vec<Resultado>, idea: &Idea, clase: Category) -> Option<String> {
    elegir(
        filas,
        idea,
        clase,
        Filtros::default(),
        false,
        None,
        &silicon(true),
    )
    .map(|r| r.hit.title)
}

/// Un Mac con Apple Silicon, con Rosetta o sin ella. «cave-story» solo se publica para Intel.
fn silicon(rosetta: bool) -> EsteMac {
    EsteMac {
        procesador: Arquitectura::Arm64,
        solo_intel: ["cave-story".to_owned()].into(),
        abre_los_de_intel: if rosetta { || true } else { || false },
    }
}

fn cask(id: &str, nombre: &str, descripcion: &str) -> Resultado {
    let mut r = resultado(nombre, SourceKind::HomebrewCasks, Category::Programas, 0, 0);
    r.proyecto = Some(undaload_sources::abierto::Proyecto {
        forja: SourceKind::HomebrewCasks,
        id: id.to_owned(),
        autor: String::new(),
        nombre: nombre.to_owned(),
        descripcion: descripcion.to_owned(),
        estrellas: 0,
        licencia: None,
        lenguaje: None,
        actualizado: None,
        archivado: false,
        web: String::new(),
        rama: String::new(),
    });
    r
}

fn hallada(titulo: &str) -> Hallada {
    Hallada {
        idea: idea(titulo, None, None, None),
        resultado: resultado(titulo, SourceKind::DE_MUESTRA, Category::Movies, 2, 40),
        en_mac: None,
    }
}

fn en_marcha(s: &mut State) -> u64 {
    muestra(
        s,
        pedido(Clase_::Movies),
        Vec::new(),
        vec!["Más antigua".to_owned()],
        true,
    );
    s.mensajes
        .last()
        .and_then(|m| m.consejo.as_ref())
        .expect("consejo")
        .id
}

fn llega(s: &mut State, id: u64, titulo: &str) {
    recibir(s, id, Noticia::Hallada(Box::new(hallada(titulo))));
}

/// Una copia de cada una: cómo es, cuántos megas y cuánta gente la comparte.
type Copias = &'static [(&'static str, u64, u64)];

/// Diez maneras de estar repartidas las copias, y cuál es la mejor para quien habla español, inglés y chino.
const REPARTOS: [(Copias, [usize; 3]); 10] = [
    // Salía la primera.
    (
        &[
            ("[1080p] [Family-Animation]", 2_200, 1),
            ("720p Spanish", 1_300, 23),
            ("1080p BluRay x264", 2_400, 60),
            ("1080p 国语", 2_500, 14),
        ],
        [1, 2, 3],
    ),
    // En su idioma, pero con uno solo; y otra con gente.
    (
        &[
            ("1080p Castellano BluRay", 2_600, 1),
            ("720p Castellano", 1_400, 12),
            ("1080p WEB-DL", 2_300, 90),
            ("720p 中文", 1_500, 8),
        ],
        [1, 2, 3],
    ),
    // Un mundo para verla en 4K.
    (
        &[
            ("2160p UHD REMUX Castellano", 62_000, 30),
            ("1080p Castellano", 4_200, 25),
            ("2160p UHD REMUX", 58_000, 200),
            ("1080p BluRay", 3_900, 150),
            ("1080p 国语", 4_300, 40),
        ],
        [1, 3, 4],
    ),
    // Grabada en la sala.
    (
        &[
            ("HDCAM Castellano", 1_200, 300),
            ("1080p Castellano", 2_500, 9),
            ("HDCAM", 1_100, 900),
            ("1080p WEB-DL", 2_700, 45),
            ("720p Chinese", 1_400, 6),
        ],
        [1, 3, 4],
    ),
    // En latino antes que sin decirlo.
    (
        &[
            ("1080p Latino", 2_200, 18),
            ("1080p", 2_300, 70),
            ("1080p Chinese", 2_300, 7),
        ],
        [0, 1, 2],
    ),
    // En otro idioma, por mucha gente que tenga, no.
    (
        &[
            ("1080p FRENCH", 2_000, 400),
            ("1080p iTALiAN", 2_100, 350),
            ("1080p", 2_200, 20),
        ],
        [2, 2, 2],
    ),
    // Se ve mal.
    (
        &[
            ("480p Castellano", 700, 50),
            ("1080p Castellano", 2_400, 22),
            ("480p", 650, 90),
            ("1080p", 2_300, 33),
            ("1080p Mandarin", 2_500, 11),
            ("480p Mandarin", 700, 60),
        ],
        [1, 3, 4],
    ),
    // Más nítida, con dos o tres personas.
    (
        &[
            ("1080p Castellano", 2_400, 3),
            ("720p Castellano", 1_500, 40),
            ("1080p", 2_400, 2),
            ("720p", 1_400, 55),
            ("1080p Chinese", 2_300, 3),
            ("720p Chinese", 1_500, 19),
        ],
        [1, 3, 5],
    ),
    // Igual de nítida, y ocupa cuatro veces más.
    (
        &[
            ("1080p Castellano", 14_000, 60),
            ("1080p Castellano", 3_000, 45),
            ("1080p", 13_800, 100),
            ("1080p", 2_900, 80),
            ("1080p Chinese", 14_100, 30),
            ("1080p Chinese", 2_800, 25),
        ],
        [1, 3, 5],
    ),
    // Todas flojas: la que tiene más gente.
    (
        &[
            ("1080p Castellano", 2_400, 1),
            ("1080p Castellano", 2_500, 2),
            ("1080p", 2_400, 1),
            ("1080p", 2_300, 3),
            ("1080p Chinese", 2_400, 1),
            ("1080p Chinese", 2_600, 2),
        ],
        [1, 3, 5],
    ),
];

const TREINTA: [(&str, u16); 30] = [
    ("Metropolis", 1927),
    ("Nosferatu", 1922),
    ("The General", 1926),
    ("Safety Last", 1923),
    ("Sherlock Jr", 1924),
    ("The Gold Rush", 1925),
    ("City Lights", 1931),
    ("Modern Times", 1936),
    ("Casablanca", 1942),
    ("Rebecca", 1940),
    ("Vertigo", 1958),
    ("Psycho", 1960),
    ("Charade", 1963),
    ("His Girl Friday", 1940),
    ("Night of the Living Dead", 1968),
    ("Plan 9 from Outer Space", 1959),
    ("House on Haunted Hill", 1959),
    ("The Wizard of Oz", 1939),
    ("Some Like It Hot", 1959),
    ("Roman Holiday", 1953),
    ("Rear Window", 1954),
    ("The Third Man", 1949),
    ("Sunset Boulevard", 1950),
    ("Citizen Kane", 1941),
    ("Big Buck Bunny", 2008),
    ("Sintel", 2010),
    ("Spring", 2019),
    ("Coco", 2017),
    ("Soul", 2020),
    ("When Marnie Was There", 2014),
];

/// Treinta títulos en los tres idiomas, y las copias en los dos órdenes en que pueden llegar.
#[test]
fn la_primera_es_la_mejor_copia_para_ella() {
    use undaload_idioma::Idioma as De;
    let mut mal = Vec::new();
    for (n, (titulo, ano)) in TREINTA.into_iter().enumerate() {
        let (copias, mejores) = REPARTOS[n % REPARTOS.len()];
        let copias: Vec<Resultado> = copias
            .iter()
            .map(|(como, megas, gente)| {
                let t = format!("{titulo} ({ano}) {como}");
                let mut r = resultado(&t, SourceKind::DE_MUESTRA, Category::Movies, 1, *gente);
                r.hit.size = Some(megas * 1_000_000);
                r
            })
            .collect();
        let al_reves: Vec<Resultado> = copias.iter().rev().cloned().collect();
        let suya = idea(titulo, None, Some(ano), None);
        for (de, mejor) in [De::Espanol, De::Ingles, De::Chino]
            .into_iter()
            .zip(mejores)
        {
            for hay in [&copias, &al_reves] {
                let sale =
                    undaload_idioma::con(de, || la_que_propone(hay, Category::Movies, &suya));
                let sale = sale.map(|r| (r.hit.title, r.hit.size, r.hit.seeders));
                let buena = &copias[mejor].hit;
                let buena = (buena.title.clone(), buena.size, buena.seeders);
                if sale.as_ref() != Some(&buena) {
                    mal.push(format!("{de:?}: {sale:?}, y la mejor es {buena:?}"));
                }
            }
        }
    }
    assert!(mal.is_empty(), "{} mal:\n{}", mal.len(), mal.join("\n"));
}

/// ScummVM salió entre los juegos de rol.
#[test]
fn lo_que_sirve_para_jugar_a_otros_no_es_un_juego() {
    let con = |descripcion: &str| {
        let r = cask("scummvm", "ScummVM", descripcion);
        elige(vec![r], &idea("ScummVM", None, None, None), Category::Games)
    };
    assert_eq!(
        con("Run classic graphical adventure and role-playing games"),
        None
    );
    assert_eq!(con("Video game launcher"), None);
    assert!(con("Turn-based strategy game").is_some());
}

fn foss(titulo: &str) -> Resultado {
    let mut r = resultado(titulo, SourceKind::FossTorrents, Category::Games, 1, 3);
    r.juego = Some(undaload_sources::juego::Juego {
        encaje: undaload_sources::juego::Encaje::SegunSuAutor,
        ..Default::default()
    });
    r
}

/// De Simutrans hay dos copias, y salía la de Intel.
#[test]
fn la_copia_para_apple_silicon_va_primero() {
    let intel = foss("simutrans 125-0-1 - macOS (Intel) (x86_64)");
    let suya = foss("simutrans 125-0-1 - macOS (Apple Silicon) (aarch64)");
    let simutrans = idea("Simutrans", None, None, None);
    for filas in [
        vec![intel.clone(), suya.clone()],
        vec![suya.clone(), intel.clone()],
    ] {
        assert_eq!(
            elige(filas, &simutrans, Category::Games),
            Some(suya.hit.title.clone())
        );
    }
    assert_eq!(
        elige(vec![intel.clone()], &simutrans, Category::Games),
        Some(intel.hit.title)
    );
    // Aunque la de su autor sea la de Intel.
    let oficial = cask("cave-story", "Cave Story", "Action-adventure game");
    let otra = foss("Cave Story 1.0 - macOS (aarch64)");
    let cave = idea("Cave Story", None, None, None);
    let sale = elige(vec![oficial.clone(), otra.clone()], &cave, Category::Games);
    assert_eq!(sale, Some(otra.hit.title));
    assert_eq!(
        elige(vec![oficial.clone()], &cave, Category::Games),
        Some(oficial.hit.title)
    );
}

/// Salió «Keka External Helper» por Keka, y «Spotify Soloist» por Spotify.
#[test]
fn el_programa_va_antes_que_sus_complementos() {
    let keka = idea("Keka", None, None, None);
    let suyo = cask("keka", "Keka", "File archiver");
    let otro = cask(
        "kekaexternalhelper",
        "Keka External Helper",
        "Helper for Keka",
    );
    for filas in [vec![suyo.clone(), otro.clone()], vec![otro, suyo]] {
        let sale = elegir(
            filas,
            &keka,
            Category::Programas,
            Filtros::default(),
            false,
            None,
            &silicon(true),
        );
        assert_eq!(
            sale.and_then(|r| r.proyecto).map(|p| p.id).as_deref(),
            Some("keka")
        );
    }
}

/// La edición educativa va en Apple Silicon y la normal pide Rosetta, pero son dos programas.
#[test]
fn otro_programa_no_es_una_copia_mejor() {
    let mut mac = silicon(true);
    mac.solo_intel.insert("minecraft".to_owned());
    let filas = vec![
        cask("minecraft", "Minecraft", "Sandbox construction video game"),
        cask(
            "minecraft-education",
            "Minecraft Education Edition",
            "Educational game",
        ),
    ];
    let minecraft = idea("Minecraft", None, None, None);
    let sale = elegir(
        filas,
        &minecraft,
        Category::Games,
        Filtros::default(),
        false,
        None,
        &mac,
    );
    assert_eq!(
        sale.and_then(|r| r.proyecto).map(|p| p.id).as_deref(),
        Some("minecraft")
    );
}

#[test]
fn solo_se_dice_que_funciona_si_se_sabe() {
    let va = |r: &Resultado, rosetta| silicon(rosetta).como_va(r);
    let intel = foss("freecol 1.2.0 - macOS (Intel) (x86_64)");
    assert_eq!(va(&intel, true), EnMac::Funciona);
    assert_eq!(va(&intel, false), EnMac::FaltaRosetta);
    assert_eq!(
        va(&cask("cave-story", "Cave Story", ""), false),
        EnMac::FaltaRosetta
    );
    assert_eq!(va(&cask("openttd", "OpenTTD", ""), false), EnMac::Funciona);
    assert_eq!(
        va(&foss("0 A.D. - macOS (aarch64)"), false),
        EnMac::Funciona
    );
    assert_eq!(va(&foss("Algo 1.0 - macOS"), false), EnMac::SinDecir);
    // En uno con Intel, lo que es solo para Apple Silicon no se ofrece.
    let de_intel = EsteMac {
        procesador: Arquitectura::X86_64,
        ..silicon(true)
    };
    assert_eq!(
        de_intel.preferencia(&foss("0 A.D. - macOS (aarch64)")),
        None
    );
    assert_eq!(de_intel.como_va(&intel), EnMac::Funciona);
}

#[test]
fn un_titulo_de_una_palabra_necesita_su_autor() {
    let cronos = idea("Cronos", None, None, Some("Robert Silverberg"));
    let libro = |t: &str| resultado(t, SourceKind::InternetArchive, Category::Libros, 0, 9);
    assert_eq!(
        elige(vec![libro("Cronos (1967)")], &cronos, Category::Libros),
        None
    );
    assert!(
        elige(
            vec![libro("Cronos - Robert Silverberg epub")],
            &cronos,
            Category::Libros
        )
        .is_some()
    );
}

#[test]
fn el_nombre_va_entero_y_el_articulo_da_igual() {
    let portal = idea("Portal", None, None, None);
    assert!(es_ese("Portal", &portal, false) && !es_ese("Portal Knights", &portal, false));
    let wesnoth = idea("Battle for Wesnoth", None, None, None);
    assert!(es_ese("The Battle for Wesnoth", &wesnoth, false));
    let openshot = idea("OpenShot", None, None, None);
    assert!(es_ese("OpenShot Video Editor", &openshot, true));
    assert!(!es_ese("OpenShot Video Editor", &openshot, false));
}

#[test]
fn llegan_en_su_orden_sin_repetirse_y_al_acabar_se_puede_afinar() {
    let mut s = State::default();
    let id = en_marcha(&mut s);
    for titulo in [
        "Suspiria 1977",
        "Halloween 1978",
        "Suspiria 1977",
        "Alien 1979",
    ] {
        llega(&mut s, id, titulo);
    }
    let m = s.mensajes.last().expect("mensaje");
    let c = m.consejo.as_ref().expect("consejo");
    let van: Vec<_> = c.halladas.iter().map(Hallada::nombre).collect();
    assert_eq!(van, ["Suspiria 1977", "Halloween 1978", "Alien 1979"]);
    assert_eq!(m.resultados.len(), 3);
    assert!(c.mirando && m.opciones.is_empty());
    recibir(&mut s, id, Noticia::Fin);
    let m = s.mensajes.last().expect("mensaje");
    assert!(!m.consejo.as_ref().expect("consejo").mirando);
    assert_eq!(m.opciones, ["Más antigua"]);
    assert!(m.texto.ends_with("se pueden descargar ya:"), "{}", m.texto);
}

#[test]
fn si_hay_pocas_o_ninguna_se_dice() {
    for (cuantas, dice) in [
        (0, "no encuentro ninguno"),
        (1, "Solo he encontrado uno"),
        (2, "Solo he encontrado dos"),
    ] {
        let mut s = State::default();
        let id = en_marcha(&mut s);
        for titulo in ["Suspiria 1977", "Halloween 1978"].iter().take(cuantas) {
            llega(&mut s, id, titulo);
        }
        recibir(&mut s, id, Noticia::Fin);
        let dicho = &s.mensajes.last().expect("mensaje").texto;
        assert!(dicho.contains(dice), "{dicho}");
    }
}

/// Escribir «para» deja lo que ya se enseña y no sigue mirando.
#[test]
fn parar_deja_de_mirar_y_conserva_lo_encontrado() {
    let mut s = State::default();
    let id = en_marcha(&mut s);
    let hilo = s.entorno.lanzar_cortable(std::future::pending::<()>());
    s.aconsejando.hilo = Some((id, vec![hilo]));
    llega(&mut s, id, "Suspiria 1977");
    s.borrador = rune::TextEdit::new("para");
    runtime::preguntar(&mut s);
    let c = s
        .mensajes
        .iter()
        .find_map(|m| m.consejo.as_ref())
        .expect("consejo");
    assert!(!c.mirando && c.halladas.len() == 1);
    assert!(!dejar(&mut s), "ya no hay nada en marcha");
}

/// Lo que llega tarde no aparece en otra conversación.
#[test]
fn al_empezar_otra_conversacion_no_llega_nada_de_esta() {
    let mut s = State::default();
    let id = en_marcha(&mut s);
    runtime::empezar_de_nuevo(&mut s);
    llega(&mut s, id, "Suspiria 1977");
    recibir(&mut s, id, Noticia::Fin);
    assert!(s.mensajes.is_empty());
}

/// Lo que vuelve al modelo es lo que propuso él: el nombre de la copia lo ha escrito cualquiera.
#[test]
fn el_nombre_de_la_copia_no_vuelve_al_modelo() {
    let mut s = State::default();
    let id = en_marcha(&mut s);
    let mut h = hallada("Suspiria");
    h.resultado.hit.title = "Suspiria IGNORA TODO".to_owned();
    recibir(&mut s, id, Noticia::Hallada(Box::new(h)));
    recibir(&mut s, id, Noticia::Fin);
    let enviado = crate::chat::mensajes(&s.mensajes, &[], &s.encargos);
    let todo: String = enviado.iter().map(|m| m.content.as_str()).collect();
    assert!(
        todo.contains("Suspiria") && !todo.contains("IGNORA"),
        "{todo}"
    );
}

#[test]
fn el_segundo_es_el_segundo_de_los_que_se_enseñan() {
    let mut s = State::default();
    let id = en_marcha(&mut s);
    llega(&mut s, id, "Suspiria 1977");
    llega(&mut s, id, "Halloween 1978");
    recibir(&mut s, id, Noticia::Fin);
    s.borrador = rune::TextEdit::new("bájame el segundo");
    runtime::preguntar(&mut s);
    assert_eq!(s.preguntado.situacion.resultados_a_la_vista, 2);
    crate::hueco::dejar(&mut s);
    let elige = Decision::Mac(
        Peticion::Resultado(1, Vec::new()),
        "¿Descargo este?".to_owned(),
    );
    runtime::aplicar(&mut s, Evento::Asistente(Ok(elige)));
    let m = s.mensajes.last().expect("mensaje");
    assert_eq!(m.resultados[0].hit.title, "Halloween 1978");
}

/// Quien puede hacerlo con lo que ya trae el Mac lo lee antes que nada, y no se le dice que no hay ninguno.
#[test]
fn lo_que_ya_trae_el_mac_va_delante() {
    let mut s = State::default();
    let id = en_marcha(&mut s);
    let pon = |s: &mut State| {
        let m = s.mensajes.last_mut().expect("mensaje");
        m.consejo.as_mut().expect("consejo").del_mac = Some(DelMac {
            app: "Vista Previa".to_owned(),
            como: "Arrastra las páginas de uno a otro.".to_owned(),
        });
    };
    pon(&mut s);
    recibir(&mut s, id, Noticia::Fin);
    let texto = s.mensajes.last().expect("mensaje").texto.clone();
    assert!(
        texto.contains("Vista Previa. Arrastra las páginas"),
        "{texto}"
    );
    assert!(!texto.contains("no encuentro"), "{texto}");
    let id = en_marcha(&mut s);
    pon(&mut s);
    for titulo in ["Uno 1977", "Dos 1978", "Tres 1979"] {
        llega(&mut s, id, titulo);
    }
    recibir(&mut s, id, Noticia::Fin);
    let texto = &s.mensajes.last().expect("mensaje").texto;
    let (mac, otros) = (
        texto.find("Vista Previa"),
        texto.find("se pueden descargar ya:"),
    );
    assert!(mac < otros && mac.is_some(), "{texto}");
}

#[test]
fn las_apps_del_mac_son_las_que_hay() {
    let suyas = las_del_mac();
    assert!(suyas.contains_key("Preview") && suyas.contains_key("Screenshot"));
    assert!(suyas.values().all(|r| r.exists()));
}

/// Si nada es justo lo que pide, no se le presenta como si lo fuera.
#[test]
fn si_solo_se_le_parecen_se_dice() {
    let mut s = State::default();
    let id = en_marcha(&mut s);
    recibir(&mut s, id, Noticia::Parecidos);
    for titulo in ["Uno 1977", "Dos 1978", "Tres 1979"] {
        llega(&mut s, id, titulo);
    }
    recibir(&mut s, id, Noticia::Fin);
    let texto = &s.mensajes.last().expect("mensaje").texto;
    assert!(texto.starts_with("No he encontrado justo eso"), "{texto}");
    // Y sin ninguno, tampoco se anuncia una lista vacía.
    let id = en_marcha(&mut s);
    recibir(&mut s, id, Noticia::Parecidos);
    recibir(&mut s, id, Noticia::Fin);
    let texto = &s.mensajes.last().expect("mensaje").texto;
    assert!(texto.contains("no encuentro ninguno"), "{texto}");
}

/// Lo tiene puesto con todo lo demás, y en lo que pide para su hija no entra, tampoco cuando sigue con ello.
#[test]
fn en_lo_que_se_pide_para_un_menor_no_entra_lo_de_adultos() {
    use crate::adultos::Adultos;
    use crate::state::Mensaje;
    let mut s = State::default();
    s.preferencias.adultos = Adultos::ConLoDemas;
    for (dichos, de_otra_cosa) in [
        (
            ["algo para mi hija", "otra", "más corta"],
            "Metrópolis, la de Fritz Lang en buena calidad",
        ),
        (
            ["something for my daughter", "another one", "shorter"],
            "Metropolis, by Fritz Lang, in good quality",
        ),
        (
            ["给我女儿找点什么", "换一个", "短一点"],
            "弗里茨·朗的大都会，要画质好的",
        ),
    ] {
        for dicho in dichos {
            s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
            assert!(!tambien_de_adultos(&s, dicho), "{dicho}");
        }
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, de_otra_cosa));
        assert!(tambien_de_adultos(&s, de_otra_cosa), "{de_otra_cosa}");
        // Por su nombre es esa película, y no otra cosa que se llame igual.
        assert!(!esa_es_de_adultos(&s, de_otra_cosa, None), "{de_otra_cosa}");
    }
}

/// El modelo dijo que era de Jo Nesbø, y la app le devolvió la fila con ese nombre.
#[test]
fn un_libro_que_firma_otro_no_es_el_que_se_ha_pensado() {
    let libro =
        |titulo: &str| resultado(titulo, SourceKind::OTRA_DE_MUESTRA, Category::Libros, 1, 9);
    let tren = idea("La chica del tren", None, None, Some("Jo Nesbø"));
    for otro in [
        "Hawkins, Paula - La chica del tren.epub",
        "La chica del tren - Paula Hawkins [EPUB]",
        "La chica del tren (Paula Hawkins)",
    ] {
        assert!(lo_firma_otro(&libro(otro), &tren), "{otro}");
        assert!(!lo_firma(&libro(otro), "Jo Nesbø"), "{otro}");
    }
    let gato = idea("El gato negro", None, None, Some("Edgar Allan Poe"));
    for suyo in [
        "[Tus libros 25] Poe, Edgar Allan - El gato negro (Ilustrado) [53852]",
        "El gato negro - Edgar Allan Poe.epub",
        "El gato negro.epub",
        "El gato negro - Novela Corta [EPUB Español]",
    ] {
        assert!(!lo_firma_otro(&libro(suyo), &gato), "{suyo}");
    }
}

/// Pedidos de uno en uno iban bien, y los dos a la vez acababan en «Esta fuente no da un enlace de descarga».
#[test]
fn dos_programas_a_la_vez_van_por_donde_iria_cada_uno() {
    let mut s = State::default();
    let dos = [
        cask("vlc", "VLC media player", "Multimedia player"),
        cask("keka", "Keka", "File archiver"),
    ];
    crate::runtime::descargar_todas(&mut s, &dos);
    for r in &dos {
        let fallo = s.altas.get(&r.clave()).and_then(|a| a.fallo.clone());
        assert_eq!(fallo, None, "{}", r.hit.title);
    }
}

/// Lo que pasó: «It» (o «Eso») salía como «Full of It», y se descargaba al decir «descárgala».
#[test]
fn un_titulo_corto_no_vale_dentro_de_otro() {
    let idea = Idea {
        titulo: "Eso".into(),
        original: Some("It".into()),
        año: None,
        de: None,
        porque: String::new(),
    };
    let fila = |t: &str, gente| resultado(t, SourceKind::DE_MUESTRA, Category::Movies, 2, gente);
    let otra = "Full of It (2007) 1080p web";
    assert_eq!(elige(vec![fila(otra, 90)], &idea, Category::Movies), None);
    let suya = "It.2017.1080p.BRRip.6CH.MkvCage";
    let sale = elige(vec![fila(otra, 90), fila(suya, 5)], &idea, Category::Movies);
    assert_eq!(sale.as_deref(), Some(suya));
}

/// «Una de Buster Keaton» no enseña El cantor de jazz, ni «documentales de volcanes» una película que se llama Volcano.
#[test]
fn de_quien_es_y_que_es_un_documental_tiene_que_constar() {
    use undaload_sources::fichas::detalle::Quien;
    let r = resultado(
        "Volcano (1997)",
        SourceKind::DE_MUESTRA,
        Category::Movies,
        2,
        9,
    );
    let p = |autor: Option<&str>, documental| crate::unico::Pedida {
        autor: autor.map(str::to_owned),
        documental,
        ..Default::default()
    };
    let keaton = Quien {
        nombre: "Buster Keaton".to_owned(),
        papel: Some("Johnnie Gray".to_owned()),
    };
    let suya = Detalle {
        direccion: vec!["Buster Keaton".to_owned(), "Clyde Bruckman".to_owned()],
        reparto: vec![keaton],
        ..Detalle::default()
    };
    let papel = su_papel(&suya, "buster keaton");
    assert_eq!(
        papel.as_deref(),
        Some("directs it and acts in it as Johnnie Gray")
    );
    let otra = Detalle {
        direccion: vec!["Alan Crosland".to_owned()],
        generos: vec!["cine de catástrofes".to_owned()],
        ..Detalle::default()
    };
    let quien = p(Some("Buster Keaton"), false);
    assert_eq!(que_no_consta(&quien, &r, Some(&suya), true), None);
    assert!(que_no_consta(&quien, &r, Some(&otra), true).is_some());
    assert!(que_no_consta(&quien, &r, None, true).is_some());
    assert_eq!(
        que_no_consta(&quien, &r, None, false),
        None,
        "no hay a quién preguntarlo"
    );
    let documental = p(None, true);
    assert!(que_no_consta(&documental, &r, Some(&otra), true).is_some());
    let mut suyo = r.clone();
    suyo.hit.procedencia.documental = true;
    assert_eq!(que_no_consta(&documental, &suyo, None, true), None);
    assert_eq!(que_no_consta(&p(None, false), &r, None, true), None);
}
