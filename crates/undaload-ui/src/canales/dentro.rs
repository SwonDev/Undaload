//! Lo que trae ahora un canal, para bajar algo suelto, y en qué carpeta se guarda lo que baja solo.

use std::path::PathBuf;

use rune::Tx;

use crate::consultor;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, Resultado, State};

/// Por dónde va la lectura.
#[derive(Clone, Debug, PartialEq)]
pub enum Paso {
    Leyendo,
    Fallo(String),
    Leido(Vec<Resultado>),
}

/// Abre lo que trae un canal y lo lee.
pub fn abrir(s: &mut State, id: &str) {
    let direccion = runtime::direccion_del_canal(s, id);
    let paso = match &direccion {
        Some(_) => Paso::Leyendo,
        None => Paso::Fallo(
            t!("Su dirección no está en el Llavero: quítalo y vuelve a añadirlo").into(),
        ),
    };
    s.abrir(Dialogo::LoDelCanal {
        id: id.to_owned(),
        paso,
    });
    let Some(url) = direccion else { return };
    let (infra, buzon, id) = (s.entorno.infra.clone(), s.entorno.buzon(), id.to_owned());
    s.entorno.runtime.spawn(async move {
        let leido = consultor::canal(&url, &infra).await.map(|(_, r)| r);
        buzon.enviar(Evento::LoDelCanal(id, leido));
    });
}

pub(crate) fn recibir(s: &mut State, de: &str, leido: Result<Vec<Resultado>, String>) {
    if let Some(Dialogo::LoDelCanal { id, paso }) = &mut s.dialogo
        && id == de
    {
        *paso = match leido {
            Ok(trae) => Paso::Leido(trae),
            Err(motivo) => Paso::Fallo(motivo),
        };
    }
}

/// Baja uno de los que trae, donde se guarde lo del canal.
pub fn bajar(s: &mut State, i: usize) {
    let Some(Dialogo::LoDelCanal {
        id,
        paso: Paso::Leido(trae),
    }) = &s.dialogo
    else {
        return;
    };
    let Some(elegido) = trae.get(i).cloned() else {
        return;
    };
    let carpeta = carpeta_de(s, id);
    pedir(s, &elegido, carpeta);
}

/// Dónde se guarda lo de un canal, si se ha elegido.
pub fn carpeta_de(s: &State, id: &str) -> Option<PathBuf> {
    let canal = s.preferencias.canales.iter().find(|c| c.id == id)?;
    canal.carpeta.clone()
}

/// Baja algo de un canal. Con carpeta va allí; sin ella, donde toque.
pub(crate) fn pedir(s: &mut State, r: &Resultado, carpeta: Option<PathBuf>) {
    match carpeta {
        Some(carpeta) => runtime::descargar_en(s, r, Some(carpeta)),
        None => runtime::descargar(s, r),
    }
}

/// Elige dónde se guarda lo de un canal.
pub fn elegir_carpeta(tx: &mut Tx, id: String) {
    runtime::elegir_carpeta(tx, move |s, carpeta| {
        // Sin recordarla, lo que baje quedaría fuera de donde se puede analizar.
        runtime::recordar_destinos(s, [carpeta.clone()]);
        poner_carpeta(s, &id, Some(carpeta));
    });
}

/// Cambia dónde se guarda; con nada, donde lo demás.
pub fn poner_carpeta(s: &mut State, id: &str, carpeta: Option<PathBuf>) {
    runtime::preferir(s, |p| {
        if let Some(c) = p.canales.iter_mut().find(|c| c.id == id) {
            c.carpeta = carpeta;
        }
    });
}
