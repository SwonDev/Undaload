//! Qué querría de un programa o de un juego quien busca desde este Mac: que vaya aquí, que venga de quien lo hace y que
//! sea el último. Es un solo criterio: con él se ordena la lista, se elige la copia que baja el botón, se recomienda una
//! y lo cuentan la fila y la ficha. De lo que no es un programa no opina.

use std::collections::{HashMap, HashSet};

use undaload_sources::category::Category;
use undaload_sources::juego::Encaje;
use undaload_sources::programa::{self, Chip, Programa, Sistema, Version};
use undaload_sources::publicacion::{self, Especie};
use undaload_sources::rank::Cobertura;
use undaload_sources::source::SourceKind;

use crate::consultor::{self, Pedido};
use crate::programas::visto::hay_rosetta;
use crate::state::Resultado;

/// ¿Va donde se quiere?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Va {
    Si,
    /// Nadie dice para qué es, o es de una consola y va con un emulador.
    NoConsta,
    No,
}

/// Lo que ordena a los programas, de mejor a peor: si va aquí y de quién viene, cuántas versiones más nuevas hay y si es
/// la de este procesador. Buscando programas, lo que no lo es va detrás de los que sirven.
pub type Puesto = (u8, usize, u8);

/// El criterio de una búsqueda, con lo que hay en su lista.
#[derive(Debug, PartialEq, Eq)]
pub struct Criterio {
    /// Para qué se quiere: este Mac, salvo que se pida otra cosa.
    destino: Sistema,
    /// Lo que se busca, por su nombre y por los otros que tiene, sin espacios.
    buscados: Vec<String>,
    /// Se buscan programas: si no, que uno vaya aquí no lo pone por delante de una película.
    de_programas: bool,
    /// Las versiones que hay de cada uno, de la que conviene a la que menos.
    versiones: HashMap<String, Vec<Version>>,
    /// Entre lo que lleva todo lo buscado hay alguno que va donde se quiere.
    hay_donde_se_quiere: bool,
    /// La última acabada de cada uno, según quien es de fiar; si no hay nadie, según los demás.
    ultimas: HashMap<String, Version>,
    /// En este Mac se abre lo que es para Intel.
    rosetta: bool,
    /// Se pide un parche, una ampliación o su música: entonces no van detrás.
    pide_anadidos: bool,
}

/// Lo que dice de él su nombre, si es un programa o un juego.
pub fn programa(r: &Resultado) -> Option<&Programa> {
    r.ficha.programa.as_deref()
}

/// ¿Es algo que se abre en un ordenador, un móvil o una consola?
pub fn es_programa(r: &Resultado) -> bool {
    match r.hit.category {
        Category::Programas | Category::Games | Category::Android => true,
        Category::Otros => {
            de_un_instalador(r) || programa(r).is_some_and(|p| !p.para_que().is_empty())
        }
        _ => false,
    }
}

/// ¿Es un programa para este Mac que, una vez bajado y analizado, se instala desde la app?
pub fn se_instala_aqui(r: &Resultado) -> bool {
    r.descargable()
        && es_programa(r)
        && sistemas(r).contains(&undaload_sources::programa::Sistema::Mac)
        && va_aqui(r) != Some(false)
}

/// ¿Es uno de los trozos de un instalador de Windows?
fn de_un_instalador(r: &Resultado) -> bool {
    // Partir el nombre de todos costaría: los que lo son ya se han leído como trozos.
    r.ficha
        .obra
        .as_deref()
        .is_some_and(|o| o.starts_with(undaload_sources::obra::DE_TROZOS))
        && undaload_sources::piezas::trozo(&r.hit.title).is_some_and(|t| t.con_instalador)
}

/// ¿Acompaña a un juego o a un programa sin serlo? Un parche, una ampliación, su música, su guía.
fn es_un_anadido(r: &Resultado) -> bool {
    r.proyecto.is_none()
        && matches!(
            crate::entera::leido(r).lectura.especie,
            Some(
                Especie::Parche
                    | Especie::Ampliacion
                    | Especie::BandaSonora
                    | Especie::Libro
                    | Especie::Comic
                    | Especie::Audiolibro
                    | Especie::Acerca
            )
        )
}

/// Para qué sistemas es: lo dice su nombre o, si calla, la fuente que solo tiene de uno.
pub fn sistemas(r: &Resultado) -> Vec<Sistema> {
    if de_un_instalador(r) {
        return vec![Sistema::Windows];
    }
    let dichos = programa(r).map_or_else(Vec::new, |p| p.para_que().to_vec());
    if !dichos.is_empty() || !es_programa(r) || programa(r).is_some_and(|p| p.sistema_entero) {
        return dichos;
    }
    if let Some(Encaje::Funciona | Encaje::SegunSuAutor) = r.juego.as_ref().map(|j| j.encaje) {
        return vec![Sistema::Mac];
    }
    match r.hit.source {
        SourceKind::Homebrew | SourceKind::HomebrewCasks => vec![Sistema::Mac],
        SourceKind::Fdroid | SourceKind::IzzyOnDroid => vec![Sistema::Android],
        SourceKind::HomebrewHub => vec![Sistema::Maquina(t!("Game Boy"))],
        SourceKind::MsxDev => vec![Sistema::Maquina("MSX")],
        SourceKind::Mame => vec![Sistema::Maquina(t!("una recreativa"))],
        _ => Vec::new(),
    }
}

/// Para qué procesador dice ser.
pub fn chip(r: &Resultado) -> Option<Chip> {
    let p = programa(r)?;
    // FOSS Torrents pone «(amd64)» cuando no lo sabe, también a los universales y al código. Si es de Intel, dice
    // «Intel» o «x86_64».
    let de_relleno = r.hit.source == SourceKind::FossTorrents
        && p.chip == Some(Chip::Intel)
        && p.es_para(Sistema::Mac)
        && r.hit.title.contains("amd64")
        && !r.hit.title.contains("Intel");
    p.chip.filter(|_| !de_relleno)
}

/// ¿Lo publica quien lo hace, o un sitio que solo reparte lo que publica quien lo hace? De lo demás puede haberlo
/// tocado cualquiera.
///
/// En una forja publica cualquiera: hay cuentas que copian el nombre de un programa conocido para colar otra cosa. Vale
/// la que ha marcado bastante gente.
pub fn es_de_fiar(r: &Resultado) -> bool {
    /// Estrellas que no se consiguen con un puñado de cuentas de mentira.
    const BASTANTES: u64 = 100;
    let de_su_autor = r.proyecto.as_ref().is_some_and(|p| {
        !matches!(p.forja, SourceKind::GitHub | SourceKind::GitLab)
            || p.estrellas >= BASTANTES
            || r.es_rehecho()
    });
    r.aviso.is_none()
        && (de_su_autor
            || r.hit.source.lo_publica_su_autor()
            || matches!(
                r.hit.source,
                SourceKind::FossTorrents
                    | SourceKind::Sistemas
                    | SourceKind::Tiendas
                    | SourceKind::ItchIo
                    | SourceKind::Mame
                    | SourceKind::Aventuras
            ))
}

impl Default for Criterio {
    fn default() -> Self {
        Self {
            destino: Sistema::Mac,
            buscados: Vec::new(),
            de_programas: false,
            versiones: HashMap::new(),
            hay_donde_se_quiere: false,
            ultimas: HashMap::new(),
            rosetta: hay_rosetta(),
            pide_anadidos: false,
        }
    }
}

impl Criterio {
    /// El de lo que se ha pedido. `lista` es todo lo que se va a comparar.
    pub fn de(pedido: &Pedido<'_>, claves: &[Vec<String>], lista: &[Resultado]) -> Self {
        let destino = programa::sistema_pedido(pedido.texto).unwrap_or(match pedido.categoria {
            Some(Category::Android) => Sistema::Android,
            _ => Sistema::Mac,
        });
        let buscados: Vec<String> = std::iter::once(pedido.texto)
            .chain(pedido.nombres.iter().map(String::as_str))
            .map(programa::junto)
            .filter(|n| !n.is_empty())
            .collect();
        let de_programas = match pedido.categoria {
            Some(Category::Programas | Category::Games | Category::Android) => true,
            // Lo tiene quien solo reparte programas, y con ese nombre: es un programa, por mucho manual que haya.
            None | Some(Category::Otros)
                if lista.iter().any(|r| {
                    es_programa(r)
                        && es_de_fiar(r)
                        && programa(r).is_some_and(|p| buscados.contains(&p.familia))
                }) =>
            {
                true
            }
            None | Some(Category::Otros) => {
                // Lo que más hay entre lo que lleva todo lo buscado.
                let suyos = lista.iter().filter(|r| {
                    !r.hit.source.es_plataforma()
                        && consultor::cobertura(r, claves) == Cobertura::Toda
                });
                let (si, no) = suyos.fold((0, 0), |(si, no), r| {
                    let es = es_programa(r);
                    (si + usize::from(es), no + usize::from(!es))
                });
                si > no
            }
            _ => false,
        };
        let mut versiones: HashMap<String, Vec<Version>> = HashMap::new();
        let mut ultimas: HashMap<String, (bool, Version)> = HashMap::new();
        for r in lista.iter().filter(|_| de_programas) {
            // La versión de un parche no es la de ningún juego.
            let Some(p) = programa(r).filter(|_| !es_un_anadido(r)) else {
                continue;
            };
            if let Some(v) = &p.version {
                if !v.de_prueba() {
                    let suya = (es_de_fiar(r), v);
                    match ultimas.get_mut(&p.familia) {
                        Some(ya) if (ya.0, &ya.1) >= suya => {}
                        Some(ya) => *ya = (suya.0, v.clone()),
                        None => {
                            ultimas.insert(p.familia.clone(), (suya.0, v.clone()));
                        }
                    }
                }
                match versiones.get_mut(&p.familia) {
                    Some(suyas) => suyas.push(v.clone()),
                    None => {
                        versiones.insert(p.familia.clone(), vec![v.clone()]);
                    }
                }
            }
        }
        for suyas in versiones.values_mut() {
            suyas.sort_by(|a, b| b.cmp(a));
            suyas.dedup();
            // Una de prueba no es la que se quiere mientras haya una acabada, aunque sea más nueva.
            if let Some(acabada) = suyas.iter().position(|v| !v.de_prueba()) {
                suyas[..=acabada].rotate_right(1);
            }
        }
        let mut criterio = Self {
            destino,
            buscados,
            de_programas,
            versiones,
            hay_donde_se_quiere: false,
            ultimas: ultimas.into_iter().map(|(f, (_, v))| (f, v)).collect(),
            rosetta: hay_rosetta(),
            pide_anadidos: publicacion::especie(pedido.texto).is_some(),
        };
        criterio.hay_donde_se_quiere = de_programas
            && lista.iter().any(|r| {
                criterio.es_programa(r)
                    && criterio.va(r) == Va::Si
                    && consultor::cobertura(r, claves) == Cobertura::Toda
            });
        criterio
    }

    fn va(&self, r: &Resultado) -> Va {
        let suyos = sistemas(r);
        let p = programa(r);
        if p.is_some_and(|p| p.aparte) {
            Va::No
        } else if suyos.contains(&self.destino) {
            if self.destino == Sistema::Mac && !se_abre(chip(r), self.rosetta) {
                Va::No
            } else {
                Va::Si
            }
        } else if suyos.iter().any(|s| matches!(s, Sistema::Maquina(_))) {
            Va::NoConsta
        } else if suyos.is_empty() {
            match r.juego.as_ref().map(|j| j.encaje) {
                Some(Encaje::No | Encaje::TodaviaNo) => Va::No,
                _ => Va::NoConsta,
            }
        } else {
            Va::No
        }
    }

    /// Su puesto entre los programas. Lo demás se queda en medio, donde va lo que no se sabe.
    pub fn puesto(&self, r: &Resultado) -> Puesto {
        if !self.de_programas {
            return (0, 0, 0);
        }
        if !self.es_programa(r) {
            return (4, usize::MAX, 0);
        }
        if self.es_anadido(r) {
            return (8, self.mas_nuevas(r), 0);
        }
        // Que vaya aquí pesa más que de quién venga, pero un archivo suelto que dice ir aquí no pasa delante de lo que
        // publica su autor sin decir para qué es.
        let imita = r.proyecto.is_some() && !es_de_fiar(r);
        let como_de_bien = match (self.va(r), es_de_fiar(r)) {
            _ if programa(r).is_some_and(|p| p.aparte) => 7,
            // Un proyecto con el nombre de otro que nadie conoce: puede ser cualquier cosa.
            _ if imita => 6,
            (Va::Si, true) => 0,
            (Va::NoConsta, true) => 1,
            (Va::Si, false) => 2,
            (Va::No, true) => 3,
            (Va::NoConsta, false) => 4,
            // «PC» no dice más que lo que callan los demás: por decirlo no va detrás de ellos.
            (Va::No, false) if programa(r).is_some_and(|p| p.para_pc) => 4,
            (Va::No, false) => 5,
        };
        (como_de_bien, self.mas_nuevas(r), self.chip(r))
    }

    /// ¿Va detrás por ser un parche, una ampliación o lo que acompaña a lo que se busca?
    pub fn es_anadido(&self, r: &Resultado) -> bool {
        self.de_programas && !self.pide_anadidos && self.es_programa(r) && es_un_anadido(r)
    }

    /// Un comprimido que nadie ha clasificado y se llama como el programa que se busca, también lo es.
    pub fn es_programa(&self, r: &Resultado) -> bool {
        es_programa(r)
            || r.hit.category == Category::Otros
                && programa(r).is_some_and(|p| self.buscados.contains(&p.familia))
    }

    /// Cuántas versiones suyas hay mejores que esta. Un catálogo que da siempre la de ahora no la dice.
    fn mas_nuevas(&self, r: &Resultado) -> usize {
        let Some(p) = programa(r).filter(|_| r.proyecto.is_none()) else {
            return 0;
        };
        let suyas = self
            .versiones
            .get(&p.familia)
            .map_or(&[][..], Vec::as_slice);
        match &p.version {
            Some(v) => suyas.iter().position(|x| x == v).unwrap_or(suyas.len()),
            None => suyas.len(),
        }
    }

    fn chip(&self, r: &Resultado) -> u8 {
        let p = programa(r);
        let entero = p.is_some_and(|p| p.sistema_entero);
        let para = match self.va(r) {
            Va::Si => self.destino,
            // Lo de Windows se usa con Mast, y casi todo se prueba con el de siempre.
            _ => sistemas(r).first().copied().unwrap_or(self.destino),
        };
        match (chip(r), para) {
            (Some(Chip::DeAntes), _) => 3,
            // Un sistema entero puede ser para otro ordenador: no se sabe cuál conviene.
            _ if entero => 0,
            (Some(Chip::Intel), Sistema::Mac) => 2,
            // Que no lo diga va detrás de que lo diga, salvo lo que da su catálogo, que elige el que toca.
            (None, Sistema::Mac) if r.proyecto.is_none() => 1,
            (Some(Chip::Arm), Sistema::Windows | Sistema::Linux) => 1,
            _ if r
                .juego
                .as_ref()
                .is_some_and(|j| j.encaje == Encaje::SegunSuAutor) =>
            {
                1
            }
            _ => 0,
        }
    }

    /// ¿Es lo que se querría, o conviene esperar a lo que falta por llegar? Si no se buscan programas, no se discute.
    pub fn convence(&self, r: &Resultado) -> bool {
        !self.de_programas || es_de_fiar(r) && self.va(r) != Va::No
    }

    /// Por qué se recomienda un programa. Nada si no se puede recomendar: de uno que no consta quién lo ha hecho así no
    /// se dice nunca.
    pub fn recomendar(&self, r: &Resultado) -> Option<String> {
        let aparte = self.es_anadido(r) || programa(r).is_some_and(|p| p.aparte);
        if !self.de_programas || !es_de_fiar(r) || aparte {
            return None;
        }
        // «Solo sale para Windows» tiene que ser verdad.
        if self.va(r) == Va::No && self.hay_donde_se_quiere {
            return None;
        }
        let mut razones = self.razones(r);
        if self.va(r) == Va::No && !razones.is_empty() {
            let de_intel = sistemas(r).contains(&Sistema::Mac) && chip(r) == Some(Chip::Intel);
            let (sistema, como) = if de_intel {
                (t!("Mac con Intel"), t!("a este le falta Rosetta"))
            } else {
                (
                    sistemas(r)
                        .first()
                        .map_or(t!("otro sistema"), |s| s.nombre()),
                    como_se_usa(r).unwrap_or(t!("Aquí no se abre")),
                )
            };
            razones[0] = tf!("solo sale para {sistema}");
            razones.insert(1, crate::formato::minuscula(como));
        }
        Some(razones.join(" · "))
    }

    /// Lo que más pesa de [`Self::recomendar`], para que quepa entero en su fila. Lo demás está en su ficha.
    pub fn en_corto(&self, r: &Resultado) -> String {
        let mac = self.destino == Sistema::Mac;
        match self.va(r) {
            Va::Si if mac && chip(r) == Some(Chip::Intel) => t!("con Rosetta").to_owned(),
            Va::Si if mac => t!("para tu Mac").to_owned(),
            Va::No if sistemas(r).contains(&Sistema::Mac) => t!("falta Rosetta").to_owned(),
            Va::No => match sistemas(r).first() {
                Some(s) => tf!("solo {}", s.nombre()),
                None => t!("la única").to_owned(),
            },
            // Si se pide para otro sistema ya se sabe cuál es, y lo dice su nombre.
            Va::Si | Va::NoConsta if self.es_la_ultima(r) => t!("la última").to_owned(),
            Va::Si | Va::NoConsta => match de_quien_viene(r) {
                DE_SU_AUTOR => t!("de su autor").to_owned(),
                DE_FOSS => t!("fuente fiable").to_owned(),
                quien => undaload_idioma::texto(quien).to_owned(),
            },
        }
    }

    /// La última, si no es la suya.
    fn mejor_version(&self, r: &Resultado) -> Option<&Version> {
        let p = programa(r)?;
        let ultima = self.ultimas.get(&p.familia)?;
        (p.version.as_ref()? < ultima).then_some(ultima)
    }

    /// Por qué está donde está un programa, con lo mismo que lo ordena: «para tu Mac · oficial · la última».
    pub fn razones(&self, r: &Resultado) -> Vec<String> {
        if !self.de_programas || !self.es_programa(r) {
            return Vec::new();
        }
        let p = programa(r);
        let mut razones = Vec::new();
        if p.is_some_and(|p| p.aparte) {
            razones.push(t!("no es el programa").to_owned());
        } else {
            match (self.va(r), self.destino) {
                (Va::Si, Sistema::Mac) => razones.push(
                    if chip(r) == Some(Chip::Intel) {
                        t!("para tu Mac, con Rosetta")
                    } else {
                        t!("para tu Mac")
                    }
                    .to_owned(),
                ),
                (Va::Si, otro) => razones.push(tf!("para {}", otro.nombre())),
                (Va::No, Sistema::Mac) => razones.push(
                    match chip(r).filter(|_| sistemas(r).contains(&Sistema::Mac)) {
                        Some(Chip::Intel) => t!("es para Mac con Intel"),
                        Some(_) => t!("es para Mac antiguos"),
                        None => t!("no es para Mac"),
                    }
                    .to_owned(),
                ),
                (Va::No, otro) => razones.push(tf!("no es para {}", otro.nombre())),
                (Va::NoConsta, _) => {}
            }
        }
        let quien = de_quien_viene(r);
        let corta = quien == OFICIAL;
        razones.extend(corta.then(|| undaload_idioma::texto(quien).to_owned()));
        if let Some(v) = self.mejor_version(r) {
            razones.push(tf!("hay una más nueva, la {v}"));
        } else if self.es_la_ultima(r) {
            razones.push(t!("la última").to_owned());
        }
        // En la fila lo último es lo que se corta, y la fuente ya tiene allí su columna.
        razones.extend((!corta).then(|| undaload_idioma::texto(quien).to_owned()));
        razones
    }

    /// ¿Consta que es la última? Lo es la que da un catálogo que se pone al día solo, y la más nueva de varias.
    fn es_la_ultima(&self, r: &Resultado) -> bool {
        if matches!(
            r.hit.source,
            SourceKind::Homebrew | SourceKind::HomebrewCasks
        ) {
            return true;
        }
        programa(r).is_some_and(|p| {
            p.version.is_some()
                && p.version.as_ref() == self.ultimas.get(&p.familia)
                && self.versiones.get(&p.familia).is_some_and(|v| v.len() > 1)
        })
    }
}

/// Lo da el catálogo que lleva lo de sus autores.
const OFICIAL: &str = "oficial";

const DE_SU_AUTOR: &str = "lo publica su autor";
const DE_FOSS: &str = "de FOSS Torrents";

/// ¿Se abre en este Mac lo que es para un Mac con ese procesador? Lo de 32 bits o `PowerPC`, nunca.
fn se_abre(chip: Option<Chip>, rosetta: bool) -> bool {
    match chip {
        Some(Chip::DeAntes) => false,
        Some(Chip::Intel) => rosetta,
        Some(Chip::Arm | Chip::Universal) | None => true,
    }
}

/// De quién viene, dicho para decidir.
fn de_quien_viene(r: &Resultado) -> &'static str {
    match r.hit.source {
        SourceKind::Homebrew | SourceKind::HomebrewCasks | SourceKind::Sistemas => OFICIAL,
        SourceKind::FossTorrents => DE_FOSS,
        SourceKind::Tiendas => "de su tienda",
        _ if es_de_fiar(r) => DE_SU_AUTOR,
        _ => "no se sabe quién lo ha subido",
    }
}

/// Cómo se usaría aquí lo que no es para Mac, en pocas palabras: para su fila.
pub fn como_se_usa(r: &Resultado) -> Option<&'static str> {
    if programa(r).is_some_and(|p| p.aparte) {
        return Some(t!("Es su código o su manual"));
    }
    let suyos = sistemas(r);
    if suyos.contains(&Sistema::Mac) {
        return None;
    }
    Some(match suyos.first()? {
        Sistema::Mac => return None,
        Sistema::Windows => t!("Aquí, con Mast"),
        Sistema::Linux => t!("Aquí, en una máquina virtual"),
        Sistema::Android | Sistema::Ios => t!("Para el móvil"),
        Sistema::Maquina(_) => t!("Aquí, con un emulador"),
    })
}

/// Si va en este Mac y cómo, para su ficha. Nada si nadie lo dice.
pub fn en_este_mac(r: &Resultado) -> Option<String> {
    en_un_mac(r, hay_rosetta())
}

/// Lo que se dice de uno que solo es para Mac con Intel.
pub fn de_intel(rosetta: bool) -> &'static str {
    if rosetta {
        t!("Es para Mac con Intel: en el tuyo funciona a través de Rosetta, que ya está puesto")
    } else {
        t!(
            "Es para Mac con Intel: en el tuyo, al abrirlo, macOS ofrece instalar Rosetta, que es gratis"
        )
    }
}

fn en_un_mac(r: &Resultado, rosetta: bool) -> Option<String> {
    let p = programa(r);
    if p.is_some_and(|p| p.aparte) {
        return Some(t!("No es el programa: es su código o su manual").to_owned());
    }
    if p.is_some_and(|p| p.sistema_entero) {
        return Some(t!("Es un sistema entero: aquí, en una máquina virtual").to_owned());
    }
    let suyos = sistemas(r);
    if suyos.contains(&Sistema::Mac) {
        let dicho = match chip(r) {
            Some(Chip::Arm) => t!("Es para Mac con Apple Silicon, como el tuyo"),
            Some(Chip::Universal) => t!("Es para cualquier Mac"),
            Some(Chip::Intel) => de_intel(rosetta),
            Some(Chip::DeAntes) => t!("Es para Mac antiguos: en el tuyo no se abre"),
            // Se lee en su nombre, justo debajo: sin decir por qué no vale, parece que la app no lo ha visto.
            None if p.is_some_and(|p| p.chip.is_some()) => {
                t!(
                    "Es para Mac; no dice si con Intel o con Apple Silicon: su «amd64» lo pone esta web en todos"
                )
            }
            // Lo dice su nombre y no pasa de ahí.
            None if p.is_some_and(|p| p.es_para(Sistema::Mac)) => {
                t!("Es para Mac; no dice si con Intel o con Apple Silicon")
            }
            None => t!("Es para Mac"),
        };
        // Lo que consta en una fuente de juegos ya se dice con sus palabras.
        let consta = r.juego.as_ref().map(|j| j.encaje);
        return Some(match consta {
            Some(e @ (Encaje::Funciona | Encaje::SegunSuAutor)) if chip(r).is_none() => {
                e.frase().to_owned()
            }
            _ => dicho.to_owned(),
        });
    }
    match suyos.first() {
        Some(Sistema::Windows) => {
            let consta = crate::de_windows::lo_que_consta(&crate::obra::de_resultado(r));
            Some(match consta {
                Some(dicho) => tf!("Es para Windows. {dicho}"),
                None => {
                    t!("Es para Windows: aquí se intenta con Mast, gratis. No consta si este va")
                        .to_owned()
                }
            })
        }
        Some(Sistema::Linux) => Some(t!("Es para Linux: aquí, en una máquina virtual").to_owned()),
        Some(Sistema::Maquina(cual)) => Some(tf!("Es de {cual}: aquí, con un emulador")),
        Some(movil) => Some(tf!("Es para {}, no para Mac", movil.nombre())),
        None => r
            .juego
            .as_ref()
            .filter(|j| j.encaje != Encaje::NoConsta)
            .map(|j| j.encaje.frase().to_owned()),
    }
}

/// La versión que dice su nombre, para su ficha. La de un proyecto se pregunta.
pub fn version(r: &Resultado) -> Option<String> {
    let p = programa(r).filter(|_| r.proyecto.is_none() && es_programa(r))?;
    p.version.as_ref().map(ToString::to_string)
}

/// Si va en este Mac, para quien solo necesita un sí o un no.
pub fn va_aqui(r: &Resultado) -> Option<bool> {
    let suyos = sistemas(r);
    if programa(r).is_some_and(|p| p.aparte) {
        return Some(false);
    }
    if suyos.contains(&Sistema::Mac) {
        // Sin Rosetta también: macOS ofrece ponerlo al abrirlo.
        return Some(se_abre(chip(r), true));
    }
    if !suyos.is_empty() {
        return Some(false);
    }
    match r.juego.as_ref()?.encaje {
        Encaje::Funciona | Encaje::SegunSuAutor => Some(true),
        Encaje::No | Encaje::TodaviaNo => Some(false),
        Encaje::NoConsta => None,
    }
}

/// Escribe cada programa como lo escriben los que mejor lo escriben: «OpenTTD» en todas sus copias, aunque un archivo
/// se llame «openttd».
pub fn igualar_nombres(lista: &mut [Resultado]) {
    let con_gracia = |n: &str| n.contains(char::is_uppercase) && n.contains(char::is_lowercase);
    let mut votos: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    for r in lista.iter().filter(|r| es_programa(r)) {
        if let Some(p) = programa(r).filter(|p| con_gracia(&p.nombre)) {
            // El de quien lo publica vale por muchos.
            let peso = if es_de_fiar(r) { 100 } else { 1 };
            *votos
                .entry(&p.familia)
                .or_default()
                .entry(&p.nombre)
                .or_default() += peso;
        }
    }
    // De los que reparte con su versión alguien de fiar, la versión también dice cuál es aunque otra fuente no diga para
    // qué ordenador: «OpenTTD v14.1».
    let con_version: HashSet<String> = lista
        .iter()
        .filter(|r| es_programa(r) && es_de_fiar(r))
        .filter_map(programa)
        .filter(|p| p.version.is_some())
        .map(|p| p.familia.clone())
        .collect();
    let mejores: HashMap<String, String> = votos
        .into_iter()
        .filter_map(|(familia, votos)| {
            let (nombre, _) = votos
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))?;
            Some((familia.to_owned(), nombre.to_owned()))
        })
        .collect();
    for r in lista.iter_mut() {
        let Some(p) = r.ficha.programa.as_deref() else {
            continue;
        };
        if r.hit.category == Category::Games
            && con_version.contains(&p.familia)
            && !p.se_llama_asi(&r.ficha.titulo)
            && let (Some(llamado), Some(llave)) = (p.llamado(&p.nombre), p.llave())
        {
            r.ficha.titulo = llamado;
            r.ficha.entero = None;
            r.ficha.obra = Some(undaload_sources::obra::de_programa(&llave));
        }
        let Some(p) = r.ficha.programa.as_deref() else {
            continue;
        };
        if let Some(mejor) = mejores.get(&p.familia)
            && *mejor != p.nombre
            && let Some(llamado) = p.llamado(mejor).filter(|_| p.se_llama_asi(&r.ficha.titulo))
        {
            r.ficha.titulo = llamado;
        }
    }
}

#[cfg(test)]
mod pruebas {
    use undaload_sources::abierto::Proyecto;

    use super::*;
    use crate::consultor::{Filtros, claves, combinar, preparar};
    use crate::escenas::resultado;
    use crate::state::Orden;

    fn de(fuente: SourceKind, titulo: &str, gente: Option<u64>) -> Resultado {
        let clase = match fuente {
            SourceKind::Ed2k => consultor::categoria_por_extension(titulo),
            _ => Category::Programas,
        };
        let mut r = resultado(titulo, fuente, clase, 0, gente.unwrap_or_default());
        r.hit.seeders = gente;
        r
    }

    fn proyecto(forja: SourceKind, nombre: &str, estrellas: u64) -> Resultado {
        consultor::de_proyecto(Proyecto {
            forja,
            id: format!("{nombre}/{nombre}").to_lowercase(),
            autor: nombre.to_owned(),
            nombre: nombre.to_owned(),
            descripcion: String::new(),
            estrellas,
            licencia: None,
            lenguaje: None,
            actualizado: None,
            archivado: false,
            web: "https://ejemplo.org".to_owned(),
            rama: "main".to_owned(),
        })
    }

    /// Los ordena como la app y devuelve sus títulos y el criterio.
    fn ordenados(
        texto: &str,
        categoria: Option<Category>,
        filas: Vec<Resultado>,
    ) -> (Vec<Resultado>, Criterio) {
        let filtros = Filtros::default();
        let filas = preparar(filas, texto, &[], categoria, &filtros);
        let pedido = Pedido {
            texto,
            nombres: &[],
            categoria,
            conocida: None,
            filtros: &filtros,
        };
        let lista = combinar(&filas, &[], &pedido, Orden::Mejores).lista;
        let criterio = Criterio::de(&pedido, &claves(texto, &[], categoria), &lista);
        (lista, criterio)
    }

    const PC: SourceKind = SourceKind::Ed2k;
    const FOSS: SourceKind = SourceKind::FossTorrents;

    #[test]
    fn lo_de_este_mac_y_de_quien_es_de_fiar_va_primero() {
        let (lista, criterio) = ordenados(
            "openttd",
            None,
            vec![
                de(PC, "openttd-15.3-windows-win64.exe", None),
                de(PC, "openttd-15.3-windows-arm64.exe", Some(9)),
                de(PC, "openttd-99.0-macos-universal.dmg", Some(400)),
                de(FOSS, "OpenTTD 15.3 - macOS (amd64)", None),
                de(FOSS, "OpenTTD 16.0 - Source Code (amd64)", None),
                de(FOSS, "OpenTTD 16.0 - Windows (win64)", None),
                de(FOSS, "OpenTTD 16.0 - macOS (amd64)", None),
                de(PC, "openttd-1.9.2-windows-win64.exe", Some(1)),
            ],
        );
        let titulos: Vec<&str> = lista.iter().map(|r| r.hit.title.as_str()).collect();
        assert_eq!(
            titulos,
            [
                "OpenTTD 16.0 - macOS (amd64)",
                "OpenTTD 15.3 - macOS (amd64)",
                "openttd-99.0-macos-universal.dmg",
                "OpenTTD 16.0 - Windows (win64)",
                "openttd-15.3-windows-win64.exe",
                "openttd-15.3-windows-arm64.exe",
                "openttd-1.9.2-windows-win64.exe",
                "OpenTTD 16.0 - Source Code (amd64)",
            ]
        );
        assert_eq!(
            criterio.recomendar(&lista[0]).as_deref(),
            Some("para tu Mac · la última · de FOSS Torrents")
        );
        // De un archivo suelto no se dice nunca, por muy de este Mac que sea.
        assert_eq!(criterio.recomendar(&lista[2]), None);
        // Ni «solo sale para Windows» de lo que también está para este Mac.
        assert_eq!(criterio.recomendar(&lista[3]), None);
        assert!(criterio.convence(&lista[0]) && !criterio.convence(&lista[4]));
        assert_eq!(
            criterio.razones(&lista[4]),
            [
                "no es para Mac",
                "hay una más nueva, la 16.0",
                "no se sabe quién lo ha subido"
            ]
        );
    }

    #[test]
    fn el_chip_de_este_mac_va_antes_que_el_de_intel() {
        let (lista, _) = ordenados(
            "gimp",
            None,
            vec![
                de(FOSS, "GIMP 3.2.8 - macOS (Intel) (x86_64)", None),
                de(FOSS, "GIMP 3.2.8 - macOS (Apple Silicon) (arm64)", None),
                de(PC, "gimp-2.0-macosx-ppc.dmg", Some(5)),
            ],
        );
        assert!(
            lista[0].hit.title.contains("arm64"),
            "{}",
            lista[0].hit.title
        );
        assert_eq!(va_aqui(&lista[2]), Some(false), "de PowerPC no se abre");
    }

    /// «amd64» en FOSS Torrents es relleno; «x86_64» lo dice en serio.
    #[test]
    fn lo_de_intel_se_dice_y_se_cuenta_si_hay_rosetta() {
        let intel = "Audacity 4.0.2 - macOS (x86_64)";
        let fila = |titulo: &str| de(FOSS, titulo, None);
        let (lista, mut criterio) = ordenados(
            "audacity",
            None,
            vec![
                fila(intel),
                fila("Audacity 4.0.2 - macOS (amd64)"),
                fila("Audacity 4.0.2 - macOS (arm64)"),
            ],
        );
        let titulos: Vec<&str> = lista.iter().map(|r| r.hit.title.as_str()).collect();
        assert!(titulos[0].contains("arm64"), "{titulos:?}");
        assert_eq!(titulos[2], intel, "la de Intel, la última");
        let dice = |i: usize, rosetta| en_un_mac(&lista[i], rosetta).expect("es para Mac");
        assert!(dice(0, false).contains("Apple Silicon, como el tuyo"));
        assert!(dice(1, false).contains("no dice si con Intel"));
        assert!(
            dice(1, false).contains("«amd64»"),
            "y por qué no vale el del nombre"
        );
        assert!(dice(2, true).contains("funciona a través de Rosetta"));
        assert!(dice(2, false).contains("macOS ofrece instalar Rosetta"));

        assert_eq!(criterio.en_corto(&lista[0]), "para tu Mac");
        assert_eq!(criterio.en_corto(&lista[2]), "con Rosetta");
        criterio.rosetta = false;
        assert_eq!(criterio.recomendar(&lista[2]), None, "habiendo otra que va");
        assert!(criterio.puesto(&lista[2]) > criterio.puesto(&lista[1]));
        assert_eq!(criterio.razones(&lista[2])[0], "es para Mac con Intel");
        criterio.hay_donde_se_quiere = false;
        assert_eq!(
            criterio.recomendar(&lista[2]).as_deref(),
            Some("solo sale para Mac con Intel · a este le falta Rosetta · de FOSS Torrents")
        );
        assert_eq!(criterio.en_corto(&lista[2]), "falta Rosetta");
    }

    #[test]
    fn si_se_pide_otro_sistema_manda_quien_busca() {
        let filas = || {
            vec![
                de(
                    FOSS,
                    "LibreOffice 26.8.4 - macOS - Apple Silicon (aarch64)",
                    None,
                ),
                de(FOSS, "LibreOffice 26.8.4 - Windows 64 bits (x64)", None),
                de(PC, "LibreOffice_26.8.4_Win_x86-64.msi", Some(40)),
            ]
        };
        let categoria = Some(Category::Programas);
        let (lista, criterio) = ordenados("libreoffice windows", categoria, filas());
        assert!(lista[0].hit.title.contains("Windows 64"));
        assert_eq!(
            criterio.recomendar(&lista[0]).as_deref(),
            Some("para Windows · de FOSS Torrents")
        );
        assert_eq!(criterio.en_corto(&lista[0]), "fuente fiable");
        assert!(
            lista[1].hit.title.contains("Win_x86"),
            "«Win» también es Windows"
        );
        let (lista, _) = ordenados("libreoffice", categoria, filas());
        assert!(lista[0].hit.title.contains("macOS"));
    }

    #[test]
    fn si_solo_lo_hay_para_windows_se_recomienda_y_se_dice_como_se_usa() {
        let (lista, criterio) = ordenados(
            "faro editor",
            Some(Category::Programas),
            vec![
                de(PC, "Faro.Editor.4.2.x64.exe", Some(80)),
                de(FOSS, "Faro Editor 4.2 - Windows (win64)", None),
            ],
        );
        assert_eq!(
            criterio.recomendar(&lista[0]).as_deref(),
            Some("solo sale para Windows · aquí, con Mast · de FOSS Torrents")
        );
        assert_eq!(criterio.recomendar(&lista[1]), None);
    }

    /// Hay cuentas que copian el nombre de un programa conocido.
    #[test]
    fn un_proyecto_que_no_conoce_nadie_no_pasa_por_el_bueno() {
        let (lista, criterio) = ordenados(
            "handbrake",
            Some(Category::Programas),
            vec![
                proyecto(SourceKind::GitLab, "HandBrake", 0),
                de(PC, "HandBrake-1.9.0-x86_64-Win_GUI.exe", Some(12)),
                proyecto(SourceKind::HomebrewCasks, "HandBrake", 0),
            ],
        );
        let fuentes: Vec<SourceKind> = lista.iter().map(|r| r.hit.source).collect();
        assert_eq!(fuentes, [SourceKind::HomebrewCasks, PC, SourceKind::GitLab]);
        assert_eq!(
            criterio.recomendar(&lista[0]).as_deref(),
            Some("para tu Mac · oficial · la última")
        );
        assert_eq!(criterio.recomendar(&lista[2]), None);
    }
}
