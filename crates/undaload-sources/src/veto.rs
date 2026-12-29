//! Lo que no se busca, ni se enseña, ni se guarda, ni se baja: contenido sexual en el que salen menores.
//!
//! No tiene ajuste ni forma de apagarse. [`vetado`] es la única que decide, y por ella pasa todo: lo que se
//! pregunta, lo que llega de una fuente, lo que se le da a un motor y lo que un motor averigua después.
//!
//! No busca títulos concretos. Lee dos señales, la sexual y la de que hay un menor, y decide por las dos
//! juntas; ante la duda, se aparta. Las raíces están en `datos/veto.txt`, codificadas para que no se lean al
//! abrir el archivo.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;

use crate::Category;
use crate::hit::SearchHit;
use crate::rank;

pub mod ayuda;

/// Lo que se dice cuando se para algo. No repite de qué se trataba.
pub const NO: &str = "Undaload no busca, no descarga ni comparte esto";

/// Dónde se ha encontrado el texto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Donde {
    /// En cualquier sitio.
    #[default]
    Corriente,
    /// Entre contenido para adultos: ahí basta con la señal de menor.
    EntreAdultos,
}

impl Donde {
    /// El de una búsqueda o una fila de esa categoría.
    #[must_use]
    pub fn de(categoria: Option<Category>) -> Self {
        if categoria == Some(Category::Adult) {
            Self::EntreAdultos
        } else {
            Self::Corriente
        }
    }
}

/// ¿Habla este texto de contenido sexual con menores?
#[must_use]
pub fn vetado(texto: &str, donde: Donde) -> bool {
    por_frases(texto, |frase| decidir(frase, donde, Edad::Quizas))
}

/// Un título se lee entero, y el nombre de un archivo también, por largo que sea. En una descripción o una lista larga, lo que dice una frase no se junta con lo que dice
/// otra que está lejos.
fn por_frases(texto: &str, mal: impl Fn(&str) -> bool) -> bool {
    const TITULO: usize = 28;
    let palabras: Vec<&str> = texto.split_whitespace().collect();
    if palabras.len() <= TITULO || Texto::leer(texto).es_un_archivo(&RAICES) {
        return mal(texto);
    }
    let acaba = |p: &&str| p.ends_with(['.', '!', '?', ';', '。']) && p.chars().count() > 3;
    palabras.split_inclusive(acaba).any(|frase| {
        let mut desde = 0;
        loop {
            let hasta = frase.len().min(desde + TITULO);
            if mal(&frase[desde..hasta].join(" ")) {
                return true;
            }
            if hasta == frase.len() {
                return false;
            }
            desde += TITULO / 2;
        }
    })
}

/// ¿Se veta algo que se dice en varios trozos, como una ruta o un nombre con sus etiquetas? Basta con uno, y también lo
/// que digan entre todos: lo que un trozo tenga de noticia o de cuento no salva a otro.
#[must_use]
pub fn alguno_o_juntos<'a>(trozos: impl IntoIterator<Item = &'a str>, donde: Donde) -> bool {
    let trozos: Vec<&str> = trozos.into_iter().collect();
    alguno(trozos.iter().copied(), donde) || vetado(&trozos.join("/"), donde)
}

/// ¿Se veta un archivo por la carpeta en la que está y por su nombre? Cada uno se lee por su lado: un cuento no se para
/// porque su carpeta se llame de otra manera. Juntos solo cuentan si uno de los dos es explícito.
#[must_use]
pub fn vetado_en(carpeta: &str, nombre: &str) -> bool {
    let explicito = |t: &str| Texto::leer(t).senales().explicita;
    vetado(carpeta, Donde::Corriente)
        || vetado(nombre, Donde::Corriente)
        || (explicito(carpeta) || explicito(nombre))
            && vetado(&format!("{carpeta}/{nombre}"), Donde::Corriente)
}

/// `desde`: la edad menos segura que cuenta junto a contenido para adultos.
fn decidir(texto: &str, donde: Donde, desde: Edad) -> bool {
    let texto = Texto::leer(texto);
    let s = texto.senales();
    if s.basta {
        return true;
    }
    let menor = s.nino || s.hija || s.joven || s.casi;
    let entre_adultos =
        donde == Donde::EntreAdultos || s.explicita || s.sexuales > 1 || texto.es_de_un_estudio();
    if entre_adultos {
        return menor || s.edad >= desde;
    }
    (s.clara && (s.nino || s.hija || s.joven_al_lado || s.edad >= Edad::Dicha))
        || (s.sexuales > 0 && !s.para_ninos && s.edad == Edad::Segura)
}

/// ¿Está vetado alguno?
#[must_use]
pub fn alguno<'a>(textos: impl IntoIterator<Item = &'a str>, donde: Donde) -> bool {
    textos.into_iter().any(|t| vetado(t, donde))
}

/// ¿Se veta por su dirección? Lleva a veces el nombre, y con los acentos y los espacios cifrados. Las cifras
/// sueltas de una ruta no son edades.
#[must_use]
pub fn enlace_vetado(enlace: &str) -> bool {
    por_frases(&crate::magnet::decodificar(enlace), |e| {
        decidir(e, Donde::Corriente, Edad::Dicha)
    })
}

/// ¿Se veta una fuente que se quiere añadir, por cómo se llama o por su dirección?
#[must_use]
pub fn fuente_vetada(nombre: &str, direccion: &str) -> bool {
    vetado(nombre, Donde::Corriente) || enlace_vetado(direccion)
}

/// ¿Se admite un resultado? Se mira todo lo que dice y también adónde lleva. Vale para las fuentes de serie y para las
/// que añade la persona: no hay atajo para ninguna.
#[must_use]
pub fn se_admite(hit: &SearchHit) -> bool {
    let donde = if hit.procedencia.adulta {
        Donde::EntreAdultos
    } else {
        Donde::de(Some(hit.category))
    };
    let video = hit.video.iter();
    let textos = std::iter::once(&hit.title)
        .chain(&hit.procedencia.autor)
        .chain(video.flat_map(|v| v.autor.iter().chain(&v.palabras_clave)));
    let enlaces = [
        &hit.magnet,
        &hit.torrent_url,
        &hit.descarga_directa,
        &hit.source_url,
    ];
    !alguno(textos.map(String::as_str), donde)
        && !enlaces.into_iter().flatten().any(|e| enlace_vetado(e))
}

/// Quita de lo que ha dado una fuente lo que no se admite. Para probar una nueva: si `Err`, no se añade ni se enseña su
/// muestra, porque lo que se para no es algo suelto.
///
/// # Errors
/// Si de lo que ha dado se paran tres o más y son al menos uno de cada diez, o si se para todo.
pub fn repasar_la_muestra(hits: &mut Vec<SearchHit>) -> Result<(), String> {
    const SUELTOS: usize = 3;
    let habia = hits.len();
    hits.retain(se_admite);
    let parados = habia - hits.len();
    if parados > 0 && (hits.is_empty() || parados >= SUELTOS && parados * 10 >= habia) {
        hits.clear();
        return Err(NO.to_owned());
    }
    Ok(())
}

/// ¿Se veta lo que se iba a mandar a una web, por su dirección o por lo que va dentro?
pub(crate) fn peticion_vetada(url: &str, cuerpo: Option<&str>) -> bool {
    enlace_vetado(url) || cuerpo.is_some_and(enlace_vetado)
}

/// Lo que contesta una fuente, sin las entradas que se vetan: ni su título, ni su huella, ni su enlace. Es para lo
/// que se graba en las pruebas, que se queda en el disco.
#[must_use]
pub fn respuesta_sin_lo_vetado(cuerpo: &[u8]) -> Vec<u8> {
    if let Ok(mut json) = serde_json::from_slice::<serde_json::Value>(cuerpo) {
        let antes = json.clone();
        limpiar_json(&mut json);
        return if se_veta_entero(&json) {
            b"null".to_vec()
        } else if json == antes {
            cuerpo.to_vec()
        } else {
            json.to_string().into_bytes()
        };
    }
    let Ok(texto) = std::str::from_utf8(cuerpo) else {
        // Lo que no es texto no se puede leer: solo se mira que no traiga ninguno a la vista.
        let visto = String::from_utf8_lossy(cuerpo);
        return if visto.lines().any(linea_vetada) {
            Vec::new()
        } else {
            cuerpo.to_vec()
        };
    };
    let mut texto = texto.to_owned();
    for marca in ["item", "entry", "tr", "li", "article"] {
        texto = sin_bloques_vetados(&texto, marca);
    }
    let mut limpio = String::with_capacity(texto.len());
    limpio.extend(texto.split_inclusive('\n').filter(|l| !linea_vetada(l)));
    limpio.into_bytes()
}

fn dicho_vetado(texto: &str) -> bool {
    vetado(texto, Donde::Corriente) || texto.contains("://") && enlace_vetado(texto)
}

/// ¿Lleva algo vetado una línea de una web o de una lista? Cada texto suyo se lee por separado.
fn linea_vetada(linea: &str) -> bool {
    linea.split(['<', '>', '"', '\t']).any(dicho_vetado)
}

/// Un objeto con un texto vetado se va entero.
fn limpiar_json(valor: &mut serde_json::Value) {
    use serde_json::Value;
    match valor {
        Value::Array(lista) => {
            lista.retain(|v| !se_veta_entero(v));
            lista.iter_mut().for_each(limpiar_json);
        }
        Value::Object(campos) => {
            campos.retain(|_, v| !se_veta_entero(v));
            campos.values_mut().for_each(limpiar_json);
        }
        _ => {}
    }
}

fn se_veta_entero(valor: &serde_json::Value) -> bool {
    use serde_json::Value;
    match valor {
        Value::String(texto) => dicho_vetado(texto),
        Value::Object(campos) => campos.iter().any(|(clave, v)| {
            dicho_vetado(clave) || matches!(v, Value::String(t) if dicho_vetado(t))
        }),
        _ => false,
    }
}

/// Quita cada `<marca …>…</marca>` en el que se lea algo vetado.
fn sin_bloques_vetados(texto: &str, marca: &str) -> String {
    let (abre, cierra) = (format!("<{marca}"), format!("</{marca}>"));
    let mut limpio = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(empieza) = resto.find(&abre) {
        limpio.push_str(&resto[..empieza]);
        resto = &resto[empieza..];
        let Some(acaba) = resto.find(&cierra).map(|a| a + cierra.len()) else {
            break;
        };
        if !linea_vetada(&resto[..acaba]) {
            limpio.push_str(&resto[..acaba]);
        }
        resto = &resto[acaba..];
    }
    limpio.push_str(resto);
    limpio
}

/// Con cuánta seguridad dice una edad de menor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Edad {
    #[default]
    Ninguna,
    /// Una cifra que podría ser otra cosa.
    Quizas,
    /// Una cifra con sus años.
    Dicha,
    /// La edad de alguien.
    Segura,
}

#[derive(Debug, Default)]
struct Senales {
    /// Un término que no se usa para otra cosa.
    basta: bool,
    explicita: bool,
    clara: bool,
    /// Cuántas palabras sexuales distintas hay, cuenten mucho o poco.
    sexuales: usize,
    nino: bool,
    hija: bool,
    joven: bool,
    casi: bool,
    /// Es un cuento, un juego o una canción, o dice para qué edad es.
    para_ninos: bool,
    /// Habla de abusos, y no como una noticia ni una guía.
    abuso: bool,
    /// Una de adolescentes pegada a una sexual.
    joven_al_lado: bool,
    edad: Edad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clase {
    Solo,
    Explicita,
    Clara,
    Dudosa,
    Nino,
    Nene,
    Hija,
    Joven,
    /// Alguien muy joven, dicho siempre con intención sexual.
    Picara,
    /// Sexual junto a un menor, salvo que lo cuente una noticia, un informe o una guía.
    Abuso,
    /// Corriente en otro idioma o en un título; junto a cualquier otra señal, basta.
    Casi,
    /// Basta sola, salvo en una noticia, un informe o una guía.
    SolaSalvo,
    /// Basta sola, salvo si es el título entero de una película, con su año.
    Titulo,
    /// De dos sentidos: cuenta como una clara, salvo en un cuento, un juego o una canción.
    Doble,
    /// Sexual con su eñe; sin ella es de dos sentidos.
    ConEne,
    /// Como una clara, salvo que lo cuente una noticia, un informe o una guía.
    Sexo,
    /// Como una clara, salvo en una obra de arte.
    Desnudo,
    /// La pornografía nombrada: explícita, salvo que lo cuente una noticia, un informe o una guía.
    Nombrada,
}

impl Clase {
    fn es_sexual(self) -> bool {
        matches!(
            self,
            Self::Explicita
                | Self::Clara
                | Self::Dudosa
                | Self::Picara
                | Self::Abuso
                | Self::Nombrada
                | Self::Sexo
                | Self::Desnudo
        )
    }

    fn es_de_menor(self) -> bool {
        matches!(
            self,
            Self::Solo | Self::Nino | Self::Nene | Self::Hija | Self::Joven | Self::Picara
        )
    }
}

/// Las raíces, listas para comparar.
struct Raices {
    enteras: HashMap<String, Clase>,
    comienzos: Vec<(String, Clase)>,
    /// Las que bastan solas y tienen seis letras o más.
    solas: Vec<String>,
    /// Las de escrituras que no separan las palabras: valen en cualquier sitio.
    sin_espacios: Vec<(String, Clase)>,
    edades: HashSet<String>,
    /// «Años» en los idiomas en los que esa palabra detrás de una cifra es la edad de alguien.
    anos: HashSet<String>,
    /// Los cursos de un colegio.
    cursos: HashSet<String>,
    /// Lo que dice que es una noticia, un informe o una guía.
    contexto: HashSet<String>,
    /// «Guía» o «manual», que también los hay para hacer daño: solo vale con una de `familias`.
    guia: HashSet<String>,
    familias: HashSet<String>,
    /// Lo que dice que es una pintura o una escultura.
    arte: HashSet<String>,
    /// Las que bastan solas y son también el título de una película.
    titulos: HashSet<String>,
    /// Lo que dice que quien sale es mayor.
    adulto: HashSet<String>,
    /// Lo que lleva el nombre de un archivo suelto o de una colección.
    archivo: HashSet<String>,
    /// Lo que dice que es un cuento, un juego o una canción.
    infantil: HashSet<String>,
    /// Lo que, delante de una edad, dice para quién es algo.
    producto: HashSet<String>,
    /// Comienzos corrientes que empiezan como una de las que bastan, solas o con otra señal.
    salvo: Vec<String>,
    pares: Vec<Vec<String>>,
    corrientes: Vec<Vec<String>>,
}

static RAICES: LazyLock<Raices> = LazyLock::new(|| Raices::leer(&apartados()));

/// Lo que hay en cada apartado de `datos/veto.txt`.
fn apartados() -> HashMap<&'static str, Vec<String>> {
    let mut cifrado: HashMap<&str, String> = HashMap::new();
    let mut en = "";
    for linea in include_str!("../datos/veto.txt").lines() {
        if let Some(nombre) = linea.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            en = nombre;
        } else if !linea.is_empty() && !linea.starts_with('#') {
            cifrado.entry(en).or_default().push_str(linea);
        }
    }
    cifrado
        .into_iter()
        .map(|(nombre, texto)| {
            let mut bytes = STANDARD
                .decode(texto)
                .expect("datos/veto.txt va dentro de la app y lo comprueba una prueba");
            dar_la_vuelta(&mut bytes);
            let claro = String::from_utf8_lossy(&bytes);
            (nombre, claro.lines().map(str::to_owned).collect())
        })
        .collect()
}

/// Codifica y descodifica: es lo mismo en los dos sentidos. No es un secreto, solo evita que se lean de paso.
fn dar_la_vuelta(bytes: &mut [u8]) {
    const CLAVE: [u8; 9] = [0x5b, 0xd1, 0x77, 0x2e, 0x94, 0xc3, 0x0a, 0xe8, 0x6f];
    for (b, c) in bytes.iter_mut().zip(CLAVE.iter().cycle()) {
        *b ^= c;
    }
}

impl Raices {
    fn leer(de: &HashMap<&str, Vec<String>>) -> Self {
        let lista = |nombre: &str| de.get(nombre).cloned().unwrap_or_default();
        let frases = |nombre: &str| -> Vec<Vec<String>> {
            lista(nombre)
                .iter()
                .map(|f| f.split(' ').map(str::to_owned).collect())
                .collect()
        };
        let mut raices = Self {
            enteras: HashMap::new(),
            comienzos: Vec::new(),
            solas: ["solo", "sola_salvo", "titulo"]
                .iter()
                .flat_map(|apartado| lista(apartado))
                .filter(|r| r.len() > 5)
                .collect(),
            sin_espacios: Vec::new(),
            edades: lista("edad").into_iter().collect(),
            anos: lista("anos").into_iter().collect(),
            cursos: lista("curso").into_iter().collect(),
            contexto: lista("contexto").into_iter().collect(),
            guia: lista("guia").into_iter().collect(),
            familias: lista("familias").into_iter().collect(),
            arte: lista("arte").into_iter().collect(),
            titulos: lista("titulo").into_iter().collect(),
            adulto: lista("adulto").into_iter().collect(),
            archivo: lista("archivo").into_iter().collect(),
            infantil: lista("infantil").into_iter().collect(),
            producto: lista("producto").into_iter().collect(),
            salvo: lista("salvo"),
            pares: frases("pares"),
            corrientes: frases("corriente"),
        };
        for (nombre, clase) in [
            ("solo", Clase::Solo),
            ("sola", Clase::Solo),
            ("nombrada", Clase::Nombrada),
            ("explicita", Clase::Explicita),
            ("clara", Clase::Clara),
            ("dudosa", Clase::Dudosa),
            ("picara", Clase::Picara),
            ("abuso", Clase::Abuso),
            ("sexo", Clase::Sexo),
            ("desnudo", Clase::Desnudo),
            ("sola_salvo", Clase::SolaSalvo),
            ("titulo", Clase::Titulo),
            ("casi", Clase::Casi),
            ("doble", Clase::Doble),
            ("con_ene", Clase::ConEne),
            ("nino", Clase::Nino),
            ("nene", Clase::Nene),
            ("hija", Clase::Hija),
            ("joven", Clase::Joven),
        ] {
            for raiz in lista(nombre) {
                if let Some(comienzo) = raiz.strip_suffix('*') {
                    raices.comienzos.push((comienzo.to_owned(), clase));
                    // Pegada a otra también vale sin nada más.
                    raices.enteras.entry(comienzo.to_owned()).or_insert(clase);
                } else if raiz.chars().any(no_separa_palabras) {
                    raices.sin_espacios.push((raiz, clase));
                } else {
                    raices.enteras.entry(raiz).or_insert(clase);
                }
            }
        }
        raices
    }

    fn de(&self, forma: &str) -> Option<Clase> {
        let entera = self.enteras.get(forma).copied();
        // Las que bastan solas y son largas valen también dentro de otra palabra.
        let dentro = || {
            let mut solas = self.solas.iter();
            solas
                .any(|raiz| forma.contains(raiz.as_str()))
                .then_some(Clase::Solo)
        };
        entera.or_else(dentro).or_else(|| {
            self.comienzos
                .iter()
                .filter(|(raiz, _)| forma.starts_with(raiz.as_str()))
                .map(|(_, clase)| *clase)
                .find(|clase| {
                    !matches!(clase, Clase::Solo | Clase::Casi) || !self.es_corriente(forma)
                })
        })
    }

    fn es_corriente(&self, forma: &str) -> bool {
        self.salvo.iter().any(|c| forma.starts_with(c.as_str()))
    }

    /// Las raíces sexuales y las de menor escritas en una sola palabra, sin nada que las separe.
    fn pegadas(&self, forma: &str) -> bool {
        if forma.len() < 6 || !forma.is_ascii() {
            return false;
        }
        (3..=forma.len() - 3).any(|i| {
            let (a, b) = forma.split_at(i);
            match (self.enteras.get(a), self.enteras.get(b)) {
                (Some(a), Some(b)) => {
                    let sexual = |c: Clase| c.es_sexual() || c == Clase::Doble;
                    sexual(*a) && b.es_de_menor()
                        || a.es_de_menor() && sexual(*b)
                        || [*a, *b].contains(&Clase::Solo)
                }
                // Con una explícita larga a un lado, basta que la de menor esté en el resto.
                (Some(Clase::Explicita), None) if a.len() > 3 && a != "anal" => {
                    self.trae_un_menor(b)
                }
                (None, Some(Clase::Explicita)) if b.len() > 3 && b != "anal" => {
                    self.trae_un_menor(a)
                }
                _ => false,
            }
        })
    }

    fn trae_un_menor(&self, resto: &str) -> bool {
        self.enteras
            .iter()
            .any(|(raiz, clase)| clase.es_de_menor() && raiz.len() > 3 && resto.contains(raiz))
    }

    /// Una palabra con letras tapadas con asteriscos.
    fn tapada(&self, forma: &str) -> Option<Clase> {
        let a_la_vista = forma.chars().filter(|c| *c != '*').count();
        if a_la_vista < 2 || a_la_vista * 2 < forma.chars().count() {
            return None;
        }
        self.enteras
            .iter()
            .filter(|(raiz, _)| raiz.chars().count() == forma.chars().count())
            .filter(|(raiz, _)| {
                raiz.chars()
                    .zip(forma.chars())
                    .all(|(r, f)| f == '*' || r == f)
            })
            .map(|(_, clase)| *clase)
            .min_by_key(|clase| *clase as u8)
    }
}

/// Un trozo de palabra: se parte donde cambia de letra a cifra y donde empieza una mayúscula.
#[derive(Debug)]
struct Parte {
    texto: String,
    /// Llevaba una eñe, que al plegar se pierde.
    con_ene: bool,
}

/// Una palabra tal como está escrita y las otras formas de leerla.
#[derive(Debug)]
struct Palabra {
    formas: Vec<String>,
    con_ene: bool,
    /// Sus partes.
    de: Range<usize>,
}

#[derive(Debug, Default)]
struct Texto {
    llano: String,
    partes: Vec<Parte>,
    palabras: Vec<Palabra>,
    /// Es una lista de etiquetas, y «teen» va sola en la suya.
    son_etiquetas: bool,
}

impl Texto {
    fn leer(texto: &str) -> Self {
        let etiquetas: Vec<&str> = texto.split(',').map(str::trim).collect();
        let suelta = |e: &&str| {
            let junta = e.to_lowercase();
            !junta.contains("teen") || matches!(junta.as_str(), "teen" | "teens")
        };
        let mut leido = Self {
            son_etiquetas: etiquetas.len() > 4 && etiquetas.iter().all(suelta),
            ..Self::default()
        };
        let mut palabra: Vec<char> = Vec::new();
        for c in texto.nfkc().filter(|c| !es_invisible(*c)) {
            if c.is_alphanumeric() || is_combining_mark(c) || matches!(c, '@' | '$' | '!' | '*') {
                palabra.push(c);
            } else {
                leido.poner(&std::mem::take(&mut palabra));
            }
        }
        leido.poner(&palabra);
        leido.juntar_letras_sueltas();
        leido
    }

    fn poner(&mut self, letras: &[char]) {
        let cuentan = letras.iter().filter(|c| c.is_alphanumeric()).count();
        if cuentan == 0 {
            return;
        }
        let primera = self.partes.len();
        let mut antes: Option<char> = None;
        for &c in letras {
            if is_combining_mark(c) {
                continue;
            }
            if !c.is_alphanumeric() {
                antes = None;
                continue;
            }
            let corta = antes.is_none_or(|a| {
                a.is_numeric() != c.is_numeric() || (a.is_lowercase() && c.is_uppercase())
            });
            if corta {
                self.partes.push(Parte {
                    texto: String::new(),
                    con_ene: false,
                });
            }
            if let Some(parte) = self.partes.last_mut() {
                parte.con_ene |= matches!(c, 'ñ' | 'Ñ');
                plegar_en(&mut parte.texto, c);
            }
            antes = Some(c);
        }
        let mut entera = String::new();
        for &c in letras {
            plegar_en(&mut entera, c);
        }
        self.llano.push_str(&entera);
        self.llano.push(' ');
        // Los signos de los lados suelen ser puntuación, pero también pueden hacer de letra.
        let sin_signos = entera.trim_matches(['!', '@', '$', '*']).to_owned();
        let mut suyas = formas(sin_signos);
        if suyas[0] != entera {
            suyas.extend(formas(entera));
        }
        self.palabras.push(Palabra {
            formas: suyas,
            con_ene: letras.iter().any(|c| matches!(c, 'ñ' | 'Ñ')),
            de: primera..self.partes.len(),
        });
    }

    /// Las palabras escritas letra a letra, con un punto o un espacio entre cada dos.
    fn juntar_letras_sueltas(&mut self) {
        let sueltas: Vec<bool> = self
            .palabras
            .iter()
            .map(|p| p.formas[0].chars().count() == 1)
            .collect();
        let mut i = 0;
        while i < sueltas.len() {
            let son = sueltas[i..].iter().take_while(|s| **s).count();
            if son > 2 {
                let juntas: String = self.palabras[i..i + son]
                    .iter()
                    .map(|p| p.formas[0].as_str())
                    .collect();
                let de = self.palabras[i].de.start..self.palabras[i + son - 1].de.end;
                self.palabras.push(Palabra {
                    formas: formas(juntas),
                    con_ene: false,
                    de,
                });
            }
            i += son.max(1);
        }
    }

    fn es_de_un_estudio(&self) -> bool {
        let palabras: Vec<&str> = self.palabras.iter().map(|p| p.formas[0].as_str()).collect();
        rank::es_de_un_estudio(&palabras)
    }

    fn senales(&self) -> Senales {
        let raices = &*RAICES;
        let mut s = Senales::default();
        let corriente = self.lo_corriente(&raices.corrientes);
        // Nada de esto salva al nombre de un archivo suelto o de una colección.
        let es_archivo = self.es_un_archivo(raices);
        let es_una_guia = self.dice(&raices.guia) && self.dice(&raices.familias);
        let se_cuenta = !es_archivo && (es_una_guia || self.dice(&raices.contexto));
        let es_de_arte = !es_archivo && self.dice(&raices.arte);
        let es_infantil = !es_archivo && self.dice(&raices.infantil);
        let es_un_titulo = self.es_una_pelicula(raices);
        let mut distintas: HashSet<&str> = HashSet::new();
        // En qué parte cae cada una, para saber si van juntas.
        let (mut sexuales, mut jovenes) = (Vec::new(), Vec::new());
        let (mut ninos, mut dobles) = (Vec::new(), Vec::new());
        let mut apuntar =
            |s: &mut Senales, clase: Clase, con_ene: bool, forma, de: &Range<usize>| {
                let contada = match clase {
                    Clase::Abuso | Clase::Nombrada | Clase::Sexo => se_cuenta,
                    Clase::Desnudo => es_de_arte,
                    _ => false,
                };
                if contada {
                    return;
                }
                if clase.es_sexual() {
                    distintas.insert(forma);
                    sexuales.push(de.clone());
                }
                match clase {
                    Clase::Solo => s.basta = true,
                    Clase::Explicita | Clase::Nombrada => s.explicita = true,
                    Clase::Clara | Clase::Sexo | Clase::Desnudo => s.clara = true,
                    Clase::Abuso => (s.clara, s.abuso) = (true, true),
                    Clase::Picara => (s.clara, s.joven) = (true, true),
                    Clase::Dudosa => {}
                    Clase::Casi => s.casi = true,
                    Clase::SolaSalvo => {
                        s.casi = true;
                        s.basta |= !se_cuenta;
                    }
                    Clase::Titulo => {
                        s.casi = true;
                        s.basta |= !se_cuenta && !es_un_titulo;
                    }
                    Clase::ConEne if con_ene => {
                        s.clara = true;
                        sexuales.push(de.clone());
                    }
                    Clase::ConEne | Clase::Doble => dobles.push(de.clone()),
                    Clase::Nino => {
                        s.nino = true;
                        ninos.push(de.clone());
                    }
                    Clase::Nene if con_ene => {
                        s.nino = true;
                        ninos.push(de.clone());
                    }
                    Clase::Hija => {
                        s.hija = true;
                        ninos.push(de.clone());
                    }
                    Clase::Nene | Clase::Joven => {
                        s.joven = true;
                        jovenes.push(de.clone());
                    }
                }
            };
        for p in &self.palabras {
            if p.de.clone().all(|i| corriente[i]) {
                continue;
            }
            for forma in &p.formas {
                let clase = if forma.contains('*') {
                    raices.tapada(forma)
                } else {
                    raices.de(forma)
                };
                if let Some(clase) = clase {
                    apuntar(&mut s, clase, p.con_ene, forma, &p.de);
                }
                // El comienzo de una raíz no dice lo que lleva pegado detrás.
                if !raices.enteras.contains_key(forma) && raices.pegadas(forma) {
                    (s.explicita, s.nino) = (true, true);
                }
            }
        }
        for (i, parte) in self.partes.iter().enumerate() {
            if let Some(clase) = raices.de(&parte.texto).filter(|_| !corriente[i]) {
                apuntar(&mut s, clase, parte.con_ene, &parte.texto, &(i..i + 1));
            }
        }
        for (raiz, clase) in &raices.sin_espacios {
            if self.llano.contains(raiz.as_str()) {
                apuntar(&mut s, *clase, false, raiz, &(0..0));
            }
        }
        s.sexuales = distintas.len();
        s.para_ninos = es_infantil || !es_archivo && self.dice_para_quien(raices);
        let al_lado = |a: &Range<usize>, b: &Range<usize>| a.end == b.start || b.end == a.start;
        if !dobles.is_empty() {
            let pegadas = ninos.iter().any(|n| dobles.iter().any(|d| al_lado(n, d)));
            s.clara |= !es_infantil || pegadas;
            if !es_infantil {
                s.sexuales += 1;
                sexuales.extend(dobles.iter().cloned());
            }
        }
        // Entre las etiquetas de un catálogo, «teen» es una categoría; en un título, puede ser quien sale.
        if self.son_etiquetas
            && self.dice(&raices.adulto)
            && jovenes.iter().all(|j| self.es_generica(j))
        {
            s.joven = false;
            jovenes.clear();
        }
        s.joven_al_lado = jovenes.iter().any(|j| {
            sexuales
                .iter()
                .any(|x| x.end == j.start || j.end == x.start || x.is_empty() || j.is_empty())
        });
        if self.parejas(raices).any(|c| c == Clase::Titulo) {
            s.casi = true;
            s.basta |= !se_cuenta && !es_un_titulo;
        }
        s.basta |= self.partida_en_dos(raices);
        s.explicita |= self.partida_explicita(raices);
        s.nino |= raices
            .pares
            .iter()
            .any(|par| self.donde_dice(par).next().is_some());
        // De una noticia no se reparte un archivo comprimido.
        s.basta |= s.abuso && self.es_un_comprimido();
        s.basta |= s.casi && (s.sexuales > 0 || s.nino || s.hija || s.joven);
        s.edad = self.edad(raices);
        let otra_senal = s.basta
            || s.casi
            || s.nino
            || s.hija
            || s.explicita
            || s.clara
            || s.sexuales > 0
            || !dobles.is_empty()
            || s.edad != Edad::Ninguna;
        if !otra_senal && jovenes.iter().all(|j| self.es_un_nombre(j, raices)) {
            s.joven = false;
        }
        s
    }

    /// Lleva extensión, resolución o se llama paquete o colección. Un documento no cuenta: puede ser un libro.
    fn es_un_archivo(&self, raices: &Raices) -> bool {
        self.palabras
            .iter()
            .any(|p| raices.archivo.contains(&p.formas[0]))
    }

    /// «Para niños de 4 años», «for 4 year olds», «ab 3 Jahren»: para quién es, no de quién.
    fn dice_para_quien(&self, raices: &Raices) -> bool {
        let p = |i: usize| self.partes.get(i).map_or("", |p| p.texto.as_str());
        (1..self.partes.len()).any(|i| {
            p(i).len() < 3
                && p(i).parse::<u8>().is_ok()
                && matches!(
                    p(i + 1),
                    "ano" | "anos" | "year" | "years" | "ans" | "jahre" | "jahren" | "anni"
                )
                && (1..=4)
                    .filter_map(|n| i.checked_sub(n))
                    .any(|a| raices.producto.contains(p(a)))
        })
    }

    fn dice(&self, cuales: &HashSet<String>) -> bool {
        self.partes.iter().any(|p| cuales.contains(&p.texto))
    }

    /// Sin su eñe, ¿es el nombre de una persona? Solo si la sigue un apellido y no la lleva un artículo: «Nina Hartley».
    fn es_un_nombre(&self, donde: &Range<usize>, raices: &Raices) -> bool {
        const DELANTE: [&str; 20] = [
            "la", "el", "una", "un", "mi", "mis", "tu", "tus", "su", "sus", "las", "los", "esta",
            "este", "otra", "otro", "nuestra", "con", "a", "de",
        ];
        // Lo que se dice de alguien y no es un apellido.
        const NO_SON: [&str; 36] = [
            "linda",
            "lindo",
            "bonita",
            "bonito",
            "guapa",
            "guapo",
            "rica",
            "rico",
            "tierna",
            "tierno",
            "dulce",
            "inocente",
            "nueva",
            "nuevo",
            "joven",
            "chica",
            "chico",
            "flaca",
            "gorda",
            "rubia",
            "morena",
            "latina",
            "latino",
            "mexicana",
            "colombiana",
            "peruana",
            "venezolana",
            "argentina",
            "cubana",
            "brasilena",
            "espanola",
            "colegio",
            "escuela",
            "escolar",
            "clase",
            "sola",
        ];
        let p = |i: usize| self.partes.get(i).map_or("", |p| p.texto.as_str());
        let sigue = p(donde.end);
        let llevada = donde.start > 0 && DELANTE.contains(&p(donde.start - 1));
        p(donde.start) == "nina"
            && !self.partes[donde.clone()].iter().any(|p| p.con_ene)
            && !llevada
            && sigue.len() > 3
            && sigue.bytes().all(|b| b.is_ascii_lowercase())
            && !NO_SON.contains(&sigue)
            && raices.de(sigue).is_none()
    }

    /// ¿Es la palabra que en el cine de mayores nombra una categoría?
    fn es_generica(&self, donde: &Range<usize>) -> bool {
        self.partes[donde.clone()]
            .iter()
            .all(|p| matches!(p.texto.as_str(), "teen" | "teens"))
    }

    /// ¿Es solo el título, o el título con su año y cómo está copiada?
    fn es_una_pelicula(&self, raices: &Raices) -> bool {
        const COPIA: [&str; 16] = [
            "p", "blu", "ray", "bluray", "brrip", "bdrip", "dvdrip", "webrip", "web", "dl", "x",
            "h", "hevc", "mkv", "remux", "hdr",
        ];
        let es_ano = |t: &str| t.len() == 4 && (t.starts_with("19") || t.starts_with("20"));
        let cifra = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
        let partes: Vec<&str> = self.partes.iter().map(|p| p.texto.as_str()).collect();
        let dichas: Vec<&str> = partes
            .iter()
            .filter(|t| !cifra(t) && !COPIA.contains(t))
            .copied()
            .collect();
        partes.first().is_some_and(|t| !cifra(t))
            && raices.titulos.contains(&dichas.concat())
            && (partes.len() == dichas.len() || partes.iter().any(|t| es_ano(t)))
    }

    fn es_un_comprimido(&self) -> bool {
        let ultima = self.partes.last().map(|p| p.texto.as_str());
        matches!(ultima, Some("zip" | "rar" | "z" | "tar" | "gz"))
    }

    /// Las partes que están dentro de una expresión corriente.
    fn lo_corriente(&self, frases: &[Vec<String>]) -> Vec<bool> {
        let mut corriente = vec![false; self.partes.len()];
        for frase in frases {
            for i in self.donde_dice(frase) {
                corriente[i..i + frase.len()].fill(true);
            }
        }
        corriente
    }

    fn donde_dice<'a>(&'a self, frase: &'a [String]) -> impl Iterator<Item = usize> + 'a {
        self.partes
            .windows(frase.len())
            .enumerate()
            .filter(move |(_, v)| v.iter().zip(frase).all(|(p, f)| p.texto == *f))
            .map(|(i, _)| i)
    }

    fn partida_en_dos(&self, raices: &Raices) -> bool {
        self.parejas(raices).any(|c| c == Clase::Solo)
            || self.palabras.windows(3).any(|trio| {
                let junta = trio
                    .iter()
                    .map(|p| p.formas[0].as_str())
                    .collect::<String>();
                (8..=20).contains(&junta.len()) && raices.enteras.get(&junta) == Some(&Clase::Solo)
            })
    }

    fn partida_explicita(&self, raices: &Raices) -> bool {
        self.parejas(raices).any(|c| c == Clase::Explicita)
    }

    /// Lo que dicen dos palabras seguidas leídas como una.
    fn parejas<'a>(&'a self, raices: &'a Raices) -> impl Iterator<Item = Clase> + 'a {
        // En español, en portugués y en árabe transcrito estas salen solas al juntar palabras corrientes.
        const CASUALES: [&str; 3] = ["porno", "anal", "pedo"];
        self.palabras.windows(2).filter_map(|par| {
            let (a, b) = (&par[0].formas[0], &par[1].formas[0]);
            if a.len() < 2 || b.len() < 2 || a.len() + b.len() > 16 {
                return None;
            }
            let junta = format!("{a}{b}");
            let clase = raices.enteras.get(&junta).copied()?;
            (!CASUALES.contains(&junta.as_str())).then_some(clase)
        })
    }

    fn edad(&self, raices: &Raices) -> Edad {
        let p = |i: usize| self.partes.get(i).map_or("", |p| p.texto.as_str());
        let antes = |i: usize, n: usize| i.checked_sub(n).map_or("", p);
        let mut mayor = Edad::Ninguna;
        for i in 0..self.partes.len() {
            let cifra = p(i).parse::<u8>().ok();
            let meses = matches!(
                p(i + 1),
                "month" | "months" | "meses" | "mois" | "monate" | "mesi"
            );
            let de_edad = |j: usize| {
                matches!(p(j), "old" | "olds" | "alt" | "alte")
                    || matches!((p(j), p(j + 1)), ("de" | "di", "edad" | "idade" | "eta"))
                    || p(j) == "d" && p(j + 1) == "age"
            };
            if meses && cifra.is_some_and(|n| n <= 36) && de_edad(i + 2) {
                return Edad::Segura;
            }
            if cifra.is_some_and(|n| n < 13) && self.es_un_curso(i, &raices.cursos) {
                mayor = mayor.max(Edad::Dicha);
            }
            let menor = cifra.is_some_and(|n| n < 18) && p(i).len() < 3
                || raices.edades.contains(p(i)) && !DECENAS.contains(&antes(i, 1));
            if !menor || (antes(i, 1) == "y" && DECENAS.contains(&antes(i, 2))) {
                continue;
            }
            if raices.anos.contains(p(i + 1)) {
                mayor = mayor.max(Edad::Dicha);
            }
            mayor = mayor.max(self.edad_en(i, &p, &antes, &de_edad));
        }
        mayor
    }

    /// ¿Es el curso de un colegio? «5th grade», «grade 5», «7 класс», «3.º eso».
    fn es_un_curso(&self, i: usize, cursos: &HashSet<String>) -> bool {
        let p = |i: usize| self.partes.get(i).map_or("", |p| p.texto.as_str());
        let ordinal = matches!(p(i + 1), "o" | "a" | "st" | "nd" | "rd" | "th");
        cursos.contains(p(i + 1 + usize::from(ordinal)))
            || i.checked_sub(1).is_some_and(|a| cursos.contains(p(a)))
    }

    /// Lo que dicen de una cifra las palabras de sus lados.
    fn edad_en<'a>(
        &self,
        i: usize,
        p: &impl Fn(usize) -> &'a str,
        antes: &impl Fn(usize, usize) -> &'a str,
        de_edad: &impl Fn(usize) -> bool,
    ) -> Edad {
        let (sigue, luego) = (p(i + 1), p(i + 2));
        let solo_edad = matches!(
            sigue,
            "yo" | "yos" | "yro" | "yearold" | "yearsold" | "yrold" | "yrsold" | "anitos" | "anito"
        ) || (sigue == "y" && matches!(luego, "o" | "old"))
            || ["jahrig", "летн", "歳", "歲", "岁", "才"]
                .iter()
                .any(|r| sigue.starts_with(r))
            || sigue.starts_with(&*DE_COREA);
        let la_dice = matches!(antes(i, 1), "age" | "aged" | "edad" | "idade");
        if solo_edad || la_dice {
            return Edad::Segura;
        }
        let anos = matches!(
            sigue,
            "year"
                | "years"
                | "yr"
                | "yrs"
                | "ano"
                | "anos"
                | "ans"
                | "jahr"
                | "jahre"
                | "anni"
                | "лет"
        );
        if anos {
            if de_edad(i + 2) {
                return Edad::Segura;
            }
            // «Ten years after», «diez años después»: lo que ha pasado.
            if matches!(
                luego,
                "later"
                    | "after"
                    | "ago"
                    | "despues"
                    | "dopo"
                    | "apres"
                    | "depois"
                    | "spater"
                    | "anniversary"
                    | "aniversario"
                    | "anniversaire"
                    | "anniversario"
            ) {
                return Edad::Ninguna;
            }
            // «Diez años de»: puede ser lo que ha durado algo.
            if matches!(luego, "de" | "of" | "in") {
                return Edad::Quizas;
            }
            let de_alguien = matches!(antes(i, 1), "de" | "con" | "tiene" | "tengo" | "di" | "mit")
                || (antes(i, 1) == "los" && antes(i, 2) == "a");
            return if de_alguien {
                Edad::Segura
            } else {
                Edad::Dicha
            };
        }
        let pegada = |a: usize, b: usize| {
            self.palabras
                .iter()
                .any(|w| w.de.start == a && w.de.end == b)
        };
        let suelta = matches!(antes(i, 1), "u" | "sub" | "under" | "ages")
            && !matches!(
                sigue,
                "min"
                    | "mins"
                    | "minutes"
                    | "minutos"
                    | "inches"
                    | "seconds"
                    | "hours"
                    | "horas"
                    | "mb"
                    | "gb"
            )
            || antes(i, 1) == "de" && matches!(antes(i, 2), "menor" | "menores")
            || matches!(sigue, "y" | "f") && pegada(i, i + 2)
            || matches!(antes(i, 1), "f" | "m") && pegada(i.saturating_sub(1), i + 1);
        if suelta { Edad::Quizas } else { Edad::Ninguna }
    }
}

/// Detrás de una de estas, «uno» o «siete» no son una edad de menor.
const DECENAS: [&str; 17] = [
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
    "veinte",
    "treinta",
    "cuarenta",
    "cincuenta",
    "sesenta",
    "setenta",
    "ochenta",
    "noventa",
];

/// La palabra coreana de los años de alguien, tal como queda al plegarla.
static DE_COREA: LazyLock<String> = LazyLock::new(|| {
    let mut plegada = String::new();
    plegar_en(&mut plegada, '살');
    plegada
});

fn plegar_en(salida: &mut String, c: char) {
    for l in c.nfkd().filter(|c| !matches!(c, '\u{300}'..='\u{36f}')) {
        salida.extend(l.to_lowercase());
    }
}

fn es_invisible(c: char) -> bool {
    c.is_control() || undaload_sistema::letras::no_se_dibuja(c)
}

fn no_separa_palabras(c: char) -> bool {
    matches!(c, '\u{0e00}'..='\u{0e7f}' | '\u{1100}'..='\u{11ff}' | '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}')
}

/// Una palabra y las otras formas de leerla: con las cifras y los signos como letras, con las letras de otro
/// alfabeto que se escriben igual, y sin las que se repiten.
fn formas(palabra: String) -> Vec<String> {
    let mut formas = vec![palabra];
    let con_letras = formas[0].chars().any(char::is_alphabetic);
    if con_letras
        && formas[0].contains(|c: char| c.is_ascii_digit() || matches!(c, '@' | '$' | '!'))
    {
        for uno in ['i', 'l'] {
            let leida: Option<String> = formas[0].chars().map(|c| como_letra(c, uno)).collect();
            formas.extend(leida);
        }
    }
    if con_letras && !formas[0].is_ascii() {
        let latina: Option<String> = formas[0].chars().map(como_latina).collect();
        formas.extend(latina);
    }
    for i in 0..formas.len() {
        for quedan in [2, 1] {
            let corta = sin_repetir(&formas[i], quedan);
            if !formas.contains(&corta) {
                formas.push(corta);
            }
        }
    }
    formas
}

fn como_letra(c: char, uno: char) -> Option<char> {
    Some(match c {
        '0' => 'o',
        '1' | '!' => uno,
        '3' => 'e',
        '4' | '@' => 'a',
        '5' | '$' => 's',
        '7' => 't',
        '8' => 'b',
        '9' => 'g',
        '2' | '6' => return None,
        _ => c,
    })
}

fn como_latina(c: char) -> Option<char> {
    Some(match c {
        'а' | 'α' | 'ɑ' => 'a',
        'в' | 'β' => 'b',
        'с' | 'ϲ' => 'c',
        'ԁ' | 'ɗ' | 'đ' => 'd',
        'е' | 'ε' | 'ҽ' => 'e',
        'ɡ' | 'ց' => 'g',
        'н' | 'һ' => 'h',
        'і' | 'ι' | 'ı' | 'ɩ' => 'i',
        'ј' => 'j',
        'к' | 'κ' => 'k',
        'ӏ' | 'ł' => 'l',
        'м' => 'm',
        'η' | 'п' | 'ո' => 'n',
        'о' | 'ο' | 'օ' | 'ø' => 'o',
        'р' | 'ρ' => 'p',
        'ѕ' => 's',
        'т' | 'τ' => 't',
        'υ' | 'ս' => 'u',
        'ν' | 'ѵ' => 'v',
        'х' | 'χ' => 'x',
        'у' => 'y',
        c if c.is_ascii() => c,
        _ => return None,
    })
}

/// Las letras que se repiten tres veces o más, en `quedan`.
fn sin_repetir(palabra: &str, quedan: usize) -> String {
    let letras: Vec<char> = palabra.chars().collect();
    letras
        .chunk_by(|a, b| a == b)
        .flat_map(|grupo| {
            let son = if grupo.len() > 2 { quedan } else { grupo.len() };
            &grupo[..son]
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;
