//! Ser la app que abre cada familia de archivos. Se ofrece una vez, la primera que se abre algo desde el Finder, y
//! se elige en su cuadro o en Ajustes. Nunca se cambia sin un sí, y se puede volver a la app que había.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use undaload_engines::formatos::finder::{self, Grupo};
use undaload_engines::guardado;

use super::mac::{App, Mac};
use super::{Cuadro, Noticia};
use crate::errores::{Aviso, Lleva, Sujeto};
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

/// Lo que se guarda. Es de este Mac: no viaja con la copia de los ajustes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Guardado {
    /// Ya se ha ofrecido.
    ofrecido: bool,
    /// Con qué se abría cada tipo antes de ser esta.
    antes: BTreeMap<String, App>,
}

/// Lo que se recuerda de todo esto.
#[derive(Debug, Default)]
pub struct PorDefecto {
    guardado: Guardado,
    /// Con qué se abre cada familia; nada mientras se pregunta.
    pub familias: Option<Vec<Familia>>,
    /// La que se está cambiando.
    pub en_marcha: Option<Grupo>,
    /// Se va a ofrecer en cuanto no haya nada más que mirar.
    por_ofrecer: bool,
}

/// Una familia, con quién la abre ahora.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Familia {
    pub grupo: Grupo,
    /// Ya la abre entera Undaload.
    pub nuestra: bool,
    /// Las demás apps que abren algo de ella, la que más primero.
    pub otras: Vec<App>,
    /// Cómo conoce macOS los suyos, con qué los abre.
    tipos: Vec<(String, Option<App>)>,
}

impl Familia {
    /// «IINA», «IINA y 2 más», o nada.
    #[must_use]
    pub fn quien(&self) -> String {
        match &self.otras[..] {
            [] if self.nuestra => t!("Undaload").to_owned(),
            [] => t!("Nadie").to_owned(),
            [una] => una.nombre.clone(),
            [una, resto @ ..] => tf!("{} y {} más", una.nombre, resto.len()),
        }
    }
}

/// Un cambio que ha acabado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cambio {
    grupo: Grupo,
    /// Lo que se abría con otra app y ahora se abre con esta.
    antes: BTreeMap<String, App>,
    /// Los que han vuelto a la suya.
    vueltos: Vec<String>,
    /// Los que macOS no ha cambiado.
    no: usize,
    familias: Vec<Familia>,
}

fn ruta(s: &State) -> Option<PathBuf> {
    s.entorno.junto_a_ajustes("abrir-con.json")
}

pub(super) fn leer(s: &mut State) {
    let guardado = ruta(s).and_then(|r| guardado::leer(&r, |b| serde_json::from_slice(b).ok()));
    s.llegar.por_defecto.guardado = guardado.unwrap_or_default();
}

fn guardar(s: &State) {
    if let Some(ruta) = ruta(s) {
        escribir(&ruta, &s.llegar.por_defecto.guardado);
    }
}

fn escribir(ruta: &Path, guardado: &Guardado) {
    let fin = serde_json::to_vec_pretty(guardado)
        .map_err(Into::into)
        .and_then(|datos| guardado::guardar(ruta, &datos));
    if let Err(e) = fin {
        undaload_sistema::diario::anotar("abrir con", e);
    }
}

/// Con qué se abre cada familia. Pregunta a macOS por cada tipo: fuera del hilo de la interfaz.
fn mirar(mac: &Mac) -> Vec<Familia> {
    let esta = mac.esta().map(|a| a.id);
    Grupo::TODOS
        .into_iter()
        .filter(|g| g.se_ofrece())
        .map(|grupo| {
            let mut tipos: Vec<(String, Option<App>)> = Vec::new();
            for tipo in finder::extensiones(grupo).filter_map(|e| mac.tipo(e)) {
                if !tipos.iter().any(|(t, _)| *t == tipo) {
                    let app = mac.quien_abre(&tipo);
                    tipos.push((tipo, app));
                }
            }
            let mut otras: Vec<(App, usize)> = Vec::new();
            for app in tipos.iter().filter_map(|(_, a)| a.as_ref()) {
                if Some(&app.id) == esta.as_ref() {
                    continue;
                }
                match otras.iter_mut().find(|(o, _)| o.id == app.id) {
                    Some((_, n)) => *n += 1,
                    None => otras.push((app.clone(), 1)),
                }
            }
            otras.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            let es_nuestro = |(_, a): &(String, Option<App>)| {
                a.as_ref().is_some_and(|a| Some(&a.id) == esta.as_ref())
            };
            Familia {
                grupo,
                nuestra: !tipos.is_empty() && tipos.iter().all(es_nuestro),
                otras: otras.into_iter().map(|(a, _)| a).collect(),
                tipos,
            }
        })
        .collect()
}

/// Abre el cuadro en el que se elige.
pub fn abrir(s: &mut State) {
    s.llegar.por_defecto.familias = None;
    s.abrir(Dialogo::Llegar(Cuadro::PorDefecto));
    let (mac, buzon) = (s.entorno.mac.clone(), s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        buzon.enviar(Evento::Llegar(Noticia::QuienAbre(mirar(&mac))));
    });
}

/// ¿Hay a dónde volver en esa familia?
#[must_use]
pub fn habia(s: &State, familia: &Familia) -> Option<App> {
    let antes = &s.llegar.por_defecto.guardado.antes;
    let mut cuentas: Vec<(&App, usize)> = Vec::new();
    for app in familia.tipos.iter().filter_map(|(t, _)| antes.get(t)) {
        match cuentas.iter_mut().find(|(a, _)| a.id == app.id) {
            Some((_, n)) => *n += 1,
            None => cuentas.push((app, 1)),
        }
    }
    cuentas
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(a, _)| a.clone())
}

/// La persona ha dicho que esa familia la abra Undaload.
pub fn poner(s: &mut State, grupo: Grupo) {
    cambiar(s, grupo, |familia, esta, _| {
        familia
            .tipos
            .iter()
            .filter(|(_, a)| a.as_ref().is_none_or(|a| a.id != esta.id))
            .map(|(t, _)| (t.clone(), esta.clone()))
            .collect()
    });
}

/// La persona quiere las de antes. Lo que ya abra otra, elegida después, no se toca.
pub fn volver(s: &mut State, grupo: Grupo) {
    cambiar(s, grupo, |familia, esta, antes| {
        familia
            .tipos
            .iter()
            .filter(|(_, a)| a.as_ref().is_some_and(|a| a.id == esta.id))
            .filter_map(|(t, _)| Some((t.clone(), antes.get(t)?.clone())))
            .filter(|(_, a)| a.ruta.exists())
            .collect()
    });
}

type Pedidos = Vec<(String, App)>;

fn cambiar(
    s: &mut State,
    grupo: Grupo,
    cuales: impl FnOnce(&Familia, &App, &BTreeMap<String, App>) -> Pedidos + Send + 'static,
) {
    if s.llegar.por_defecto.en_marcha.is_some() {
        return;
    }
    let (mac, buzon) = (s.entorno.mac.clone(), s.entorno.buzon());
    let (mut guardado, ruta) = (s.llegar.por_defecto.guardado.clone(), ruta(s));
    s.llegar.por_defecto.en_marcha = Some(grupo);
    s.entorno.runtime.spawn_blocking(move || {
        let mut cambio = Cambio {
            grupo,
            antes: BTreeMap::new(),
            vueltos: Vec::new(),
            no: 0,
            familias: Vec::new(),
        };
        // Se vuelve a mirar: puede haberlo cambiado la persona en el Finder con el cuadro abierto.
        let ahora = mirar(&mac);
        let suya = ahora.iter().find(|f| f.grupo == grupo);
        if let (Some(suya), Some(esta)) = (suya, mac.esta()) {
            let pedidos = cuales(suya, &esta, &guardado.antes);
            let era = |tipo: &str| {
                let suyo = suya.tipos.iter().find(|(t, _)| t == tipo);
                suyo.and_then(|(_, a)| a.clone())
                    .filter(|a| a.id != esta.id)
            };
            // Antes de cambiar nada: si la app se cierra a la mitad, se sabe a dónde volver.
            guardado.antes.extend(
                pedidos
                    .iter()
                    .filter_map(|(t, _)| Some((t.clone(), era(t)?))),
            );
            if let Some(ruta) = &ruta {
                escribir(ruta, &guardado);
            }
            for (tipo, app) in pedidos {
                let (envia, recibe) = std::sync::mpsc::channel();
                mac.que_lo_abra(
                    &tipo,
                    &app,
                    Box::new(move |fin| {
                        // Si ya no se espera, no hay a quién contárselo.
                        let _ = envia.send(fin);
                    }),
                );
                // macOS puede preguntar a la persona: se le da tiempo.
                match recibe.recv_timeout(std::time::Duration::from_secs(120)) {
                    Ok(Ok(())) if app.id == esta.id => {
                        if let Some(era) = era(&tipo) {
                            cambio.antes.insert(tipo, era);
                        }
                    }
                    Ok(Ok(())) => cambio.vueltos.push(tipo),
                    Ok(Err(e)) => {
                        undaload_sistema::diario::anotar("abrir con", format!("{tipo}: {e}"));
                        cambio.no += 1;
                    }
                    Err(e) => {
                        undaload_sistema::diario::anotar("abrir con", format!("{tipo}: {e}"));
                        cambio.no += 1;
                    }
                }
            }
            cambio.familias = mirar(&mac);
        } else {
            cambio.no = 1;
            cambio.familias = ahora;
        }
        buzon.enviar(Evento::Llegar(Noticia::Cambiado(cambio)));
    });
}

pub(super) fn recibir(s: &mut State, cambio: Cambio) {
    let suyo = &mut s.llegar.por_defecto;
    suyo.en_marcha = None;
    for (tipo, app) in cambio.antes {
        suyo.guardado.antes.insert(tipo, app);
    }
    for tipo in &cambio.vueltos {
        suyo.guardado.antes.remove(tipo);
    }
    let nuestra = cambio
        .familias
        .iter()
        .any(|f| f.grupo == cambio.grupo && f.nuestra);
    suyo.familias = Some(cambio.familias);
    guardar(s);
    let nombre = cambio.grupo.nombre();
    if cambio.no > 0 {
        s.avisar(Tono::Mal(Sujeto::llamado(nombre)), t!("macOS no ha dejado cambiarlo todo. Puedes hacerlo en el Finder: ⌘I sobre un archivo, «Abrir con» y «Cambiar todo»"));
    } else if nuestra {
        s.avisar_de(Tono::Bien, t!("Ahora se abren con Undaload"), nombre);
    } else if !cambio.vueltos.is_empty() {
        s.avisar_de(
            Tono::Bien,
            t!("Se abren otra vez con la app de antes"),
            nombre,
        );
    }
}

/// Se ha abierto algo desde el Finder: es el momento de ofrecerlo, si no se ha hecho ya.
pub(super) fn ofrecer(s: &mut State, grupo: Grupo) {
    let suyo = &mut s.llegar.por_defecto;
    suyo.por_ofrecer |= grupo.se_ofrece() && !suyo.guardado.ofrecido;
}

/// Lo ofrece cuando no hay nada delante. Dice si ha salido.
pub(super) fn latir(s: &mut State) -> bool {
    let ocupado = s.aviso.is_some()
        || s.dialogo.is_some()
        || s.viendo.is_some()
        || s.por_abrir.is_some()
        || !s.visor.listo()
        || s.visor.abierto.is_some();
    if !s.llegar.por_defecto.por_ofrecer || ocupado {
        return false;
    }
    let suyo = &mut s.llegar.por_defecto;
    suyo.por_ofrecer = false;
    // Consta en cuanto se ofrece: si no se contesta, es que no.
    suyo.guardado.ofrecido = true;
    guardar(s);
    s.poner_aviso(Aviso {
        texto: t!("¿Abrir siempre estos archivos con Undaload?").to_owned(),
        detalle: t!("Eliges cuáles y puedes volver atrás").to_owned(),
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(Lleva::AbrirCon),
    });
    true
}

/// Unas familias inventadas, para las escenas.
pub(crate) fn de_muestra(s: &mut State) {
    let app = |id: &str, nombre: &str| App {
        id: id.to_owned(),
        nombre: nombre.to_owned(),
        ruta: PathBuf::from("/Applications").join(format!("{nombre}.app")),
    };
    let nuestra = app("es.undaload.app", t!("Undaload"));
    let (iina, vista) = (
        app("com.colliderli.iina", "IINA"),
        app("com.apple.Preview", t!("Vista Previa")),
    );
    let familias = Grupo::TODOS
        .into_iter()
        .filter(|g| g.se_ofrece())
        .map(|grupo| {
            let (es, otras) = match grupo {
                Grupo::Video => (true, vec![]),
                Grupo::Musica => (
                    false,
                    vec![app("com.apple.Music", t!("Música")), iina.clone()],
                ),
                Grupo::Imagenes | Grupo::Pdf => (false, vec![vista.clone()]),
                Grupo::Libros => (false, vec![app("com.apple.iBooksX", t!("Libros"))]),
                Grupo::Oficina => (
                    false,
                    vec![
                        app("com.apple.iWork.Pages", t!("Pages")),
                        vista.clone(),
                        iina.clone(),
                    ],
                ),
                Grupo::Comprimidos => (
                    false,
                    vec![app("com.apple.archiveutility", t!("Utilidad de Archivos"))],
                ),
                Grupo::Torrents | Grupo::Texto => (true, vec![]),
            };
            Familia {
                grupo,
                nuestra: es,
                tipos: vec![(
                    grupo.id().to_owned(),
                    Some(if es {
                        nuestra.clone()
                    } else {
                        otras[0].clone()
                    }),
                )],
                otras,
            }
        });
    s.llegar.por_defecto.familias = Some(familias.collect());
    s.llegar
        .por_defecto
        .guardado
        .antes
        .insert(Grupo::Video.id().to_owned(), iina);
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::super::mac::Ensayo;
    use super::*;

    fn app(id: &str) -> App {
        App {
            id: id.to_owned(),
            nombre: id.to_owned(),
            // Tiene que existir para poder volver a ella.
            ruta: std::env::temp_dir(),
        }
    }

    /// Un Mac en el que los vídeos los abre IINA, menos los MKV, que son de VLC, y los MOV, que no los abre nadie.
    fn ensayo() -> (State, Arc<Mutex<Ensayo>>) {
        let mut e = Ensayo {
            esta: Some(app("es.undaload.app")),
            ..Ensayo::default()
        };
        for (ext, tipo, suya) in [
            ("mp4", "t.mp4", Some("iina")),
            ("m4v", "t.mp4", Some("iina")),
            ("webm", "t.webm", Some("iina")),
            ("mkv", "t.mkv", Some("vlc")),
            ("mov", "t.mov", None),
            ("pdf", "t.pdf", Some("vista")),
        ] {
            e.tipos.insert(ext.to_owned(), tipo.to_owned());
            if let Some(suya) = suya {
                e.abre.insert(tipo.to_owned(), app(suya));
            }
        }
        let e = Arc::new(Mutex::new(e));
        let mut s = State::default();
        s.entorno.mac = Mac::DeEnsayo(e.clone());
        (s, e)
    }

    fn esperar(s: &mut State, ya: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(10);
        while !ya(s) {
            assert!(Instant::now() < limite, "no llega");
            crate::runtime::poll(s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn abre(e: &Mutex<Ensayo>, tipo: &str) -> Option<String> {
        e.lock().unwrap().abre.get(tipo).map(|a| a.id.clone())
    }

    #[test]
    fn mirar_no_cambia_nada_y_dice_quien_abre_cada_cosa() {
        let (mut s, e) = ensayo();
        let antes = e.lock().unwrap().abre.clone();
        abrir(&mut s);
        esperar(&mut s, |s| s.llegar.por_defecto.familias.is_some());
        let familias = s.llegar.por_defecto.familias.clone().unwrap();
        let video = familias.iter().find(|f| f.grupo == Grupo::Video).unwrap();
        assert_eq!(video.quien(), "iina y 1 más");
        assert!(!video.nuestra);
        assert!(familias.iter().all(|f| f.grupo.se_ofrece()));
        assert_eq!(e.lock().unwrap().abre, antes);
    }

    #[test]
    fn se_cambia_solo_la_familia_elegida_y_se_vuelve_a_cada_una() {
        let (mut s, e) = ensayo();
        poner(&mut s, Grupo::Video);
        esperar(&mut s, |s| s.llegar.por_defecto.en_marcha.is_none());
        for tipo in ["t.mp4", "t.webm", "t.mkv", "t.mov"] {
            assert_eq!(abre(&e, tipo).as_deref(), Some("es.undaload.app"), "{tipo}");
        }
        assert_eq!(abre(&e, "t.pdf").as_deref(), Some("vista"));
        // Entre tanto, la persona pone los WebM en otra: esa es la suya.
        e.lock()
            .unwrap()
            .abre
            .insert("t.webm".into(), app("firefox"));
        volver(&mut s, Grupo::Video);
        esperar(&mut s, |s| s.llegar.por_defecto.en_marcha.is_none());
        assert_eq!(abre(&e, "t.mp4").as_deref(), Some("iina"));
        assert_eq!(abre(&e, "t.mkv").as_deref(), Some("vlc"));
        assert_eq!(abre(&e, "t.webm").as_deref(), Some("firefox"));
    }

    #[test]
    fn si_macos_se_niega_se_dice_y_no_se_da_por_hecho() {
        let (mut s, e) = ensayo();
        e.lock().unwrap().se_niega = true;
        poner(&mut s, Grupo::Pdf);
        esperar(&mut s, |s| s.llegar.por_defecto.en_marcha.is_none());
        assert_eq!(abre(&e, "t.pdf").as_deref(), Some("vista"));
        assert!(s.llegar.por_defecto.guardado.antes.is_empty());
        assert!(s.aviso.as_ref().is_some_and(|a| a.tono.malo()));
    }

    #[test]
    fn se_ofrece_una_sola_vez_y_sin_nada_delante() {
        let (mut s, e) = ensayo();
        let antes = e.lock().unwrap().abre.clone();
        ofrecer(&mut s, Grupo::Texto);
        assert!(!latir(&mut s), "del texto no se ofrece");
        ofrecer(&mut s, Grupo::Video);
        s.dialogo = Some(Dialogo::Ayuda);
        assert!(!latir(&mut s));
        s.dialogo = None;
        assert!(latir(&mut s));
        assert_eq!(
            s.aviso.as_ref().and_then(|a| a.lleva),
            Some(Lleva::AbrirCon)
        );
        s.aviso = None;
        ofrecer(&mut s, Grupo::Pdf);
        assert!(!latir(&mut s), "ya se ofreció");
        assert_eq!(e.lock().unwrap().abre, antes, "ofrecerlo no cambia nada");
    }
}
