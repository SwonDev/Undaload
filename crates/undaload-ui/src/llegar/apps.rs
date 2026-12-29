//! Quitar cualquier app de este Mac con lo suyo, y lo que dejaron las que ya no están. Siempre se enseña cada cosa
//! antes, se elige una a una y va a la Papelera por su diario.
//!
//! Dónde se mira lo dice [`super::mac::Mac::sitios`]: en las pruebas, carpetas inventadas.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::TextEdit;
use undaload_engines::apps::{self, App, Huerfano, Vista};
use undaload_engines::desinstalar::{Impedimento, Quitado};

use super::{Cuadro, Noticia};
use crate::biblioteca::acciones::apuntar_tirados;
use crate::errores::Sujeto;
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

/// En qué punto está quitar una.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Paso {
    /// Buscando lo suyo.
    #[default]
    Mirando,
    /// Falta que la persona diga que sí.
    Lista(Box<Vista>),
    Quitando,
    Hecha(Quitado),
    Impedida(Impedimento),
}

#[derive(Debug, Default)]
pub struct Apps {
    /// Las que se pueden quitar; nada mientras se miran.
    pub lista: Option<Vec<App>>,
    pub filtro: TextEdit,
    /// Lo que ocupa cada una, según se va sabiendo.
    pub ocupan: HashMap<PathBuf, u64>,
    /// Se sigue midiendo mientras no se cierre la lista.
    midiendo: Arc<AtomicBool>,
    /// Se ha pedido ver dónde está cada cosa.
    pub con_rutas: bool,
    /// La que se está quitando.
    pub cual: Option<App>,
    pub paso: Paso,
    /// Lo que dejaron las que ya no están.
    pub huerfanos: Option<Vec<Huerfano>>,
    /// Se están llevando a la Papelera.
    pub quitando_restos: bool,
    /// Lo que se va a llevar, de una app o de los restos.
    pub elegidos: BTreeSet<PathBuf>,
}

/// Abre la lista de las que se pueden quitar.
pub fn abrir(s: &mut State) {
    s.llegar.apps.lista = None;
    s.llegar.apps.filtro = TextEdit::new("");
    s.abrir(Dialogo::Llegar(Cuadro::Apps));
    let (mac, buzon) = (s.entorno.mac.clone(), s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        let hay = mac
            .sitios()
            .map(|x| apps::instaladas(&x))
            .unwrap_or_default();
        buzon.enviar(Evento::Llegar(Noticia::Instaladas(hay)));
    });
}

pub(super) fn recibir_lista(s: &mut State, hay: Vec<App>) {
    let rutas: Vec<PathBuf> = hay.iter().map(|a| a.ruta.clone()).collect();
    s.llegar.apps.lista = Some(hay);
    super::iconos::pedir(s, rutas.clone());
    if s.entorno.mac.sitios().is_none() {
        return;
    }
    s.llegar.apps.midiendo.store(false, Ordering::Release);
    let sigue = Arc::new(AtomicBool::new(true));
    s.llegar.apps.midiendo = Arc::clone(&sigue);
    let buzon = s.entorno.buzon();
    s.entorno.runtime.spawn_blocking(move || {
        for unas in rutas.chunks(6) {
            if !sigue.load(Ordering::Acquire) {
                return;
            }
            let hay = unas.iter().map(|r| (r.clone(), apps::ocupa(r))).collect();
            buzon.enviar(Evento::Llegar(Noticia::Ocupan(hay)));
        }
    });
}

pub(super) fn recibir_lo_que_ocupan(s: &mut State, hay: Vec<(PathBuf, u64)>) {
    s.llegar.apps.ocupan.extend(hay);
    // Medir una app es recorrerla entera: sin nadie que lo mire, se deja.
    let se_ve = matches!(s.dialogo, Some(Dialogo::Llegar(Cuadro::Apps)));
    if !se_ve {
        s.llegar.apps.midiendo.store(false, Ordering::Release);
    }
}

/// Mira qué hay que quitar con una, y lo enseña.
pub fn preguntar(s: &mut State, app: App) {
    s.llegar.apps.cual = Some(app.clone());
    s.llegar.apps.paso = Paso::Mirando;
    s.llegar.apps.elegidos.clear();
    s.llegar.apps.con_rutas = false;
    super::iconos::pedir(s, [app.ruta.clone()]);
    s.abrir(Dialogo::Llegar(Cuadro::QuitarApp));
    let (mac, buzon) = (s.entorno.mac.clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let paso = match mac.sitios() {
            Some(sitios) => apps::mirar(&app, &sitios, &mac.quien_mas()).await,
            None => Err(Impedimento::NoEsta),
        };
        let paso = paso.map_or_else(Paso::Impedida, |v| Paso::Lista(Box::new(v)));
        buzon.enviar(Evento::Llegar(Noticia::DeApp(app.ruta, paso)));
    });
}

/// Se ha soltado una app en la ventana, o se ha elegido en el Finder.
pub fn preguntar_por(s: &mut State, ruta: &std::path::Path) {
    match apps::la_de(ruta) {
        Ok(app) => preguntar(s, app),
        Err(no) => {
            let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
            s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), no);
        }
    }
}

/// Elige o deja algo de lo que se ve.
pub fn alternar(s: &mut State, ruta: PathBuf) {
    if !s.llegar.apps.elegidos.remove(&ruta) {
        s.llegar.apps.elegidos.insert(ruta);
    }
}

/// La persona ha dicho que sí.
pub fn quitar_ya(s: &mut State) {
    let Paso::Lista(vista) = &s.llegar.apps.paso else {
        return;
    };
    let vista = vista.clone();
    let elegidos: Vec<PathBuf> = s.llegar.apps.elegidos.iter().cloned().collect();
    s.llegar.apps.paso = Paso::Quitando;
    let (mac, motores, buzon) = (
        s.entorno.mac.clone(),
        s.entorno.motores(),
        s.entorno.buzon(),
    );
    // Cerrar la app a la mitad dejaría el programa quitado y lo suyo sin mover.
    let a_medias = s.entorno.a_medias();
    s.entorno.lanzar(async move {
        let _a_medias = a_medias;
        let fin = match mac.sitios() {
            Some(sitios) => apps::quitar(&vista, &sitios, &mac.quien_mas(), &elegidos).await,
            None => Err(Impedimento::NoEsta),
        };
        let paso = match fin {
            Ok(mut fin) => {
                let titulo = tf!("Quitar «{}»", vista.app.nombre);
                apuntar_tirados(&motores, &buzon, &titulo, std::mem::take(&mut fin.tirados));
                // Si además la puso la app, ya no consta.
                if let Err(e) = motores.store().olvidar_instalada(&vista.app.ruta) {
                    undaload_sistema::diario::anotar("desinstalar", e);
                }
                Paso::Hecha(fin)
            }
            Err(e) => Paso::Impedida(e),
        };
        buzon.enviar(Evento::Llegar(Noticia::DeApp(vista.app.ruta.clone(), paso)));
    });
}

pub(super) fn recibir(s: &mut State, ruta: PathBuf, paso: Paso) {
    let a = &mut s.llegar.apps;
    if a.cual.as_ref().is_none_or(|c| c.ruta != ruta) {
        return;
    }
    if let Paso::Lista(v) = &paso {
        // Todo lo que es suyo seguro va elegido: a eso se viene. Se puede dejar cualquiera.
        a.elegidos = v.restos.iter().map(|r| r.ruta.clone()).collect();
    }
    let hecha = matches!(paso, Paso::Hecha(_));
    a.paso = paso;
    if hecha {
        s.instaladas.retain(|i| i.ruta != ruta);
        let nombre = s.llegar.apps.cual.as_ref().map(|c| c.nombre.clone());
        if !matches!(s.dialogo, Some(Dialogo::Llegar(Cuadro::QuitarApp))) {
            s.avisar_de(
                Tono::Bien,
                t!("En la Papelera"),
                &nombre.unwrap_or_default(),
            );
        }
    }
}

/// Busca lo que dejaron las que ya no están, y lo enseña. No va nada elegido.
pub fn restos(s: &mut State) {
    s.llegar.apps.huerfanos = None;
    s.llegar.apps.elegidos.clear();
    s.abrir(Dialogo::Llegar(Cuadro::Restos));
    mirar_restos(s);
}

fn mirar_restos(s: &State) {
    let (mac, buzon) = (s.entorno.mac.clone(), s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        let hay = mac
            .sitios()
            .map(|x| apps::huerfanos(&x, |id| mac.se_conoce(id)));
        buzon.enviar(Evento::Llegar(Noticia::Restos(hay.unwrap_or_default())));
    });
}

/// Elige o deja todo lo que dejó una.
pub fn alternar_huerfano(s: &mut State, id: &str) {
    let a = &mut s.llegar.apps;
    let suyos = a.huerfanos.iter().flatten().find(|h| h.id == id);
    let Some(rutas) = suyos.map(|h| h.restos.iter().map(|r| r.ruta.clone()).collect::<Vec<_>>())
    else {
        return;
    };
    if rutas.iter().all(|r| a.elegidos.contains(r)) {
        a.elegidos.retain(|r| !rutas.contains(r));
    } else {
        a.elegidos.extend(rutas);
    }
}

pub fn quitar_restos(s: &mut State) {
    if s.llegar.apps.quitando_restos || s.llegar.apps.elegidos.is_empty() {
        return;
    }
    s.llegar.apps.quitando_restos = true;
    let elegidos: Vec<PathBuf> = s.llegar.apps.elegidos.iter().cloned().collect();
    let (mac, motores, buzon) = (
        s.entorno.mac.clone(),
        s.entorno.motores(),
        s.entorno.buzon(),
    );
    let a_medias = s.entorno.a_medias();
    s.entorno.lanzar(async move {
        let _a_medias = a_medias;
        let fin = match mac.sitios() {
            Some(sitios) => {
                let suyo = mac.clone();
                apps::quitar_restos(&sitios, &elegidos, move |id| suyo.se_conoce(id)).await
            }
            None => Err(Impedimento::NoEsta),
        };
        let fin = match fin {
            Ok(mut fin) => {
                let tirados = std::mem::take(&mut fin.tirados);
                let cuantos = tirados.len();
                apuntar_tirados(
                    &motores,
                    &buzon,
                    t!("Quitar restos de apps que ya no están"),
                    tirados,
                );
                Ok((cuantos, fin.fallos.len()))
            }
            Err(Impedimento::Fallo(causa)) => Err(causa),
            Err(Impedimento::NoEsta | Impedimento::EsOtro | Impedimento::Abierto) => {
                Err(t!("ya no están donde estaban").to_owned())
            }
        };
        buzon.enviar(Evento::Llegar(Noticia::RestosQuitados(fin)));
    });
}

pub(super) fn recibir_restos(s: &mut State, hay: Vec<Huerfano>) {
    s.llegar.apps.huerfanos = Some(hay);
}

pub(super) fn recibir_quitados(s: &mut State, fin: Result<(usize, usize), String>) {
    s.llegar.apps.quitando_restos = false;
    s.llegar.apps.elegidos.clear();
    match fin {
        Ok((0, _)) => s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("macOS no ha dejado mover nada a la Papelera"),
        ),
        Ok((_, 0)) => s.avisar(Tono::Bien, t!("Los restos están en la Papelera")),
        Ok((_, no)) => s.avisar(
            Tono::Mal(Sujeto::LaApp),
            tf!("macOS no ha dejado mover {no}. Lo demás está en la Papelera"),
        ),
        Err(causa) => s.avisar(
            Tono::Mal(Sujeto::LaApp),
            tf!("No se han podido quitar: {causa}"),
        ),
    }
    mirar_restos(s);
}

/// Por qué no se puede y qué hacer.
pub fn explicar(e: &Impedimento) -> String {
    match e {
        Impedimento::NoEsta => t!("Ya no está ahí: no hay nada que quitar.").to_owned(),
        Impedimento::EsOtro => {
            t!("Ha cambiado desde que se miró. Ábrela otra vez desde la lista.").to_owned()
        }
        Impedimento::Abierto => t!("Está abierta. Ciérrala y vuelve a intentarlo.").to_owned(),
        Impedimento::Fallo(causa) => tf!(
            "macOS no ha dejado moverla: {causa}. Si la puso otra persona o la App Store, arrástrala tú a la \
             Papelera desde Aplicaciones: te pedirá la contraseña."
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::super::mac::{Ensayo, Mac};
    use super::*;

    /// Un Mac inventado, con una app suya y algo guardado.
    fn inventado(que: &str) -> (State, PathBuf) {
        let base =
            std::env::temp_dir().join(format!("undaload-ui-apps-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let app = base.join("Aplicaciones/Faena.app/Contents");
        for c in [
            &app,
            &base.join("casa/Library/Preferences"),
            &base.join("comun"),
        ] {
            std::fs::create_dir_all(c).expect("carpeta");
        }
        std::fs::write(
            app.join("Info.plist"),
            r#"<?xml version="1.0"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>org.faena.app</string></dict></plist>"#,
        )
        .expect("ficha");
        std::fs::write(
            base.join("casa/Library/Preferences/org.faena.app.plist"),
            "x",
        )
        .expect("ajustes");
        let base = base.canonicalize().expect("ruta");
        let e = Ensayo {
            sitios: Some(apps::Sitios {
                aplicaciones: vec![base.join("Aplicaciones")],
                casa: base.join("casa"),
                comun: base.join("comun"),
            }),
            ..Ensayo::default()
        };
        let mut s = State::default();
        s.entorno.mac = Mac::DeEnsayo(Arc::new(Mutex::new(e)));
        (s, base)
    }

    fn esperar(s: &mut State, ya: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(20);
        while !ya(s) {
            assert!(
                Instant::now() < limite,
                "no llega: {:?}",
                s.llegar.apps.paso
            );
            crate::runtime::poll(s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn se_ensena_se_elige_y_se_puede_devolver() {
        let (mut s, base) = inventado("quitar");
        abrir(&mut s);
        esperar(&mut s, |s| s.llegar.apps.lista.is_some());
        let app = s.llegar.apps.lista.as_ref().expect("lista")[0].clone();
        preguntar(&mut s, app.clone());
        esperar(&mut s, |s| matches!(s.llegar.apps.paso, Paso::Lista(_)));
        let ajustes = base.join("casa/Library/Preferences/org.faena.app.plist");
        assert!(s.llegar.apps.elegidos.contains(&ajustes));
        assert!(app.ruta.exists(), "mirar no quita nada");
        // Deja los ajustes y quita la app.
        alternar(&mut s, ajustes.clone());
        quitar_ya(&mut s);
        esperar(&mut s, |s| matches!(s.llegar.apps.paso, Paso::Hecha(_)));
        assert!(!app.ruta.exists() && ajustes.exists());
        let apuntes = s
            .entorno
            .motores()
            .store()
            .cambios_apuntados(undaload_engines::biblioteca::diario::Estado::Hecho)
            .expect("diario");
        assert!(
            apuntes.iter().any(|a| a.titulo == "Quitar «Faena»"),
            "sin apuntarlo no se podría devolver: {apuntes:?}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sin_la_app_de_verdad_no_se_mira_este_mac() {
        let mut s = State::default();
        abrir(&mut s);
        esperar(&mut s, |s| s.llegar.apps.lista.is_some());
        assert_eq!(s.llegar.apps.lista, Some(Vec::new()));
    }
}
