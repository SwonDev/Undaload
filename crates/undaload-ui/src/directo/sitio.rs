//! Qué ocupa el sitio, hablando. Con su nombre y su ruta: «3,1 GB en algo» no le dice nada a quien tiene el disco lleno.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use undaload_brain::agente::cerebro::Llamada;
use undaload_brain::agente::orden::{ConArchivos, Orden};
use undaload_brain::agente::{Manos, Tarea, vale_para_otro};
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::que_ocupa::{Clase, Contado, Cosa, Vuelve};

use super::{Hace, internet, mover};
use crate::formato;
use crate::llegar::mac::{Mac, Visto};
use crate::state::State;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pide {
    carpeta: String,
}

/// Lo que pide, si es de mirar una carpeta.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Option<Hace> {
    if l.nombre != "que_hay_en" {
        return None;
    }
    let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
    let dicha = p.carpeta.trim().trim_end_matches('/').to_owned();
    if dicha.is_empty() {
        return Some(Hace::falta(
            "say which folder, as they said it or with its path.",
        ));
    }
    if s.directo
        .va
        .as_ref()
        .and_then(|v| s.mensajes.get(v.pregunta))
        .is_some_and(|m| m.desde_movil)
    {
        return Some(Hace::no(
            "What is in their folders is not shown to the phone: it is looked at on the Mac.",
        ));
    }
    // Los nombres de lo que hay dentro los ha puesto cualquiera.
    crate::agente::suelta::ha_leido(s, t!("los nombres de una carpeta"));
    super::ha_leido(s);
    if super::es_de_fuera(s) {
        // Se le pregunta a ella con su tarjeta de siempre, y luego sigue en `para_otro`.
        let pregunta = s.directo.va.as_ref()?.pregunta;
        crate::agente::suelta::pedir(s, pregunta, l.clone(), None);
        return Some(Hace::Luego(String::new()));
    }
    let busca = MirarCarpeta::nueva(s, dicha);
    internet::luego(s, &l.id, async move {
        match busca.carpeta().await {
            Ok(carpeta) => busca.mirar(&carpeta).await,
            Err(no) => no,
        }
    });
    Some(Hace::Luego(t!("Miro qué hay dentro").to_owned()))
}

/// La carpeta que se ha dicho, y con qué se busca y se mira.
pub(crate) struct MirarCarpeta {
    dicha: String,
    /// De las que la app ya conoce, por su nombre. Las demás se buscan fuera del hilo de la ventana.
    conocida: Option<PathBuf>,
    mac: Mac,
}

impl MirarCarpeta {
    fn nueva(s: &State, dicha: String) -> Self {
        Self {
            conocida: mover::donde(s, &dicha).ok(),
            mac: s.entorno.mac.clone(),
            dicha,
        }
    }

    /// Lo mismo, de lo que ha pedido otro programa. Nada, si no es de mirar una carpeta.
    pub(crate) fn de_otro(s: &State, l: &Llamada) -> Option<Self> {
        let suya = l.nombre == "que_hay_en";
        let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
        suya.then(|| Self::nueva(s, p.carpeta.trim().trim_end_matches('/').to_owned()))
    }

    async fn carpeta(&self) -> Result<PathBuf, String> {
        let (dicha, conocida, casa) = (self.dicha.clone(), self.conocida.clone(), mover::casa());
        let busca = tokio::task::spawn_blocking(move || {
            conocida.map_or_else(|| encontrar(&dicha, casa.as_deref()), Ok)
        });
        busca.await.diciendo(
            "puerta",
            "NOT DONE: the app could not look for that folder. They can ask again.",
        )?
    }

    async fn mirar(&self, carpeta: &Path) -> String {
        match self.mac.que_ocupa(Some(carpeta.to_owned())).await {
            Some(Visto::Ocupa(c)) if c.vedados.is_empty() => {
                let dentro = lo_que_ocupa(&c);
                format!(
                    "In {}:\n{dentro}\nThis is only what takes up room. To see every file in it by its name, find the repeated ones or tidy it up: archivos, in the group carpetas. It needs no setting.",
                    visible(carpeta)
                )
            }
            Some(_) => format!(
                "macOS has not let Undaload into {}: what is there is not known. They can allow it in Ajustes del Sistema › Privacidad y seguridad › Archivos y carpetas.",
                visible(carpeta)
            ),
            None => "macOS has not said it: it could not be looked at.".to_owned(),
        }
    }

    /// La mira para otro programa, si ella dice que sí con la carpeta delante. Sin eso, ni siquiera sabe si existe.
    pub(crate) async fn para_otro(self, manos: &impl Manos, tarea: &Tarea) -> String {
        let Ok(carpeta) = self.carpeta().await else {
            return "NOT DONE: that folder cannot be looked at.".to_owned();
        };
        let mira = Orden::Archivos {
            carpeta: carpeta.to_string_lossy().into_owned(),
            que: ConArchivos::Ver(None),
        };
        match vale_para_otro(manos, tarea, &mira).await {
            Ok(()) => self.mirar(&carpeta).await,
            Err(no) => no,
        }
    }
}

/// La carpeta que dice ella, por su nombre o por el camino que da: «Descargas/Mis cosas». Nada, si no está.
pub(crate) fn la_que_dice(dicha: &str) -> Option<PathBuf> {
    encontrar(dicha, mover::casa().as_deref()).ok()
}

/// Esa carpeta, por su ruta o por su nombre: en su carpeta personal, o dentro de una de las que hay en ella.
fn encontrar(dicha: &str, casa: Option<&Path>) -> Result<PathBuf, String> {
    let no_esta = |donde: &str| {
        format!(
            "Looked for it and it is not there: {donde}. Tell them where you have looked, and ask them where it is."
        )
    };
    let casa = casa.ok_or("Their home folder is not known: it could not be looked at.")?;
    if dicha.starts_with(['/', '~']) {
        let ruta = dicha
            .strip_prefix("~/")
            .map_or_else(|| PathBuf::from(dicha), |d| casa.join(d));
        let ruta = ruta.canonicalize().ok().filter(|r| r.is_dir());
        let ruta = ruta.ok_or_else(|| no_esta(&formato::de_fuera(dicha)))?;
        let suya = [casa, Path::new("/Volumes"), Path::new("/Applications")]
            .iter()
            .any(|d| d.canonicalize().is_ok_and(|d| ruta.starts_with(d)));
        return if suya {
            Ok(ruta)
        } else {
            Err("That belongs to macOS: it is not theirs to clean, and nothing in it should be removed.".to_owned())
        };
    }
    let mut partes = dicha.split('/').map(str::trim);
    let primera = partes.next().unwrap_or_default();
    let de_casa: Vec<PathBuf> = std::fs::read_dir(casa)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|r| r.is_dir() && !r.is_symlink() && !r.ends_with("Library"))
        .collect();
    let suya = mover::la_de_dentro(casa, primera)
        .or_else(|| de_casa.iter().find_map(|c| mover::la_de_dentro(c, primera)));
    let mut ruta = suya.ok_or_else(|| {
        no_esta("their home folder and, one level down, every folder in it: Downloads, Desktop, Documents and the rest")
    })?;
    for parte in partes {
        ruta = mover::la_de_dentro(&ruta, parte)
            .ok_or_else(|| no_esta(&format!("inside {}", visible(&ruta))))?;
    }
    Ok(ruta)
}

/// Entera, que con ella se le puede pedir otra cosa; lo que hay en ella lo ha puesto cualquiera.
fn visible(ruta: &Path) -> String {
    let suya = formato::ruta_visible(ruta);
    format!("«{}»", formato::de_fuera(&suya).replace(['«', '»'], "'"))
}

/// Para el modelo, por el orden en que conviene proponerlo.
pub(crate) fn lo_que_ocupa(c: &Contado) -> String {
    const SITIOS: usize = 10;
    let mut dice = Vec::new();
    if !c.sitios.is_empty() {
        let sitios = c.sitios.iter().take(SITIOS);
        let sitios: Vec<String> = sitios
            .map(|(r, b)| format!("{} {}", visible(r), formato::tamano(*b)))
            .collect();
        dice.push(format!(
            "How much is in each place, only to give them an idea. These folders are never removed whole, whoever asks: {}.",
            sitios.join("; ")
        ));
    }
    let grupos = [
        (
            Vuelve::SeRehace,
            "Can go without losing anything: programs make it again by themselves",
        ),
        (
            Vuelve::SeVuelveABajar,
            "Can go, and be downloaded again if they ever need it",
        ),
        (
            Vuelve::EsUnico,
            "Theirs, and as far as is known there is no other copy. Only if they say so, one by one, and telling them that it is the only one",
        ),
        (
            Vuelve::DeUnPrograma,
            "It belongs to a program, and is only removed from it. Do not propose it, only say what it is",
        ),
    ];
    for (vuelve, que) in grupos {
        let suyas: Vec<String> = c
            .cosas
            .iter()
            .filter(|x| x.vuelve == vuelve)
            .map(una)
            .collect();
        if !suyas.is_empty() {
            dice.push(format!("{que}:\n{}", suyas.join("\n")));
        }
    }
    if c.cosas.is_empty() {
        dice.push("Nothing in there takes up more than 5 MB.".to_owned());
    }
    if c.a_medias {
        dice.push("There was no time to measure everything: say so.".to_owned());
    }
    if !c.vedados.is_empty() {
        let suyos: Vec<String> = c.vedados.iter().map(|r| visible(r)).collect();
        dice.push(format!(
            "macOS has not let Undaload into {}: what they take up is not known. Say so.",
            suyos.join(", ")
        ));
    }
    dice.push(
        "Tell them the names, where each one is and how much would be freed. What goes to the Trash frees nothing until it is emptied."
            .to_owned(),
    );
    dice.join("\n")
}

fn una(c: &Cosa) -> String {
    let es = match c.clase {
        Clase::Carpeta => format!("folder with {} files", c.archivos),
        Clase::Video => "video".to_owned(),
        Clase::Musica => "music".to_owned(),
        Clase::Imagen => "picture".to_owned(),
        Clase::Documento => "document".to_owned(),
        Clase::Instalador => "installer".to_owned(),
        Clase::Comprimido => "compressed file".to_owned(),
        Clase::App => "app".to_owned(),
        Clase::Paquete => {
            "library or project of an app: it looks like one file and has everything inside"
                .to_owned()
        }
        Clase::CopiaDeMovil => "backup of an iPhone or iPad".to_owned(),
        Clase::DePaso => "what a program keeps to go faster".to_owned(),
        Clase::Otra => "file".to_owned(),
    };
    let usado = match c.dias {
        None => String::new(),
        Some(0) => ", used today".to_owned(),
        Some(1) => ", last used yesterday".to_owned(),
        Some(d) if d < 60 => format!(", last used {d} days ago"),
        Some(d) if d < 730 => format!(", last used {} months ago", d / 30),
        Some(d) => format!(", last used {} years ago", d / 365),
    };
    let igual = c.como.as_ref().map(|r| {
        format!(
            ", takes up exactly the same as {}: it may be the same one, and that has not been checked",
            visible(r)
        )
    });
    format!(
        "- {}, {}, {es}{usado}{}",
        visible(&c.ruta),
        formato::tamano(c.bytes),
        igual.unwrap_or_default()
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_dice_que_es_y_no_un_codigo() {
        let cosa = |ruta: &str, vuelve, clase| Cosa {
            ruta: PathBuf::from(ruta),
            bytes: 3_100_000_000,
            archivos: 4,
            clase,
            vuelve,
            dias: Some(400),
            como: None,
        };
        let dice = lo_que_ocupa(&Contado {
            cosas: vec![
                cosa(
                    "/yo/Downloads/Programa.dmg",
                    Vuelve::SeVuelveABajar,
                    Clase::Instalador,
                ),
                cosa("/yo/Desktop/tesis", Vuelve::EsUnico, Clase::Carpeta),
            ],
            sitios: vec![(PathBuf::from("/yo/Downloads"), 5_000_000_000)],
            ..Contado::default()
        });
        for lleva in [
            "«/yo/Downloads/Programa.dmg», 3,1 GB, installer, last used 13 months ago",
            "«/yo/Desktop/tesis», 3,1 GB, folder with 4 files",
            "never removed whole",
            "there is no other copy",
        ] {
            assert!(dice.contains(lleva), "{lleva}: {dice}");
        }
        assert!(!dice.contains('#'), "{dice}");
        assert!(dice.find("Programa.dmg") < dice.find("tesis"));
    }

    #[test]
    fn una_carpeta_se_busca_antes_de_decir_que_no_esta() {
        let casa = std::env::temp_dir().join(format!("undaload-que-hay-{}", std::process::id()));
        let vieja = casa.join("Downloads/instaladores viejos");
        std::fs::create_dir_all(&vieja).expect("se hace");
        for dicha in [
            "instaladores viejos",
            "Descargas/instaladores viejos",
            "~/Downloads/instaladores viejos",
        ] {
            let suya = encontrar(dicha, Some(&casa)).expect(dicha);
            assert!(suya.ends_with("Downloads/instaladores viejos"), "{suya:?}");
        }
        let no = encontrar("fotos del verano", Some(&casa)).expect_err("no está");
        assert!(no.contains("one level down"), "{no}");
        assert!(encontrar("/System/Library", Some(&casa)).is_err());
        std::fs::remove_dir_all(&casa).expect("se quita");
    }
}
