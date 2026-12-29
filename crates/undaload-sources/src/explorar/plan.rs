//! Qué archivos hacen falta de un modelo, y ninguno más.
//!
//! Un repositorio de Hugging Face suele traer el mismo modelo en varios tamaños y formatos, además de
//! fotos y ejemplos. Aquí se separa en [`Opcion`]es: cada una es un modelo entero, con sus trozos y lo que
//! necesita al lado, y una se recomienda para este Mac.

use super::Clase;
use super::cabe::{self, Encaje, Equipo};
use crate::magnet::encode_component;

/// Qué papel tiene un archivo: de eso depende en qué carpeta lo busca cada programa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pieza {
    /// El modelo entero, en un archivo.
    Modelo,
    /// Solo la parte que dibuja, sin sus codificadores.
    Difusion,
    /// Un añadido de estilo.
    Lora,
    /// Una guía.
    ControlNet,
    /// La que pasa los números a imagen.
    Vae,
    /// La que entiende el texto.
    Codificador,
    /// La que entiende las imágenes.
    Vision,
    /// La que amplía.
    Ampliador,
    /// Lo que acompaña: ajustes y vocabulario.
    Ajustes,
}

/// Un archivo que hay que bajar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archivo {
    /// Dónde está dentro del repositorio, con sus carpetas.
    pub ruta: String,
    /// De dónde se baja.
    pub url: String,
    /// Lo que ocupa.
    pub tamano: Option<u64>,
    /// Su SHA-256, si el sitio lo publica.
    pub sha256: Option<String>,
    /// De los archivos pequeños de Hugging Face, su huella de git.
    pub git: Option<String>,
    /// Qué papel tiene.
    pub pieza: Pieza,
}

impl Archivo {
    /// Su nombre, sin carpetas.
    #[must_use]
    pub fn nombre(&self) -> &str {
        self.ruta.rsplit('/').next().unwrap_or(&self.ruta)
    }

    /// ¿Es de los que al abrirse pueden ejecutar algo?
    #[must_use]
    pub fn es_pickle(&self) -> bool {
        es_pickle(&self.ruta)
    }
}

/// Algo que se puede bajar y funciona por sí solo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opcion {
    /// Cómo se llama: `Q4_K_M`, «Completo»…
    pub nombre: String,
    /// Qué la distingue, en palabras.
    pub explicacion: &'static str,
    /// Todo lo que hay que bajar.
    pub archivos: Vec<Archivo>,
    /// Es un repositorio entero: sus archivos tienen que seguir juntos y con sus carpetas.
    pub juntos: bool,
    /// Es la que conviene en este Mac.
    pub recomendada: bool,
    /// Los programas que lo abren ejecutan para ello código que su autor ha puesto al lado. No se baja.
    pub con_codigo: bool,
}

impl Opcion {
    /// Lo que ocupa entera, si se sabe de todos sus archivos.
    #[must_use]
    pub fn tamano(&self) -> Option<u64> {
        self.archivos.iter().map(|a| a.tamano).sum()
    }

    /// ¿Lleva algo que pueda ejecutar otra cosa al abrirse?
    #[must_use]
    pub fn con_pickle(&self) -> bool {
        self.archivos.iter().any(Archivo::es_pickle)
    }

    /// ¿Cabe en este Mac?
    #[must_use]
    pub fn encaje(&self, clase: Clase, equipo: Option<Equipo>) -> Encaje {
        equipo.map_or(Encaje::NoSeSabe, |e| {
            cabe::encaje(clase, self.en_memoria(), e)
        })
    }

    /// Lo que está a la vez en la memoria. Los dos de una pareja se turnan: cuenta el mayor.
    fn en_memoria(&self) -> Option<u64> {
        let de = |cual: Ruido| -> Option<u64> {
            let suyos = self
                .archivos
                .iter()
                .filter(|a| ruido(&a.ruta) == Some(cual));
            suyos.map(|a| a.tamano).sum()
        };
        let turnan = de(Ruido::Alto)?.min(de(Ruido::Bajo)?);
        Some(self.tamano()?.saturating_sub(turnan))
    }

    /// Si es de los que van en pareja, como los de Wan 2.2.
    #[must_use]
    pub fn pareja(&self) -> Option<Pareja> {
        let hay = |cual| self.archivos.iter().any(|a| ruido(&a.ruta) == Some(cual));
        match (hay(Ruido::Alto), hay(Ruido::Bajo)) {
            (true, true) => Some(Pareja::Entera),
            (true, false) => Some(Pareja::Falta(Ruido::Bajo)),
            (false, true) => Some(Pareja::Falta(Ruido::Alto)),
            (false, false) => None,
        }
    }
}

/// Un vídeo se hace entre dos modelos: con uno se empieza, cuando casi todo es ruido, y con el otro se acaba.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ruido {
    /// El que empieza.
    Alto,
    /// El que termina.
    Bajo,
}

/// Cómo está una pareja.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pareja {
    /// Van los dos.
    Entera,
    /// Solo hay uno de ese tamaño, y falta este.
    Falta(Ruido),
}

/// Cuál de los dos es, por su nombre: `…high_noise…`, `…LowNoise…`.
fn ruido(ruta: &str) -> Option<Ruido> {
    let nombre = llano(ruta.rsplit('/').next().unwrap_or(ruta));
    match (nombre.contains("highnoise"), nombre.contains("lownoise")) {
        (true, false) => Some(Ruido::Alto),
        (false, true) => Some(Ruido::Bajo),
        _ => None,
    }
}

/// La ruta sin decir cuál de los dos es: la misma en la pareja.
fn sin_ruido(ruta: &str) -> String {
    let mut ruta = ruta.to_owned();
    for cual in ["high", "low"] {
        for raya in ["_", "-", ""] {
            let palabra = format!("{cual}{raya}noise");
            while let Some(i) = ruta.to_ascii_lowercase().find(&palabra) {
                // Con la raya de detrás o, si acaba ahí, con la de delante.
                let fin = i + palabra.len();
                let detras = ruta[fin..].starts_with(['_', '-']);
                let delante = !detras && ruta[..i].ends_with(['_', '-']);
                ruta.replace_range(i - usize::from(delante)..fin + usize::from(detras), "");
            }
        }
    }
    ruta
}

const PICKLES: [&str; 5] = [".bin", ".pt", ".pth", ".ckpt", ".pkl"];

/// ¿Es, por su nombre, de los que al abrirse pueden ejecutar algo?
#[must_use]
pub fn es_pickle(ruta: &str) -> bool {
    let ruta = ruta.to_ascii_lowercase();
    // Los de whisper.cpp también acaban en `.bin`, y solo llevan números.
    PICKLES.iter().any(|e| ruta.ends_with(e)) && !es_ggml(&ruta)
}

fn es_ggml(ruta: &str) -> bool {
    let nombre = ruta.rsplit('/').next().unwrap_or(ruta);
    nombre.starts_with("ggml-") && nombre.ends_with(".bin")
}

/// Un archivo del árbol de un repositorio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hoja {
    pub ruta: String,
    pub tamano: Option<u64>,
    pub sha256: Option<String>,
    pub git: Option<String>,
}

/// Complementos de otro modelo, no el modelo.
const COMPLEMENTOS: [&str; 6] = ["mmproj", "mtp", "dflash", "draft", "imatrix", "speculative"];

/// Lo que acompaña a un modelo y no lo dice delante: un añadido, su vocabulario, un parche o una de sus piezas. Con su
/// compresión en el nombre es un modelo entero que se llama así.
const SUELTOS: [&str; 9] = [
    "lora",
    "adapter",
    "vocab",
    "direction",
    "patch",
    "dspark",
    "audio",
    "vision",
    "encoder",
];

/// ¿Es un GGUF que por sí solo no conversa ni dibuja?
fn es_complemento(ruta: &str) -> bool {
    let nombre = ruta.rsplit('/').next().unwrap_or(ruta).to_ascii_lowercase();
    COMPLEMENTOS.iter().any(|c| nombre.contains(c)) || es_suelto(ruta)
}

fn es_suelto(ruta: &str) -> bool {
    let nombre = ruta.rsplit('/').next().unwrap_or(ruta).to_ascii_lowercase();
    let lleva = |cuales: &[&str]| {
        nombre
            .trim_end_matches(".gguf")
            .split(['-', '_', '.'])
            .any(|p| cuales.contains(&p))
    };
    match bits(&compresion(ruta)) {
        None => lleva(&SUELTOS),
        // Un añadido no se comprime; un modelo que ya lo lleva mezclado, sí.
        Some(16..) => lleva(&["lora", "adapter"]),
        Some(_) => false,
    }
}

/// ¿Es el código que hace falta ejecutar para abrir un repositorio? Lo busca Transformers en la raíz.
fn es_codigo(ruta: &str) -> bool {
    !ruta.contains('/')
        && ruta.ends_with(".py")
        && [
            "modeling_",
            "configuration_",
            "tokenization_",
            "processing_",
        ]
        .iter()
        .any(|p| ruta.starts_with(p))
}

/// Carpetas con el mismo modelo para otros programas, o con nada que haga falta.
const APARTE: [&str; 15] = [
    "onnx",
    "openvino",
    "coreml",
    "tflite",
    "flax",
    "tensorflow",
    "original",
    "assets",
    "images",
    "examples",
    "samples",
    "docs",
    "metal",
    "runs",
    "logs",
];

/// Lo que se puede bajar de `repo` en `revision`.
pub(crate) fn opciones(
    repo: &str,
    revision: &str,
    clase: Clase,
    hojas: &[Hoja],
    equipo: Option<Equipo>,
) -> Vec<Opcion> {
    let arma = |h: &Hoja, pieza: Pieza| Archivo {
        url: format!(
            "https://huggingface.co/{repo}/resolve/{revision}/{}",
            h.ruta
                .split('/')
                .map(encode_component)
                .collect::<Vec<_>>()
                .join("/")
        ),
        ruta: h.ruta.clone(),
        tamano: h.tamano,
        sha256: h.sha256.clone(),
        git: h.git.clone(),
        pieza,
    };
    let llana = |h: &Hoja| h.ruta.to_ascii_lowercase();
    let sirven: Vec<&Hoja> = hojas
        .iter()
        .filter(|h| {
            let ruta = h.ruta.to_ascii_lowercase();
            !ruta.starts_with('.')
                && !ruta
                    .rsplit_once('/')
                    .is_some_and(|(c, _)| c.split('/').any(|t| APARTE.contains(&t)))
        })
        .collect();

    let mut salida = Vec::new();
    // GGUF: cada compresión es una opción, con todos sus trozos.
    let ggufs: Vec<&Hoja> = sirven
        .iter()
        .copied()
        .filter(|h| llana(h).ends_with(".gguf"))
        .collect();
    let carpeta = |ruta: &str| ruta.split_once('/').map(|(c, _)| c.to_owned());
    // Con varios modelos por carpetas, la que está con el suyo.
    let mirada = |de: &str| {
        let suyas = ggufs.iter().filter(|h| llana(h).contains("mmproj"));
        suyas.min_by_key(|h| {
            let ruta = llana(h);
            // La de 16 bits no pierde nada y ocupa la mitad que la de 32.
            let gusto = match () {
                () if ruta.contains("bf16") => 1,
                () if ruta.contains("f16") => 0,
                () if ruta.contains("f32") => 3,
                () => 2,
            };
            (carpeta(&h.ruta) != carpeta(de), gusto, h.tamano)
        })
    };
    // «MTP» en todos los nombres es que lo llevan dentro, no que falte el modelo.
    let solo_dentro = ggufs.iter().all(|h| es_complemento(&h.ruta));
    let mut grupos: Vec<(String, Vec<&Hoja>)> = Vec::new();
    for h in &ggufs {
        let sobra = if solo_dentro {
            es_suelto(&h.ruta) || !llana(h).contains("mtp") || llana(h).contains("mmproj")
        } else {
            es_complemento(&h.ruta)
        };
        if sobra {
            continue;
        }
        let tronco = sin_ruido(sin_trozo(&h.ruta));
        match grupos.iter_mut().find(|(t, _)| *t == tronco) {
            Some((_, suyos)) => suyos.push(h),
            None => grupos.push((tronco, vec![h])),
        }
    }
    let nombres: Vec<String> = grupos.iter().map(|(t, _)| compresion(t)).collect();
    for ((tronco, suyos), nombre) in grupos.iter().zip(&nombres) {
        if !entero(suyos) {
            continue;
        }
        let repetido = nombres.iter().filter(|n| *n == nombre).count() > 1;
        let solo = tronco.rsplit('/').next().unwrap_or(tronco);
        let papel = match clase {
            Clase::Imagen | Clase::Video | Clase::Adultos => Pieza::Difusion,
            _ => Pieza::Modelo,
        };
        let mut archivos: Vec<Archivo> = suyos.iter().map(|h| arma(h, papel)).collect();
        archivos.extend(mirada(tronco).map(|h| arma(h, Pieza::Vision)));
        salida.push(Opcion {
            nombre: if repetido || nombre.is_empty() {
                solo.trim_end_matches(".gguf").to_owned()
            } else {
                nombre.clone()
            },
            explicacion: que_se_pierde(nombre),
            archivos,
            juntos: false,
            recomendada: false,
            con_codigo: false,
        });
    }
    salida.sort_by_key(Opcion::tamano);

    if salida.is_empty() {
        salida = sin_comprimir(&sirven, clase, &arma);
        recomendar(&mut salida, clase, equipo, |_| true);
    } else {
        let suyo = el_del_repositorio(repo, &salida);
        // Uno que no dice cómo va comprimido no se puede comparar con los que sí.
        let lo_dicen = salida.iter().any(|o| bits_de(o).is_some());
        recomendar(&mut salida, clase, equipo, |o| {
            suyo.as_deref() == Some(&*modelo_de(o)) && (!lo_dicen || bits_de(o).is_some())
        });
    }
    salida
}

/// De qué modelo es, por su nombre sin la compresión.
fn modelo_de(o: &Opcion) -> String {
    let archivo = sin_trozo(&o.archivos[0].ruta);
    let nombre = sin_ruido(archivo.rsplit('/').next().unwrap_or(archivo));
    let nombre = nombre.trim_end_matches(".gguf").to_ascii_uppercase();
    let compresion = llano(&compresion(&nombre));
    // Algunos dicen además los bits de media: «3.84bpw».
    let partes = nombre.split('-').filter(|p| !p.ends_with("BPW"));
    let junto: String = partes.map(llano).collect();
    junto.replacen(&compresion, "", 1)
}

/// Solo sus letras y sus números.
fn llano(nombre: &str) -> String {
    nombre
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Un repositorio puede traer varios modelos: el suyo es el que se llama como él o, si no lo dice ninguno, el que viene en
/// la mitad de los tamaños o más. Entre varios que no se distinguen, no se elige.
fn el_del_repositorio(repo: &str, opciones: &[Opcion]) -> Option<String> {
    let modelos: Vec<String> = opciones.iter().map(modelo_de).collect();
    let repo = llano(repo.rsplit('/').next().unwrap_or(repo));
    let se_llama_igual = |m: &&String| !m.is_empty() && repo.starts_with(m.as_str());
    let cuantos = |m: &String| modelos.iter().filter(|o| *o == m).count();
    let de_la_mayoria = |m: &&String| {
        let suyos = cuantos(m);
        suyos * 2 >= modelos.len() && modelos.iter().all(|o| o == *m || cuantos(o) < suyos)
    };
    modelos
        .iter()
        .filter(se_llama_igual)
        // «Obra» y «Obra Mini» empiezan igual: el que más se parece.
        .max_by_key(|m| m.len())
        .or_else(|| modelos.iter().find(de_la_mayoria))
        .cloned()
}

/// Cómo se llama el repositorio entero.
const COMPLETO: &str = "Completo";

/// Lo que no viene en GGUF: un repositorio que se usa entero, o archivos sueltos.
fn sin_comprimir(
    sirven: &[&Hoja],
    clase: Clase,
    arma: &impl Fn(&Hoja, Pieza) -> Archivo,
) -> Vec<Opcion> {
    let de = |h: &Hoja| h.ruta.to_ascii_lowercase();
    let hay = |ruta: &str| sirven.iter().any(|h| h.ruta == ruta);
    let es_safetensors = |h: &&&Hoja| de(h).ends_with(".safetensors");
    let con_seguros = sirven.iter().any(|h| de(h).ends_with(".safetensors"));
    let pesos: Vec<&Hoja> = sirven
        .iter()
        .filter(|h| {
            if con_seguros {
                es_safetensors(h)
            } else {
                es_pickle(&h.ruta) || es_ggml(&de(h))
            }
        })
        // El entrenamiento a medias y sus ajustes no son el modelo.
        .filter(|h| {
            !["optimizer", "training_args", "scheduler.pt", "rng_state"]
                .iter()
                .any(|n| de(h).contains(n))
        })
        .copied()
        .collect();
    let en_raiz = |h: &&&Hoja| !h.ruta.contains('/');
    let suelta = |h: &Hoja, nombre: String| Opcion {
        nombre,
        explicacion: "Un solo archivo",
        archivos: vec![arma(h, papel(&de(h), clase))],
        juntos: false,
        recomendada: false,
        con_codigo: false,
    };
    let sin_extension = |h: &Hoja| {
        let nombre = h.ruta.rsplit('/').next().unwrap_or(&h.ruta);
        nombre
            .rsplit_once('.')
            .map_or(nombre, |(n, _)| n)
            .to_owned()
    };
    // Un trozo no es un modelo: van todos, con el índice que dice qué hay en cada uno.
    let sueltas = || -> Vec<Opcion> {
        let mut grupos: Vec<Vec<&Hoja>> = Vec::new();
        let de_quien = |h: &Hoja| sin_ruido(sin_trozo(&h.ruta));
        for h in &pesos {
            let suyo = |g: &&mut Vec<&Hoja>| de_quien(g[0]) == de_quien(h);
            match grupos.iter_mut().find(suyo) {
                Some(g) => g.push(h),
                None => grupos.push(vec![h]),
            }
        }
        grupos.retain(|g| entero(g));
        grupos
            .into_iter()
            .map(|g| match g[..] {
                [h] => suelta(h, sin_extension(h)),
                [a, b] if trozo(&a.ruta).is_none() => Opcion {
                    archivos: vec![arma(a, papel(&de(a), clase)), arma(b, papel(&de(b), clase))],
                    ..suelta(a, sin_ruido(&sin_extension(a)))
                },
                _ => {
                    let tronco = de_quien(g[0]);
                    let suyos: Vec<String> = g
                        .iter()
                        .map(|h| format!("{}.safetensors.index.json", sin_trozo(&h.ruta)))
                        .collect();
                    let indice = sirven.iter().filter(|h| suyos.contains(&h.ruta));
                    let pesos = g.iter().map(|h| arma(h, papel(&de(h), clase)));
                    Opcion {
                        nombre: tronco.trim_start_matches('/').to_owned(),
                        explicacion: "Con todas sus piezas, para programas que lo abren entero",
                        archivos: pesos
                            .chain(indice.map(|h| arma(h, Pieza::Ajustes)))
                            .collect(),
                        juntos: true,
                        recomendada: false,
                        con_codigo: false,
                    }
                }
            })
            .collect()
    };
    let por_carpetas = por_carpetas(&pesos, sirven);
    let por_piezas = hay("model_index.json") || por_carpetas;
    let con_ajustes = hay("config.json") && !clase.es_complemento();
    // Con los pesos en una carpeta y los ajustes fuera no se sabe qué va con qué.
    if !por_piezas && (!con_ajustes || !pesos.iter().any(|h| !h.ruta.contains('/'))) {
        // Con ajustes y muchos archivos es uno repartido a su manera, y sueltos no sirven.
        return if con_ajustes && pesos.len() > 20 {
            Vec::new()
        } else {
            sueltas()
        };
    }

    // Entero: sus pesos, sin las copias, y los ajustes y vocabularios que van con ellos.
    let del_conjunto: Vec<&Hoja> = if por_piezas {
        let dentro: Vec<&Hoja> = pesos
            .iter()
            .filter(|h| h.ruta.contains('/'))
            .copied()
            .collect();
        sin_copias(&dentro)
    } else {
        let fuera: Vec<&Hoja> = pesos.iter().filter(en_raiz).copied().collect();
        // Mistral publica además el modelo entero con otro nombre.
        let con_nombre = fuera.iter().any(|h| de(h).starts_with("model"));
        let fuera: Vec<&Hoja> = fuera
            .into_iter()
            .filter(|h| !(con_nombre && de(h).starts_with("consolidated")))
            .collect();
        sin_copias(&fuera)
    };
    let mut salida = Vec::new();
    if !del_conjunto.is_empty() {
        let carpetas: Vec<&str> = del_conjunto
            .iter()
            .filter_map(|h| h.ruta.split_once('/').map(|(c, _)| c))
            .collect();
        let acompana = |h: &&&Hoja| {
            const VALEN: [&str; 7] = [
                ".json",
                ".txt",
                ".model",
                ".jinja",
                ".tiktoken",
                ".vocab",
                ".spm",
            ];
            let ruta = de(h);
            let nombre = ruta.rsplit('/').next().unwrap_or(&ruta);
            let carpeta = h.ruta.split_once('/').map(|(c, _)| c);
            VALEN.iter().any(|e| ruta.ends_with(e))
                && !["license.txt", "notice.txt", "requirements.txt", "readme.txt"].contains(&nombre)
                // El índice de los trozos en otro formato.
                && !(!por_carpetas && nombre.ends_with(".index.json")
                    && !del_conjunto.iter().any(|p| {
                        let peso = de(p);
                        let peso = peso.rsplit('/').next().unwrap_or(&peso);
                        let tronco = nombre.trim_end_matches(".index.json");
                        let (tronco, extension) =
                            tronco.rsplit_once('.').unwrap_or((tronco, ""));
                        peso.starts_with(tronco) && peso.ends_with(extension)
                    }))
                && carpeta.is_none_or(|c| {
                    carpetas.contains(&c)
                        || por_piezas
                            && ["scheduler", "tokenizer", "feature_extractor", "processor", "image_processor"]
                                .iter()
                                .any(|p| c.starts_with(p))
                })
        };
        let mut archivos: Vec<Archivo> = del_conjunto
            .iter()
            .map(|h| arma(h, papel(&de(h), clase)))
            .collect();
        archivos.extend(
            sirven
                .iter()
                .filter(acompana)
                .map(|h| arma(h, Pieza::Ajustes)),
        );
        salida.push(Opcion {
            nombre: COMPLETO.to_owned(),
            explicacion: "Con todas sus piezas, para programas que lo abren entero",
            archivos,
            juntos: true,
            recomendada: false,
            con_codigo: sirven.iter().any(|h| es_codigo(&h.ruta)),
        });
    }
    if por_piezas {
        // Muchos traen además el modelo en un archivo, que es lo que abren los programas de imagen.
        let sueltos = pesos.iter().filter(en_raiz);
        salida.extend(sueltos.map(|h| suelta(h, sin_extension(h))));
    }
    salida
}

/// ¿Está repartido en carpetas, cada una con su índice y ningún peso fuera? Así los deja mflux, que no pone más.
fn por_carpetas(pesos: &[&Hoja], sirven: &[&Hoja]) -> bool {
    let con_indice = |h: &&Hoja| {
        h.ruta.rsplit_once('/').is_some_and(|(c, _)| {
            let indice = format!("{c}/model.safetensors.index.json");
            sirven.iter().any(|x| x.ruta == indice)
        })
    };
    let solo_numeros = |h: &&Hoja| {
        let nombre = h.ruta.rsplit('/').next().unwrap_or(&h.ruta);
        nombre
            .trim_end_matches(".safetensors")
            .bytes()
            .all(|b| b.is_ascii_digit())
    };
    !pesos.is_empty() && pesos.iter().all(|h| con_indice(h) && solo_numeros(h))
}

/// De dos copias con distinta precisión, la normal.
fn sin_copias<'a>(pesos: &[&'a Hoja]) -> Vec<&'a Hoja> {
    const VARIANTES: [&str; 5] = [".fp16", ".bf16", ".non_ema", ".fp8", ".int8"];
    let normal = |ruta: &str| {
        VARIANTES
            .iter()
            .fold(ruta.to_ascii_lowercase(), |r, v| r.replace(v, ""))
    };
    pesos
        .iter()
        .filter(|h| {
            let suya = h.ruta.to_ascii_lowercase();
            let base = normal(&suya);
            // Los trozos se numeran aparte en cada variante: se comparan sin su número.
            suya == base
                || !pesos.iter().any(|o| {
                    let otra = o.ruta.to_ascii_lowercase();
                    otra == normal(&otra) && sin_trozo(&otra) == sin_trozo(&base)
                })
        })
        .copied()
        .collect()
}

/// Qué papel tiene un archivo suelto, por la carpeta en que está o por lo que es el repositorio.
fn papel(ruta: &str, clase: Clase) -> Pieza {
    let en = |nombres: &[&str]| {
        ruta.rsplit_once('/')
            .is_some_and(|(c, _)| c.split('/').any(|t| nombres.contains(&t)))
    };
    let nombre = ruta.rsplit('/').next().unwrap_or(ruta);
    match () {
        () if en(&["diffusion_models", "unet", "transformer"]) => Pieza::Difusion,
        () if en(&["text_encoders", "text_encoder", "text_encoder_2", "clip"]) => {
            Pieza::Codificador
        }
        () if en(&["vae"]) => Pieza::Vae,
        () if en(&["loras", "lora"]) => Pieza::Lora,
        () if en(&["controlnet"]) => Pieza::ControlNet,
        () if en(&["clip_vision", "image_encoder"]) => Pieza::Vision,
        () => match clase {
            Clase::Lora => Pieza::Lora,
            Clase::ControlNet => Pieza::ControlNet,
            Clase::Vae => Pieza::Vae,
            Clase::Ampliar => Pieza::Ampliador,
            _ if nombre.contains("lora") => Pieza::Lora,
            _ if nombre.contains("vae") => Pieza::Vae,
            _ => Pieza::Modelo,
        },
    }
}

/// La ruta sin el `-00001-of-00003` de un trozo.
fn sin_trozo(ruta: &str) -> &str {
    trozo(ruta).map_or(ruta, |(tronco, _, _)| tronco)
}

/// De `…-00002-of-00003.ext`, lo de delante, el número y cuántos son.
fn trozo(ruta: &str) -> Option<(&str, u32, u32)> {
    let (resto, _) = ruta.rsplit_once('.')?;
    let (delante, total) = resto.rsplit_once("-of-")?;
    let (tronco, numero) = delante.rsplit_once('-')?;
    Some((tronco, numero.parse().ok()?, total.parse().ok()?))
}

/// ¿Está todo? De una pareja, los dos.
fn entero(hojas: &[&Hoja]) -> bool {
    let de = |cual| -> Vec<&Hoja> {
        let suyos = hojas.iter().filter(|h| ruido(&h.ruta) == Some(cual));
        suyos.copied().collect()
    };
    match (de(Ruido::Alto), de(Ruido::Bajo)) {
        (altos, bajos) if !altos.is_empty() && !bajos.is_empty() => {
            con_sus_trozos(&altos) && con_sus_trozos(&bajos)
        }
        _ => con_sus_trozos(hojas),
    }
}

/// ¿Están todos los trozos?
fn con_sus_trozos(hojas: &[&Hoja]) -> bool {
    match trozo(&hojas[0].ruta) {
        None => hojas.len() == 1,
        Some((_, _, total)) => {
            let mut numeros: Vec<u32> = hojas
                .iter()
                .filter_map(|h| trozo(&h.ruta))
                .map(|(_, n, _)| n)
                .collect();
            numeros.sort_unstable();
            numeros.into_iter().eq(1..=total)
        }
    }
}

/// `Q4_K_M` de `Modelo-8B-Q4_K_M.gguf`; vacío si el nombre no lo dice.
fn compresion(tronco: &str) -> String {
    let nombre = tronco.rsplit('/').next().unwrap_or(tronco);
    let nombre = nombre.trim_end_matches(".gguf").to_ascii_uppercase();
    let mut partes = nombre.split(['-', '.']).rev();
    let con_cifra = |r: &str| r.starts_with(|c: char| c.is_ascii_digit());
    let es = |p: &str| {
        let sin_letra = p.trim_start_matches(['I', 'T', 'P']);
        sin_letra.strip_prefix('Q').is_some_and(con_cifra)
            || p.strip_prefix("MXFP").is_some_and(con_cifra)
            || ["F16", "BF16", "F32", "FP16"].contains(&p)
    };
    let Some(cual) = partes.find(|p| es(p)) else {
        // También va detrás de una raya baja, que la propia compresión lleva: «modelo_Q4_K».
        let detras = nombre.match_indices('_').map(|(i, _)| &nombre[i + 1..]);
        return detras
            .filter(|p| !p.contains(['-', '.']))
            .find(|p| es(p))
            .unwrap_or_default()
            .to_owned();
    };
    // Unsloth llama «UD» a las suyas, que reparten los bits de otra manera.
    if partes.next() == Some("UD") {
        format!("UD-{cual}")
    } else {
        cual.to_owned()
    }
}

/// Bits por número, más o menos.
fn bits(compresion: &str) -> Option<u32> {
    let c = compresion.trim_start_matches("UD-");
    if c.contains("F32") {
        return Some(32);
    }
    if c.contains("F16") || c.contains("FP16") {
        return Some(16);
    }
    if let Some(resto) = c.strip_prefix("MXFP") {
        return resto.chars().next()?.to_digit(10);
    }
    c.split('Q').nth(1)?.chars().next()?.to_digit(10)
}

/// Los de una opción, que puede llamarse como su archivo entero.
fn bits_de(o: &Opcion) -> Option<u32> {
    let suya = compresion(&o.nombre);
    bits(if suya.is_empty() { &o.nombre } else { &suya })
}

/// ¿Dice con cuántos bits va cada número?
fn precision(nombre: &str) -> bool {
    let nombre = nombre.to_ascii_lowercase();
    bits(&nombre.to_ascii_uppercase()).is_some()
        || ["fp", "bf", "int", "nf", "nvfp", "mxfp"]
            .iter()
            .any(|p| nombre.starts_with(p))
}

fn es_de_nvidia(o: &Opcion) -> bool {
    o.nombre.to_ascii_lowercase().contains("nvfp")
}

pub(super) fn que_se_pierde(compresion: &str) -> &'static str {
    // Hechos para ir con uno o dos bits: no son una copia peor de otro.
    if ["TQ", "PQ", "PTQ"]
        .iter()
        .any(|p| compresion.starts_with(p))
    {
        return "Un solo archivo";
    }
    match bits(compresion) {
        Some(0..=2) => "Lo más pequeño: se equivoca bastante más",
        Some(3) => "Pequeño, algo menos preciso",
        Some(4) => "Equilibrado: el que usa casi todo el mundo",
        Some(5 | 6) => "Más fiel al original, ocupa más",
        Some(7..=8) => "Casi igual que el original",
        Some(_) => "El original, sin comprimir",
        None => "Un solo archivo",
    }
}

/// Si solo las hay de las que casi no pierden, la más pequeña que cabe.
fn la_menor(
    opciones: &[Opcion],
    clase: Clase,
    equipo: Equipo,
    vale: &impl Fn(&Opcion) -> bool,
) -> Option<usize> {
    [Encaje::Bien, Encaje::Justo]
        .into_iter()
        .find_map(|encaje| {
            let cabe = |o: &Opcion| o.encaje(clase, Some(equipo)) == encaje;
            (0..opciones.len())
                .filter(|i| {
                    let o = &opciones[*i];
                    vale(o) && cabe(o) && !es_de_nvidia(o)
                })
                .min_by_key(|i| opciones[*i].tamano())
        })
}

/// Marca la que conviene: la mejor que cabe con holgura, sin pasar de lo que se nota; si ninguna, la mejor
/// de las que caben justas; y si no cabe ninguna, nada. Solo de las que valen.
pub(super) fn recomendar(
    opciones: &mut [Opcion],
    clase: Clase,
    equipo: Option<Equipo>,
    vale: impl Fn(&Opcion) -> bool,
) {
    let Some(equipo) = equipo else {
        // Sin saber la memoria, la de siempre.
        if let Some(o) = opciones
            .iter_mut()
            .find(|o| vale(o) && compresion(&o.nombre) == "Q4_K_M")
        {
            o.recomendada = true;
        } else if let [unica] = opciones {
            unica.recomendada = true;
        }
        return;
    };
    let normales = |o: &Opcion| vale(o) && bits_de(o).is_none_or(|b| b <= 6) && !es_de_nvidia(o);
    let elegir = |encaje: Encaje, entre: std::ops::RangeInclusive<u32>| {
        opciones
            .iter()
            .enumerate()
            .filter(|(_, o)| {
                o.encaje(clase, Some(equipo)) == encaje
                    && normales(o)
                    && !o.con_pickle()
                    && bits_de(o).is_none_or(|b| entre.contains(&b))
            })
            // Una sola de varias sin bits que comparar no se puede elegir por su tamaño.
            .max_by_key(|(_, o)| (o.tamano(), o.juntos))
            .map(|(i, _)| i)
    };
    let mut las_que_valen = opciones.iter().filter(|o| vale(o)).peekable();
    let comparables = las_que_valen.peek().is_some() && las_que_valen.all(|o| bits_de(o).is_some());
    let cual = if comparables {
        // Con dos bits se equivoca bastante más: antes, una que quepa justa.
        elegir(Encaje::Bien, 3..=6)
            .or_else(|| elegir(Encaje::Justo, 3..=4))
            .or_else(|| elegir(Encaje::Bien, 0..=2))
            .or_else(|| elegir(Encaje::Justo, 0..=2))
            .or_else(|| la_menor(opciones, clase, equipo, &vale))
    } else if let [_] = opciones {
        let bien = opciones[0].encaje(clase, Some(equipo)) != Encaje::No;
        bien.then_some(0)
    } else {
        // Un modelo de imagen en un archivo, antes que por piezas. Entre varias precisiones del mismo,
        // la mayor que cabe; entre archivos que no se sabe en qué se distinguen, ninguna.
        let sueltos: Vec<usize> = (0..opciones.len())
            .filter(|i| {
                let o = &opciones[*i];
                vale(o) && !o.juntos && !o.con_pickle()
            })
            .collect();
        match sueltos[..] {
            // Con otros en trozos al lado, puede ser una pieza de ellos.
            [uno]
                if opciones[uno].encaje(clase, Some(equipo)) != Encaje::No
                    && opciones.iter().all(|o| !o.juntos || o.nombre == COMPLETO) =>
            {
                Some(uno)
            }
            [_, _, ..] if sueltos.iter().all(|i| precision(&opciones[*i].nombre)) => {
                elegir(Encaje::Bien, 0..=32)
                    .or_else(|| elegir(Encaje::Justo, 0..=32))
                    .or_else(|| elegir(Encaje::ConSuBase, 0..=32))
            }
            _ => None,
        }
    };
    if let Some(i) = cual {
        opciones[i].recomendada = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: Option<Equipo> = Some(Equipo { memoria_gib: 24.0 });

    fn hojas(lista: &[(&str, u64)]) -> Vec<Hoja> {
        lista
            .iter()
            .map(|(ruta, tamano)| Hoja {
                ruta: (*ruta).to_owned(),
                tamano: Some(*tamano),
                sha256: None,
                git: None,
            })
            .collect()
    }

    fn rutas(o: &Opcion) -> Vec<&str> {
        o.archivos.iter().map(|a| a.ruta.as_str()).collect()
    }

    fn de(clase: Clase, lista: &[(&str, u64)]) -> Vec<Opcion> {
        opciones("a/b", "rev", clase, &hojas(lista), MAC)
    }

    /// Los archivos de `unsloth/Qwen3-VL-8B-Instruct-GGUF`, el 23-dic-2026.
    #[test]
    fn de_un_gguf_se_baja_una_compresion_con_lo_que_necesita_para_ver() {
        let o = de(
            Clase::Chat,
            &[
                (".gitattributes", 3_416),
                ("README.md", 9_037),
                ("Q-8B-BF16.gguf", 16_388_045_408),
                ("Q-8B-IQ4_XS.gguf", 4_581_288_800),
                ("Q-8B-Q2_K.gguf", 3_281_734_496),
                ("Q-8B-Q4_K_M.gguf", 5_027_785_568),
                ("Q-8B-Q6_K.gguf", 6_725_901_152),
                ("Q-8B-Q8_0.gguf", 8_709_520_224),
                ("Q-8B-UD-Q4_K_XL.gguf", 5_148_699_488),
                ("imatrix_unsloth.gguf_file", 5_316_790),
                ("mmproj-BF16.gguf", 1_162_569_280),
                ("mmproj-F16.gguf", 1_159_030_336),
                ("mmproj-F32.gguf", 2_305_574_464),
            ],
        );
        let nombres: Vec<_> = o.iter().map(|o| o.nombre.as_str()).collect();
        assert_eq!(
            nombres,
            [
                "Q2_K",
                "IQ4_XS",
                "Q4_K_M",
                "UD-Q4_K_XL",
                "Q6_K",
                "Q8_0",
                "BF16"
            ]
        );
        let elegida = o.iter().find(|o| o.recomendada).unwrap();
        assert_eq!(elegida.nombre, "Q6_K");
        assert_eq!(rutas(elegida), ["Q-8B-Q6_K.gguf", "mmproj-F16.gguf"]);
        assert_eq!(o.iter().filter(|o| o.recomendada).count(), 1);
        assert_eq!(
            elegida.archivos[0].url,
            "https://huggingface.co/a/b/resolve/rev/Q-8B-Q6_K.gguf"
        );
    }

    #[test]
    fn un_modelo_en_partes_va_entero_o_no_va() {
        let o = de(
            Clase::Chat,
            &[
                ("Q4_K_M/M-Q4_K_M-00001-of-00002.gguf", 5_000_000_000),
                ("Q4_K_M/M-Q4_K_M-00002-of-00002.gguf", 4_000_000_000),
                ("Q8_0/M-Q8_0-00001-of-00003.gguf", 5_000_000_000),
                ("Q8_0/M-Q8_0-00003-of-00003.gguf", 5_000_000_000),
            ],
        );
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].tamano(), Some(9_000_000_000));
        assert_eq!(rutas(&o[0]).len(), 2);
        assert!(o[0].recomendada);
    }

    /// Los de `black-forest-labs/FLUX.2-klein-4B`, el 23-dic-2026.
    #[test]
    fn de_uno_de_imagen_todas_sus_piezas_o_el_archivo_suelto() {
        let o = de(
            Clase::Imagen,
            &[
                ("LICENSE.md", 9_584),
                ("README.md", 9_991),
                ("editing.jpg", 2_506_178),
                ("flux-2-klein-4b.safetensors", 7_751_105_712),
                ("model_index.json", 446),
                ("scheduler/scheduler_config.json", 486),
                ("text_encoder/config.json", 1_536),
                (
                    "text_encoder/model-00001-of-00002.safetensors",
                    4_967_215_360,
                ),
                (
                    "text_encoder/model-00002-of-00002.safetensors",
                    3_077_766_632,
                ),
                ("text_encoder/model.safetensors.index.json", 32_855),
                ("tokenizer/merges.txt", 1_671_853),
                ("tokenizer/tokenizer.json", 11_422_654),
                ("transformer/config.json", 541),
                (
                    "transformer/diffusion_pytorch_model.safetensors",
                    7_751_109_744,
                ),
                ("vae/config.json", 821),
                ("vae/diffusion_pytorch_model.fp16.safetensors", 84_000_000),
                ("vae/diffusion_pytorch_model.safetensors", 168_120_878),
            ],
        );
        assert_eq!(o.len(), 2);
        let (completo, suelto) = (&o[0], &o[1]);
        assert!(completo.juntos && !suelto.juntos && suelto.recomendada);
        let lleva = rutas(completo);
        assert_eq!(lleva.len(), 12, "{lleva:?}");
        for sobra in ["fp16", ".jpg", "README", "LICENSE", "flux-2"] {
            assert!(!lleva.iter().any(|r| r.contains(sobra)), "{sobra}");
        }
        assert!(lleva.contains(&"text_encoder/model.safetensors.index.json"));
        assert_eq!(rutas(suelto), ["flux-2-klein-4b.safetensors"]);
        let papel_de = |ruta: &str| {
            let a = completo.archivos.iter().find(|a| a.ruta == ruta);
            a.map(|a| a.pieza)
        };
        assert_eq!(
            papel_de("vae/diffusion_pytorch_model.safetensors"),
            Some(Pieza::Vae)
        );
        assert_eq!(
            papel_de("transformer/diffusion_pytorch_model.safetensors"),
            Some(Pieza::Difusion)
        );
    }

    #[test]
    fn se_prefiere_lo_que_no_ejecuta_nada_y_se_dejan_las_copias() {
        let o = de(
            Clase::Transcribir,
            &[
                ("config.json", 100),
                ("merges.txt", 100),
                ("model.safetensors", 1_617_824_864),
                ("pytorch_model.bin", 1_617_900_000),
                ("pytorch_model.bin.index.json", 50),
                ("flax_model.msgpack", 1_617_000_000),
                ("onnx/model.onnx", 900_000_000),
                ("modeling_raro.py", 100),
            ],
        );
        assert_eq!(o.len(), 1);
        assert_eq!(
            rutas(&o[0]),
            ["model.safetensors", "config.json", "merges.txt"]
        );
        assert!(!o[0].con_pickle() && o[0].recomendada);

        let solo_pickle = de(
            Clase::Voz,
            &[("config.json", 10), ("pytorch_model.bin", 500_000_000)],
        );
        assert!(solo_pickle[0].con_pickle());

        let ggml = de(
            Clase::Transcribir,
            &[
                ("ggml-base.bin", 147_951_465),
                ("ggml-large-v3-turbo-q5_0.bin", 574_041_195),
            ],
        );
        assert_eq!(ggml.len(), 2);
        assert!(ggml.iter().all(|o| !o.con_pickle()));
    }

    #[test]
    fn de_un_repositorio_de_piezas_sueltas_se_sabe_que_es_cada_una() {
        let o = de(
            Clase::Imagen,
            &[
                (
                    "split_files/diffusion_models/z_image.safetensors",
                    6_000_000_000,
                ),
                ("split_files/text_encoders/qwen.safetensors", 4_000_000_000),
                ("split_files/vae/ae.safetensors", 300_000_000),
            ],
        );
        let piezas: Vec<_> = o.iter().map(|o| o.archivos[0].pieza).collect();
        assert_eq!(piezas, [Pieza::Difusion, Pieza::Codificador, Pieza::Vae]);
        // Hay que elegir: aquí no se adivina cuál.
        assert!(o.iter().all(|o| !o.recomendada));
        let lora = de(
            Clase::Lora,
            &[("config.json", 1), ("estilo.safetensors", 100_000_000)],
        );
        assert_eq!(lora[0].archivos[0].pieza, Pieza::Lora);
        assert_eq!(rutas(&lora[0]), ["estilo.safetensors"]);
        assert!(lora[0].recomendada);
    }

    #[test]
    fn si_no_cabe_ninguno_no_se_recomienda_ninguno() {
        let o = de(
            Clase::Chat,
            &[
                ("M-Q2_K.gguf", 40_000_000_000),
                ("M-Q4_K_M.gguf", 70_000_000_000),
            ],
        );
        assert!(o.iter().all(|o| !o.recomendada));
        assert_eq!(o[0].encaje(Clase::Chat, MAC), Encaje::No);
        assert_eq!(o[0].encaje(Clase::Chat, None), Encaje::NoSeSabe);
    }

    fn conviene(repo: &str, memoria_gib: f64, lista: &[(&str, u64)]) -> Option<Opcion> {
        let equipo = Some(Equipo { memoria_gib });
        let todas = opciones(repo, "rev", Clase::Chat, &hojas(lista), equipo);
        todas.into_iter().find(|o| o.recomendada)
    }

    const GB: u64 = 1_000_000_000;

    /// Los de 200 repositorios de 2026 en los que no se elegía ninguno o se elegía mal.
    #[test]
    fn un_anadido_o_un_nombre_raro_no_impiden_elegir() {
        // Con su LoRA al lado, sin comprimir o sin decir nada.
        let o = conviene(
            "a/LFM-24B-GGUF",
            24.0,
            &[
                ("LFM-24B-Q4_K_M.gguf", 9 * GB),
                ("LFM-24B-Q8_0.gguf", 20 * GB),
                ("LFM-24B-F16-LoRA.gguf", GB / 5),
                ("lora/LFM-24B-LoRA.gguf", GB / 5),
            ],
        );
        assert_eq!(o.map(|o| o.nombre).as_deref(), Some("Q4_K_M"));
        // «MTP» en todos: lo llevan dentro. Antes parecía que no publicaba nada.
        let mtp = [
            ("Tiel-35B-MTP-UD-IQ3_S.gguf", 9 * GB),
            ("Tiel-35B-MTP-UD-Q4_K_S.gguf", 21 * GB),
        ];
        let o = conviene("a/Tiel-35B-GGUF-MTP", 24.0, &mtp);
        assert_eq!(o.map(|o| o.nombre).as_deref(), Some("UD-IQ3_S"));
        // Solo lo hay con ocho bits.
        let o = conviene(
            "a/Voz-GGUF",
            16.0,
            &[("Voz-Q8_0.gguf", GB), ("Voz-BF16.gguf", 2 * GB)],
        );
        assert_eq!(o.map(|o| o.nombre).as_deref(), Some("Q8_0"));
        // Con dos bits se nota mucho más que cerrar otras cosas.
        let o = conviene(
            "a/Gema-GGUF",
            24.0,
            &[("Gema-Q2_K.gguf", 11 * GB), ("Gema-IQ4_XS.gguf", 14 * GB)],
        );
        assert_eq!(o.map(|o| o.nombre).as_deref(), Some("IQ4_XS"));
    }

    #[test]
    fn de_varios_modelos_se_elige_el_del_repositorio_con_su_mirada() {
        let dos = [
            ("Qwen-27B-Q4_K_M.gguf", 9 * GB),
            ("Otro-9B-Q6_K.gguf", 9 * GB + 1),
        ];
        let o = conviene("a/Qwen-27B-GGUF", 32.0, &dos).expect("el suyo");
        assert_eq!(rutas(&o), ["Qwen-27B-Q4_K_M.gguf"]);
        // Si ninguno se llama como él y hay tantos de uno como de otro, lo dice la persona.
        assert_eq!(conviene("a/audio-gguf", 32.0, &dos), None);
        let carpetas = [
            ("suyo/M-Q4_K_M.gguf", 5 * GB),
            ("suyo/M-Q6_K.gguf", 7 * GB),
            ("suyo/mmproj-BF16.gguf", GB),
            ("otro/N-Q4_K_M.gguf", 5 * GB),
            ("otro/mmproj-F16.gguf", GB),
        ];
        let o = conviene("a/varios", 24.0, &carpetas).expect("el de la mayoría");
        assert_eq!(rutas(&o), ["suyo/M-Q6_K.gguf", "suyo/mmproj-BF16.gguf"]);
    }

    /// Los nombres son los de tres repositorios de Wan 2.2.
    #[test]
    fn los_de_ruido_alto_y_bajo_van_juntos() {
        let o = de(
            Clase::Video,
            &[
                ("alto/wan2.2_A14b_high_noise_4step-Q4_K_M.gguf", 9 * GB),
                ("alto/wan2.2_A14b_high_noise_4step-Q6_K.gguf", 12 * GB),
                ("alto/wan2.2_A14b_high_noise_4step-Q8_0.gguf", 15 * GB),
            ],
        );
        // Sin su pareja se ofrece, y se sabe cuál falta.
        assert!(
            o.iter()
                .all(|o| o.pareja() == Some(Pareja::Falta(Ruido::Bajo)))
        );
        let o = de(
            Clase::Video,
            &[
                (
                    "high_noise/wan2.2_A14b_high_noise_4step-Q4_K_M.gguf",
                    9 * GB,
                ),
                ("high_noise/wan2.2_A14b_high_noise_4step-Q6_K.gguf", 12 * GB),
                ("low_noise/wan2.2_A14b_low_noise_4step-Q4_K_M.gguf", 9 * GB),
                ("low_noise/wan2.2_A14b_low_noise_4step-Q6_K.gguf", 12 * GB),
            ],
        );
        let nombres: Vec<_> = o.iter().map(|o| o.nombre.as_str()).collect();
        assert_eq!(nombres, ["Q4_K_M", "Q6_K"]);
        assert!(o.iter().all(|o| o.pareja() == Some(Pareja::Entera)));
        assert_eq!(o[0].tamano(), Some(18 * GB));
        // Cabe como uno, porque se turnan.
        assert_eq!(o[0].encaje(Clase::Video, MAC), Encaje::Bien);
        assert!(o[0].recomendada);
        let o = de(
            Clase::Video,
            &[
                ("dm/wan2.2_camera_high_noise_14B_bf16.safetensors", 29 * GB),
                ("dm/wan2.2_camera_high_noise_14B_fp8.safetensors", 15 * GB),
                ("dm/wan2.2_camera_low_noise_14B_bf16.safetensors", 29 * GB),
                ("dm/wan2.2_camera_low_noise_14B_fp8.safetensors", 15 * GB),
                ("vae/wan_2.1_vae.safetensors", GB / 4),
            ],
        );
        let nombres: Vec<_> = o
            .iter()
            .map(|o| (o.nombre.as_str(), o.archivos.len()))
            .collect();
        assert_eq!(
            nombres,
            [
                ("wan2.2_camera_14B_bf16", 2),
                ("wan2.2_camera_14B_fp8", 2),
                ("wan_2.1_vae", 1)
            ]
        );
        assert_eq!(o[2].pareja(), None);
    }

    #[test]
    fn un_trozo_suelto_no_se_ofrece_como_modelo() {
        let o = de(
            Clase::Video,
            &[
                ("flex/model-00001-of-00002.safetensors", 5 * GB),
                ("flex/model-00002-of-00002.safetensors", 2 * GB),
                ("flex/model.safetensors.index.json", 900),
                ("roto/model-00001-of-00003.safetensors", 5 * GB),
                ("entero.safetensors", GB),
            ],
        );
        let nombres: Vec<_> = o.iter().map(|o| o.nombre.as_str()).collect();
        assert_eq!(nombres, ["flex/model", "entero"]);
        assert_eq!((rutas(&o[0]).len(), o[0].juntos), (3, true));
        // Los de mflux van por carpetas y sin decir más: es uno.
        let mflux = de(
            Clase::Imagen,
            &[
                ("transformer/0.safetensors", 2 * GB),
                ("transformer/model.safetensors.index.json", 900),
                ("vae/0.safetensors", GB / 5),
                ("vae/model.safetensors.index.json", 900),
                ("tokenizer/tokenizer.json", 900),
            ],
        );
        assert_eq!(mflux.len(), 1);
        assert_eq!(rutas(&mflux[0]).len(), 5);
    }

    #[test]
    fn se_dice_si_hace_falta_ejecutar_codigo_de_su_autor() {
        let con = |codigo: &'static str| {
            let lista = [("config.json", 9), ("model.safetensors", GB), (codigo, 9)];
            de(Clase::Chat, &lista)
        };
        let o = con("modeling_raro.py");
        assert!(o[0].con_codigo && !rutas(&o[0]).iter().any(|r| r.ends_with(".py")));
        assert!(!con("ejemplo.py")[0].con_codigo);
    }

    #[test]
    fn la_compresion_sale_del_nombre() {
        for (nombre, es) in [
            ("Qwen3-8B-Q4_K_M.gguf", "Q4_K_M"),
            ("d/Qwen3-8B-UD-IQ1_S.gguf", "UD-IQ1_S"),
            ("modelo.Q5_0.gguf", "Q5_0"),
            ("Qwen3-8B-bf16.gguf", "BF16"),
            ("modelo-raro.gguf", ""),
            ("Flash-AD-3.84bpw-IQ4_XS-M64.gguf", "IQ4_XS"),
            ("Bonsai-27B-PTQ1_0.gguf", "PTQ1_0"),
            ("Qwen3-35B-MXFP4_MOE.gguf", "MXFP4_MOE"),
            ("RVN-Q6_K-multilingual.gguf", "Q6_K"),
            ("qwen_vl_Q4_K.gguf", "Q4_K"),
        ] {
            assert_eq!(compresion(nombre), es, "{nombre}");
        }
        assert_eq!(bits("UD-IQ1_S"), Some(1));
        assert_eq!(bits("MXFP4_MOE"), Some(4));
    }
}
