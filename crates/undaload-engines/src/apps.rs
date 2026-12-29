//! Quitar del todo cualquier app de este Mac, menos las de Apple, y lo que dejaron las que ya no están.
//!
//! Todo se enseña antes y va a la Papelera. Ante la duda no se propone: solo cuenta lo que lleva justo el
//! identificador de la app o el de una pieza que va dentro de ella. Lo que comparten varias apps de un mismo autor,
//! lo que pide la contraseña del Mac y lo que solo se llama parecido se dice y no se toca.
//!
//! Dónde se mira lo dice [`Sitios`]: las pruebas trabajan con carpetas inventadas y nunca con las de este Mac.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::desinstalar::{Impedimento, Quitado, Resto, SITIOS, abierta, vale};
use crate::instalar::equipo_que_dice;
use crate::propiedades::Propiedades;
use crate::salud::tirar_lo_de;

/// La nuestra se quita desde su propio cuadro, que sabe también de sus claves y de sus navegadores.
const NUESTRA: &str = "es.undaload.app";
/// Un resto tocado hace menos puede ser de algo que sigue vivo sin tener app.
const RECIENTE: Duration = Duration::from_secs(60 * 86_400);
/// En los que solo deja algo una app con ventanas o encerrada: un programa de Terminal no llega a ellos.
const DE_APP: [&str; 3] = [
    "Library/Saved Application State/",
    "Library/Containers/",
    "Library/WebKit/",
];

/// Dónde se mira.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sitios {
    /// Las carpetas de apps.
    pub aplicaciones: Vec<PathBuf>,
    /// La carpeta de la persona.
    pub casa: PathBuf,
    /// La biblioteca de todo el Mac, que pide contraseña.
    pub comun: PathBuf,
}

impl Sitios {
    /// Los de este Mac.
    #[must_use]
    pub fn de_este_mac(casa: &Path) -> Self {
        Self {
            aplicaciones: vec!["/Applications".into(), casa.join("Applications")],
            casa: casa.to_owned(),
            comun: "/Library".into(),
        }
    }
}

/// Dónde conoce macOS apps con ese identificador, estén donde estén: en Descargas, en otro disco…
pub type QuienMas = Arc<dyn Fn(&str) -> Vec<PathBuf> + Send + Sync>;

/// Una app que se puede quitar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub ruta: PathBuf,
    pub id: String,
    pub nombre: String,
    pub version: Option<String>,
    /// Los identificadores de las piezas que van dentro: extensiones, auxiliares.
    pub piezas: Vec<String>,
}

/// Lo que se sabe de una antes de quitarla.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vista {
    pub app: App,
    pub ocupa: u64,
    /// Lo suyo, que se puede llevar.
    pub restos: Vec<Resto>,
    /// Se llama como ella y podría no serlo.
    pub dudosos: Vec<PathBuf>,
    /// Es suyo y pide la contraseña del Mac.
    pub con_contrasena: Vec<PathBuf>,
    /// Hay otra app con el mismo identificador: lo guardado es de las dos.
    pub otra_igual: Option<PathBuf>,
    /// Quién la firma, para comprobar al quitarla que sigue siendo la misma.
    equipo: Option<String>,
}

impl Vista {
    /// Una ya mirada, para las escenas.
    #[must_use]
    pub fn de_muestra(
        app: App,
        ocupa: u64,
        restos: Vec<Resto>,
        dudosos: Vec<PathBuf>,
        con_contrasena: Vec<PathBuf>,
    ) -> Self {
        Self {
            app,
            ocupa,
            restos,
            dudosos,
            con_contrasena,
            otra_igual: None,
            equipo: None,
        }
    }
}

/// Lo que dejó una app que ya no está.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Huerfano {
    pub id: String,
    pub restos: Vec<Resto>,
    /// La última vez que cambió algo suyo.
    pub ultima: Option<SystemTime>,
}

/// ¿Es de Apple, por lo que dice de sí?
fn es_de_apple(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    id == "com.apple" || id.starts_with("com.apple.")
}

/// ¿Es la nuestra, o una pieza suya?
fn es_nuestra(id: &str) -> bool {
    es_o_cuelga(id, NUESTRA) || es_o_cuelga(NUESTRA, id)
}

/// ¿`id` es ese o uno de sus derivados?
fn es_o_cuelga(id: &str, de: &str) -> bool {
    id.eq_ignore_ascii_case(de)
        || id.len() > de.len()
            && id.is_char_boundary(de.len())
            && id[..de.len()].eq_ignore_ascii_case(de)
            && id.as_bytes()[de.len()] == b'.'
}

/// Quién lo hizo, según el identificador: «org.videolan» de «org.videolan.vlc».
fn autor(id: &str) -> String {
    let mut partes = id.split('.');
    let (a, b) = (partes.next().unwrap_or(""), partes.next().unwrap_or(""));
    format!("{a}.{b}").to_ascii_lowercase()
}

fn es_paquete(ruta: &Path) -> bool {
    undaload_sistema::es_app(ruta) && ruta.symlink_metadata().is_ok_and(|m| m.is_dir())
}

fn dentro_de(carpeta: &Path) -> Vec<PathBuf> {
    let hay = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
    let mut hay: Vec<PathBuf> = hay.map(|e| e.path()).collect();
    hay.sort();
    hay
}

/// Los paquetes que hay en las carpetas de apps, también un nivel más adentro.
fn paquetes(sitios: &Sitios) -> Vec<PathBuf> {
    let mut hay = Vec::new();
    for carpeta in &sitios.aplicaciones {
        for ruta in dentro_de(carpeta) {
            if es_paquete(&ruta) {
                hay.push(ruta);
            } else if ruta.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                hay.extend(dentro_de(&ruta).into_iter().filter(|r| es_paquete(r)));
            }
        }
    }
    hay
}

/// Los identificadores de lo que lleva dentro.
fn piezas_de(ruta: &Path) -> Vec<String> {
    let contenido = ruta.join("Contents");
    let mut ids = BTreeSet::new();
    for sitio in [
        "PlugIns",
        "Extensions",
        "XPCServices",
        "Library/LoginItems",
        "Library/SystemExtensions",
        "Helpers",
        "Frameworks",
    ] {
        for pieza in dentro_de(&contenido.join(sitio)) {
            let ficha = Propiedades::leer(&pieza.join("Contents/Info.plist"));
            ids.extend(ficha.and_then(|f| f.texto("CFBundleIdentifier")));
        }
    }
    ids.into_iter().filter(|id| vale(id)).collect()
}

/// La ficha de una app, sea de quien sea.
fn leer(ruta: &Path) -> Option<App> {
    let ficha = Propiedades::leer(&ruta.join("Contents/Info.plist")).or_else(|| {
        // Las de iPhone y iPad llevan la suya dentro de otra.
        let dentro = dentro_de(&ruta.join("Wrapper"));
        let suya = dentro.into_iter().find(|r| es_paquete(r))?;
        Propiedades::leer(&suya.join("Info.plist"))
    })?;
    let nombre = ruta.file_stem()?.to_string_lossy().into_owned();
    Some(App {
        id: ficha.texto("CFBundleIdentifier")?,
        nombre,
        version: ficha.texto("CFBundleShortVersionString"),
        piezas: piezas_de(ruta),
        ruta: ruta.to_owned(),
    })
}

/// ¿Se puede ofrecer quitarla? Ni las de Apple, ni la nuestra, ni una de la que no se sabe bien quién es.
fn se_ofrece(app: &App) -> bool {
    vale(&app.id) && !es_de_apple(&app.id) && !es_nuestra(&app.id)
}

/// Las apps que se pueden quitar, por orden. No calcula lo que ocupan: eso lleva su tiempo.
#[must_use]
pub fn instaladas(sitios: &Sitios) -> Vec<App> {
    let mut hay: Vec<App> = paquetes(sitios)
        .iter()
        .filter_map(|r| leer(r))
        .filter(se_ofrece)
        .collect();
    hay.sort_by_cached_key(|a| a.nombre.to_lowercase());
    hay
}

/// Lo que ocupa una app. Lleva su tiempo: se mira aparte.
#[must_use]
pub fn ocupa(app: &Path) -> u64 {
    crate::desinstalar::ocupa(app)
}

/// Una app que ya está en Aplicaciones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Puesta {
    pub ruta: PathBuf,
    pub version: Option<String>,
    /// El equipo que dice su firma.
    pub equipo: Option<String>,
}

/// De esos identificadores, cuáles están ya puestos en esas carpetas. Con varias copias vale la primera.
#[must_use]
pub fn puestas(ids: &HashSet<String>, carpetas: &[PathBuf]) -> BTreeMap<String, Puesta> {
    let sitios = Sitios {
        aplicaciones: carpetas.to_vec(),
        casa: PathBuf::new(),
        comun: PathBuf::new(),
    };
    let mut hay = BTreeMap::new();
    if ids.is_empty() {
        return hay;
    }
    for ruta in paquetes(&sitios) {
        let Some(ficha) = Propiedades::leer(&ruta.join("Contents/Info.plist")) else {
            continue;
        };
        let suyo = ficha.texto("CFBundleIdentifier").unwrap_or_default();
        let Some(id) = ids.iter().find(|i| i.eq_ignore_ascii_case(&suyo)) else {
            continue;
        };
        hay.entry(id.clone()).or_insert_with(|| Puesta {
            version: ficha.texto("CFBundleShortVersionString"),
            equipo: None,
            ruta,
        });
    }
    hay
}

/// Lo mismo, con el equipo de quien firma cada una.
pub async fn puestas_con_firma(
    ids: HashSet<String>,
    carpetas: Vec<PathBuf>,
) -> BTreeMap<String, Puesta> {
    let hay = tokio::task::spawn_blocking(move || puestas(&ids, &carpetas)).await;
    let mut hay = hay.unwrap_or_default();
    for suya in hay.values_mut() {
        suya.equipo = equipo_que_dice(&suya.ruta).await;
    }
    hay
}

/// La que hay en esa ruta, si se puede quitar: la que se suelta en la ventana.
///
/// # Errors
/// Por qué no, para la persona.
pub fn la_de(ruta: &Path) -> Result<App, &'static str> {
    if ruta.starts_with("/System") {
        return Err("Es de macOS y no se puede quitar");
    }
    if !es_paquete(ruta) {
        return Err("Eso no es una app");
    }
    let app = leer(ruta).ok_or("Esta app no dice quién es, así que no se sabe qué es suyo")?;
    if es_de_apple(&app.id) {
        return Err("Es de Apple: las suyas no se quitan desde aquí");
    }
    if es_nuestra(&app.id) {
        return Err("Undaload se quita desde Ajustes, «Desinstalar Undaload»");
    }
    if !se_ofrece(&app) {
        return Err("Esta app no dice bien quién es, así que no se sabe qué es suyo");
    }
    Ok(app)
}

/// Lo que hay en la biblioteca de la persona con uno de esos identificadores.
fn restos_de<'a>(ids: impl Iterator<Item = &'a str>, casa: &Path) -> Vec<Resto> {
    let mut hay: Vec<Resto> = Vec::new();
    for id in ids.filter(|id| vale(id) && !es_de_apple(id)) {
        for (donde, que) in SITIOS {
            let ruta = casa.join(donde.replace("{}", id));
            if ruta.symlink_metadata().is_err() || hay.iter().any(|r| r.ruta == ruta) {
                continue;
            }
            hay.push(Resto {
                // Entrar ahí haría que macOS preguntara a la persona solo por mirar.
                ocupa: (!ruta.starts_with(casa.join("Library/Containers"))).then(|| ocupa(&ruta)),
                ruta,
                que,
            });
        }
    }
    hay
}

/// Lo suyo que está en la biblioteca de todo el Mac.
fn con_contrasena(app: &App, comun: &Path) -> Vec<PathBuf> {
    let sitios = [
        "Application Support/{}",
        "Preferences/{}.plist",
        "Caches/{}",
        "LaunchAgents/{}.plist",
        "LaunchDaemons/{}.plist",
        "PrivilegedHelperTools/{}",
    ];
    let ids = std::iter::once(&app.id).chain(&app.piezas);
    ids.flat_map(|id| sitios.map(|s| comun.join(s.replace("{}", id))))
        .filter(|r| r.symlink_metadata().is_ok())
        .collect()
}

/// Los identificadores de las demás apps y de sus piezas, en minúsculas: lo guardado con uno de esos puede ser de
/// otra. Quien hace una app escribe en ella el que quiere.
fn de_las_demas(esta: &Path, sitios: &Sitios) -> BTreeSet<String> {
    paquetes(sitios)
        .iter()
        .filter(|r| *r != esta)
        .filter_map(|r| leer(r))
        .flat_map(|o| std::iter::once(o.id).chain(o.piezas))
        .map(|id| id.to_ascii_lowercase())
        .collect()
}

/// Otra app con ese identificador fuera de las carpetas de siempre. No cuentan las que `esta` lleva dentro ni las que
/// están en la Papelera.
fn en_otro_sitio(id: &str, esta: &Path, quien_mas: &QuienMas) -> Option<PathBuf> {
    let tirada = |r: &Path| r.iter().any(|c| c == ".Trash" || c == ".Trashes");
    quien_mas(id)
        .into_iter()
        .find(|r| !r.starts_with(esta) && !tirada(r) && r.exists())
}

/// ¿Puede ser de otra app lo guardado con `id`?
pub(crate) fn es_de_otra(id: &str, esta: &Path, sitios: &Sitios, quien_mas: &QuienMas) -> bool {
    de_las_demas(esta, sitios).contains(&id.to_ascii_lowercase())
        || en_otro_sitio(id, esta, quien_mas).is_some()
}

fn mirada(mut app: App, equipo: Option<String>, sitios: &Sitios, quien_mas: &QuienMas) -> Vista {
    let otra_igual = paquetes(sitios)
        .into_iter()
        .filter(|r| *r != app.ruta)
        .find(|r| leer(r).is_some_and(|o| o.id.eq_ignore_ascii_case(&app.id)))
        .or_else(|| en_otro_sitio(&app.id, &app.ruta, quien_mas));
    let demas = de_las_demas(&app.ruta, sitios);
    app.piezas.retain(|id| {
        !demas.contains(&id.to_ascii_lowercase())
            && en_otro_sitio(id, &app.ruta, quien_mas).is_none()
    });
    let ids = || std::iter::once(app.id.as_str()).chain(app.piezas.iter().map(String::as_str));
    // Con otra copia puesta, lo guardado sigue haciendo falta.
    let restos = if otra_igual.is_some() {
        Vec::new()
    } else {
        restos_de(ids(), &sitios.casa)
    };
    let llano = !app.nombre.starts_with('.') && app.nombre != app.id;
    let dudosos = ["Library/Application Support", "Library/Caches"]
        .iter()
        .filter(|_| llano && otra_igual.is_none())
        .map(|d| sitios.casa.join(d).join(&app.nombre))
        .filter(|r| r.symlink_metadata().is_ok())
        .collect();
    Vista {
        ocupa: ocupa(&app.ruta),
        con_contrasena: con_contrasena(&app, &sitios.comun),
        restos,
        dudosos,
        otra_igual,
        equipo,
        app,
    }
}

/// Comprueba que lo que hay en su sitio sigue siendo ella y que no está abierta.
async fn es_ella(app: &App) -> Result<App, Impedimento> {
    match app.ruta.symlink_metadata() {
        Ok(m) if m.is_dir() => {}
        Ok(_) => return Err(Impedimento::EsOtro),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Impedimento::NoEsta),
        Err(e) => return Err(Impedimento::Fallo(crate::fallos::causa(&e))),
    }
    let ruta = app.ruta.clone();
    let ahora = tokio::task::spawn_blocking(move || la_de(&ruta).ok())
        .await
        .ok()
        .flatten()
        .filter(|a| a.id == app.id)
        .ok_or(Impedimento::EsOtro)?;
    if abierta(&app.ruta).await? {
        return Err(Impedimento::Abierto);
    }
    Ok(ahora)
}

/// Mira qué hay que quitar con una app y qué quedaría. No toca nada.
///
/// # Errors
/// Si no está, es otra o está abierta.
pub async fn mirar(app: &App, sitios: &Sitios, quien_mas: &QuienMas) -> Result<Vista, Impedimento> {
    let app = es_ella(app).await?;
    let equipo = equipo_que_dice(&app.ruta).await;
    let (sitios, quien_mas) = (sitios.clone(), quien_mas.clone());
    tokio::task::spawn_blocking(move || mirada(app, equipo, &sitios, &quien_mas))
        .await
        .map_err(|e| Impedimento::Fallo(crate::fallos::causa(&e)))
}

/// La manda a la Papelera con lo que la persona ha elegido de lo suyo. Todo se vuelve a mirar: nada que no saliera
/// ahora en la lista se mueve, aunque se pida.
///
/// # Errors
/// Si no se puede quitar la app; entonces lo suyo sigue donde estaba.
pub async fn quitar(
    vista: &Vista,
    sitios: &Sitios,
    quien_mas: &QuienMas,
    elegidos: &[PathBuf],
) -> Result<Quitado, Impedimento> {
    let ahora = mirar(&vista.app, sitios, quien_mas).await?;
    if ahora.equipo != vista.equipo {
        return Err(Impedimento::EsOtro);
    }
    let elegidos: HashSet<PathBuf> = elegidos.iter().cloned().collect();
    en_su_hilo(move || {
        let suya = &ahora.app.ruta;
        let mut fin = Quitado {
            tirados: vec![tirar_lo_de(suya, suya).map_err(Impedimento::Fallo)?],
            ..Quitado::default()
        };
        llevar(&mut fin, ahora.restos, &elegidos);
        fin.quedan.extend(ahora.dudosos);
        fin.quedan.extend(ahora.con_contrasena);
        Ok(fin)
    })
    .await
}

fn llevar(fin: &mut Quitado, restos: Vec<Resto>, elegidos: &HashSet<PathBuf>) {
    for resto in restos {
        if !elegidos.contains(&resto.ruta) {
            fin.quedan.push(resto.ruta);
            continue;
        }
        match tirar_lo_de(&resto.ruta, &resto.ruta) {
            Ok(tirado) => fin.tirados.push(tirado),
            Err(e) => {
                undaload_sistema::diario::anotar("desinstalar", e);
                fin.fallos.push(resto.ruta);
            }
        }
    }
}

async fn en_su_hilo<T: Send + 'static>(
    hacer: impl FnOnce() -> Result<T, Impedimento> + Send + 'static,
) -> Result<T, Impedimento> {
    tokio::task::spawn_blocking(hacer)
        .await
        .map_err(|e| Impedimento::Fallo(crate::fallos::causa(&e)))?
}

/// El identificador que hay en el nombre de un resto, según el sitio en el que está.
fn id_en(nombre: &str, patron: &str) -> Option<String> {
    let cola = patron.rsplit_once("{}")?.1;
    let id = nombre.strip_suffix(cola)?;
    // «algo.binarycookies» también está en el sitio de los que no llevan cola.
    let limpio = cola.is_empty() && (id.ends_with(".binarycookies") || id.ends_with(".plist"));
    (!limpio && vale(id)).then(|| id.to_owned())
}

/// Lo que dejaron las apps que ya no están. `se_conoce` pregunta a macOS si sabe de una app con ese identificador
/// en cualquier otro sitio.
///
/// Solo sale lo que casi seguro era de una app: ha dejado algo en dos sitios, uno de ellos de los que solo usan las
/// apps; no queda ninguna con su identificador, ni otra de su mismo autor; y no cambia desde hace dos meses.
#[must_use]
pub fn huerfanos(sitios: &Sitios, se_conoce: impl Fn(&str) -> bool) -> Vec<Huerfano> {
    let paquetes = paquetes(sitios);
    let puestas: Vec<App> = paquetes.iter().filter_map(|r| leer(r)).collect();
    if puestas.len() < paquetes.len() {
        // La que no dice quién es puede ser la dueña de cualquiera de ellos.
        undaload_sistema::diario::anotar("restos", "hay una app que no dice quién es");
        return Vec::new();
    }
    let ids: Vec<&str> = puestas
        .iter()
        .flat_map(|a| std::iter::once(a.id.as_str()).chain(a.piezas.iter().map(String::as_str)))
        .collect();
    let autores: HashSet<String> = ids.iter().map(|id| autor(id)).collect();
    let mut hallados: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for (patron, _) in SITIOS {
        let Some((carpeta, _)) = patron.split_once("{}") else {
            continue;
        };
        for ruta in dentro_de(&sitios.casa.join(carpeta)) {
            let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
            if let Some(id) = id_en(&nombre, patron) {
                hallados.entry(id).or_default().insert(patron);
            }
        }
    }
    let ahora = SystemTime::now();
    hallados
        .into_iter()
        .filter(|(id, donde)| {
            donde.len() >= 2
                && donde
                    .iter()
                    .any(|d| DE_APP.iter().any(|a| d.starts_with(a)))
                && !es_de_apple(id)
                && !es_nuestra(id)
                && !autores.contains(&autor(id))
                && !ids.iter().any(|p| es_o_cuelga(id, p) || es_o_cuelga(p, id))
                && !se_conoce(id)
        })
        .filter_map(|(id, _)| {
            let restos = restos_de(std::iter::once(id.as_str()), &sitios.casa);
            let ultima = restos
                .iter()
                .filter_map(|r| r.ruta.metadata().and_then(|m| m.modified()).ok())
                .max();
            let quieto =
                ultima.is_some_and(|u| ahora.duration_since(u).is_ok_and(|hace| hace >= RECIENTE));
            quieto.then_some(Huerfano { id, restos, ultima })
        })
        .collect()
}

/// Lleva a la Papelera lo elegido de lo que dejaron unas apps que ya no están. Se vuelve a mirar todo.
///
/// # Errors
/// Si no se puede trabajar.
pub async fn quitar_restos(
    sitios: &Sitios,
    elegidos: &[PathBuf],
    se_conoce: impl Fn(&str) -> bool + Send + 'static,
) -> Result<Quitado, Impedimento> {
    let (sitios, elegidos) = (sitios.clone(), elegidos.to_vec());
    en_su_hilo(move || {
        let elegidos: HashSet<PathBuf> = elegidos.into_iter().collect();
        let mut fin = Quitado::default();
        for h in huerfanos(&sitios, se_conoce) {
            let suyos = h.restos.into_iter().filter(|r| elegidos.contains(&r.ruta));
            llevar(&mut fin, suyos.collect(), &elegidos);
        }
        Ok(fin)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nadie_mas() -> QuienMas {
        Arc::new(|_| Vec::new())
    }

    async fn mirar(app: &App, sitios: &Sitios) -> Result<Vista, Impedimento> {
        super::mirar(app, sitios, &nadie_mas()).await
    }

    async fn quitar(
        vista: &Vista,
        sitios: &Sitios,
        elegidos: &[PathBuf],
    ) -> Result<Quitado, Impedimento> {
        super::quitar(vista, sitios, &nadie_mas(), elegidos).await
    }

    /// Un Mac inventado: sus apps, su carpeta personal y su biblioteca común.
    struct Mac {
        base: PathBuf,
        sitios: Sitios,
    }

    impl Mac {
        fn nuevo(que: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("undaload-apps-{que}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            for c in ["Aplicaciones", "casa/Library", "comun"] {
                std::fs::create_dir_all(base.join(c)).expect("carpeta");
            }
            let base = base.canonicalize().expect("ruta");
            Self {
                sitios: Sitios {
                    aplicaciones: vec![base.join("Aplicaciones")],
                    casa: base.join("casa"),
                    comun: base.join("comun"),
                },
                base,
            }
        }

        fn poner(&self, ruta: &str) -> PathBuf {
            let ruta = self.base.join(ruta);
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("crear");
            std::fs::write(&ruta, "x").expect("escribir");
            ruta
        }

        fn ficha(&self, paquete: &str, id: &str) {
            let ruta = self.poner(&format!("{paquete}/Contents/Info.plist"));
            let plist = format!(
                r#"<?xml version="1.0"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleShortVersionString</key><string>1.2</string></dict></plist>"#
            );
            std::fs::write(ruta, plist).expect("ficha");
        }

        fn app(&self, nombre: &str, id: &str) -> App {
            let paquete = format!("Aplicaciones/{nombre}.app");
            self.ficha(&paquete, id);
            leer(&self.base.join(paquete)).expect("app")
        }

        /// Algo de la persona que no se toca desde hace tres meses.
        fn viejo(&self, ruta: &str) -> PathBuf {
            let ruta = self.poner(ruta);
            let hace = SystemTime::now() - Duration::from_secs(90 * 86_400);
            let mut suya = ruta.clone();
            while suya != self.sitios.casa && suya.starts_with(&self.sitios.casa) {
                let f = std::fs::File::open(&suya).expect("abrir");
                f.set_modified(hace).expect("fecha");
                suya.pop();
            }
            ruta
        }

        fn huerfanos(&self) -> Vec<String> {
            let hay = huerfanos(&self.sitios, |_| false);
            hay.into_iter().map(|h| h.id).collect()
        }
    }

    impl Drop for Mac {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn ni_las_de_apple_ni_la_nuestra_ni_las_que_no_dicen_quien_son() {
        let mac = Mac::nuevo("cuales");
        mac.app("Faena", "org.faena.app");
        mac.app("Notas", "com.apple.Notes");
        mac.app("Undaload", "es.undaload.app");
        mac.app("Panel", "es.undaload.app.panel");
        mac.app("Rara", "../../Documents");
        std::fs::create_dir_all(mac.base.join("Aplicaciones/Vacia.app")).expect("vacía");
        let hay: Vec<_> = instaladas(&mac.sitios)
            .into_iter()
            .map(|a| a.nombre)
            .collect();
        assert_eq!(hay, ["Faena"]);
        for (nombre, dice) in [
            ("Notas", "Apple"),
            ("Undaload", "Ajustes"),
            ("Rara", "quién es"),
            ("Vacia", "quién es"),
        ] {
            let no = la_de(&mac.base.join(format!("Aplicaciones/{nombre}.app")));
            assert!(no.expect_err(nombre).contains(dice), "{nombre}");
        }
        // Lo de macOS se sabe por el sitio, sin llegar a mirar el disco.
        let de_macos = la_de(Path::new("/System/Applications/Inventada.app"));
        assert!(de_macos.expect_err("de macOS").contains("macOS"));
    }

    #[tokio::test]
    async fn se_va_lo_elegido_y_nada_mas() {
        let mac = Mac::nuevo("quitar");
        let app = mac.app("Faena", "org.faena.app");
        mac.ficha(
            "Aplicaciones/Faena.app/Contents/PlugIns/Widget.appex",
            "org.faena.app.widget",
        );
        let datos = mac.poner("casa/Library/Application Support/org.faena.app/a");
        let ajustes = mac.poner("casa/Library/Preferences/org.faena.app.plist");
        let pieza = mac.poner("casa/Library/Containers/org.faena.app.widget/Data/b");
        let ajeno = mac.poner("casa/Library/Preferences/org.faena.app2.plist");
        let hermano = mac.poner("casa/Library/Preferences/org.faena.otra.plist");
        let parecido = mac.poner("casa/Library/Application Support/Faena/c");
        let grupo = mac.poner("casa/Library/Group Containers/ABC.org.faena/d");
        let comun = mac.poner("comun/LaunchDaemons/org.faena.app.plist");
        let vista = mirar(&app, &mac.sitios).await.expect("se mira");
        let suyos: Vec<_> = vista.restos.iter().map(|r| r.ruta.clone()).collect();
        assert_eq!(suyos.len(), 3, "{vista:#?}");
        assert_eq!(vista.con_contrasena, std::slice::from_ref(&comun));
        assert_eq!(vista.dudosos, [parecido.parent().expect("carpeta")]);
        // Se pide también algo que no era suyo: no se mueve.
        let elegidos = [
            datos.parent().expect("carpeta").to_owned(),
            ajeno.clone(),
            mac.sitios.casa.clone(),
        ];
        let fin = quitar(&vista, &mac.sitios, &elegidos)
            .await
            .expect("se quita");
        assert!(!app.ruta.exists() && !datos.exists());
        for sigue in [
            &ajustes, &pieza, &ajeno, &hermano, &parecido, &grupo, &comun,
        ] {
            assert!(sigue.exists(), "{}", sigue.display());
        }
        let de: Vec<_> = fin.tirados.iter().map(|t| t.de.clone()).collect();
        assert_eq!(
            de,
            [app.ruta, elegidos[0].clone()],
            "para poder devolverlos"
        );
        assert!(fin.fallos.is_empty());
    }

    #[tokio::test]
    async fn con_otra_copia_puesta_lo_guardado_no_se_propone() {
        let mac = Mac::nuevo("copia");
        let app = mac.app("Faena", "org.faena.app");
        let otra = mac.app("Otras/Faena vieja", "org.faena.app");
        mac.poner("casa/Library/Preferences/org.faena.app.plist");
        let vista = mirar(&app, &mac.sitios).await.expect("se mira");
        assert!(vista.restos.is_empty());
        assert_eq!(vista.otra_igual, Some(otra.ruta));
    }

    /// La de verdad puede estar en Descargas o en otro disco: macOS sabe dónde.
    #[tokio::test]
    async fn la_que_esta_fuera_de_aplicaciones_tambien_cuenta() {
        let mac = Mac::nuevo("fuera");
        let app = mac.app("Faena", "org.faena.app");
        mac.app("Faena.app/Contents/PlugIns/Suya", "org.faena.app.suya");
        for id in ["org.faena.app", "org.faena.app.suya"] {
            mac.poner(&format!("casa/Library/Preferences/{id}.plist"));
        }
        mac.ficha("Descargas/La buena.app", "org.faena.app");
        mac.ficha("casa/.Trash/Vieja.app", "org.faena.app");
        let [buena, tirada] =
            ["Descargas/La buena.app", "casa/.Trash/Vieja.app"].map(|r| mac.base.join(r));
        let dentro = app.ruta.join("Contents/PlugIns/Suya.app");
        let con = |de: &'static str, donde: Vec<PathBuf>| -> QuienMas {
            Arc::new(move |id| if id == de { donde.clone() } else { Vec::new() })
        };
        for (quien, quedan) in [
            (
                con(
                    "org.faena.app",
                    vec![app.ruta.clone(), tirada, mac.base.join("no-esta.app")],
                ),
                2,
            ),
            (con("org.faena.app.suya", vec![dentro]), 2),
            (con("org.faena.app.suya", vec![buena.clone()]), 1),
            (con("org.faena.app", vec![app.ruta.clone(), buena]), 0),
        ] {
            let vista = super::mirar(&app, &mac.sitios, &quien)
                .await
                .expect("se mira");
            assert_eq!(vista.restos.len(), quedan, "{vista:#?}");
            assert_eq!(vista.otra_igual.is_some(), quedan == 0);
        }
    }

    /// Una pieza de dentro también puede llevar el identificador de otra app.
    #[tokio::test]
    async fn lo_de_una_pieza_que_dice_ser_otra_no_se_propone() {
        let mac = Mac::nuevo("pieza");
        let app = mac.app("Faena", "org.faena.app");
        for (pieza, id) in [("Suya", "org.faena.app.suya"), ("Ajena", "net.siempre.app")] {
            mac.app(&format!("Faena.app/Contents/PlugIns/{pieza}"), id);
            mac.poner(&format!("casa/Library/Preferences/{id}.plist"));
        }
        let rutas = |v: Vista| -> Vec<String> {
            let nombre = |r: &Resto| r.ruta.file_name().unwrap().to_string_lossy().into_owned();
            v.restos.iter().map(nombre).collect()
        };
        let mirada = || async { rutas(mirar(&app, &mac.sitios).await.expect("se mira")) };
        assert_eq!(mirada().await.len(), 2);
        mac.app("La de siempre", "net.siempre.app");
        assert_eq!(mirada().await, ["org.faena.app.suya.plist"]);
    }

    #[tokio::test]
    async fn si_ya_es_otra_no_se_toca() {
        let mac = Mac::nuevo("otra");
        let app = mac.app("Faena", "org.faena.app");
        let vista = mirar(&app, &mac.sitios).await.expect("se mira");
        mac.app("Faena", "org.distinta.app");
        assert_eq!(
            quitar(&vista, &mac.sitios, &[]).await,
            Err(Impedimento::EsOtro)
        );
        assert!(app.ruta.exists());
        std::fs::remove_dir_all(&app.ruta).expect("quitar");
        assert_eq!(mirar(&app, &mac.sitios).await, Err(Impedimento::NoEsta));
        // Un enlace en su sitio llevaría a otra carpeta.
        std::os::unix::fs::symlink(&mac.sitios.casa, &app.ruta).expect("enlace");
        assert_eq!(mirar(&app, &mac.sitios).await, Err(Impedimento::EsOtro));
    }

    #[test]
    fn los_restos_de_una_que_ya_no_esta() {
        let mac = Mac::nuevo("huerfanos");
        mac.app("Faena", "org.faena.app");
        // De una que se quitó: en dos sitios, uno de app, y viejo.
        mac.viejo("casa/Library/Saved Application State/net.vieja.app.savedState/a");
        mac.viejo("casa/Library/Preferences/net.vieja.app.plist");
        assert_eq!(mac.huerfanos(), ["net.vieja.app"]);
        // macOS sabe de ella en otra carpeta: no es huérfana.
        assert!(huerfanos(&mac.sitios, |id| id == "net.vieja.app").is_empty());
        // Con una app que no dice quién es, cualquiera puede ser suyo.
        std::fs::create_dir_all(mac.base.join("Aplicaciones/Muda.app")).expect("muda");
        assert!(mac.huerfanos().is_empty());
    }

    /// Lo peor que podría pasar aquí es proponer algo que sigue haciendo falta.
    #[test]
    fn ante_la_duda_no_se_propone() {
        let mac = Mac::nuevo("duda");
        mac.app("Faena", "org.faena.app");
        let en_dos = |id: &str| {
            mac.viejo(&format!("casa/Library/WebKit/{id}/a"));
            mac.viejo(&format!("casa/Library/Preferences/{id}.plist"));
        };
        // La que está, una pieza suya, otra del mismo autor, las de Apple, la nuestra y un nombre que no vale.
        for id in [
            "org.faena.app",
            "org.faena.app.ayudante",
            "org.faena.otra",
            "com.apple.Safari",
            "es.undaload.app",
            "suelto",
        ] {
            en_dos(id);
        }
        // Un programa de Terminal solo deja ajustes y caché.
        mac.viejo("casa/Library/Preferences/com.terminal.cosa.plist");
        mac.viejo("casa/Library/Caches/com.terminal.cosa/a");
        // Solo en un sitio.
        mac.viejo("casa/Library/WebKit/net.sola.app/a");
        // Se usó hace poco.
        mac.poner("casa/Library/WebKit/net.reciente.app/a");
        mac.poner("casa/Library/Preferences/net.reciente.app.plist");
        assert!(mac.huerfanos().is_empty(), "{:?}", mac.huerfanos());
    }

    #[tokio::test]
    async fn de_los_restos_se_va_solo_lo_que_salia() {
        let mac = Mac::nuevo("quitar-restos");
        mac.viejo("casa/Library/WebKit/net.vieja.app/a");
        let ajustes = mac.viejo("casa/Library/Preferences/net.vieja.app.plist");
        let otra = mac.poner("casa/Documents/mio.txt");
        let elegidos = [ajustes.clone(), otra.clone()];
        let fin = quitar_restos(&mac.sitios, &elegidos, |_| false)
            .await
            .expect("se quita");
        assert_eq!(fin.tirados.len(), 1);
        assert!(!ajustes.exists() && otra.exists());
        assert!(
            mac.sitios
                .casa
                .join("Library/WebKit/net.vieja.app")
                .exists()
        );
    }

    #[test]
    fn se_sabe_cual_esta_ya_puesta_y_con_que_version() {
        let mac = Mac::nuevo("puestas");
        mac.ficha("Aplicaciones/Faro.app", "org.Faro");
        mac.ficha("Aplicaciones/Juegos/Ola.app", "org.ola");
        let ids = ["org.faro", "org.ola", "org.nada"].map(str::to_owned);
        let hay = puestas(&ids.into(), &mac.sitios.aplicaciones);
        assert_eq!(hay.keys().collect::<Vec<_>>(), ["org.faro", "org.ola"]);
        assert_eq!(hay["org.faro"].version.as_deref(), Some("1.2"));
        assert!(hay["org.ola"].ruta.ends_with("Juegos/Ola.app"));
        assert!(puestas(&HashSet::new(), &mac.sitios.aplicaciones).is_empty());
    }
}
