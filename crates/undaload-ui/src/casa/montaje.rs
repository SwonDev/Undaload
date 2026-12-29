//! Encender la casa: sus claves en el Llavero, lo que se recuerda y a dónde va lo que llega.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use rune::credentials::Credentials;
use tokio::sync::watch;
use undaload_casa::identidad::DURA_PAGINA;
use undaload_casa::pagina::{self, Pagina, QbittorrentConfig, Vista};
use undaload_casa::teles::{self, Teles};
use undaload_casa::vecindad::{self, Llegado, Vecindad};
use undaload_casa::{Fallo, Identidad};
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::manager::EngineManager;
use undaload_engines::store::Descarga;
use undaload_engines::store::carpetas::DE_CASA;
use undaload_engines::{EngineKind, EstadoDescarga};

use super::{Recuerdo, Suceso};
use crate::runtime::{Buzon, Evento, LLAVERO};
use crate::state::State;

pub(crate) const ARCHIVO: &str = "casa.json";
const CLAVE_APARATOS: &str = "casa-aparatos";
const CLAVE_PAGINA: &str = "casa-pagina";
const CLAVE_API_QB: &str = "casa-qbittorrent";

/// Lo que queda en marcha cuando se enciende.
pub struct Montada {
    pub vecindad: Vecindad,
    pub pagina: Pagina,
    pub vista: Arc<super::movil::Puente>,
    pub teles: Teles,
    pub api_usuario: String,
    pub api_clave: String,
}

pub(crate) fn leer(ruta: &Path) -> Recuerdo {
    undaload_engines::guardado::leer(ruta, |b| serde_json::from_slice(b).ok()).unwrap_or_default()
}

pub(crate) fn escribir(ruta: &Path, recuerdo: &Recuerdo) -> undaload_engines::Result<()> {
    undaload_engines::guardado::guardar(ruta, &serde_json::to_vec_pretty(recuerdo)?)
}

/// «Mac Studio», «MacBook Pro»: lo que es, sin el nombre de su dueño, que se lo diría a toda la red.
pub(crate) fn que_mac_es() -> String {
    static CUAL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CUAL.get_or_init(|| {
        let sale = std::process::Command::new("/usr/sbin/system_profiler")
            .args(["SPHardwareDataType", "-json"])
            .output();
        let dicho: Option<serde_json::Value> = sale
            .ok()
            .and_then(|s| serde_json::from_slice(&s.stdout).ok());
        dicho
            .and_then(|d| {
                let suyo = &d["SPHardwareDataType"][0]["machine_name"];
                Some(undaload_casa::limpio(suyo.as_str()?, 40))
            })
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| t!("Mac").to_owned())
    })
    .clone()
}

/// La que hay en el Llavero o una nueva, que se guarda. Si no se puede guardar no se sigue: mañana sería otro
/// aparato para todos los que se fían de él.
fn identidad(
    llavero: &Credentials,
    cual: &str,
    nueva: impl FnOnce() -> Result<Identidad, Fallo>,
) -> Result<Identidad, String> {
    textos! { const NO_LEE: &str = t!("El Llavero no deja leer la clave de este Mac para los aparatos de casa"); }
    let guardada = llavero
        .read_account(LLAVERO, cual)
        .diciendo("casa", *NO_LEE)?;
    let guardada = guardada
        .as_ref()
        .and_then(|g| Identidad::leer(std::str::from_utf8(&g.secret).ok()?));
    // El de la página se cambia un mes antes de que caduque.
    let vale = |i: &Identidad| cual != CLAVE_PAGINA || i.dias() < DURA_PAGINA - 30;
    if let Some(guardada) = guardada.filter(vale) {
        return Ok(guardada);
    }
    let nueva = nueva().map_err(|e| crate::formato::mayuscula(&e.to_string()))?;
    llavero
        .write_account(LLAVERO, cual, nueva.para_guardar().as_bytes())
        .diciendo(
            "casa",
            t!("No se ha podido guardar en el Llavero la clave para los aparatos de casa"),
        )?;
    Ok(nueva)
}

fn credenciales_qb(llavero: &Credentials) -> Result<(String, String), String> {
    let guardadas = llavero.read_account(LLAVERO, CLAVE_API_QB).diciendo(
        "casa",
        t!("El Llavero no deja leer la clave de acceso de qBittorrent"),
    )?;
    if let Some((usuario, clave)) = guardadas
        .as_ref()
        .and_then(|g| std::str::from_utf8(&g.secret).ok())
        .and_then(|s| s.split_once('\n'))
        .filter(|(u, p)| !u.is_empty() && !p.is_empty())
    {
        return Ok((usuario.to_owned(), clave.to_owned()));
    }
    let usuario = format!("undaload-{}", pagina::secreto_aleatorio());
    let clave = pagina::secreto_aleatorio();
    let guardadas = format!("{usuario}\n{clave}");
    llavero
        .write_account(LLAVERO, CLAVE_API_QB, guardadas.as_bytes())
        .diciendo(
            "casa",
            t!("No se ha podido guardar en el Llavero la clave de qBittorrent"),
        )?;
    Ok((usuario, clave))
}

pub(crate) fn cambiar_clave_qb(llavero: &Credentials) -> Result<String, String> {
    let (usuario, _) = credenciales_qb(llavero)?;
    let clave = pagina::secreto_aleatorio();
    let guardadas = format!("{usuario}\n{clave}");
    llavero
        .write_account(LLAVERO, CLAVE_API_QB, guardadas.as_bytes())
        .diciendo(
            "casa",
            t!("No se ha podido guardar en el Llavero la nueva clave de qBittorrent"),
        )?;
    Ok(clave)
}

/// Lo prepara todo fuera del hilo de la interfaz: el Llavero puede preguntar algo. Falso si no hay dónde.
pub(super) fn montar(s: &State) -> bool {
    if s.entorno.junto_a_ajustes(ARCHIVO).is_none() {
        return false;
    }
    let (llavero, buzon) = (s.entorno.llavero(), s.entorno.buzon());
    let (motores, pulso) = (s.entorno.motores(), s.entorno.pulso());
    let recuerdo = s.casa.recuerdo.clone();
    let colores = Mutex::new(super::movil::colores(s));
    s.entorno.lanzar(async move {
        let nombre = recuerdo.nombre.clone();
        let claves = tokio::task::spawn_blocking(move || {
            let aparatos = identidad(&llavero, CLAVE_APARATOS, Identidad::nueva)?;
            // A nombre de ninguna dirección: cambian, y con otro certificado el navegador volvería a avisar.
            let web = identidad(&llavero, CLAVE_PAGINA, || Identidad::de_la_pagina(&[]))?;
            let (api_usuario, api_clave) = credenciales_qb(&llavero)?;
            let nombre = if nombre.is_empty() {
                que_mac_es()
            } else {
                nombre
            };
            Ok::<_, String>((aparatos, web, nombre, api_usuario, api_clave))
        });
        let (aparatos, web, alias, api_usuario, api_clave) = match claves.await {
            Ok(Ok(claves)) => claves,
            Ok(Err(motivo)) => return buzon.enviar(Evento::DeCasa(Suceso::NoEnciende(motivo))),
            Err(e) => return undaload_sistema::diario::anotar("casa", e),
        };
        let (suyos, de_moviles, cuentan) = (buzon.clone(), buzon.clone(), buzon.clone());
        let donde = motores.clone();
        let (huella, nombre) = (aparatos.huella(), alias.clone());
        let (vecindad, llegan) = Vecindad::nueva(vecindad::Opciones {
            identidad: aparatos,
            alias,
            llegada: Box::new(move || {
                donde
                    .carpeta_general()
                    .unwrap_or_else(|| std::env::temp_dir().join("Undaload"))
            }),
            conocidos: recuerdo.conocidos,
            guardar: Box::new(move |c| suyos.enviar(Evento::DeCasa(Suceso::Conocidos(c)))),
            puerto: None,
            suyo: Some(vecindad::LoSuyo {
                base: motores.store().clone(),
                ha_cambiado: Box::new(move || cuentan.enviar(Evento::DeCasa(Suceso::HanContado))),
            }),
        });
        let vista = Arc::new(super::movil::Puente {
            vista: watch::Sender::new(Vista::default()),
            buzon: buzon.clone(),
            tiras: Arc::default(),
            colores,
        });
        let pagina = Pagina::nueva(pagina::Opciones {
            mando: vista.clone(),
            vecindad: vecindad.clone(),
            moviles: recuerdo.moviles,
            guardar: Box::new(move |m| de_moviles.enviar(Evento::DeCasa(Suceso::Moviles(m)))),
            identidad: web,
            puerto: recuerdo.puerto,
            nombre: undaload_sistema::en_la_red::nombre,
            qbittorrent: Some(QbittorrentConfig {
                usuario: api_usuario.clone(),
                clave: api_clave.clone(),
                base: motores.store().clone(),
            }),
        });
        let teles = Teles::nueva(teles::Opciones {
            mando: vista.clone(),
            nombre,
            huella,
        });
        let (mut gente, mut fotos) = (vecindad.mirar(), pagina.mirar());
        let mut iguales = vecindad.mirar_iguales();
        let mut de_teles = teles.mirar();
        buzon.enviar(Evento::DeCasa(Suceso::Montada(Box::new(Montada {
            vecindad,
            pagina,
            vista,
            teles,
            api_usuario,
            api_clave,
        }))));
        let recoge = recoger(llegan, &motores, &buzon, &pulso);
        let mira_gente = async {
            while gente.changed().await.is_ok() {
                let foto = gente.borrow_and_update().clone();
                buzon.enviar(Evento::DeCasa(Suceso::Gente(Box::new(foto))));
            }
        };
        let mira_web = async {
            while fotos.changed().await.is_ok() {
                let foto = fotos.borrow_and_update().clone();
                buzon.enviar(Evento::DeCasa(Suceso::Web(Box::new(foto))));
            }
        };
        let mira_iguales = async {
            while iguales.changed().await.is_ok() {
                let foto = iguales.borrow_and_update().clone();
                buzon.enviar(Evento::DeCasa(Suceso::Iguales(Box::new(foto))));
            }
        };
        let mira_teles = async {
            while de_teles.changed().await.is_ok() {
                let foto = de_teles.borrow_and_update().clone();
                buzon.enviar(Evento::DeCasa(Suceso::Teles(foto)));
            }
        };
        tokio::join!(recoge, mira_gente, mira_web, mira_iguales, mira_teles);
    });
    true
}

/// Apunta lo que llega entre lo descargado: desde ahí se analiza y sale en la Biblioteca, como lo demás.
async fn recoger(
    mut llegan: tokio::sync::mpsc::UnboundedReceiver<Llegado>,
    motores: &EngineManager,
    buzon: &Buzon,
    pulso: &tokio::sync::Notify,
) {
    while let Some(l) = llegan.recv().await {
        let alta = motores.store().alta(&Descarga {
            infohash: format!("{DE_CASA}{}", l.sesion),
            nombre: l.nombre.clone(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(l.bytes),
            ruta: Some(l.ruta.to_string_lossy().into_owned()),
        });
        let suceso = match alta {
            Ok(()) => Suceso::Llegado(l),
            Err(e) => Suceso::NoEnciende(tf!(
                "«{}» ha llegado a tu carpeta, pero no se ha podido añadir a la lista ni analizar: {}",
                l.nombre,
                undaload_engines::fallos::en_frase(e)
            )),
        };
        buzon.enviar(Evento::DeCasa(suceso));
        pulso.notify_one();
    }
}

impl super::movil::Puente {
    pub(super) fn pintar_de(&self, colores: String) {
        *self.colores.lock().unwrap_or_else(PoisonError::into_inner) = colores;
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cambiar_clave_guarda_otra_y_conserva_el_usuario() {
        let llavero = Credentials::memory();
        let (usuario, antes) = credenciales_qb(&llavero).expect("credenciales de prueba");

        let nueva = cambiar_clave_qb(&llavero).expect("clave nueva");
        let (usuario_despues, despues) = credenciales_qb(&llavero).expect("credenciales guardadas");

        assert_eq!(usuario_despues, usuario);
        assert_ne!(despues, antes);
        assert_eq!(despues, nueva);
    }
}
