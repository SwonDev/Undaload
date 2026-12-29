//! Quitar Undaload de este Mac: qué ha dejado y dónde. Solo lo suyo, por sitios escritos aquí, y todo a la
//! Papelera.
//!
//! Lo que la persona ha bajado no está en esta cuenta: se queda, y si pide llevárselo lo dice quien lo sabe,
//! archivo a archivo. Los modelos que ya tenía en su propia carpeta tampoco: Undaload los usa, no los puso.

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

/// Con qué conoce macOS a la app.
const APLICACION: &str = "es.undaload.app";
/// Con qué nombre guarda macOS algunas cosas de su programa.
const PROGRAMA: &str = "undaload";

/// Dónde está cada cosa. Las pruebas ponen una casa inventada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lugares {
    /// La carpeta personal.
    pub casa: PathBuf,
    /// La de datos de la app.
    pub datos: PathBuf,
    /// La app, si está en su paquete.
    pub app: Option<PathBuf>,
    /// Las carpetas en las que se baja: en ellas quedan, ocultos, los vídeos a medias.
    pub destinos: Vec<PathBuf>,
    /// Las fichas con las que los navegadores hablan con ella.
    pub fichas: Vec<PathBuf>,
}

/// Una cosa de las que se van, con palabras.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pieza {
    pub que: &'static str,
    /// Lo que ocupa en el disco.
    pub ocupa: u64,
}

/// Lo que hay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventario {
    pub piezas: Vec<Pieza>,
    /// Lo que se mueve, en orden. La app va al final: si algo falla antes, se puede volver a intentar.
    pub rutas: Vec<PathBuf>,
    /// Lo que macOS guarda aparte de sus piezas: se dice y no se toca.
    pub aparte: Vec<PathBuf>,
}

/// Qué es cada cosa de la carpeta de datos. Lo que no está aquí son listas y ajustes.
const EN_LOS_DATOS: [(&str, &[&str]); 9] = [
    ("Undine", &["asistente", "ojos", "apuntes", "manos"]),
    ("El orden por significado", &["significado"]),
    ("El antivirus", &["antivirus", "firmas", "7zz"]),
    (
        "El reproductor y las herramientas de vídeo",
        &[
            "reproductor",
            "yt-dlp",
            "deno",
            "deno.anterior",
            "ffmpeg",
            "ffmpeg.anterior",
            "gallery-dl",
            "piezas-nuevas",
        ],
    ),
    (
        "eD2k y lo que está a medio descargar",
        &["amule", "directas", "video"],
    ),
    ("Los juegos preparados", &["juegos", "Aplicaciones"]),
    ("Los archivos en cuarentena", &["Cuarentena"]),
    (
        "Los originales de la música que has cambiado",
        &["musica-originales"],
    ),
    ("La red Tor y las invitaciones", &["tor", "carpetas"]),
];
const LO_DEMAS: &str = "Tus listas, ajustes, historial y conversaciones";
const LA_APP: &str = "La app";
const DE_MACOS: &str = "Lo que macOS guarda de ella";

/// Lo que macOS guarda de una app en la biblioteca de la persona, con su nombre en lugar de `{}`.
const SITIOS: [&str; 6] = [
    "Library/Preferences/{}.plist",
    "Library/Caches/{}",
    "Library/HTTPStorages/{}",
    "Library/HTTPStorages/{}.binarycookies",
    "Library/WebKit/{}",
    "Library/Saved Application State/{}.savedState",
];
/// Las piezas que van dentro de la app y a las que macOS da su propia carpeta.
const PIEZAS: [&str; 3] = [
    "es.undaload.app.atajos",
    "es.undaload.app.panel",
    "es.undaload.app.safari",
];

/// Mira qué hay. No toca nada. Son miles de archivos: fuera del hilo de la interfaz.
#[must_use]
pub fn mirar(l: &Lugares) -> Inventario {
    let mut hay = Inventario::default();
    let mut suman = [0_u64; EN_LOS_DATOS.len()];
    let mut demas = 0;
    let dentro = std::fs::read_dir(&l.datos).into_iter().flatten().flatten();
    for entrada in dentro {
        let nombre = entrada.file_name();
        let cual = EN_LOS_DATOS
            .iter()
            .position(|(_, suyos)| suyos.iter().any(|s| nombre == **s));
        let ocupa = ocupa(&entrada.path());
        match cual {
            Some(i) => suman[i] += ocupa,
            None => demas += ocupa,
        }
    }
    let videos = videos_a_medias(&l.destinos);
    if let Some(i) = EN_LOS_DATOS.iter().position(|(_, s)| s.contains(&"video")) {
        suman[i] += videos.iter().map(|r| ocupa(r)).sum::<u64>();
    }
    if let Some(app) = &l.app {
        hay.piezas.push(Pieza {
            que: LA_APP,
            ocupa: ocupa(app),
        });
    }
    let con_algo = EN_LOS_DATOS
        .iter()
        .map(|(que, _)| *que)
        .zip(suman)
        .chain([(LO_DEMAS, demas)])
        .filter(|(_, ocupa)| *ocupa > 0)
        .map(|(que, ocupa)| Pieza { que, ocupa });
    hay.piezas.extend(con_algo);

    let nombres = [APLICACION];
    let suyo_de_macos: Vec<PathBuf> = nombres
        .iter()
        .flat_map(|app| SITIOS.map(|donde| l.casa.join(donde.replace("{}", app))))
        .chain([l.casa.join("Library/Caches").join(PROGRAMA)])
        .filter(|r| esta(r))
        .collect();
    let ocupa_macos: u64 = suyo_de_macos.iter().map(|r| ocupa(r)).sum();
    if ocupa_macos > 0 {
        hay.piezas.push(Pieza {
            que: DE_MACOS,
            ocupa: ocupa_macos,
        });
    }
    hay.rutas
        .extend(l.fichas.iter().filter(|r| esta(r)).cloned());
    hay.rutas.extend(suyo_de_macos);
    hay.rutas.extend(videos);
    hay.rutas.extend(
        [&l.datos]
            .into_iter()
            .chain(&l.app)
            .filter(|r| esta(r))
            .cloned(),
    );
    hay.aparte = PIEZAS
        .iter()
        .map(|p| l.casa.join("Library/Containers").join(p))
        .filter(|r| esta(r))
        .collect();
    hay
}

/// Las carpetas ocultas donde se preparan los vídeos, en cada destino y en las que tiene dentro. Solo las que se
/// llaman justo así.
fn videos_a_medias(destinos: &[PathBuf]) -> Vec<PathBuf> {
    let mut hay: Vec<PathBuf> = destinos
        .iter()
        .flat_map(|d| {
            let dentro = std::fs::read_dir(d).into_iter().flatten().flatten();
            let carpetas = dentro.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
            std::iter::once(d.clone()).chain(carpetas.map(|e| e.path()))
        })
        .flat_map(|d| [crate::video::CARPETA_TRABAJO].map(|nombre| d.join(nombre)))
        .filter(|r| r.symlink_metadata().is_ok_and(|m| m.is_dir()))
        .collect();
    hay.sort();
    hay.dedup();
    hay
}

/// Lo manda a la Papelera, cada cosa por su cuenta. Devuelve lo que macOS no ha dejado mover.
#[must_use]
pub fn llevar(rutas: &[PathBuf]) -> Vec<PathBuf> {
    rutas
        .iter()
        .filter(|r| esta(r))
        .filter(|r| match crate::salud::tirar(r) {
            Ok(()) => false,
            Err(motivo) => {
                undaload_sistema::diario::anotar("despedida", motivo);
                true
            }
        })
        .cloned()
        .collect()
}

/// De lo bajado, lo que se puede llevar: nunca una carpeta que tenga dentro algo de `intocable`, como la de
/// descargas, una de la Biblioteca o la personal, ni nada que esté dentro de `ajeno`, que es lo que la persona
/// comparte suyo.
#[must_use]
pub fn lo_bajado(
    rutas: impl IntoIterator<Item = PathBuf>,
    intocable: &[PathBuf],
    ajeno: &[PathBuf],
) -> Vec<PathBuf> {
    let mut suyas: Vec<PathBuf> = rutas
        .into_iter()
        .filter(|r| r.is_absolute() && esta(r))
        .filter(|r| !intocable.iter().chain(ajeno).any(|i| i.starts_with(r)))
        .filter(|r| !ajeno.iter().any(|a| r.starts_with(a)))
        .collect();
    suyas.sort();
    // Con la carpeta se va lo de dentro.
    suyas.dedup_by(|una, antes| una.starts_with(&*antes));
    suyas
}

fn esta(ruta: &Path) -> bool {
    ruta.symlink_metadata().is_ok()
}

/// Lo que ocupa de verdad en el disco, sin seguir enlaces: lo que baja a medias tiene huecos.
#[must_use]
pub fn ocupa(ruta: &Path) -> u64 {
    let mut suma = 0;
    let mut pendientes = vec![ruta.to_owned()];
    while let Some(ruta) = pendientes.pop() {
        let Ok(datos) = ruta.symlink_metadata() else {
            continue;
        };
        suma += datos.blocks() * 512;
        if datos.is_dir() {
            let dentro = std::fs::read_dir(&ruta).into_iter().flatten().flatten();
            pendientes.extend(dentro.map(|e| e.path()));
        }
    }
    suma
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una casa inventada, con lo que deja Undaload y con cosas de la persona al lado.
    struct Casa(PathBuf);

    impl Casa {
        fn nueva(nombre: &str) -> Self {
            let base = std::env::temp_dir().join(format!(
                "undaload-despedida-{nombre}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("casa");
            Self(base.canonicalize().expect("ruta"))
        }

        fn poner(&self, ruta: &str) -> PathBuf {
            let ruta = self.0.join(ruta);
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
            std::fs::write(&ruta, vec![7; 5_000]).expect("archivo");
            ruta
        }

        fn lugares(&self) -> Lugares {
            Lugares {
                casa: self.0.clone(),
                datos: self.0.join("Library/Application Support/Undaload"),
                app: Some(self.0.join("Applications/Undaload.app")),
                destinos: vec![self.0.join("Downloads/Undaload")],
                fichas: vec![self.0.join(
                    "Library/Application Support/Google/Chrome/NativeMessagingHosts/es.undaload.navegador.json",
                )],
            }
        }
    }

    impl Drop for Casa {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn se_va_todo_lo_suyo_y_nada_de_lo_de_al_lado() {
        let c = Casa::nueva("todo");
        let suyo = [
            "Applications/Undaload.app/Contents/MacOS/undaload",
            "Library/Application Support/Undaload/undaload.db",
            "Library/Application Support/Undaload/asistente/modelos/uno.gguf",
            "Library/Application Support/Undaload/firmas/main.cvd",
            "Library/Application Support/Undaload/Cuarentena/malo",
            "Library/Application Support/Google/Chrome/NativeMessagingHosts/es.undaload.navegador.json",
            "Library/Preferences/es.undaload.app.plist",
            "Library/Caches/es.undaload.app/a",
            "Library/Caches/undaload/b",
            "Downloads/Undaload/.undaload-video/ab/trozo",
            "Downloads/Undaload/Vídeos/.undaload-video/cd/trozo",
        ]
        .map(|r| c.poner(r));
        let ajeno = [
            "Downloads/Undaload/Películas/Metropolis.mkv",
            "Downloads/Undaload/Vídeos/entero.mp4",
            "Downloads/Undaload/.otra-oculta/x",
            "Library/Application Support/Undaload Pro/datos",
            "Library/Application Support/Google/Chrome/NativeMessagingHosts/otro.json",
            "Library/Preferences/es.undaload.app2.plist",
            "Library/Caches/otra/a",
            "AI/models/mio.gguf",
        ]
        .map(|r| c.poner(r));
        let aparte = c.poner("Library/Containers/es.undaload.app.safari/Data/x");

        let hay = mirar(&c.lugares());
        assert!(suyo.iter().all(|r| r.exists()), "mirar no toca nada");
        let que: Vec<&str> = hay.piezas.iter().map(|p| p.que).collect();
        assert_eq!(
            que,
            [
                LA_APP,
                "Undine",
                "El antivirus",
                "eD2k y lo que está a medio descargar",
                "Los archivos en cuarentena",
                LO_DEMAS,
                DE_MACOS
            ]
        );
        assert!(hay.piezas.iter().all(|p| p.ocupa >= 5_000), "{hay:?}");
        assert!(
            hay.rutas
                .last()
                .is_some_and(|r| r.ends_with("Undaload.app"))
        );
        assert_eq!(hay.aparte.len(), 1);

        assert_eq!(llevar(&hay.rutas), Vec::<PathBuf>::new());
        assert!(suyo.iter().all(|r| !r.exists()));
        assert!(ajeno.iter().all(|r| r.exists()));
        assert!(aparte.exists());
        // Una segunda vez ya no hay nada, y no falla.
        assert_eq!(mirar(&c.lugares()).rutas, Vec::<PathBuf>::new());
        assert!(llevar(&hay.rutas).is_empty());
    }

    #[test]
    fn de_lo_bajado_nunca_se_lleva_una_carpeta_de_la_persona() {
        let c = Casa::nueva("bajado");
        let suelta = c.poner("Movies/Metropolis.mkv");
        let dentro = c.poner("Movies/Serie/T1/a.mkv");
        let serie = c.0.join("Movies/Serie");
        let mia = c.poner("Movies/Boda/video.mov");
        let boda = c.0.join("Movies/Boda");
        let rutas = [
            suelta.clone(),
            dentro,
            serie.clone(),
            mia,
            // La carpeta elegida para bajar, la personal y el disco entero.
            c.0.join("Movies"),
            c.0.clone(),
            PathBuf::from("/"),
            c.0.join("Movies/no-esta"),
            PathBuf::from("relativa"),
        ];
        let intocable = [c.0.join("Movies"), c.0.clone()];
        assert_eq!(lo_bajado(rutas, &intocable, &[boda]), [suelta, serie]);
    }
}
