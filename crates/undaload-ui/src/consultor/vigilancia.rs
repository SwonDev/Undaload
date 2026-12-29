//! Pasa todas las fuentes en vivo y dice cuál da, cuál no y desde cuándo. Se lanza con `scripts/vigilar-fuentes.sh`
//! antes de cada versión: sale a Internet y no forma parte de la puerta.
//!
//! A las que reparten material libre se les pregunta por diez cosas que tienen. A las demás se les mira el estado con
//! una sola petición a su portada: no se busca nada en ellas. Ningún título se escribe en ningún sitio.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::Instant;

use undaload_sources::propio::robots::Normas;

use super::*;

/// Lo que se deja pasar entre dos preguntas a la misma fuente.
const CALMA: Duration = Duration::from_secs(4);
/// Fuentes a las que se pregunta a la vez, cada una en su servidor.
const A_LA_VEZ: usize = 16;

/// Cómo se mira una fuente.
#[derive(Debug)]
enum Mirar {
    /// Diez cosas que tiene que tener.
    Preguntar(Option<Category>, [&'static str; 10]),
    /// Solo si contesta.
    Estado,
    /// No es una web a la que preguntar: su catálogo va dentro o pide la cuenta de la persona.
    Nada(&'static str),
}

const VIDEO: [&str; 10] = [
    "big buck bunny",
    "sintel",
    "tears of steel",
    "blender",
    "linux",
    "debian",
    "privacy",
    "animation",
    "volcano",
    "history",
];
const PROGRAMAS: [&str; 10] = [
    "vlc",
    "blender",
    "firefox",
    "gimp",
    "inkscape",
    "audacity",
    "krita",
    "libreoffice",
    "obs",
    "handbrake",
];
const LIBROS: [&str; 10] = [
    "quijote",
    "cervantes",
    "frankenstein",
    "dracula",
    "pride and prejudice",
    "sherlock holmes",
    "bécquer",
    "galdós",
    "moby dick",
    "alice in wonderland",
];
const CIENCIA: [&str; 10] = [
    "biodiversidad",
    "climate change",
    "malaria",
    "breast cancer",
    "ocean plastic",
    "solar energy",
    "earthquake",
    "migration",
    "covid-19",
    "open data",
];
const MODELOS: [&str; 10] = [
    "qwen",
    "mistral",
    "llama",
    "gemma",
    "whisper",
    "flux",
    "phi",
    "deepseek",
    "stable diffusion",
    "bert",
];
const DISTRIBUCIONES: [&str; 10] = [
    "ubuntu",
    "debian",
    "fedora",
    "linux mint",
    "arch",
    "kali",
    "opensuse",
    "tails",
    "raspberry",
    "zorin",
];
const TEXTURAS: [&str; 10] = [
    "wood", "rock", "brick", "metal", "grass", "sand", "concrete", "forest", "snow", "fabric",
];

fn mirar(kind: SourceKind) -> Mirar {
    use Category as C;
    use SourceKind as F;
    let con = |categoria, que| Mirar::Preguntar(Some(categoria), que);
    match kind {
        F::PeerTube | F::WikimediaCommons => con(C::Movies, VIDEO),

        F::InternetArchive | F::Gutenberg | F::OpenLibrary | F::Wikisource | F::Gallica => {
            con(C::Libros, LIBROS)
        }
        F::LibriVox => con(
            C::Libros,
            [
                "quijote",
                "cervantes",
                "bécquer",
                "galdós",
                "clarín",
                "poe",
                "quiroga",
                "poemas",
                "cuentos",
                "pardo bazán",
            ],
        ),
        F::FreeProgrammingBooks | F::FreeTechBooks => con(
            C::Libros,
            [
                "python",
                "linux",
                "algorithms",
                "java",
                "git",
                "machine learning",
                "javascript",
                "haskell",
                "compilers",
                "networks",
            ],
        ),
        F::OpenStax => con(
            C::Libros,
            [
                "physics",
                "biology",
                "calculus",
                "chemistry",
                "statistics",
                "economics",
                "psychology",
                "algebra",
                "anatomy",
                "computer science",
            ],
        ),
        F::Kiwix => con(
            C::Libros,
            [
                "wikipedia",
                "wiktionary",
                "stack overflow",
                "gutenberg",
                "wikivoyage",
                "devdocs",
                "ted",
                "phet",
                "medicine",
                "ubuntu",
            ],
        ),
        F::PepperCarrot => con(
            C::Libros,
            [
                "pepper", "carrot", "episode", "potion", "contest", "birthday", "cooking",
                "spirit", "picnic", "secret",
            ],
        ),
        F::LinuxTracker | F::Sistemas => con(C::Programas, DISTRIBUCIONES),
        F::FossTorrents => con(
            C::Programas,
            [
                "blender",
                "libreoffice",
                "gimp",
                "krita",
                "ubuntu",
                "debian",
                "fedora",
                "tails",
                "qubes",
                "manjaro",
            ],
        ),
        F::GitHub | F::GitLab | F::Homebrew | F::HomebrewCasks => con(C::Programas, PROGRAMAS),
        F::Fdroid | F::IzzyOnDroid => con(
            C::Android,
            [
                "vlc", "firefox", "calendar", "notes", "keyboard", "music", "maps", "camera",
                "weather", "podcast",
            ],
        ),
        F::AcademicTorrents => con(
            C::Otros,
            [
                "wikipedia",
                "imagenet",
                "reddit",
                "mnist",
                "stanford",
                "coursera",
                "brain",
                "covid",
                "arxiv",
                "images",
            ],
        ),
        F::Zenodo | F::OpenAlex | F::EuropePmc | F::OpenAire => con(C::Otros, CIENCIA),
        F::DatosGob => con(
            C::Otros,
            [
                "empleo",
                "calidad del aire",
                "bibliotecas",
                "transporte",
                "población",
                "turismo",
                "elecciones",
                "agua",
                "residuos",
                "presupuestos",
            ],
        ),
        F::WorldBank => con(
            C::Otros,
            [
                "gdp",
                "population",
                "solar energy",
                "climate change",
                "educación",
                "agua",
                "pobreza",
                "mortality",
                "exports",
                "internet",
            ],
        ),
        F::Openface | F::HuggingFace => con(C::Modelos, MODELOS),

        F::Nasa => con(
            C::Movies,
            [
                "apollo 11",
                "mars rover",
                "saturn",
                "hubble",
                "webb telescope",
                "space shuttle",
                "moon",
                "eclipse",
                "artemis",
                "volcán",
            ],
        ),

        F::HomebrewHub | F::MsxDev => con(
            C::Games,
            [
                "puzzle",
                "game",
                "space",
                "adventure",
                "snake",
                "star",
                "quest",
                "ninja",
                "tower",
                "world",
            ],
        ),
        F::ItchIo => con(
            C::Games,
            [
                "puzzle",
                "platformer",
                "horror",
                "adventure",
                "cozy",
                "roguelike",
                "pixel",
                "strategy",
                "racing",
                "cat",
            ],
        ),
        F::Modrinth => con(
            C::Recursos,
            [
                "sodium",
                "iris",
                "minimap",
                "shaders",
                "biomes",
                "lithium",
                "furniture",
                "food",
                "storage",
                "dragons",
            ],
        ),
        F::OpenGameArt | F::LoopLoop => con(
            C::Recursos,
            [
                "wizard",
                "dungeon",
                "tileset",
                "music",
                "knight",
                "forest",
                "spaceship",
                "explosion",
                "ui",
                "tree",
            ],
        ),
        F::AmbientCg | F::PolyHaven => con(C::Recursos, TEXTURAS),
        F::Smithsonian => con(
            C::Recursos,
            [
                "apollo", "mammoth", "fossil", "skull", "aircraft", "orchid", "lincoln", "coral",
                "mask", "whale",
            ],
        ),
        F::Mutopia => con(
            C::Recursos,
            [
                "bach",
                "mozart",
                "beethoven",
                "chopin",
                "sor",
                "tárrega",
                "schumann",
                "moonlight sonata",
                "satie",
                "händel",
            ],
        ),
        F::Met => con(
            C::Recursos,
            [
                "van gogh",
                "armor",
                "goya",
                "egypt",
                "samurai",
                "vermeer",
                "arte mexicano",
                "rembrandt",
                "greek vase",
                "monet",
            ],
        ),
        F::Imslp => con(
            C::Recursos,
            [
                "bach",
                "mozart",
                "beethoven",
                "chopin",
                "albéniz",
                "falla",
                "tárrega",
                "satie",
                "moonlight sonata",
                "cello suite",
            ],
        ),
        F::MitOcw => con(
            C::Libros,
            [
                "calculus",
                "physics",
                "linear algebra",
                "economics",
                "biology",
                "algorithms",
                "python",
                "chemistry",
                "music",
                "history",
            ],
        ),
        F::Incompetech => con(
            C::Music,
            [
                "piano",
                "jazz",
                "horror",
                "epic",
                "guitar",
                "relaxed",
                "drums",
                "monkeys spinning monkeys",
                "strings",
                "flute",
            ],
        ),
        F::GoogleFonts => con(
            C::Recursos,
            [
                "roboto",
                "lobster",
                "open sans",
                "inter",
                "handwriting",
                "monospace",
                "serif",
                "noto",
                "lora",
                "pacifico",
            ],
        ),
        F::Openclipart => con(
            C::Recursos,
            [
                "cat", "tree", "car", "house", "flower", "heart", "star", "dog", "computer", "sun",
            ],
        ),
        F::Geofabrik => con(
            C::Recursos,
            [
                "andorra",
                "portugal",
                "galicia",
                "spain",
                "france",
                "japan",
                "cataluña",
                "iceland",
                "california",
                "kenya",
            ],
        ),
        F::Tiendas | F::Mame | F::Aventuras => Mirar::Nada("no se busca en una web"),

        F::Civitai => Mirar::Nada("pide la cuenta de la persona"),
        _ => Mirar::Estado,
    }
}

/// Lo que se ha visto de una fuente.
#[derive(Debug, Default)]
struct Visto {
    /// De las preguntas, cuántas han dado algo, y cuáles no.
    preguntas: usize,
    vacias: Vec<&'static str>,
    fallos: BTreeMap<String, usize>,
    /// Lo que damos en la primera página, y lo que dice ella que tiene, cuando lo dice.
    nuestras: usize,
    suyas: Option<u64>,
    ilegibles: usize,
    tiempos: Vec<Duration>,
    /// Lo que dice su `robots.txt` del camino por el que se le pregunta.
    robots: &'static str,
    nota: &'static str,
}

impl Visto {
    fn estado(&self) -> String {
        if !self.nota.is_empty() {
            return self.nota.to_owned();
        }
        let peor = self.fallos.iter().max_by_key(|(_, n)| **n);
        match peor {
            Some((motivo, _)) if self.tiempos.len() <= self.fallos.values().sum() => motivo.clone(),
            Some((motivo, n)) => format!("a medias: {motivo} ({n})"),
            None if self.preguntas == 0 => "contesta".to_owned(),
            None if self.vacias.len() == self.preguntas => "callada".to_owned(),
            None => "da".to_owned(),
        }
    }

    fn va_bien(&self) -> bool {
        matches!(self.estado().as_str(), "da" | "contesta") || !self.nota.is_empty()
    }

    fn mediana_y_peor(&self) -> String {
        let mut t = self.tiempos.clone();
        t.sort_unstable();
        match (t.get(t.len() / 2), t.last()) {
            (Some(media), Some(peor)) => {
                format!("{:.1} · {:.1} s", media.as_secs_f32(), peor.as_secs_f32())
            }
            _ => "—".to_owned(),
        }
    }
}

async fn normas(kind: SourceKind, ruta: &str, infra: &InfraRed) -> &'static str {
    let Some(cliente) = infra.cliente(kind) else {
        return "—";
    };
    match cliente.get("/robots.txt").await {
        Ok(r) if r.ok() => {
            if Normas::leer(&r.body_text(), &undaload_sources::agente()).deja(ruta) {
                "deja"
            } else {
                "no deja"
            }
        }
        Ok(r) if r.status < 500 => "no tiene",
        _ => "no se sabe",
    }
}

async fn pasar(kind: SourceKind, infra: &InfraRed) -> Visto {
    let mut visto = Visto {
        robots: "—",
        ..Visto::default()
    };
    match mirar(kind) {
        Mirar::Nada(nota) => visto.nota = nota,
        Mirar::Estado => {
            let Some(cliente) = infra.cliente(kind) else {
                visto.nota = "sin una dirección que mirar";
                return visto;
            };
            let antes = Instant::now();
            // Que la portada no exista también es contestar: varias son solo una API.
            let respuesta = tokio::time::timeout(PLAZO_BUSQUEDA_FUENTE, cliente.get("/")).await;
            visto.tiempos.push(antes.elapsed());
            let motivo = match respuesta {
                Ok(Ok(r)) if r.status < 500 => None,
                Ok(Ok(_)) | Err(_) => Some(CAIDA.to_owned()),
                Ok(Err(error)) => Some(motivo(&error)),
            };
            if let Some(motivo) = motivo {
                visto.fallos.insert(motivo, 1);
            }
        }
        Mirar::Preguntar(categoria, que) => {
            let primera = rutas(kind, que[0], categoria).into_iter().next();
            if let Some(ruta) = &primera {
                visto.robots = normas(kind, ruta, infra).await;
            }
            for texto in que {
                tokio::time::sleep(CALMA).await;
                visto.preguntas += 1;
                let antes = Instant::now();
                let respuesta = consultar_lote(kind, texto, categoria, infra).await;
                visto.tiempos.push(antes.elapsed());
                match respuesta {
                    Ok(lote) => {
                        let dadas = lote.resultados.len();
                        visto.nuestras += dadas;
                        let mut libro = lote.libro;
                        visto.ilegibles += libro.de(kind).ilegibles;
                        if dadas == 0 {
                            visto.vacias.push(texto);
                        }
                        if let Some(total) = lo_que_tiene(kind, texto, categoria, infra).await {
                            *visto.suyas.get_or_insert(0) += total;
                        }
                    }
                    Err(motivo) => *visto.fallos.entry(motivo).or_default() += 1,
                }
            }
        }
    }
    visto
}

/// Lo que dice la fuente que hay en total. Es la respuesta que ya se leyó: está en la memoria y no se vuelve a pedir.
async fn lo_que_tiene(
    kind: SourceKind,
    texto: &str,
    categoria: Option<Category>,
    infra: &InfraRed,
) -> Option<u64> {
    let consulta = rank::consulta_para_fuentes(texto, categoria);
    let ruta = rutas(kind, &consulta, categoria).into_iter().next()?;
    // A la que se le pregunta con un envío, esto sería otra petición, y ninguna de esas lo dice.
    if adaptadores::cuerpo(kind, &consulta).is_some() {
        return None;
    }
    let cuerpo = pedir(&infra.cliente(kind)?, &ruta).await.ok()?;
    adaptadores::contar(kind, &ruta, &cuerpo)?.total
}

/// Desde qué día está cada una como está: `fuente<TAB>bien|mal<TAB>día`.
fn leer_historia(texto: &str) -> BTreeMap<String, (bool, String)> {
    texto
        .lines()
        .filter_map(|linea| {
            let mut partes = linea.split('\t');
            let (id, bien, dia) = (partes.next()?, partes.next()?, partes.next()?);
            Some((id.to_owned(), (bien == "bien", dia.to_owned())))
        })
        .collect()
}

/// Apunta cómo está hoy y devuelve desde cuándo: si sigue igual, desde el día que ya se sabía.
fn desde(
    historia: &mut BTreeMap<String, (bool, String)>,
    id: &str,
    bien: bool,
    hoy: &str,
) -> String {
    let apunte = historia
        .entry(id.to_owned())
        .or_insert_with(|| (bien, hoy.to_owned()));
    if apunte.0 != bien {
        *apunte = (bien, hoy.to_owned());
    }
    apunte.1.clone()
}

#[test]
fn se_dice_desde_cuando_esta_asi_y_no_desde_la_ultima_vez_que_se_miro() {
    let mut h = leer_historia("kiwix\tmal\t2026-12-01\nnasa\tbien\t2026-12-02\nroto\n");
    assert_eq!(h.len(), 2);
    assert_eq!(desde(&mut h, "kiwix", false, "2026-12-26"), "2026-12-01");
    assert_eq!(desde(&mut h, "nasa", false, "2026-12-26"), "2026-12-26");
    assert_eq!(desde(&mut h, "nueva", true, "2026-12-26"), "2026-12-26");
}

#[test]
#[ignore = "sale a Internet; se lanza con scripts/vigilar-fuentes.sh"]
fn en_vivo_vigilar_las_fuentes() {
    let solo = std::env::var("UNDALOAD_FUENTE").ok();
    let historia = std::env::var_os("UNDALOAD_VIGILANCIA").map(PathBuf::from);
    let hoy = std::env::var("UNDALOAD_HOY").expect("lo pone scripts/vigilar-fuentes.sh");
    let elegidas: Vec<SourceKind> = FUENTES
        .into_iter()
        .filter(|k| {
            solo.as_deref()
                .is_none_or(|s| s.split(',').any(|s| s == k.id()))
        })
        .collect();
    assert!(
        !elegidas.is_empty(),
        "no hay ninguna fuente que se llame así"
    );
    let rt = tokio::runtime::Runtime::new().expect("motor");
    let infra = Arc::new(InfraRed::nueva());
    let turnos = Arc::new(tokio::sync::Semaphore::new(A_LA_VEZ));
    let vistas: BTreeMap<usize, Visto> = rt.block_on(async {
        let mut en_marcha = tokio::task::JoinSet::new();
        for (i, kind) in elegidas.iter().copied().enumerate() {
            let (infra, turnos) = (infra.clone(), turnos.clone());
            en_marcha.spawn(async move {
                let _turno = turnos.acquire().await.expect("no se cierra");
                (i, pasar(kind, &infra).await)
            });
        }
        en_marcha.join_all().await.into_iter().collect()
    });
    let leida = historia
        .as_ref()
        .and_then(|h| std::fs::read_to_string(h).ok());
    let mut dias = leer_historia(leida.as_deref().unwrap_or_default());
    println!(
        "| Fuente | Estado | Desde | Dan algo | Damos · tiene | Mediana · peor | robots.txt | Sin nada en |"
    );
    println!("|---|---|---|---:|---:|---:|---|---|");
    let mut mal = Vec::new();
    for (i, visto) in &vistas {
        let kind = elegidas[*i];
        let bien = visto.va_bien();
        if !bien {
            mal.push(kind.label());
        }
        let con_algo = visto.preguntas
            - visto.vacias.len()
            - visto.fallos.values().sum::<usize>().min(visto.preguntas);
        let mut damos = String::from("—");
        if visto.preguntas > 0 {
            damos = visto.nuestras.to_string();
            if let Some(suyas) = visto.suyas {
                let _ = write!(damos, " · {suyas}");
            }
            if visto.ilegibles > 0 {
                let _ = write!(damos, " ({} sin leer)", visto.ilegibles);
            }
        }
        println!(
            "| {} | {} | {} | {} | {damos} | {} | {} | {} |",
            kind.label(),
            visto.estado(),
            desde(&mut dias, kind.id(), bien, &hoy),
            if visto.preguntas == 0 {
                "—".to_owned()
            } else {
                format!("{con_algo}/{}", visto.preguntas)
            },
            visto.mediana_y_peor(),
            visto.robots,
            visto.vacias.join(", "),
        );
    }
    for (kind, motivo) in NO_DISPONIBLES.iter() {
        println!(
            "| {} | apagada: {motivo} | — | — | — | — | — | |",
            kind.label()
        );
    }
    println!(
        "\nNo van: {}",
        if mal.is_empty() {
            "ninguna".to_owned()
        } else {
            mal.join(", ")
        }
    );
    if let Some(ruta) = historia {
        let texto: String = dias
            .iter()
            .map(|(id, (bien, dia))| {
                format!("{id}\t{}\t{dia}\n", if *bien { "bien" } else { "mal" })
            })
            .collect();
        std::fs::write(&ruta, texto).expect("guardar desde cuándo");
    }
}
