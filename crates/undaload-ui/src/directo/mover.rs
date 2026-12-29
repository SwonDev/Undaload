//! Mover a otra carpeta y deshacer, por el camino directo. Ha pasado lo que se ve luego en el disco, y no lo que se ha mandado hacer.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use undaload_brain::agente::cerebro::Llamada;
use undaload_brain::agente::recibo::Recibo;
use undaload_engines::biblioteca::diario::{Como, Estado};

use super::Hace;
use super::compartir::limpio;
use crate::agente::escribir::{self, Sitio};
use crate::agente::suelta;
use crate::biblioteca::acciones::{self, Vuelta};
use crate::formato;
use crate::state::{Rol, State};

/// De unas cuantas se dicen estos nombres; de las demás, cuántas son.
const SE_NOMBRAN: usize = 6;
/// Las que se ofrecen para deshacer: lo de hace más ya no es de lo que se está hablando.
const VUELTAS: usize = 10;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pide {
    ids: Vec<String>,
    carpeta: String,
    nueva: bool,
    cual: String,
}

/// Lo que se está haciendo con archivos: la llamada que lo ha pedido y qué hay que mirar al acabar.
#[derive(Debug)]
pub(super) struct Obra {
    llamada: String,
    que: Que,
}

#[derive(Debug)]
enum Que {
    Lleva {
        carpeta: PathBuf,
        cuales: Vec<Llevada>,
        /// Las que ya estaban allí.
        estaban: usize,
    },
    Vuelve {
        titulo: String,
        /// Lo que tiene que haber después en cada sitio, o lo que ya no tiene que haber.
        sitios: Vec<(PathBuf, bool)>,
    },
}

#[derive(Debug)]
struct Llevada {
    de: PathBuf,
    a: PathBuf,
    /// Ya había otra con ese nombre: la que llega lleva otro.
    ocupado: bool,
}

/// Hace lo que pide esa llamada. Nada, si no es de estas.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Option<Hace> {
    let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
    let hace = match l.nombre.as_str() {
        "mover_a_carpeta" => mover(s, l, &p),
        "deshacer" => deshacer(s, l, p.cual.trim()),
        _ => return None,
    };
    Some(hace.unwrap_or_else(|por| Hace::Queda(Recibo::NoHecho(por))))
}

fn hay(ruta: &Path) -> bool {
    ruta.symlink_metadata().is_ok()
}

fn nombre_de(ruta: &Path) -> String {
    limpio(&ruta.file_name().unwrap_or_default().to_string_lossy())
}

fn nombres<'r>(rutas: impl ExactSizeIterator<Item = &'r Path>) -> String {
    let mas = rutas.len().saturating_sub(SE_NOMBRAN);
    let suyos: Vec<String> = rutas.take(SE_NOMBRAN).map(nombre_de).collect();
    let suyos = suyos.join(", ");
    match mas {
        0 => suyos,
        n => format!("{suyos} and {n} more"),
    }
}

/// Las que ya no están donde constan, dicho para el modelo.
pub(super) fn las_que_faltan(rutas: &[PathBuf]) -> Option<String> {
    let faltan: Vec<&Path> = rutas
        .iter()
        .map(PathBuf::as_path)
        .filter(|r| !hay(r))
        .collect();
    (!faltan.is_empty()).then(|| {
        format!(
            "Not where they were: {}. Their disk may not be plugged in, or somebody has moved or deleted them outside Undaload. Nothing has been done with any.",
            nombres(faltan.into_iter())
        )
    })
}

/// Solo se hace una cosa con archivos a la vez.
fn ocupada(s: &State) -> Result<(), String> {
    match &s.biblioteca.en_marcha {
        Some((otro, _)) => Err(format!(
            "The app is still with something else in the Library, {}. Nothing has been changed: ask again when it ends.",
            limpio(otro)
        )),
        None => Ok(()),
    }
}

fn mover(s: &mut State, l: &Llamada, p: &Pide) -> Result<Hace, String> {
    let ids = super::gestion::los_de(s, &p.ids)?;
    ocupada(s)?;
    let carpeta = match donde(s, &p.carpeta) {
        Err(_) if p.nueva => nueva(s, &p.carpeta)?,
        otra => otra?,
    };
    // Una carpeta que solo consta en algo leído puede ser una trampa: ahí no se lleva nada.
    if suelta::hay_algo_leido(s) && !la_ha_dicho(s, &p.carpeta, &carpeta) {
        return Err(
            "Something written by others has been read in this conversation, and they have not named that folder. Ask them to say which one."
                .to_owned(),
        );
    }
    // A la vista de otros no se lleva nada sin su sí, y aquí no se pregunta: lo hace archivos.
    if let Some(quien) = super::compartir::quien_lo_vera(s, &carpeta) {
        return Err(format!(
            "Others see what is in that folder: {quien} Moving something there is asked first, and this tool does not ask. Use archivos with que mover, with the folder where it is now and its file name: the app asks them, saying who will see it."
        ));
    }
    let fichas = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
    let suyas: Vec<(i64, PathBuf)> = fichas.map(|f| (f.e.id, f.e.ruta.clone())).collect();
    let rutas: Vec<PathBuf> = suyas.iter().map(|(_, r)| r.clone()).collect();
    if let Some(por) = las_que_faltan(&rutas) {
        return Err(por);
    }
    let alli = |r: &Path| {
        let suya = r.parent().and_then(|c| c.canonicalize().ok());
        suya.as_deref() == Some(carpeta.as_path())
    };
    let (estan, van): (Vec<_>, Vec<_>) = suyas.into_iter().partition(|(_, r)| alli(r));
    if van.is_empty() {
        return Err(format!(
            "Already there: {} was in {} before asking.",
            nombres(rutas.iter().map(PathBuf::as_path)),
            formato::ruta_visible(&carpeta)
        ));
    }
    let cuales = van.iter().filter_map(|(_, de)| {
        let a = carpeta.join(de.file_name()?);
        Some(Llevada {
            de: de.clone(),
            ocupado: hay(&a),
            a,
        })
    });
    let cuales: Vec<Llevada> = cuales.collect();
    let van: Vec<i64> = van.iter().map(|(id, _)| *id).collect();
    let en = carpeta.file_name().unwrap_or_default().to_string_lossy();
    let dice = tf!("Moviéndolo a «{en}»");
    s.biblioteca.ultimo = None;
    s.biblioteca.por_que = None;
    acciones::llevar(s, &van, carpeta.clone());
    let que = Que::Lleva {
        carpeta,
        cuales,
        estaban: estan.len(),
    };
    apuntar(s, l, que);
    Ok(Hace::Luego(dice))
}

fn apuntar(s: &mut State, l: &Llamada, que: Que) {
    s.directo.obras.push(Obra {
        llamada: l.id.clone(),
        que,
    });
}

/// La ha nombrado ella en esta conversación.
fn la_ha_dicho(s: &State, dicha: &str, carpeta: &Path) -> bool {
    let nombre = dicha.trim().trim_end_matches('/').rsplit('/').next();
    let nombre = formato::llano(nombre.unwrap_or_default());
    let mut suyos = s.mensajes.iter().filter(|m| m.rol == Rol::Usuario);
    suyos.any(|m| formato::llano(&m.texto).contains(&nombre))
        || carpeta == s.entorno.carpeta_de_descargas()
}

/// La carpeta que ha nombrado: de las que la app ya conoce, o de las que hay a la vista en su carpeta personal. No se busca por el disco.
pub(super) fn donde(s: &State, dicha: &str) -> Result<PathBuf, String> {
    let dicha = dicha.trim().trim_end_matches('/');
    if dicha.is_empty() || formato::llano(dicha) == "elegir" {
        return Err("Say which folder. If they have not said it, ask them.".to_owned());
    }
    let casa = casa();
    if dicha.starts_with('/') || dicha.starts_with("~/") {
        let ruta = match (dicha.strip_prefix("~/"), &casa) {
            (Some(dentro), Some(casa)) => casa.join(dentro),
            _ => PathBuf::from(dicha),
        };
        let ruta = ruta.canonicalize().ok().filter(|r| r.is_dir());
        let ruta = ruta.ok_or_else(|| format!("There is no folder in {}.", limpio(dicha)))?;
        return permitida(ruta, casa.as_deref());
    }
    // «Cine/Clásicas»: la primera se busca por su nombre, y las demás dentro.
    let mut partes = dicha.split('/').map(str::trim);
    let primera = partes.next().unwrap_or_default();
    let mut ruta = match escribir::sitio(s, Some(primera))? {
        Sitio::En(ruta) => ruta,
        Sitio::QueElija(_) => {
            let suya = casa.as_deref().and_then(|c| la_de_dentro(c, primera));
            let suya = suya.ok_or_else(|| {
                format!(
                    "It is not known which folder {} is: there is none, or more than one. Looked in: the one of Undaload, the ones they have used in it, the disks plugged in, and the first level of their home folder. Ask them where it is; with its path it works. If they want a new one, say nueva.",
                    limpio(primera)
                )
            })?;
            permitida(suya, casa.as_deref())?
        }
    };
    for parte in partes {
        ruta = la_de_dentro(&ruta, parte).ok_or_else(|| {
            format!(
                "There is no folder {} inside {}.",
                limpio(parte),
                formato::ruta_visible(&ruta)
            )
        })?;
    }
    Ok(ruta)
}

/// La carpeta personal. Las pruebas no miran la de quien las pasa.
pub(super) fn casa() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|c| c.is_absolute())
}

/// Cómo se llaman en el disco las que el Finder enseña en cada idioma.
pub(crate) const COMO_LAS_ENSENA_EL_FINDER: [(&str, &[&str]); 6] = [
    ("desktop", &["escritorio", "桌面"]),
    ("documents", &["documentos", "文稿"]),
    ("downloads", &["descargas", "下载"]),
    ("movies", &["peliculas", "影片"]),
    ("music", &["musica", "音乐"]),
    ("pictures", &["imagenes", "图片"]),
];

/// La que se llama así dentro de esa, sin contar enlaces ni ocultas. Las de macOS, también por como las enseña el Finder.
pub(super) fn la_de_dentro(en: &Path, nombre: &str) -> Option<PathBuf> {
    let pedida = formato::llano(nombre);
    let en_el_disco = COMO_LAS_ENSENA_EL_FINDER
        .iter()
        .find(|(_, como)| como.contains(&pedida.as_str()))
        .map(|(disco, _)| *disco);
    let mut son: Vec<(bool, PathBuf)> = std::fs::read_dir(en)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let suyo = formato::llano(&e.file_name().to_string_lossy());
            let igual = suyo == pedida;
            (igual || Some(suyo.as_str()) == en_el_disco).then(|| (!igual, e.path()))
        })
        .filter(|(_, r)| {
            !r.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .starts_with('.')
        })
        .collect();
    son.sort_unstable();
    son.into_iter().next().map(|(_, r)| r)
}

/// En lo de macOS y de los programas no se mete nada: solo en lo suyo y en los discos que ha enchufado.
fn permitida(ruta: PathBuf, casa: Option<&Path>) -> Result<PathBuf, String> {
    let casa = casa.and_then(|c| c.canonicalize().ok());
    let dentro = match casa.as_deref().and_then(|c| ruta.strip_prefix(c).ok()) {
        Some(dentro) => {
            let primera = dentro.components().next();
            let de_macos = primera.is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("library"));
            (!de_macos).then_some(dentro)
        }
        None => ruta.strip_prefix("/Volumes").ok(),
    };
    let suya = dentro.is_some_and(|d| {
        d.components().next().is_some()
            && d.components().all(|c| {
                let c = c.as_os_str().to_string_lossy();
                !c.starts_with('.') && !undaload_sistema::es_app(std::path::Path::new(&*c))
            })
    });
    if suya {
        Ok(ruta)
    } else {
        Err(format!(
            "{} belongs to macOS or to a program, or is not in their home folder or in a disk of theirs: nothing is put there.",
            limpio(&formato::ruta_visible(&ruta))
        ))
    }
}

/// Una que aún no existe, dentro de la de Undaload. Se hace al llegar lo primero.
fn nueva(s: &State, nombre: &str) -> Result<PathBuf, String> {
    let nombre = nombre.trim();
    let vale = !nombre.is_empty()
        && !nombre.contains(['/', ':', '\\'])
        && !nombre.starts_with('.')
        && nombre.chars().count() < 80;
    if !vale {
        return Err(
            "A new folder needs a plain name: no path, and not starting with a dot.".to_owned(),
        );
    }
    let Sitio::En(suya) = escribir::sitio(s, None)? else {
        return Err("The folder of Undaload is not there now.".to_owned());
    };
    Ok(suya.join(nombre))
}

fn deshacer(s: &mut State, l: &Llamada, cual: &str) -> Result<Hace, String> {
    let vueltas = &s.biblioteca.vueltas;
    if vueltas.is_empty() {
        return Err("There is nothing left to undo in the app.".to_owned());
    }
    if cual.is_empty() {
        let ultimas: Vec<Vuelta> = vueltas.iter().rev().take(VUELTAS).cloned().collect();
        let dice: Vec<String> = ultimas
            .iter()
            .enumerate()
            .map(|(n, v)| format!("- v{} {}", n + 1, limpio(&v.titulo())))
            .collect();
        s.directo.vueltas = ultimas;
        return Ok(Hace::Sabe(format!(
            "What can be undone, the latest first. Nothing has been undone yet:\n{}",
            dice.join("\n")
        )));
    }
    let n: Option<usize> = cual.strip_prefix('v').unwrap_or(cual).parse().ok();
    let suya = n
        .and_then(|n| s.directo.vueltas.get(n.checked_sub(1)?))
        .cloned();
    let suya = suya.ok_or("There is no such one. Call deshacer without cual to see them.")?;
    if !vueltas.contains(&suya) {
        return Err(format!("{} was already undone.", limpio(&suya.titulo())));
    }
    ocupada(s)?;
    let titulo = suya.titulo();
    let sitios = sitios_de(s, &suya);
    s.biblioteca.ultimo = None;
    s.biblioteca.por_que = None;
    if !acciones::deshacer_esta(s, &suya) {
        return Err("The app has not been able to start undoing it.".to_owned());
    }
    if s.biblioteca.en_marcha.is_some() {
        let dice = tf!("Deshaciendo: {}", formato::minuscula(&titulo));
        apuntar(s, l, Que::Vuelve { titulo, sitios });
        return Ok(Hace::Luego(dice));
    }
    let (que, si_no) = (
        format!("undone, {}.", limpio(&titulo)),
        format!("{} is still as it was.", limpio(&titulo)),
    );
    let consta = move |s: &State| sin_archivos(s, &suya);
    Ok(super::cuando_se_vea(s, &l.id, Box::new(consta), que, si_no))
}

/// Dónde tiene que volver a haber algo, y dónde deja de haberlo, según el diario.
fn sitios_de(s: &State, vuelta: &Vuelta) -> Vec<(PathBuf, bool)> {
    let suyos = vuelta.apuntes();
    if suyos.is_empty() {
        return Vec::new();
    }
    let motores = s.entorno.motores();
    let hechos = motores.store().cambios_apuntados(Estado::Hecho);
    hechos
        .unwrap_or_default()
        .into_iter()
        .filter(|a| suyos.contains(&a.id))
        .flat_map(|a| a.pasos)
        .filter_map(|p| match p.como {
            Como::Movido | Como::PorSuMotor { .. } | Como::Papelera { .. } => Some((p.de, true)),
            Como::Copia => Some((p.a, false)),
            _ => None,
        })
        .collect()
}

/// Lo que no son archivos vuelve en el momento, y se mira en la Biblioteca. De lo que no se ve en ella no se sabe.
fn sin_archivos(s: &State, vuelta: &Vuelta) -> Option<bool> {
    match vuelta {
        Vuelta::Favoritos { ids, puestos } => {
            let mut suyas = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
            Some(suyas.all(|f| f.e.favorito != *puestos))
        }
        Vuelta::Coleccion { id, antes, .. } => {
            let ahora = s.biblioteca.colecciones.iter().find(|c| c.id == *id);
            Some(ahora == antes.as_ref())
        }
        Vuelta::Recientes(antes) => {
            Some(antes.iter().all(|r| s.preferencias.recientes.contains(r)))
        }
        _ => s.biblioteca.ultimo,
    }
}

/// Mira si ha acabado lo que se estaba haciendo con archivos, y lo cuenta con lo que se ve en el disco. Dice si había algo.
pub(super) fn mirar(s: &mut State) -> bool {
    if s.directo.obras.is_empty() || s.biblioteca.en_marcha.is_some() {
        return false;
    }
    for obra in std::mem::take(&mut s.directo.obras) {
        let recibo = match obra.que {
            Que::Lleva {
                carpeta,
                cuales,
                estaban,
            } => llevadas(s, &carpeta, &cuales, estaban),
            Que::Vuelve { titulo, sitios } => vueltas(s, &titulo, &sitios),
        };
        super::queda(s, &obra.llamada, &recibo);
    }
    true
}

/// Por qué no ha podido la app, si lo ha dicho.
fn por_que(s: &State) -> String {
    let dicho = s.biblioteca.por_que.as_deref();
    dicho.map_or(String::new(), |d| format!("The reason: {d}. "))
}

fn llevadas(s: &State, carpeta: &Path, cuales: &[Llevada], estaban: usize) -> Recibo {
    let en = formato::ruta_visible(carpeta);
    // Con el sitio ocupado, la que ha llegado tiene otro nombre: vale lo que ha dicho la app, que las lleva todas o ninguna.
    let ha_llegado = |c: &&Llevada| {
        if c.ocupado {
            s.biblioteca.ultimo == Some(true)
        } else {
            hay(&c.a)
        }
    };
    let (si, no): (Vec<&Llevada>, Vec<&Llevada>) = cuales.iter().partition(ha_llegado);
    let suyos = |de: &[&Llevada]| {
        let suyos: Vec<&Path> = de.iter().map(|c| c.de.as_path()).collect();
        nombres(suyos.into_iter())
    };
    if !no.is_empty() {
        let llegadas = match si.len() {
            0 => String::new(),
            n => format!(" {n} did arrive in {en}: {}.", suyos(&si)),
        };
        let dice = format!(
            "{}These have not moved: {}.{llegadas}",
            por_que(s),
            suyos(&no)
        );
        return Recibo::mirado(Some(false), "", dice);
    }
    let mut dice = format!("{} now in {en}: {}.", si.len(), suyos(&si));
    if estaban > 0 {
        dice.push_str(&format!(" {estaban} more were already there."));
    }
    let otro: Vec<&Llevada> = si.iter().copied().filter(|c| c.ocupado).collect();
    if !otro.is_empty() {
        dice.push_str(&format!(
            " There was already something with that name, so it has a number behind: {}.",
            suyos(&otro)
        ));
    }
    let copias: Vec<&Llevada> = si.iter().copied().filter(|c| hay(&c.de)).collect();
    if !copias.is_empty() {
        dice.push_str(&format!(
            " The original also stays where it was, because it is still being shared: {}.",
            suyos(&copias)
        ));
    }
    dice.push_str(" It can be undone.");
    Recibo::mirado(Some(true), dice, "")
}

fn vueltas(s: &State, titulo: &str, sitios: &[(PathBuf, bool)]) -> Recibo {
    let titulo = limpio(titulo);
    let mal: Vec<&Path> = sitios
        .iter()
        .filter(|(r, tiene)| hay(r) != *tiene)
        .map(|(r, _)| r.as_path())
        .collect();
    let visto = if sitios.is_empty() {
        s.biblioteca.ultimo
    } else {
        Some(mal.is_empty())
    };
    let vuelven: Vec<&Path> = sitios
        .iter()
        .filter(|(_, tiene)| *tiene)
        .map(|(r, _)| r.as_path())
        .collect();
    let cuales = match vuelven.len() {
        0 => String::new(),
        n => format!(
            " {n} back where they were: {}.",
            nombres(vuelven.into_iter())
        ),
    };
    let si_no = match mal.len() {
        0 => format!("{}{titulo} has not been undone.", por_que(s)),
        n => format!(
            "{}{titulo} has not been undone whole: {n} are not as they were, {}.",
            por_que(s),
            nombres(mal.into_iter())
        ),
    };
    Recibo::mirado(visto, format!("undone, {titulo}.{cuales}"), si_no)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    struct Aparte(PathBuf);

    impl Aparte {
        fn nuevo(para: &str) -> Self {
            let base = std::env::temp_dir().join(format!(
                "undaload-directo-mover-{para}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&base);
            for c in ["Cine", "Library/LaunchAgents", ".oculta", "Pictures"] {
                std::fs::create_dir_all(base.join(c)).unwrap();
            }
            Self(base.canonicalize().unwrap())
        }

        fn con(&self, nombre: &str) -> PathBuf {
            let ruta = self.0.join(nombre);
            std::fs::write(&ruta, nombre).unwrap();
            ruta
        }
    }

    impl Drop for Aparte {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn llevada(de: &Path, carpeta: &Path) -> Llevada {
        let a = carpeta.join(de.file_name().unwrap());
        Llevada {
            de: de.to_owned(),
            ocupado: hay(&a),
            a,
        }
    }

    #[test]
    fn esta_movido_lo_que_se_ve_alli() {
        let casa = Aparte::nuevo("movido");
        let cine = casa.0.join("Cine");
        let (una, otra) = (casa.con("Una.mkv"), casa.con("Otra.mkv"));
        let cuales = [llevada(&una, &cine), llevada(&otra, &cine)];
        let mut s = State::default();
        // La app dice que bien y en el disco no hay nada: no está hecho.
        s.biblioteca.ultimo = Some(true);
        assert!(!llevadas(&s, &cine, &cuales, 0).esta_hecho());

        std::fs::rename(&una, &cuales[0].a).unwrap();
        s.biblioteca.por_que = Some("el disco está lleno".to_owned());
        let Recibo::NoHecho(por) = llevadas(&s, &cine, &cuales, 0) else {
            panic!("falta una");
        };
        assert!(por.contains("el disco está lleno"), "{por}");
        assert!(
            por.contains("not moved: «Otra.mkv»") && por.contains("1 did arrive"),
            "{por}"
        );

        std::fs::rename(&otra, &cuales[1].a).unwrap();
        let hecho = llevadas(&s, &cine, &cuales, 1);
        assert!(hecho.esta_hecho());
        assert!(hecho.para_el_modelo().contains("1 more were already there"));
    }

    #[test]
    fn deshecho_es_que_vuelva_a_estar_donde_estaba() {
        let casa = Aparte::nuevo("deshecho");
        let una = casa.0.join("Una.mkv");
        let copia = casa.con("Copia.mkv");
        let sitios = [(una.clone(), true), (copia.clone(), false)];
        let mut s = State::default();
        s.biblioteca.ultimo = Some(true);
        assert!(!vueltas(&s, "Mover Una", &sitios).esta_hecho());
        casa.con("Una.mkv");
        std::fs::remove_file(&copia).unwrap();
        assert!(vueltas(&s, "Mover Una", &sitios).esta_hecho());
        // Sin nada que mirar vale lo que ha dicho la app, y si no ha dicho nada, no se sabe.
        s.biblioteca.ultimo = None;
        assert!(matches!(vueltas(&s, "Quitar", &[]), Recibo::NoSeSabe(_)));
    }

    #[test]
    fn la_carpeta_se_encuentra_por_como_la_llama() {
        let casa = Aparte::nuevo("nombres");
        let en = casa.0.as_path();
        assert_eq!(la_de_dentro(en, "cine"), Some(en.join("Cine")));
        assert_eq!(la_de_dentro(en, "imágenes"), Some(en.join("Pictures")));
        for no in ["oculta", ".oculta", "Una que no está", ".."] {
            assert_eq!(la_de_dentro(en, no), None, "{no}");
        }
    }

    #[test]
    fn en_lo_de_macos_no_se_mete_nada() {
        let casa = Aparte::nuevo("macos");
        let en = Some(casa.0.as_path());
        assert!(permitida(casa.0.join("Cine"), en).is_ok());
        assert!(permitida(PathBuf::from("/Volumes/Grande/Cine"), en).is_ok());
        for no in [
            "Library/LaunchAgents",
            "library",
            ".oculta",
            "Cine/Juego.app/Contents",
            "",
        ] {
            assert!(permitida(casa.0.join(no), en).is_err(), "{no}");
        }
        for no in ["/etc", "/Applications", "/Volumes", "/usr/local/bin"] {
            assert!(permitida(PathBuf::from(no), en).is_err(), "{no}");
        }
    }

    #[test]
    fn sin_nada_que_deshacer_lo_dice() {
        let mut s = State::default();
        let l = Llamada {
            id: "c1".to_owned(),
            nombre: "deshacer".to_owned(),
            argumentos: "{}".to_owned(),
        };
        let Some(Hace::Queda(Recibo::NoHecho(por))) = hacer(&mut s, &l) else {
            panic!("no hay nada");
        };
        assert!(por.contains("nothing left to undo"), "{por}");
        s.biblioteca.vueltas = vec![
            Vuelta::Recientes(vec!["una".to_owned()]),
            Vuelta::Recientes(vec!["otra".to_owned()]),
        ];
        let Some(Hace::Sabe(dice)) = hacer(&mut s, &l) else {
            panic!("hay dos");
        };
        assert!(dice.contains("- v1") && dice.contains("- v2"), "{dice}");
        assert_eq!(s.biblioteca.vueltas.len(), 2, "solo se han dicho");
        assert_eq!(
            s.directo.vueltas[0],
            Vuelta::Recientes(vec!["otra".to_owned()])
        );
    }

    #[test]
    fn lo_que_ya_no_esta_no_se_mueve() {
        let casa = Aparte::nuevo("faltan");
        let esta = casa.con("Una.mkv");
        assert_eq!(las_que_faltan(std::slice::from_ref(&esta)), None);
        let por = las_que_faltan(&[esta, casa.0.join("Ida.mkv")]).expect("falta una");
        assert!(
            por.contains("«Ida.mkv»") && !por.contains("Una.mkv"),
            "{por}"
        );
    }
}
