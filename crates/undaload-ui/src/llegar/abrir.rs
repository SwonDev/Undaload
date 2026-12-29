//! Lo que se abre con doble clic en el Finder, o con «Abrir con»: va a su visor o a su reproductor. Ni se guarda en la
//! Biblioteca ni se mueve de donde está.
//!
//! Pasa por lo mismo que lo que se suelta en la ventana. Si es algo que bajó la app, manda su análisis; y lo que
//! ejecuta código, una carpeta o algo que no se conoce no se abre: se pregunta.

use std::path::{Path, PathBuf};

use rune::Tx;
use undaload_engines::formatos::finder;

use crate::biblioteca;
use crate::descarga::{self, Acceso};
use crate::errores::Sujeto;
use crate::reproduccion::{self, natural};
use crate::runtime;
use crate::state::{State, Tono};
use crate::visor::{self, Con, Cosa, Especie};

/// Lo que espera a que se lea la Biblioteca: antes no se sabe si es algo que bajó la app.
#[derive(Debug, Default)]
pub struct PorAbrir(Vec<PathBuf>);

/// «Abrir…»: pregunta qué, y se abre como si llegara del Finder.
pub(crate) fn elegir(tx: &mut Tx) {
    let opciones = rune::FileDialogOptions {
        confirm_label: Some(t!("Abrir").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_files(
        opciones,
        |s: &mut State, respuesta, tx: &mut Tx| match respuesta {
            Ok(Some(rutas)) => del_finder(s, &rutas, tx),
            Ok(None) => {}
            Err(e) => runtime::sin_selector(s, &e, t!("archivos")),
        },
    );
}

/// Han llegado del Finder.
pub fn del_finder(s: &mut State, rutas: &[PathBuf], tx: &mut Tx) {
    let resto = runtime::atender_archivos(s, rutas);
    if resto.is_empty() {
        return;
    }
    if s.escribiendo() {
        // El cuadro que se está rellenando no se quita: después se pregunta qué se hace con ellos.
        biblioteca::acciones::preguntar_por(s, &resto);
        return;
    }
    s.llegar.abrir.0.extend(resto);
    tx.request_poll();
}

/// Abre lo que esperaba, si ya se puede. Dice si ha hecho algo.
pub(super) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    let sabe = s.biblioteca.cargada || s.biblioteca.obrero.is_none();
    if s.llegar.abrir.0.is_empty() || !sabe {
        return false;
    }
    let mut rutas = std::mem::take(&mut s.llegar.abrir.0);
    rutas.sort_by_cached_key(|r| natural(&crate::formato::llano(&r.to_string_lossy())));
    rutas.dedup();
    varios(s, &rutas, tx);
    true
}

/// ¿Se abre aquí, sin preguntar?
fn se_abre_aqui(s: &State, ruta: &Path) -> Option<Con> {
    let conocida = ruta
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| finder::grupo(e).is_some())
        // Una película en varios trozos, o un disco que se ve.
        || matches!(Especie::de(ruta), Especie::Comprimido | Especie::Video);
    let con = visor::como_se_abre(s, Cosa::Suya(ruta)).con;
    (conocida && matches!(con, Con::Reproductor(_) | Con::Visor)).then_some(con)
}

fn varios(s: &mut State, rutas: &[PathBuf], tx: &mut Tx) {
    let Some(primera) = rutas.first() else {
        return;
    };
    let con = se_abre_aqui(s, primera);
    if con.is_none() || rutas.iter().any(|r| se_abre_aqui(s, r) != con) {
        // Un programa, una carpeta o cosas que no se ven juntas: lo dice la persona.
        biblioteca::acciones::preguntar_por(s, rutas);
        return;
    }
    s.dialogo = None;
    if !una(s, primera, tx) {
        return;
    }
    let mas: Vec<_> = rutas[1..]
        .iter()
        .filter(|r| Especie::de(r) == Especie::Video && se_puede(s, r).is_ok())
        .map(|r| reproduccion::detras::de_archivo(s, None, r))
        .collect();
    if matches!(con, Some(Con::Reproductor(_))) && !mas.is_empty() {
        reproduccion::detras::poner_detras(s, mas);
    }
    if let Some(de) = primera
        .extension()
        .and_then(|e| e.to_str())
        .and_then(finder::grupo)
    {
        super::por_defecto::ofrecer(s, de);
    }
}

/// De quién es un archivo, si la app lo conoce.
enum De {
    Descarga(Box<crate::state::Fila>),
    Nadie,
}

/// Por qué no se puede abrir algo que bajó la app, o de qué descarga es.
fn se_puede(s: &State, ruta: &Path) -> Result<De, &'static str> {
    textos! { const MALO: &str = t!("El análisis encontró malware: no se abre"); }
    // Lo que se señala con un enlace es lo que hay al final de él.
    let real = ruta.canonicalize().unwrap_or_else(|_| ruta.to_owned());
    let ficha = s
        .biblioteca
        .fichas
        .iter()
        .find(|f| f.e.ruta == ruta || f.e.ruta == real);
    let fila = s.filas().into_iter().find(|f| {
        descarga::lo_suyo(s, f)
            .iter()
            .any(|r| ruta.starts_with(r) || real.starts_with(r))
    });
    if let Some(f) = fila {
        return if reproduccion::con_malware(s, &f.id) {
            Err(*MALO)
        } else {
            Ok(De::Descarga(Box::new(f)))
        };
    }
    let Some(ficha) = ficha else {
        return Ok(De::Nadie);
    };
    if biblioteca::es_malo(s, None, &ficha.e) {
        return Err(*MALO);
    }
    match biblioteca::acceso(s, None, &ficha.e) {
        Acceso::Libre => Ok(De::Nadie),
        _ => Err(t!("Falta analizarlo: hazlo desde su menú en la Biblioteca")),
    }
}

/// Abre un archivo que llega de fuera. Dice si se ha podido pedir.
pub(crate) fn una(s: &mut State, ruta: &Path, tx: &mut Tx) -> bool {
    match se_puede(s, ruta) {
        Ok(De::Descarga(f)) if f.terminada() => visor::abrir(s, Cosa::DeDescarga(&f, ruta), tx),
        // A medias se ve como en Descargas, que sabe por dónde va.
        Ok(De::Descarga(f)) => visor::abrir(s, Cosa::Descarga(&f), tx),
        Ok(De::Nadie) => visor::abrir(s, Cosa::Suya(ruta), tx),
        Err(no) => {
            let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
            s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), no);
            return false;
        }
    }
    true
}

/// Un archivo de cualquier sitio del Mac, elegido en la paleta: aquí si se ve aquí; si no, con su app.
pub(crate) fn elegido(s: &mut State, ruta: &Path, tx: &mut Tx) {
    // Un torrent o una lista de descarga se añade, como con doble clic.
    if runtime::atender_archivos(s, &[ruta.to_owned()]).is_empty() {
        return;
    }
    if se_abre_aqui(s, ruta).is_some() {
        una(s, ruta, tx);
    } else {
        // Lo que ejecuta algo se enseña en el Finder.
        crate::entregar::entregar_archivo(s, ruta, crate::descarga::Que::Abrir, tx);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::biblioteca::{CON_MALWARE, Ficha, Lectura};
    use crate::state::Dialogo;

    fn llega(s: &mut State, rutas: &[&str]) {
        let rutas: Vec<PathBuf> = rutas.iter().map(PathBuf::from).collect();
        let mut tx = Tx::default();
        del_finder(s, &rutas, &mut tx);
        latir(s, &mut tx);
    }

    fn se_pregunta(s: &State) -> bool {
        matches!(
            &s.dialogo,
            Some(Dialogo::Biblioteca(
                biblioteca::acciones::Cuadro::Soltado { .. }
            ))
        )
    }

    #[test]
    fn cada_cosa_va_a_lo_suyo_sin_preguntar() {
        for (ruta, con) in [
            ("/x/Nosferatu.mkv", true),
            ("/x/Quijote.epub", false),
            ("/x/Fotos.zip", false),
            ("/x/playa.heic", false),
        ] {
            let mut s = State::default();
            llega(&mut s, &[ruta]);
            assert!(s.dialogo.is_none(), "{ruta}: se ha preguntado");
            assert_eq!(s.por_abrir.is_some(), con, "{ruta}: al reproductor");
            assert_eq!(!s.visor.listo(), !con, "{ruta}: a su visor");
            assert!(s.biblioteca.fichas.is_empty(), "no entra en la Biblioteca");
        }
    }

    #[test]
    fn lo_que_ejecuta_algo_o_no_se_conoce_se_pregunta() {
        for ruta in [
            "/x/Virus.command",
            "/x/Algo.app",
            "/x/raro.zzz",
            "/x/instalar.dmg",
        ] {
            let mut s = State::default();
            llega(&mut s, &[ruta]);
            assert!(se_pregunta(&s), "{ruta}");
            assert!(s.por_abrir.is_none() && s.visor.listo(), "{ruta}");
        }
    }

    #[test]
    fn varios_videos_van_seguidos_y_lo_revuelto_se_pregunta() {
        let mut s = State::default();
        llega(&mut s, &["/x/Silo 10.mkv", "/x/Silo 2.mkv"]);
        let pedida = s.por_abrir.as_ref().and_then(|p| p.ruta.clone());
        assert_eq!(pedida.as_deref(), Some(Path::new("/x/Silo 2.mkv")));
        assert_eq!(s.cine.detras.cola().len(), 1);
        let mut s = State::default();
        llega(&mut s, &["/x/Silo 2.mkv", "/x/Quijote.epub"]);
        assert!(se_pregunta(&s));
    }

    /// Lo que abre su propio cuadro no se lleva por delante lo que venía con ello.
    #[test]
    fn soltado_con_otras_cosas_se_atiende_todo_de_uno_en_uno() {
        let trayendo = |s: &State| matches!(s.dialogo, Some(Dialogo::Traer(_)));
        let mut s = State::default();
        let juntos = [
            "/x/Nosferatu.mkv",
            "/x/a.opml",
            "/x/Quijote.epub",
            "/x/b.opml",
        ];
        llega(&mut s, &juntos);
        for quedan in [2, 1] {
            assert!(trayendo(&s));
            assert_eq!(s.soltados_detras.len(), quedan);
            assert!(!s.sacar_el_que_espera(), "el de delante no se quita");
            s.dialogo = None;
            assert!(s.sacar_el_que_espera());
        }
        let Some(Dialogo::Biblioteca(biblioteca::acciones::Cuadro::Soltado { rutas, .. })) =
            &s.dialogo
        else {
            panic!("se pregunta por lo demás")
        };
        assert_eq!(rutas[..], [juntos[0], juntos[2]].map(PathBuf::from));
        s.dialogo = None;
        assert!(!s.sacar_el_que_espera(), "y ya está todo");

        // Con algo escrito, espera también si viene solo.
        s.abrir(Dialogo::Anadir {
            texto: rune::TextEdit::new("magnet:?xt="),
            carpeta: None,
        });
        llega(&mut s, &["/x/a.opml"]);
        assert!(matches!(s.dialogo, Some(Dialogo::Anadir { .. })));
        s.dialogo = None;
        assert!(s.sacar_el_que_espera() && trayendo(&s));
    }

    /// Si es algo que bajó la app y tiene malware, el doble clic no se salta el análisis.
    #[test]
    fn lo_malo_no_se_abre_ni_con_doble_clic() {
        let mut s = State::default();
        let ruta = Path::new("/x/Metropolis.mkv");
        let e = undaload_engines::store::Elemento {
            ruta: ruta.to_owned(),
            bajado: true,
            acceso: CON_MALWARE,
            id: 1,
            ..Default::default()
        };
        let l = Lectura::de(ruta, false, &[]);
        s.biblioteca.fichas = Arc::new(vec![Arc::new(Ficha::nueva(e, l))]);
        llega(&mut s, &["/x/Metropolis.mkv"]);
        assert!(s.por_abrir.is_none());
        assert!(
            s.aviso
                .as_ref()
                .is_some_and(|a| a.texto.contains("malware"))
        );
    }

    /// Ni si lo que se abre es un enlace que lleva a ello.
    #[test]
    fn lo_malo_no_se_abre_ni_por_un_enlace() {
        let sitio = std::env::temp_dir().join(format!("undaload-abrir-{}", std::process::id()));
        std::fs::create_dir_all(&sitio).expect("carpeta");
        let sitio = sitio.canonicalize().expect("está");
        let (ruta, enlace) = (sitio.join("Metropolis.mkv"), sitio.join("otro.mkv"));
        std::fs::write(&ruta, "x").expect("archivo");
        std::os::unix::fs::symlink(&ruta, &enlace).expect("enlace");
        let mut s = State::default();
        let e = undaload_engines::store::Elemento {
            ruta: ruta.clone(),
            bajado: true,
            acceso: CON_MALWARE,
            id: 1,
            ..Default::default()
        };
        let l = Lectura::de(&ruta, false, &[]);
        s.biblioteca.fichas = Arc::new(vec![Arc::new(Ficha::nueva(e, l))]);
        let puede = se_puede(&s, &enlace).is_ok();
        std::fs::remove_dir_all(&sitio).expect("quitar");
        assert!(!puede);
    }

    #[test]
    fn con_algo_escrito_espera_a_que_se_cierre_el_cuadro() {
        let mut s = State::default();
        s.abrir(Dialogo::Anadir {
            texto: rune::TextEdit::new("magnet:?xt="),
            carpeta: None,
        });
        llega(&mut s, &["/x/Nosferatu.mkv"]);
        assert!(matches!(s.dialogo, Some(Dialogo::Anadir { .. })));
        assert!(s.por_abrir.is_none());
        s.dialogo = None;
        s.sacar_el_que_espera();
        assert!(se_pregunta(&s));
    }
}
