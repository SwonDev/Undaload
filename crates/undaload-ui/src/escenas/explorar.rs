//! Escenas de Explorar y de las cuentas. Los modelos, sus autores y sus imágenes son inventados.

use std::path::PathBuf;
use std::sync::Arc;

use rune::TextEdit;
use undaload_engines::destinos::{Destino, Programa, Sitios};
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_reproductor::Imagen;
use undaload_sources::Category;
use undaload_sources::cuentas::{Falta, Que, Sitio};
use undaload_sources::explorar::{
    Archivo, Clase, Condiciones, Equipo, Escrito, Ficha, Filtros, Licencia, Muestra, Opcion, Orden,
    Pieza, Receta, Tarjeta, Version,
};

use super::equipo;
use crate::explorar::bajar::{self, Fase};
use crate::explorar::{self, Contenido};
use crate::state::{Dialogo, Pantalla, State};

const GB: u64 = 1_000_000_000;

/// Una imagen de mentira: un paisaje de agua cuyo color y forma salen de su nombre.
fn imagen(s: &mut State, nombre: &str, proporcion: f32, video: bool) -> Muestra {
    let semilla = nombre
        .bytes()
        .fold(17_u32, |h, b| h.wrapping_mul(33).wrapping_add(u32::from(b)));
    let ancho = 180_u32;
    let alto = (ancho as f32 / proporcion).round() as u32;
    let azar = |n: u32| ((semilla >> n) & 0xff) as f32 / 255.0;
    let color = |giro: f32, luz: f32| {
        let t = (azar(3) + giro) * std::f32::consts::TAU;
        [0.0, 2.1, 4.2].map(|f| (luz * (0.62 + 0.38 * (t + f).sin())).clamp(0.0, 1.0))
    };
    let (cielo, alba, agua) = (color(0.0, 0.42), color(0.12, 0.95), color(0.5, 0.34));
    let horizonte = 0.42 + azar(9) * 0.25;
    let sol = (0.2 + azar(14) * 0.6, horizonte - 0.05 - azar(20) * 0.12);
    let mut rgb = Vec::with_capacity((ancho * alto * 3) as usize);
    for y in 0..alto {
        for x in 0..ancho {
            let (u, v) = (x as f32 / ancho as f32, y as f32 / alto as f32);
            let monte = horizonte - 0.07 * (u * 9.0 + azar(5) * 6.0).sin() * (u * 3.1).cos().abs();
            let lejos = ((u - sol.0) * proporcion).hypot(v - sol.1);
            let brillo = (0.16 / (lejos + 0.05)).min(1.0);
            for c in 0..3 {
                let valor = if v > horizonte {
                    let ola = ((v * 90.0 + (u * 14.0).sin() * 2.0).sin() * 0.5 + 0.5) * 0.18;
                    let reflejo = (1.0 - ((u - sol.0) * 5.0).abs()).max(0.0) * 0.4;
                    agua[c] + alba[c] * (ola + reflejo * (1.0 - v))
                } else if v > monte {
                    cielo[c] * 0.45
                } else {
                    cielo[c] * (1.0 - v) + alba[c] * v * 0.8 + brillo * alba[c] * 0.7
                };
                rgb.push((valor.clamp(0.0, 1.0) * 255.0) as u8);
            }
        }
    }
    let url = format!("https://image.civitai.com/muestra/{semilla:08x}.jpeg");
    s.caratulas
        .poner_ejemplo_de_muestra(&url, &Imagen { ancho, alto, rgb });
    Muestra {
        mini: url.clone(),
        grande: url,
        video: video.then(|| "https://image.civitai.com/muestra/v.mp4".to_owned()),
        proporcion: Some(proporcion),
        adulta: false,
        receta: Some(Receta {
            peticion: format!(
                "{nombre}, luz de amanecer sobre el agua, reflejos largos, grano fino, plano abierto, \
                 colores tranquilos"
            ),
            evitar: Some("borroso, texto, marcas de agua".to_owned()),
            ajustes: vec![
                ("Pasos", "28".to_owned()),
                ("Muestreo", "Euler a".to_owned()),
                ("Fidelidad", "4.5".to_owned()),
                ("Semilla", semilla.to_string()),
                ("Tamaño", "832x1216".to_owned()),
            ],
        }),
    }
}

fn tarjeta(sitio: Sitio, nombre: &str, autor: &str, clase: Clase, ocupa: u64) -> Tarjeta {
    let id = match sitio {
        Sitio::HuggingFace => format!("{autor}/{}", nombre.replace(' ', "-")),
        _ => format!("{}", nombre.len() * 7919 + autor.len()),
    };
    Tarjeta {
        sitio,
        web: format!("{}/{id}", sitio.origen()),
        id,
        nombre: nombre.to_owned(),
        autor: autor.to_owned(),
        clase,
        muestras: Vec::new(),
        base: None,
        licencia: Licencia {
            nombre: "apache-2.0".to_owned(),
            permite: vec!["Puedes usarlo para lo que quieras, también para ganar dinero"],
            texto: Some("https://huggingface.co".to_owned()),
        },
        condiciones: None,
        bajadas: 128_400,
        gusta: 2_310,
        publicado: Some(1_796_000_000),
        millones: None,
        ocupa: (ocupa > 0).then_some(ocupa),
        a_ojo: sitio == Sitio::HuggingFace,
        disparadores: Vec::new(),
        adultos: false,
        revision: Some("a".repeat(40)),
    }
}

/// Nombre, autor, clase, base, proporción (cero: sin imagen), si es vídeo, lo que ocupa y millones.
type Fila = (
    &'static str,
    &'static str,
    Clase,
    Option<&'static str>,
    f32,
    bool,
    u64,
    f64,
);

const DE_TODO: [Fila; 18] = [
    (
        "Marea Turbo",
        "costa_norte",
        Clase::Imagen,
        Some("Z-Image"),
        0.75,
        false,
        6_500,
        0.0,
    ),
    (
        "Faro 8B Instruct",
        "laboratorio-ola",
        Clase::Chat,
        None,
        0.0,
        false,
        4_900,
        8_000.0,
    ),
    (
        "Acuarela de invierno",
        "tintaviva",
        Clase::Lora,
        Some("SDXL 1.0"),
        1.0,
        false,
        228,
        0.0,
    ),
    (
        "Travesía",
        "cine-abierto",
        Clase::Video,
        Some("Wan Video 2.2"),
        1.78,
        true,
        14_800,
        0.0,
    ),
    (
        "Oído grande v3",
        "voces-libres",
        Clase::Transcribir,
        None,
        0.0,
        false,
        1_620,
        1_550.0,
    ),
    (
        "Bruma realista",
        "nórdica",
        Clase::Imagen,
        Some("Flux.2 Klein 4B"),
        1.5,
        false,
        7_750,
        0.0,
    ),
    (
        "Cartel de ferry",
        "imprenta_sur",
        Clase::Lora,
        Some("Anima"),
        0.66,
        false,
        144,
        0.0,
    ),
    (
        "Marinera 35B A3B",
        "laboratorio-ola",
        Clase::Chat,
        None,
        0.0,
        false,
        21_300,
        35_000.0,
    ),
    (
        "Salitre",
        "costa_norte",
        Clase::Imagen,
        Some("SDXL 1.0"),
        1.33,
        false,
        6_940,
        0.0,
    ),
    (
        "Barro y torno",
        "taller3d",
        Clase::TresD,
        None,
        1.0,
        false,
        3_300,
        0.0,
    ),
    (
        "Olas en bucle",
        "cine-abierto",
        Clase::Lora,
        Some("LTXV 2.5"),
        0.56,
        true,
        380,
        0.0,
    ),
    (
        "Narradora",
        "voces-libres",
        Clase::Voz,
        None,
        0.0,
        false,
        330,
        82.0,
    ),
    (
        "Sal y tinta",
        "imprenta_sur",
        Clase::Imagen,
        Some("Illustrious"),
        0.8,
        false,
        6_600,
        0.0,
    ),
    (
        "Contorno fino",
        "nórdica",
        Clase::ControlNet,
        Some("SDXL 1.0"),
        1.0,
        false,
        2_500,
        0.0,
    ),
    (
        "Orquesta de bolsillo",
        "sonoteca",
        Clase::Musica,
        None,
        0.0,
        false,
        7_300,
        3_500.0,
    ),
    (
        "Niebla baja",
        "tintaviva",
        Clase::Lora,
        Some("Krea 2"),
        1.25,
        false,
        290,
        0.0,
    ),
    (
        "Dique seco",
        "costa_norte",
        Clase::Imagen,
        Some("Qwen 2.1"),
        0.7,
        false,
        40_800,
        0.0,
    ),
    (
        "Veleta 3B",
        "laboratorio-ola",
        Clase::Chat,
        None,
        0.0,
        false,
        1_900,
        3_000.0,
    ),
];

fn poblar(s: &mut State, filas: &[Fila]) -> Vec<Tarjeta> {
    filas
        .iter()
        .map(
            |&(nombre, autor, clase, base, proporcion, video, mb, millones)| {
                let sitio =
                    if clase == Clase::Imagen || clase == Clase::Lora || clase == Clase::Video {
                        Sitio::Civitai
                    } else {
                        Sitio::HuggingFace
                    };
                let mut t = tarjeta(sitio, nombre, autor, clase, mb * 1_000_000);
                t.base = base.map(str::to_owned);
                t.millones = (millones > 0.0).then_some(millones);
                if proporcion > 0.0 {
                    t.muestras.push(imagen(s, nombre, proporcion, video));
                }
                t
            },
        )
        .collect()
}

fn entrar(s: &mut State, filtros: Filtros) {
    equipo(s);
    s.pantalla = Pantalla::Buscar;
    s.categoria = Some(Category::Modelos);
    s.explorar.filtros = filtros;
    s.explorar.empezado = true;
    s.explorar.sitios = Some(Sitios {
        destinos: vec![
            destino(Programa::LmStudio, "/Users/ola/.lmstudio/models"),
            destino(Programa::ComfyUi, "/Users/ola/ComfyUI/models"),
            destino(Programa::Descargas, "/Users/ola/Downloads/Undaload/Modelos"),
        ],
        ..Sitios::default()
    });
}

fn destino(programa: Programa, raiz: &str) -> Destino {
    Destino {
        programa,
        raiz: PathBuf::from(raiz),
    }
}

fn con_cuentas(s: &mut State) {
    for (sitio, quien) in [
        (Sitio::HuggingFace, "ola-tranquila"),
        (Sitio::Civitai, "ola_tranquila"),
    ] {
        s.preferencias
            .cuentas
            .insert(sitio.id().to_owned(), quien.to_owned());
    }
}

fn llenar(s: &mut State, tarjetas: Vec<Tarjeta>) {
    s.explorar.poner_para_escena(tarjetas);
}

pub(super) fn muro(s: &mut State) {
    entrar(s, Filtros::default());
    con_cuentas(s);
    let tarjetas = poblar(s, &DE_TODO);
    llenar(s, tarjetas);
}

/// Sin cuenta de Civitai: solo lo de Hugging Face, y por qué.
pub(super) fn sin_cuenta(s: &mut State) {
    entrar(s, Filtros::default());
    let mut tarjetas = poblar(s, &DE_TODO);
    tarjetas.retain(|t| t.sitio == Sitio::HuggingFace);
    llenar(s, tarjetas);
}

pub(super) fn chat(s: &mut State) {
    entrar(
        s,
        Filtros {
            clase: Clase::Chat,
            cabe: Some(Equipo { memoria_gib: 24.0 }),
            orden: Orden::MasBajados,
            ..Filtros::default()
        },
    );
    con_cuentas(s);
    let mut tarjetas = Vec::new();
    for (nombre, autor, mb, millones) in [
        ("Faro 8B Instruct", "laboratorio-ola", 4_900, 8_000.0),
        ("Veleta 3B", "laboratorio-ola", 1_900, 3_000.0),
        ("Brújula-14B-Razonamiento-GGUF", "cuantos", 8_600, 14_000.0),
        ("Marinera 20B", "laboratorio-ola", 12_300, 20_000.0),
        ("Gaviota-1.7B-Instruct-2611", "nórdica", 1_050, 1_700.0),
        (
            "Timonel-Coder-24B-Instruct-v0.3-GGUF",
            "cuantos",
            14_700,
            24_000.0,
        ),
        ("Percebe 270M", "costa_norte", 170, 270.0),
        ("Atalaya Visión 7B", "nórdica", 4_300, 7_000.0),
    ] {
        let mut t = tarjeta(
            Sitio::HuggingFace,
            nombre,
            autor,
            Clase::Chat,
            mb * 1_000_000,
        );
        t.millones = Some(millones);
        tarjetas.push(t);
    }
    llenar(s, tarjetas);
}

pub(super) fn cargando(s: &mut State) {
    entrar(s, Filtros::default());
    con_cuentas(s);
    s.explorar.trayendo = true;
}

pub(super) fn sin_red(s: &mut State) {
    entrar(s, Filtros::default());
    con_cuentas(s);
    s.explorar.fallar_para_escena("No se pudo conectar", true);
}

/// Uno contesta y el otro no: lo que hay se ve igual.
pub(super) fn a_medias(s: &mut State) {
    muro(s);
    s.explorar
        .fallar_para_escena("Ahora mismo no da abasto", false);
}

pub(super) fn nada(s: &mut State) {
    entrar(
        s,
        Filtros {
            clase: Clase::Video,
            familia: Some("Wan"),
            cabe: Some(Equipo { memoria_gib: 24.0 }),
            ..Filtros::default()
        },
    );
    con_cuentas(s);
}

const LARGO: &str = "Supermezcla definitiva de paisajes del Cantábrico con niebla, lluvia y faros \
                     (edición de coleccionista, v12.4 final revisada)";
const SIN_ESPACIOS: &str =
    "Supermodeloentrenadocontodaslasolasdelmarquesehanfotografiadoalgunavez-Q4_K_M-imatrix";

/// Los peores nombres, sin tamaño y con una imagen que no llega.
pub(super) fn largo(s: &mut State) {
    entrar(s, Filtros::default());
    con_cuentas(s);
    let mut tarjetas = Vec::new();
    for (i, nombre) in [LARGO, SIN_ESPACIOS, "Y", LARGO, SIN_ESPACIOS]
        .iter()
        .enumerate()
    {
        let clase = if i % 2 == 0 {
            Clase::Imagen
        } else {
            Clase::Chat
        };
        let mut t = tarjeta(Sitio::HuggingFace, nombre, SIN_ESPACIOS, clase, 0);
        t.id = format!("a/{i}");
        t.base = Some(LARGO.to_owned());
        if i == 0 || i == 4 {
            t.muestras
                .push(imagen(s, nombre, if i == 0 { 0.4 } else { 3.0 }, false));
        }
        tarjetas.push(t);
    }
    tarjetas[2].muestras.push(Muestra {
        mini: "https://example.org/no-llega.png".to_owned(),
        ..Muestra::default()
    });
    llenar(s, tarjetas);
}

fn archivo(ruta: &str, pieza: Pieza, tamano: u64) -> Archivo {
    Archivo {
        ruta: ruta.to_owned(),
        url: format!("https://civitai.com/api/download/models/7?a={tamano}"),
        tamano: Some(tamano),
        sha256: Some(format!("{tamano:064x}")),
        git: None,
        pieza,
    }
}

fn opcion(nombre: &str, explicacion: &'static str, archivos: Vec<Archivo>) -> Opcion {
    Opcion {
        nombre: nombre.to_owned(),
        explicacion,
        archivos,
        juntos: false,
        recomendada: false,
        con_codigo: false,
    }
}

fn version(nombre: &str, base: &str, muestras: Vec<Muestra>, opciones: Vec<Opcion>) -> Version {
    Version {
        id: nombre.to_owned(),
        nombre: nombre.to_owned(),
        base: Some(base.to_owned()),
        fecha: Some(1_796_000_000),
        disparadores: Vec::new(),
        novedades: Escrito::Nada,
        muestras,
        opciones,
        cerrada: None,
    }
}

const DESCRIPCION: &str = "Un estilo de acuarela sobre papel grueso, con bordes que se corren y mucho \
    blanco sin pintar. Está entrenado con **ilustraciones propias** de costas del norte en invierno.\n\n\
    Funciona mejor con frases cortas y una sola figura. Si los colores salen apagados, sube un poco \
    la fuerza: entre 0,7 y 0,9 suele ir bien. Con retratos conviene bajarla a 0,5.\n\n\
    Las versiones anteriores siguen disponibles por si alguien las prefiere, pero esta corrige las \
    manchas grises que aparecían en los cielos y respeta mejor el blanco del papel.";

/// Un añadido de estilo, con sus ejemplos y las palabras que lo activan.
fn de_imagen(s: &mut State) -> (Tarjeta, Ficha) {
    let muestras: Vec<Muestra> = [
        ("Puerto nevado", 0.75),
        ("Barcas al sol", 1.5),
        ("Faro de invierno", 1.0),
        ("Calle con lluvia", 0.66),
        ("Gaviotas", 1.33),
        ("Marea baja", 1.78),
        ("Taller", 0.8),
    ]
    .iter()
    .enumerate()
    .map(|(i, (nombre, p))| imagen(s, nombre, *p, i == 4))
    .collect();
    let mut t = tarjeta(
        Sitio::Civitai,
        "Acuarela de invierno",
        "tintaviva",
        Clase::Lora,
        228_000_000,
    );
    t.base = Some("SDXL 1.0".to_owned());
    t.muestras = muestras[..1].to_vec();
    t.licencia = Licencia {
        nombre: "La que pone su autor en Civitai".to_owned(),
        permite: vec![
            "Puedes vender las imágenes que hagas",
            "El modelo no se puede vender",
            "Tienes que decir quién lo ha hecho",
            "Puedes repartir mezclas hechas con él, con estas mismas normas",
        ],
        texto: Some(t.web.clone()),
    };
    let mut una = opcion(
        "fp16",
        "El de siempre: sin pérdida que se vea",
        vec![archivo(
            "acuarela_invierno_v3.safetensors",
            Pieza::Lora,
            228_000_000,
        )],
    );
    una.recomendada = true;
    let mut tercera = version("v3", "SDXL 1.0", muestras, vec![una.clone()]);
    tercera.disparadores = [
        "acuarela",
        "papel mojado",
        "borde corrido",
        "tintaviva estilo",
    ]
    .map(str::to_owned)
    .to_vec();
    let ficha = Ficha {
        tarjeta: t.clone(),
        descripcion: Escrito::Markdown(DESCRIPCION.to_owned()),
        etiquetas: ["acuarela", "invierno", "estilo"]
            .map(str::to_owned)
            .to_vec(),
        comentarios: Some(38),
        versiones: vec![tercera, version("v2", "Pony", Vec::new(), vec![una])],
    };
    (t, ficha)
}

/// Uno de conversar, con sus compresiones.
fn de_chat() -> (Tarjeta, Ficha) {
    let mut t = tarjeta(
        Sitio::HuggingFace,
        "Faro 8B Instruct",
        "laboratorio-ola",
        Clase::Chat,
        4_900_000_000,
    );
    t.millones = Some(8_030.0);
    t.base = Some("Faro-8B".to_owned());
    let gguf = |nombre: &str, que, mb: u64| {
        let ruta = format!("Faro-8B-Instruct-{nombre}.gguf");
        opcion(
            nombre,
            que,
            vec![archivo(&ruta, Pieza::Modelo, mb * 1_000_000)],
        )
    };
    let mut opciones = vec![
        gguf("Q2_K", "Lo más pequeño: se equivoca bastante más", 3_180),
        gguf(
            "Q4_K_M",
            "Equilibrado: el que usa casi todo el mundo",
            4_920,
        ),
        gguf("Q6_K", "Más fiel al original, ocupa más", 6_600),
        gguf("Q8_0", "Casi igual que el original", 8_540),
        gguf("BF16", "El original, sin comprimir", 16_070),
    ];
    opciones[2].recomendada = true;
    let mut v = version("Revisión aaaaaaa", "Faro-8B", Vec::new(), opciones);
    v.fecha = Some(1_795_000_000);
    let ficha = Ficha {
        tarjeta: t.clone(),
        descripcion: Escrito::Markdown(
            "Un modelo de conversación pequeño, entrenado sobre todo en español y portugués. \
             Sigue bien instrucciones largas y resume textos de varias páginas."
                .to_owned(),
        ),
        etiquetas: vec!["conversación".to_owned(), "español".to_owned()],
        comentarios: None,
        versiones: vec![v],
    };
    (t, ficha)
}

fn abrir(s: &mut State, t: Tarjeta, contenido: Contenido) {
    let t = Arc::new(t);
    explorar::abrir_para_escena(s, t, contenido);
}

fn con_ficha(s: &mut State, (t, ficha): (Tarjeta, Ficha)) {
    abrir(s, t, Contenido::Esta(Box::new(ficha)));
}

pub(super) fn ficha_imagen(s: &mut State) {
    muro(s);
    let ficha = de_imagen(s);
    con_ficha(s, ficha);
}

pub(super) fn ficha_chat(s: &mut State) {
    chat(s);
    con_ficha(s, de_chat());
}

pub(super) fn ficha_llega(s: &mut State) {
    muro(s);
    let (t, _) = de_imagen(s);
    abrir(s, t, Contenido::Llega);
}

pub(super) fn ficha_fallo(s: &mut State) {
    muro(s);
    let (t, _) = de_imagen(s);
    abrir(
        s,
        t,
        Contenido::Fallo("La fuente no responde ahora mismo".to_owned()),
    );
}

/// Sus ejemplos aún no han llegado.
pub(super) fn ficha_esperando(s: &mut State) {
    let url = con_ejemplo(s, |_| {});
    s.caratulas.poner_ejemplo_cargando(&url);
}

/// Y no van a llegar.
pub(super) fn ficha_sin_ejemplo(s: &mut State) {
    let url = con_ejemplo(s, |_| {});
    s.caratulas.poner_ejemplo_fallido(&url);
}

/// El que se ve está marcado para adultos, y el candado está echado.
pub(super) fn ficha_tapada(s: &mut State) {
    con_ejemplo(s, |m| m.adulta = true);
    s.preferencias.con_candado = true;
}

fn con_ejemplo(s: &mut State, cambiar: impl Fn(&mut Muestra)) -> String {
    muro(s);
    let (t, mut ficha) = de_imagen(s);
    let suya = &mut ficha.versiones[0].muestras[0];
    // La de la escena ya está puesta.
    suya.grande = "https://image.civitai.com/muestra/otra.jpeg".to_owned();
    suya.mini.clone_from(&suya.grande);
    cambiar(suya);
    let url = suya.grande.clone();
    con_ficha(s, (t, ficha));
    url
}

pub(super) fn ficha_condiciones(s: &mut State) {
    chat(s);
    s.preferencias.cuentas.clear();
    let (mut t, mut f) = de_chat();
    t.condiciones = Some(Condiciones::ConPermiso);
    t.licencia = Licencia {
        nombre: "faro-community".to_owned(),
        permite: vec!["Puedes usarlo, con las normas que pone quien lo ha hecho"],
        texto: Some(t.web.clone()),
    };
    f.tarjeta = t.clone();
    con_ficha(s, (t, f));
}

pub(super) fn ficha_sin_disco(s: &mut State) {
    chat(s);
    if let Some(sitios) = &mut s.explorar.sitios {
        sitios.falta_disco = Some("NVME".to_owned());
    }
    con_ficha(s, de_chat());
}

pub(super) fn ficha_pickle(s: &mut State) {
    muro(s);
    let (t, mut f) = de_imagen(s);
    let v = &mut f.versiones[0];
    v.opciones[0].archivos[0].ruta = "acuarela_invierno.ckpt".to_owned();
    con_ficha(s, (t, f));
}

pub(super) fn ficha_cerrada(s: &mut State) {
    muro(s);
    let (t, mut f) = de_imagen(s);
    f.versiones[0].cerrada = Some("De momento, su autor solo la da a quien paga en Civitai");
    con_ficha(s, (t, f));
}

/// La misma ficha con la descarga por donde diga `fase`.
fn bajando(s: &mut State, fase: Fase, progreso: f64) -> String {
    chat(s);
    con_ficha(s, de_chat());
    let clave = bajar::de_prueba(s, fase);
    let id = s.explorar.bajadas[&clave]
        .que
        .ids()
        .next()
        .unwrap_or_default();
    s.transferencias.push(Transferencia {
        infohash: id.clone(),
        nombre: "Faro-8B-Instruct-Q6_K.gguf".to_owned(),
        progreso,
        estado: if progreso < 100.0 {
            EstadoDescarga::Descargando
        } else {
            EstadoDescarga::Completada
        },
        tamano: Some(6 * GB + 600_000_000),
        motor: EngineKind::Directa,
        velocidad: (progreso < 100.0).then_some(48_000_000),
        restante: (progreso < 100.0).then_some(78),
        ruta: None,
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    });
    s.preferencias
        .proyectos
        .insert(id.clone(), "Faro 8B Instruct · Q6_K".to_owned());
    id
}

pub(super) fn ficha_bajando(s: &mut State) {
    bajando(s, Fase::Bajando, 43.0);
}

pub(super) fn ficha_lista(s: &mut State) {
    bajando(s, Fase::Listo(Programa::LmStudio), 100.0);
}

pub(super) fn ficha_dudosa(s: &mut State) {
    bajando(s, Fase::SinGarantias, 100.0);
}

pub(super) fn ficha_no_pudo(s: &mut State) {
    let motivo = "Uno de sus archivos ha cambiado desde que se eligió. Vuelve a abrir su ficha";
    bajando(s, Fase::Fallo(motivo.to_owned()), 100.0);
}

fn parada(s: &mut State, que: Que) -> String {
    let id = bajando(s, Fase::Bajando, 12.0);
    if let Some(t) = s.transferencias.last_mut() {
        t.estado = EstadoDescarga::Error;
        t.velocidad = None;
        t.restante = None;
    }
    let falta = Falta {
        sitio: Sitio::HuggingFace,
        que,
    };
    s.motivos.insert(id.clone(), falta.frase());
    let pagina = Some("https://huggingface.co/laboratorio-ola/Faro-8B-Instruct".to_owned());
    s.faltas.insert(id.clone(), (falta, pagina));
    id
}

pub(super) fn ficha_falta_cuenta(s: &mut State) {
    parada(s, Que::Condiciones);
}

/// Lo mismo visto desde Descargas.
pub(super) fn descarga_falta_cuenta(s: &mut State) {
    let id = parada(s, Que::Caducada);
    s.pantalla = Pantalla::Descargas;
    s.descarga_abierta = Some(id);
}

fn cuadro(s: &mut State, sitio: Sitio, clave: &str, comprobando: bool, fallo: Option<&str>) {
    equipo(s);
    s.pantalla = Pantalla::Ajustes;
    s.dialogo = Some(Dialogo::Cuenta {
        sitio,
        clave: TextEdit::new(clave).secure(),
        comprobando,
        fallo: fallo.map(str::to_owned),
    });
}

pub(super) fn cuenta(s: &mut State) {
    cuadro(s, Sitio::HuggingFace, "", false, None);
}

pub(super) fn cuenta_comprobando(s: &mut State) {
    cuadro(s, Sitio::Civitai, "0123456789abcdef", true, None);
}

pub(super) fn cuenta_fallo(s: &mut State) {
    let motivo = "Hugging Face no reconoce esa clave. Cópiala otra vez o crea una nueva";
    cuadro(s, Sitio::HuggingFace, "hf_0123456789", false, Some(motivo));
}

/// El apartado de Ajustes: una conectada con algo que decir y otra sin conectar.
pub(super) fn cuentas(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Ajustes;
    s.preferencias.cuentas.insert(
        Sitio::HuggingFace.id().to_owned(),
        "ola-tranquila".to_owned(),
    );
    s.avisos_de_cuentas.insert(
        Sitio::HuggingFace,
        "Esta clave no puede leer modelos con condiciones: crea otra desde aquí",
    );
    s.preferencias.cuentas_web.insert("vimeo.com".to_owned());
}

/// Buscar modelos con palabras, sin la cuenta de Civitai.
/// Un modelo de Civitai encontrado al buscar, con su ficha al lado: cinco versiones, sus ejemplos y lo que cuenta su autor.
pub(super) fn resultado_civitai(s: &mut State) {
    con_un_resultado(s, |_| {});
}

/// La misma, ocupando el panel.
pub(super) fn resultado_civitai_entera(s: &mut State) {
    resultado_civitai(s);
    s.entera_desde = Some(true);
}

/// Recién abierta: solo se sabe lo de la búsqueda.
pub(super) fn resultado_civitai_llega(s: &mut State) {
    resultado_civitai(s);
    if let Some(a) = &mut s.explorar.ficha {
        a.contenido = Contenido::Llega;
        a.leidos.clear();
        let mut t = Tarjeta::clone(&a.tarjeta);
        t.muestras.clear();
        a.tarjeta = Arc::new(t);
    }
}

/// Lo que cuenta está en inglés, y este Mac sabe traducir.
pub(super) fn resultado_civitai_en_ingles(s: &mut State) {
    con_un_resultado(s, |f| {
        f.descripcion = Escrito::Html(
            "<h2>How to use it</h2><p>This is a <strong>watercolour style</strong> on thick paper, and it works best \
             with short prompts and a single figure in the frame.</p><ul><li>Strength between 0.7 and 0.9</li><li>For \
             portraits, lower it to 0.5</li></ul><p>There is more on <a href=\"https://example.org\">my page</a>.</p>"
                .to_owned(),
        );
    });
    s.lengua = crate::lengua::DelMac::de_muestra(undaload_engines::lengua::Idiomas::default());
}

/// La de más peso: doscientos ejemplos, y uno de cada diez es un vídeo.
pub(super) fn carga_ejemplos(s: &mut State) {
    let muestras: Vec<Muestra> = (0..200)
        .map(|i| {
            let proporcion = [0.75, 1.5, 1.0, 0.66, 1.78][i % 5];
            imagen(s, &format!("Estudio {i}"), proporcion, i % 10 == 9)
        })
        .collect();
    con_un_resultado(s, |f| f.versiones[0].muestras.clone_from(&muestras));
    s.entera_desde = Some(true);
}

fn con_un_resultado(s: &mut State, cambiar: impl Fn(&mut Ficha)) {
    let (t, mut ficha) = de_imagen(s);
    let una = ficha.versiones[0].opciones.clone();
    for (nombre, base) in [
        ("v1", "SDXL 1.0"),
        ("v1 ligera", "SD 1.5"),
        ("de prueba", "Flux.1 D"),
    ] {
        ficha
            .versiones
            .push(version(nombre, base, Vec::new(), una.clone()));
    }
    ficha.versiones[0].novedades = Escrito::Html(
        "<p>Corrige las manchas grises de los cielos y respeta mejor el blanco del papel.</p>"
            .to_owned(),
    );
    cambiar(&mut ficha);
    let encontrados: Vec<_> = ["v3", "v2", "v1"]
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let mut r = super::resultado(
                &format!("{} · {v}", t.nombre),
                undaload_sources::SourceKind::Civitai,
                Category::Modelos,
                0,
                0,
            );
            r.hit.infohash = None;
            r.hit.magnet = None;
            r.hit.seeders = None;
            r.hit.leechers = None;
            r.hit.size = Some(228_000_000);
            r.hit.category_code = Some("LORA".to_owned());
            r.hit.source_url = Some(t.web.clone());
            r.hit.descarga_directa = Some(format!(
                "https://civitai.com/api/download/models/{}",
                900 - i
            ));
            r.hit.procedencia.autor = Some(t.autor.clone());
            r
        })
        .collect();
    super::con_busqueda(
        s,
        "acuarela",
        encontrados.clone(),
        crate::state::Respuesta::Lista(encontrados.len()),
    );
    con_cuentas(s);
    super::equipo(s);
    s.categoria = Some(Category::Modelos);
    s.abrir_ficha(&encontrados[0]);
    let contenido = Contenido::Esta(Box::new(ficha));
    explorar::poner_la_del_resultado(s, encontrados[0].clave(), t, None, contenido);
}

pub(super) fn buscar_sin_cuenta(s: &mut State) {
    super::modelo_hugging_face(s);
    s.abierto = None;
}

/// El mismo modelo de conversación, encontrado al buscar en Hugging Face.
fn en_hugging_face(s: &mut State) -> crate::state::Resultado {
    super::programas(s);
    let faro = super::del_catalogo(
        undaload_sources::SourceKind::HuggingFace,
        "laboratorio-ola",
        "Faro-8B-Instruct-GGUF",
        "",
    );
    super::abrir_del_catalogo(
        s,
        faro,
        "main",
        vec![super::adjunto("Faro-8B-Instruct-Q4_K_M.gguf", 4_800)],
    );
    s.consulta = TextEdit::new("faro 8b");
    s.categoria = Some(Category::Modelos);
    con_cuentas(s);
    super::equipo(s);
    let r = s.abierto.clone().expect("la que se acaba de abrir");
    s.resultados.retain(|otro| otro.clave() == r.clave());
    s.reagrupar();
    r
}

pub(super) fn resultado_huggingface(s: &mut State) {
    let r = en_hugging_face(s);
    let (t, ficha) = de_chat();
    explorar::poner_la_del_resultado(s, r.clave(), t, None, Contenido::Esta(Box::new(ficha)));
}

pub(super) fn resultado_huggingface_entera(s: &mut State) {
    resultado_huggingface(s);
    s.entera_desde = Some(true);
}
