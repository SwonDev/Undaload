//! Lo que se sabe de los programas que ya están en el disco: qué trae cada paquete, si va en este Mac, si ya está
//! puesto y con qué se abre lo que la app no enseña.
//!
//! Se mira una vez, fuera del hilo de la interfaz y solo lo que el análisis da por limpio. Aquí se guarda y se
//! pregunta; pintar no toca el disco.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune::{Image, Tx};
use undaload_engines::EngineKind;
use undaload_engines::apps::{self, Puesta};
use undaload_engines::formatos::{self, Familia, Paso, Sistema};
use undaload_engines::instalar::Firma;
use undaload_engines::politica::TipoArchivo;
use undaload_engines::programa::{self, App, Encaje, Mirado, Trae};
use undaload_engines::store::Instalada;
use undaload_sources::SourceKind;
use undaload_sources::abierto::Proyecto;

use crate::biblioteca;
use crate::descarga::{self, Acceso};
use crate::errores::Sujeto;
use crate::runtime::Evento;
use crate::state::{Fila, Resultado, State, Tono};
use crate::visor::{self, Especie};

/// Lo que ha salido de mirar algo.
#[derive(Clone, Debug)]
pub enum Visto {
    /// No trae ningún programa.
    Nada,
    Hay(Arc<Mirado>),
    /// No se ha podido abrir, y por qué.
    Fallo(String),
}

/// Lo que cuentan los trabajos de fondo.
#[derive(Debug)]
pub enum Noticia {
    /// Lo que se guardó otro día y sigue valiendo.
    Guardados(HashMap<String, Visto>),
    /// Lo que trae uno, y de qué vez que se miró.
    Mirado(u32, String, Visto),
    /// Las que hay en Aplicaciones, y a qué pregunta responde.
    Puestas(u32, BTreeMap<String, Puesta>),
}

/// Lo que se recuerda de los programas.
#[derive(Debug, Default)]
pub struct Programas {
    vistos: HashMap<String, Visto>,
    iconos: HashMap<String, Image>,
    /// Los que ya están en Aplicaciones, por su identificador.
    puestas: BTreeMap<String, Puesta>,
    /// Quién firma las que se están poniendo o se acaban de poner, por su descarga.
    pub(super) firmas: HashMap<String, String>,
    /// Las instaladas que Apple ha revisado: esas las abre macOS sin más.
    pub(super) revisadas: std::collections::HashSet<String>,
    /// La última vez que se preguntó cuáles hay: lo que se contestó a otra anterior ya no vale.
    pub(super) pregunta: Cell<u32>,
    /// Con qué abre macOS cada extensión que la app no enseña.
    con: HashMap<String, Option<String>>,
    /// Las extensiones por las que ya se ha preguntado desde que se volvió a la ventana. Mientras se pregunta otra
    /// vez vale lo de antes: el botón no cambia dos veces.
    preguntadas: HashSet<String>,
    /// Lo que se está mirando.
    mirando: Option<String>,
    /// De cada una que se mira, qué vez es: si entre tanto vuelve a bajar algo, lo de esa vez ya no vale.
    veces: HashMap<String, u32>,
    ultima: u32,
    /// Ya se sabe lo guardado: hasta entonces no se mira nada.
    leidos: bool,
    /// Puede haber algo nuevo que mirar.
    revisar: bool,
    en_foco: Cell<bool>,
    pub(crate) de_paso: super::de_paso::DePaso,
}

impl Programas {
    /// Esa ya no es la que se miró: vuelve a bajar algo.
    pub(crate) fn soltar(&mut self, id: &str) {
        self.vistos.remove(id);
        self.iconos.remove(id);
        if self.veces.remove(id).is_some() && self.mirando.as_deref() == Some(id) {
            self.mirando = None;
            self.revisar = true;
        }
    }

    /// Como si se estuviera mirando, por esa vez.
    #[cfg(test)]
    pub(super) fn de_prueba(&mut self, id: &str, vez: u32) {
        self.mirando = Some(id.to_owned());
        self.veces.insert(id.to_owned(), vez);
    }

    /// Como si no hubiera ninguno en Aplicaciones.
    #[cfg(test)]
    pub(super) fn sin_puestas(&mut self) {
        self.puestas.clear();
    }
}

/// En qué se queda un programa ya puesto con el que trae el paquete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Puesto {
    /// No está.
    No,
    /// Está la misma, o una más nueva.
    AlDia,
    /// El paquete trae otra versión.
    Otra,
}

/// Con qué se conoce un archivo de la persona que no es de ninguna descarga.
pub fn clave_de_ruta(ruta: &Path) -> String {
    format!("ruta:{}", ruta.display())
}

/// Dónde está lo que hay detrás de una clave: una descarga o un archivo de la persona.
pub(crate) fn ruta_de(s: &State, id: &str) -> Option<PathBuf> {
    if let Some(ruta) = id.strip_prefix("ruta:") {
        return Some(ruta.into());
    }
    s.fila_por_id(id)?
        .ruta
        .filter(|r| !r.is_empty())
        .map(PathBuf::from)
}

/// ¿Puede ser un programa que instalar? Un torrent puede traerlo en una carpeta.
fn quiza(s: &State, f: &Fila) -> bool {
    let Some(ruta) = f.ruta.as_deref().filter(|r| !r.is_empty()).map(Path::new) else {
        return false;
    };
    if crate::jugar::es_de_un_juego(s, &f.id) {
        return false;
    }
    programa::quiza(ruta)
        || f.motor == EngineKind::Rqbit
            && ruta.extension().is_none_or(|e| e != "torrent")
            && s.visor.trae.get(&f.id).is_some_and(|e| {
                matches!(
                    e,
                    Especie::Programa | Especie::Otro | Especie::Carpeta | Especie::Comprimido
                )
            })
}

/// ¿Falta por saber qué trae?
pub(crate) fn falta_mirar(s: &State, f: &Fila) -> bool {
    !s.programas.vistos.contains_key(&f.id) && quiza(s, f)
}

/// ¿Se va a saber enseguida qué trae? Entonces el aviso de que ha terminado lo espera, y dice ya qué hacer con ella.
pub(crate) fn se_va_a_saber(s: &State, id: &str) -> bool {
    s.programas.leidos
        && s.entorno.trabajo().is_some()
        && s.fila_por_id(id).is_some_and(|f| falta_mirar(s, &f))
}

/// Lo que se ha visto en una descarga o en un archivo.
pub fn mirado<'a>(s: &'a State, id: &str) -> Option<&'a Arc<Mirado>> {
    match s.programas.vistos.get(id)? {
        Visto::Hay(m) => Some(m),
        _ => None,
    }
}

/// Por qué no se ha podido mirar.
pub fn fallo<'a>(s: &'a State, id: &str) -> Option<&'a str> {
    match s.programas.vistos.get(id)? {
        Visto::Fallo(motivo) => Some(motivo),
        Visto::Nada => Some(t!("No trae ningún programa")),
        Visto::Hay(_) => None,
    }
}

/// Lo quiere ver la persona: se mira ya, si no se había mirado o no se pudo.
pub(crate) fn pedir(s: &mut State, id: &str) {
    if mirado(s, id).is_some() || mirando(s, id) {
        return;
    }
    let Some(ruta) = ruta_de(s, id) else { return };
    s.programas.vistos.remove(id);
    mirar(s, id.to_owned(), ruta);
}

/// El icono de la app que trae.
pub fn icono<'a>(s: &'a State, id: &str) -> Option<&'a Image> {
    s.programas.iconos.get(id)
}

/// ¿Se está mirando ahora qué trae?
pub fn mirando(s: &State, id: &str) -> bool {
    s.programas.mirando.as_deref() == Some(id)
}

/// ¿Es un programa, por lo que se ha visto dentro?
pub fn es_programa(s: &State, id: &str) -> bool {
    mirado(s, id).is_some_and(|m| m.trae != Trae::Nada)
}

/// La que ya hay en Aplicaciones, si la firma el mismo o no consta que sea de otro.
pub fn puesta<'a>(s: &'a State, app: &App) -> Option<&'a Puesta> {
    let suya = s.programas.puestas.get(&app.identificador)?;
    // De un comprimido no se ha mirado quién lo firma: eso se comprueba al instalar.
    let de_otro = app.firma.is_some() && suya.equipo.is_some() && suya.equipo != app.equipo;
    (!de_otro).then_some(suya)
}

/// Dónde está puesto el programa que trae esa descarga, si lo está.
pub fn ya_puesta(s: &State, id: &str) -> Option<PathBuf> {
    let app = mirado(s, id)?.app()?;
    Some(puesta(s, app)?.ruta.clone())
}

/// Quién firma la que se acaba de poner.
pub fn revisada(s: &State, id: &str) -> bool {
    s.programas.revisadas.contains(id)
}

/// Quién firma la que se acaba de instalar.
pub fn quien_la_firma<'a>(s: &'a State, id: &str) -> Option<&'a str> {
    s.programas.firmas.get(id).map(String::as_str)
}

/// Cómo se lleva lo puesto con lo que trae.
pub fn como_esta(s: &State, app: &App) -> Puesto {
    let Some(suya) = puesta(s, app) else {
        return Puesto::No;
    };
    match (&app.version, &suya.version) {
        (Some(trae), Some(hay)) if trae != hay => match programa::comparar_versiones(trae, hay) {
            Some(orden) if orden.is_le() => Puesto::AlDia,
            _ => Puesto::Otra,
        },
        _ => Puesto::AlDia,
    }
}

/// Cómo se lleva con este Mac.
pub fn encaje(app: &App) -> Encaje {
    app.encaje(programa::este_mac(), hay_rosetta())
}

/// ¿Se abre aquí lo que es para Mac con Intel?
pub(crate) fn hay_rosetta() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static HAY: AtomicBool = AtomicBool::new(false);
    // Las capturas y las pruebas dicen lo mismo en cualquier Mac.
    if cfg!(test) || HAY.load(Ordering::Relaxed) {
        return true;
    }
    // Mientras falte se vuelve a mirar: macOS lo pone con la app abierta.
    let hay = programa::hay_rosetta();
    HAY.store(hay, Ordering::Relaxed);
    hay
}

/// Lo que se ofrece hacer con un programa: el nombre del botón y, si ahora no, por qué.
pub struct Oferta {
    pub instalar: Option<(&'static str, Option<String>)>,
    /// La que ya está puesta se abre.
    pub abrir: bool,
}

/// Qué se ofrece de lo visto en `id`. Nada si no es un programa.
pub fn oferta(s: &State, id: &str) -> Option<Oferta> {
    let instalar = |nombre, no: Option<String>| {
        Some(Oferta {
            instalar: Some((nombre, no)),
            abrir: false,
        })
    };
    let visto = match s.programas.vistos.get(id)? {
        Visto::Nada => return None,
        Visto::Fallo(motivo) => {
            return instalar(t!("Instalar"), Some(crate::formato::minuscula(motivo)));
        }
        Visto::Hay(m) => m,
    };
    match &visto.trae {
        Trae::Nada => None,
        Trae::App(app) => {
            let puesto = como_esta(s, app);
            let encaje = encaje(app);
            let no = if !encaje.sirve() {
                encaje.dicho().map(|d| crate::formato::minuscula(&d))
            } else if app.no_cuadra {
                Some(t!("su firma no corresponde a lo que trae").to_owned())
            } else if visto.suelta && !matches!(app.firma, Some(Firma::Notarizada(_))) {
                Some(
                    t!("va suelta y Apple no la ha revisado: ábrela tú desde el Finder si te fías")
                        .to_owned(),
                )
            } else {
                None
            };
            Some(match puesto {
                Puesto::No => Oferta {
                    instalar: Some((t!("Instalar"), no)),
                    abrir: false,
                },
                Puesto::AlDia => Oferta {
                    instalar: None,
                    abrir: true,
                },
                Puesto::Otra => Oferta {
                    instalar: Some((t!("Actualizar"), no)),
                    abrir: true,
                },
            })
        }
        Trae::Paquete(Some(_)) | Trae::Imagen(_) => instalar(t!("Instalar"), None),
        Trae::Paquete(None) => instalar(
            t!("Instalar"),
            Some(
                t!("Apple no ha revisado este instalador: ábrelo tú desde el Finder si te fías")
                    .into(),
            ),
        ),
        Trae::Varias(cuales) => instalar(
            t!("Instalar"),
            Some(tf!(
                "trae {} apps: ábrelo desde el Finder y elige",
                cuales.len()
            )),
        ),
    }
}

/// Lo que hay que saber de él y no dice ningún botón: que no va aquí, o que va con Rosetta.
pub fn aviso(s: &State, id: &str) -> Option<(bool, String)> {
    let m = mirado(s, id)?;
    match &m.trae {
        Trae::App(app) => {
            let encaje = encaje(app);
            if let Some(dicho) = encaje.dicho() {
                return Some((encaje.sirve(), dicho));
            }
            app.no_cuadra.then(|| {
                (
                    false,
                    t!("Su firma no corresponde a lo que trae: no se instala").to_owned(),
                )
            })
        }
        Trae::Paquete(None) => Some((
            false,
            t!("Es un instalador que Apple no ha revisado").to_owned(),
        )),
        Trae::Varias(cuales) => Some((
            true,
            tf!("Trae {} apps: ábrelo desde el Finder y elige", cuales.len()),
        )),
        _ => None,
    }
}

/// Abre la que ya está puesta. Es la de Aplicaciones, no la que se ha bajado.
pub fn abrir_puesta(s: &mut State, id: &str, tx: &mut Tx) {
    use undaload_engines::fallos::HaFallado as _;
    let Some(suya) = ya_puesta(s, id).filter(|r| r.is_dir()) else {
        // La ha quitado la persona: vuelve a ofrecerse instalarla.
        mirar_puestas(s);
        return s.avisar(
            Tono::Mal(Sujeto::descarga(id)),
            t!("Ya no está en Aplicaciones"),
        );
    };
    if tx.open_path(&suya).ha_fallado("macOS") {
        s.avisar(Tono::Mal(Sujeto::descarga(id)), t!("No se pudo abrir"));
    }
}

/// La que ya puso Undaload de ese programa de Homebrew, por cómo dice él que se llama en Aplicaciones.
pub fn instalada_de<'a>(s: &'a State, p: &Proyecto) -> Option<&'a Instalada> {
    if !matches!(p.forja, SourceKind::Homebrew | SourceKind::HomebrewCasks) {
        return None;
    }
    let suyas = s.entorno.infra().del_cask(&p.id, |c| c.apps.clone())?;
    s.instaladas.iter().find(|i| {
        let nombre = i.ruta.file_name().unwrap_or_default();
        suyas.iter().any(|a| nombre == a.as_str())
    })
}

/// ¿Es más nueva la que se publica? Si no se pueden comparar, no se dice que lo sea.
pub fn hay_otra(publica: &str, puesta: Option<&str>) -> bool {
    puesta
        .and_then(|suya| programa::comparar_versiones(publica, suya))
        .is_some_and(std::cmp::Ordering::is_gt)
}

/// Abre una que puso Undaload.
pub fn abrir_instalada(s: &mut State, ruta: &Path, tx: &mut Tx) {
    use undaload_engines::fallos::HaFallado as _;
    if !ruta.is_dir() {
        s.avisar(
            Tono::Mal(Sujeto::archivo(ruta)),
            t!("Ya no está en Aplicaciones"),
        );
    } else if tx.open_path(ruta).ha_fallado("macOS") {
        s.avisar(Tono::Mal(Sujeto::archivo(ruta)), t!("No se pudo abrir"));
    }
}

/// Lo que se hace con un programa desde su fila, sin abrir su ficha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Toca {
    /// Se baja y se instala.
    Instalar,
    /// Lo mismo, y hay puesta una anterior.
    Actualizar,
    /// Solo se baja, o aún no se sabe qué publica.
    Descargar,
    /// Ya está en Aplicaciones, y dónde.
    Abrir(PathBuf),
    /// No hay nada que descargar desde aquí: se va a su web.
    Web(String),
}

/// Lo que toca hacer con un programa que la app sabe bajar para este Mac. Nada, si no lo es o ya se está bajando.
pub fn que_toca(s: &State, r: &Resultado) -> Option<Toca> {
    use undaload_sources::{abierto, category::Category};
    if let Some(d) = s.descarga_de(r) {
        let al_dia = mirado(s, &d.id)
            .and_then(|m| m.app())
            .is_some_and(|app| como_esta(s, app) == Puesto::AlDia);
        return ya_puesta(s, &d.id).filter(|_| al_dia).map(Toca::Abrir);
    }
    let de_jugar = r.juego.is_some() || r.partida().is_some() || r.es_rehecho();
    if de_jugar || !r.descargable() {
        return None;
    }
    let Some(p) = &r.proyecto else {
        return crate::aqui::se_instala_aqui(r).then_some(Toca::Descargar);
    };
    if r.hit.category != Category::Programas || p.forja == SourceKind::HuggingFace {
        return None;
    }
    if let Some(web) = solo_su_web(s, r) {
        return Some(Toca::Web(web));
    }
    let version = version_de(s, r, p);
    let se_instala = |v: &abierto::Version| {
        abierto::para_este_mac(p, v)
            .is_some_and(|a| undaload_engines::instalar::instalable(Path::new(&a.nombre)))
    };
    let Some(version) = version.filter(se_instala) else {
        return Some(Toca::Descargar);
    };
    Some(match instalada_de(s, p) {
        Some(suya) if hay_otra(&version.etiqueta, suya.version.as_deref()) => Toca::Actualizar,
        Some(suya) => Toca::Abrir(suya.ruta.clone()),
        None => Toca::Instalar,
    })
}

/// Lo que publica. De los de Homebrew se sabe sin preguntar; de los demás, cuando se ha mirado su ficha.
fn version_de(
    s: &State,
    r: &Resultado,
    p: &Proyecto,
) -> Option<undaload_sources::abierto::Version> {
    match s.versiones.get(&r.clave()) {
        Some(Some(Ok(v))) => v.clone(),
        _ => s.entorno.infra().del_cask(&p.id, |c| c.version.clone()),
    }
}

/// Homebrew tiene muchos de los que no dice la huella, o que no vienen en un `.dmg`, un `.zip` ni un `.pkg`: lo que hay no se
/// puede comprobar y no se descarga. De esos, su web.
pub fn solo_su_web(s: &State, r: &Resultado) -> Option<String> {
    let p = r.proyecto.as_ref()?;
    let sin_nada = matches!(p.forja, SourceKind::Homebrew | SourceKind::HomebrewCasks)
        && version_de(s, r, p).is_some_and(|v| v.archivos.is_empty());
    r.web().filter(|_| sin_nada).map(str::to_owned)
}

/// Lo que ha contestado la forja de lo que publica un proyecto, si ya ha contestado.
fn publicado<'a>(
    s: &'a State,
    r: &Resultado,
) -> Option<Option<&'a undaload_sources::abierto::Version>> {
    match s.versiones.get(&r.clave()) {
        Some(Some(Ok(v))) => Some(v.as_ref()),
        _ => None,
    }
}

/// ¿Se sabe ya que no publica nada para Mac, y que lo que se puede bajar es su código?
pub fn solo_codigo(s: &State, r: &Resultado) -> bool {
    let (Some(p), Some(version)) = (&r.proyecto, publicado(s, r)) else {
        return false;
    };
    solo_da_codigo(p, version)
}

fn solo_da_codigo(p: &Proyecto, version: Option<&undaload_sources::abierto::Version>) -> bool {
    use undaload_sources::abierto;
    matches!(p.forja, SourceKind::GitHub | SourceKind::GitLab)
        && version
            .is_none_or(|v| abierto::para_este_mac(p, v).is_none() && !abierto::solo_intel(p, v))
        && abierto::codigo_fuente(p, version).is_some()
}

/// Las claves de los programas que no sirven en este Mac porque de ellos solo se puede bajar el código. Cuenta lo que ya se
/// sabe, de esta búsqueda o de otra de hoy: no se pregunta nada.
pub(crate) fn sin_nada_para_mac<'a>(
    s: &State,
    filas: impl Iterator<Item = &'a Resultado>,
) -> HashSet<String> {
    let infra = s.entorno.infra();
    let suyos = filas.filter(|r| {
        let Some(p) = r.proyecto.as_ref().filter(|p| {
            r.hit.category == undaload_sources::Category::Programas
                && matches!(p.forja, SourceKind::GitHub | SourceKind::GitLab)
        }) else {
            return false;
        };
        match publicado(s, r) {
            Some(version) => solo_da_codigo(p, version),
            None => crate::consultor::version_recordada(p, &infra)
                .is_some_and(|version| solo_da_codigo(p, version.as_ref())),
        }
    });
    suyos.map(Resultado::clave).collect()
}

/// Lo que publica para Mac, si solo es para los de Intel.
pub fn para_intel<'a>(
    s: &'a State,
    r: &Resultado,
) -> Option<&'a undaload_sources::abierto::Adjunto> {
    let (Some(p), Some(Some(version))) = (&r.proyecto, publicado(s, r)) else {
        return None;
    };
    undaload_sources::abierto::para_mac_intel(p, version)
}

/// Lo que hay que saber del que no se instala solo, para su segunda línea. Nada si aún no se sabe qué publica, o si viene de
/// otras personas y hay que abrirlo para verlo: muchos de esos sí los instala la app.
pub fn que_le_falta(s: &State, r: &Resultado) -> Option<&'static str> {
    let p = r.proyecto.as_ref()?;
    if solo_su_web(s, r).is_some() {
        Some(t!("Se baja en su web"))
    } else if solo_codigo(s, r) {
        Some(t!("Solo código"))
    } else if para_intel(s, r).is_some() {
        Some(t!("Es para Intel"))
    } else {
        version_de(s, r, p).map(|_| t!("No se instala solo"))
    }
}

/// Qué hace, si se puede leer en el idioma de la app. Homebrew lo cuenta todo en inglés.
pub fn que_hace(p: &undaload_sources::abierto::Proyecto) -> Option<&str> {
    let en_ingles = matches!(p.forja, SourceKind::Homebrew | SourceKind::HomebrewCasks);
    let se_lee = !en_ingles || undaload_idioma::actual() == undaload_idioma::Idioma::Ingles;
    Some(p.descripcion.as_str()).filter(|d| se_lee && !d.is_empty())
}

/// Por qué uno solo se descarga y no se instala, como los de al lado.
pub fn por_que_se_descarga(s: &State, r: &Resultado) -> &'static str {
    use undaload_sources::abierto;
    let Some(p) = &r.proyecto else {
        return t!("Cuando termine y se analice, lo podrás instalar");
    };
    let a_mano = t!("No viene como una app que se instale sola");
    if !matches!(p.forja, SourceKind::GitHub | SourceKind::GitLab) {
        return a_mano;
    }
    match publicado(s, r) {
        None => t!("Aún no se sabe si se instala solo"),
        Some(Some(v)) if abierto::para_este_mac(p, v).is_some() => a_mano,
        Some(Some(v)) if abierto::solo_intel(p, v) => {
            t!("Para Mac solo publica una versión de Intel: es la que se descarga")
        }
        Some(Some(v)) if !v.archivos.is_empty() => {
            t!("No tiene versión para Mac: se descarga su código")
        }
        Some(_) => t!("Trae el código, no un programa"),
    }
}

/// Un paso con el que se puede hacer algo con lo que la app no enseña.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seguir {
    /// Hay una app que lo abre, y cómo se dice.
    Con(String),
    /// Hay que conseguirla, o ir a por la versión de Mac.
    Conseguir(String),
    /// Es para un teléfono.
    AlMovil,
}

/// Lo siguiente con algo que la app explica pero no enseña: una ROM, un modelo, una escena de Blender, un `.exe`…
pub fn seguir(s: &State, ruta: &Path) -> Option<Seguir> {
    let f = formatos::de(ruta)?;
    if f.sistema == Sistema::Android {
        return Some(Seguir::AlMovil);
    }
    let de_consola = f.sistema == Sistema::Consola;
    // De lo que ejecuta código no se ofrece abrirlo.
    let segura = f.familia != Familia::Programa && !TipoArchivo::de(ruta).alto_riesgo();
    let con = s.programas.con.get(&extension(ruta)).cloned().flatten();
    if let Some(app) = con.filter(|_| segura) {
        return Some(Seguir::Con(if de_consola {
            tf!("Jugar con {app}")
        } else {
            tf!("Abrir con {app}")
        }));
    }
    match f.siguiente() {
        Paso::Instalar(p) | Paso::IrAPor(p) => {
            Some(Seguir::Conseguir(tf!("Conseguir {}", p.nombre)))
        }
        Paso::BuscarParaMac => Some(Seguir::Conseguir(t!("Buscar la de Mac").to_owned())),
        Paso::Verlo | Paso::Descomprimir | Paso::Leer(_) | Paso::ConMacos => None,
    }
}

fn extension(ruta: &Path) -> String {
    let suya = ruta.extension().unwrap_or_default();
    suya.to_string_lossy().to_ascii_lowercase()
}

/// Va a por lo que lo abre, o a por el mismo programa hecho para Mac.
pub fn conseguir(s: &mut State, id: &str, tx: &mut Tx) {
    // De uno que no va en este Mac se busca el suyo por su nombre.
    if let Some(app) = mirado(s, id).and_then(|m| m.app()) {
        let nombre = app.nombre.clone();
        return crate::que_es::buscar_programa(s, &nombre);
    }
    let Some(ruta) = ruta_de(s, id) else { return };
    let asunto = crate::que_es::Asunto::de(&ruta, None);
    crate::que_es::seguir_con(s, &asunto, tx);
}

/// Pregunta a qué aparato de casa se pasa: con LocalSend llega a un Android, que no tiene AirDrop.
pub fn al_movil(s: &mut State, id: &str) {
    let Some(ruta) = ruta_de(s, id) else { return };
    let bytes = s.fila_por_id(id).and_then(|f| f.tamano);
    crate::casa::proponer_enviar(s, vec![ruta], bytes, None);
}

/// Al abrir la app: lo que se sabía de otros días.
pub(crate) fn empezar(s: &mut State) {
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let rutas: HashMap<String, PathBuf> = s
        .registro
        .iter()
        .filter_map(|d| Some((d.infohash.clone(), PathBuf::from(d.ruta.as_deref()?))))
        .collect();
    s.entorno.runtime.spawn_blocking(move || {
        let guardados = motores.store().programas_mirados().unwrap_or_else(|e| {
            undaload_sistema::diario::anotar("programas", e);
            HashMap::new()
        });
        let valen = guardados
            .into_iter()
            .filter(|(id, (marca, _))| {
                rutas.get(id).and_then(|r| programa::marca(r)).as_ref() == Some(marca)
            })
            .map(|(id, (_, visto))| (id, visto.map_or(Visto::Nada, |m| Visto::Hay(Arc::new(m)))))
            .collect();
        buzon.enviar(Evento::Programas(Noticia::Guardados(valen)));
    });
}

/// Puede haber algo que mirar: ha acabado un análisis, se sabe qué trae un torrent…
pub(crate) fn revisar(s: &mut State) {
    s.programas.revisar = true;
}

/// En cada vuelta: mira lo que falte, de una en una.
pub(crate) fn latir(s: &mut State) {
    // Se ha podido instalar o quitar algo con otra app.
    let en_foco = s.oceano.en_foco.get();
    if en_foco && !s.programas.en_foco.replace(en_foco) {
        s.programas.preguntadas.clear();
        mirar_puestas(s);
        s.programas.revisar = true;
    }
    s.programas.en_foco.set(en_foco);
    if !s.programas.revisar || !s.programas.leidos || s.programas.mirando.is_some() {
        return;
    }
    s.programas.revisar = false;
    let filas = s.filas_hechas();
    let mut toca = None;
    for f in filas.iter().filter(|f| f.terminada()) {
        if descarga::acceso(s, f) != Acceso::Libre {
            continue;
        }
        saber_con_que(s, f);
        if let Some(ruta) = f.ruta.as_deref().filter(|r| !r.is_empty()) {
            crate::jugar::mirar_carpeta(s, &f.id, Path::new(ruta));
            crate::de_windows::mirar(s, &f.id, Path::new(ruta));
        }
        if toca.is_none() && falta_mirar(s, f) {
            toca = Some((
                f.id.clone(),
                PathBuf::from(f.ruta.clone().unwrap_or_default()),
            ));
        }
    }
    if let Some((id, ruta)) = abierta_en_la_biblioteca(s) {
        crate::jugar::mirar_carpeta(s, &id, &ruta);
        crate::de_windows::mirar(s, &id, &ruta);
    }
    let toca = toca.or_else(|| el_de_la_biblioteca(s));
    if let Some((id, ruta)) = toca {
        mirar(s, id, ruta);
    }
}

/// El que se tiene abierto en la Biblioteca y ya no está en la lista de descargas, si puede traer un programa de Mac.
fn el_de_la_biblioteca(s: &State) -> Option<(String, PathBuf)> {
    abierta_en_la_biblioteca(s)
        .filter(|(id, ruta)| programa::quiza(ruta) && !s.programas.vistos.contains_key(id))
}

/// Lo que se tiene abierto en la Biblioteca, si ya no está en la lista de descargas y se puede llegar a ello.
fn abierta_en_la_biblioteca(s: &State) -> Option<(String, PathBuf)> {
    let b = &s.biblioteca;
    let clave = b.abierta.as_ref()?;
    let entrada = b.entradas.iter().find(|e| e.clave == *clave)?;
    let ficha = b.ficha(*entrada.ids.first()?)?;
    let e = &ficha.e;
    let suya = e.descarga.as_deref().and_then(|id| s.fila_por_id(id));
    let id = clave_de_ruta(&e.ruta);
    let toca = suya.is_none() && biblioteca::acceso(s, None, e) == Acceso::Libre;
    toca.then(|| (id, e.ruta.clone()))
}

/// Pregunta a macOS con qué abre lo que la app no enseña. Una vez por extensión.
fn saber_con_que(s: &mut State, f: &Fila) {
    let Some(ruta) = f.ruta.as_deref().filter(|r| !r.is_empty()).map(Path::new) else {
        return;
    };
    let suya = extension(ruta);
    let toca = !suya.is_empty()
        && matches!(visor::especie_de(s, f), Especie::Otro | Especie::Modelo)
        && s.programas.preguntadas.insert(suya.clone());
    if toca {
        // Una prueba no depende de lo que haya instalado en el Mac.
        let app = if cfg!(test) {
            None
        } else {
            crate::entregar::nombre_de_app(ruta)
        };
        s.programas.con.insert(suya, app);
    }
}

fn mirar(s: &mut State, id: String, ruta: PathBuf) {
    s.programas.mirando = Some(id.clone());
    s.programas.ultima = s.programas.ultima.wrapping_add(1);
    let vez = s.programas.ultima;
    s.programas.veces.insert(id.clone(), vez);
    let (buzon, motores) = (s.entorno.buzon(), s.entorno.motores());
    let suyo = id.clone();
    let hay = s.entorno.con_analizador(move |gate, trabajo, dentro| {
        let marca = programa::marca(&ruta);
        let fin = dentro.block_on(programa::mirar(&ruta, &gate, &trabajo));
        let visto = match fin {
            Ok(visto) => {
                // Lo de un archivo suelto de la persona no se guarda: se mira al abrirlo.
                if let Some(marca) = &marca
                    && let Err(e) = motores.store().guardar_mirado(&suyo, marca, visto.as_ref())
                {
                    undaload_sistema::diario::anotar("programas", e);
                }
                visto.map_or(Visto::Nada, |m| Visto::Hay(Arc::new(m)))
            }
            Err(e) => Visto::Fallo(undaload_engines::fallos::en_frase(e)),
        };
        buzon.enviar(Evento::Programas(Noticia::Mirado(vez, suyo, visto)));
    });
    if !hay {
        // Sin dónde trabajar no se puede mirar ni instalar; al pulsarlo se dice.
        s.programas.mirando = None;
        s.programas.veces.remove(&id);
        s.programas.vistos.insert(id, Visto::Nada);
    }
}

/// Mira cuáles de los que se conocen están ya en Aplicaciones. Dice si lo va a contar.
pub(crate) fn mirar_puestas(s: &State) -> bool {
    let ids: HashSet<String> = s
        .programas
        .vistos
        .values()
        .filter_map(|v| match v {
            Visto::Hay(m) => m.app().map(|a| a.identificador.clone()),
            _ => None,
        })
        .filter(|id| !id.is_empty())
        .collect();
    let Some(trabajo) = s.entorno.trabajo().filter(|_| !ids.is_empty()) else {
        return false;
    };
    let (buzon, carpetas) = (s.entorno.buzon(), crate::jugar::aplicaciones(&trabajo));
    let cual = s.programas.pregunta.get().wrapping_add(1);
    s.programas.pregunta.set(cual);
    s.entorno.lanzar(async move {
        let hay = apps::puestas_con_firma(ids, carpetas).await;
        buzon.enviar(Evento::Programas(Noticia::Puestas(cual, hay)));
    });
    true
}

pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Guardados(hay) => {
            for (id, visto) in hay {
                poner(s, id, visto);
            }
            s.programas.leidos = true;
            s.programas.revisar = true;
            mirar_puestas(s);
        }
        // Montar una imagen tarda: puede llegar cuando la descarga ya es otra.
        Noticia::Mirado(vez, id, _) if s.programas.veces.get(&id) != Some(&vez) => {}
        Noticia::Mirado(_, id, visto) => {
            s.programas.veces.remove(&id);
            if mirando(s, &id) {
                s.programas.mirando = None;
            }
            s.programas.revisar = true;
            let con_app = matches!(&visto, Visto::Hay(m) if m.app().is_some());
            poner(s, id.clone(), visto);
            // Se avisa al saber también si ya está puesta.
            if !(con_app && mirar_puestas(s)) {
                crate::avisos_del_mac::al_mirar(s);
            }
        }
        // Leer la firma de una app tarda, y no encontrar ninguna no: la respuesta de antes de quitarla puede llegar
        // después de la buena.
        Noticia::Puestas(cual, _) if cual != s.programas.pregunta.get() => {}
        Noticia::Puestas(_, hay) => {
            s.programas.puestas = hay;
            crate::avisos_del_mac::al_mirar(s);
        }
    }
}

fn poner(s: &mut State, id: String, visto: Visto) {
    if let Visto::Hay(m) = &visto
        && let Some(png) = &m.icono
    {
        let dibujo = s.caratulas.de_un_programa(png.clone());
        s.programas.iconos.insert(id.clone(), dibujo);
    }
    s.programas.vistos.insert(id, visto);
}

/// Lo que se ve en las escenas y en las pruebas, sin mirar nada.
pub(crate) fn de_muestra(s: &mut State, id: &str, visto: Mirado, puesta: Option<Puesta>) {
    if let (Some(app), Some(puesta)) = (visto.app(), puesta) {
        let suya = app.identificador.clone();
        s.programas.puestas.insert(suya, puesta);
    }
    poner(s, id.to_owned(), Visto::Hay(Arc::new(visto)));
}

/// Lo mismo con la app que abre una extensión.
pub(crate) fn con_app_de_muestra(s: &mut State, extension: &str, app: Option<&str>) {
    let app = app.map(str::to_owned);
    s.programas.con.insert(extension.to_owned(), app);
}
