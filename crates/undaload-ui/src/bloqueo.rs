//! La lista de bloqueo que elige la persona. La dirección va al Llavero: las de pago llevan dentro el
//! usuario y su clave.

use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use rune::Tx;
use serde::{Deserialize, Serialize};
use undaload_engines::manager::{EstadoBloqueo, OrigenBloqueo};

use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::{Evento, LLAVERO, preferir};
use crate::state::{Dialogo, State, Tono};

/// Con qué nombre está su dirección en el Llavero.
pub const CUENTA: &str = "lista-bloqueo";

/// De dónde sale la lista.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lista {
    /// No hay.
    #[default]
    Ninguna,
    /// De la dirección que guarda el Llavero.
    Direccion,
    /// De un archivo.
    Archivo(PathBuf),
}

/// Abre el diálogo para ponerla o cambiarla.
pub fn abrir(s: &mut State) {
    s.abrir(Dialogo::ListaBloqueo {
        direccion: rune::TextEdit::new(""),
        leyendo: false,
        fallo: None,
    });
}

/// La enciende preguntando de dónde sale, o la apaga y la olvida.
pub fn alternar(s: &mut State) {
    if s.preferencias.bloqueo == Lista::Ninguna {
        return abrir(s);
    }
    olvidar_direccion(s);
    preferir(s, |p| p.bloqueo = Lista::Ninguna);
    s.bloqueo = None;
    let motores = s.entorno.motores();
    s.entorno
        .lanzar(async move { motores.quitar_lista_bloqueo().await });
}

fn olvidar_direccion(s: &mut State) {
    if s.preferencias.bloqueo == Lista::Direccion {
        crate::runtime::olvidar_del_llavero(s, CUENTA, t!("La dirección de la lista"));
    }
}

/// Pone la lista de la dirección escrita.
pub fn poner_direccion(s: &mut State) {
    let Some(Dialogo::ListaBloqueo {
        direccion, fallo, ..
    }) = &mut s.dialogo
    else {
        return;
    };
    let url = direccion.text.trim().to_owned();
    if url.is_empty() {
        return;
    }
    if !url.to_ascii_lowercase().starts_with("https://") {
        *fallo = Some(t!("La dirección tiene que empezar por https://").to_owned());
        return;
    }
    poner(s, Lista::Direccion, OrigenBloqueo::Direccion(url));
}

/// Pide el archivo con el selector del sistema.
pub fn elegir_archivo(tx: &mut Tx) {
    let opciones = rune::FileDialogOptions {
        confirm_label: Some(t!("Elegir").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_file(
        opciones,
        |s: &mut State, respuesta, _: &mut Tx| match respuesta {
            Ok(Some(ruta)) => {
                let origen = OrigenBloqueo::Archivo(ruta.clone());
                poner(s, Lista::Archivo(ruta), origen);
            }
            Ok(None) => {}
            Err(e) => crate::runtime::sin_selector(s, &e, t!("archivos")),
        },
    );
}

fn poner(s: &mut State, lista: Lista, origen: OrigenBloqueo) {
    let Some(Dialogo::ListaBloqueo { leyendo, fallo, .. }) = &mut s.dialogo else {
        return;
    };
    if std::mem::replace(leyendo, true) {
        return;
    }
    *fallo = None;
    let motores = s.entorno.motores();
    let (buzon, llavero) = (s.entorno.buzon(), s.entorno.llavero());
    s.entorno.lanzar(async move {
        let secreta = match &origen {
            OrigenBloqueo::Direccion(url) => Some(url.clone()),
            OrigenBloqueo::Archivo(_) => None,
        };
        let mut fin = motores
            .poner_lista_bloqueo(origen)
            .await
            .map_err(undaload_engines::fallos::en_frase);
        if let (Ok(_), Some(url)) = (&fin, secreta) {
            let guardada = tokio::task::spawn_blocking(move || {
                llavero.write_account(LLAVERO, CUENTA, url.as_bytes())
            })
            .await;
            if crate::runtime::sin_guardar(guardada) {
                // Sin la dirección no se podría renovar.
                motores.quitar_lista_bloqueo().await;
                fin = Err(t!("No se pudo guardar la dirección en el Llavero").to_owned());
            }
        }
        buzon.enviar(Evento::Bloqueo(lista, fin));
    });
}

/// Se leyó la lista elegida, o no se pudo.
pub(crate) fn recibir(s: &mut State, lista: Lista, fin: Result<EstadoBloqueo, String>) {
    s.bloqueo = s.entorno.motores().estado_bloqueo();
    match fin {
        Ok(estado) => {
            if lista != Lista::Direccion {
                olvidar_direccion(s);
            }
            preferir(s, |p| p.bloqueo = lista);
            if matches!(s.dialogo, Some(Dialogo::ListaBloqueo { .. })) {
                s.dialogo = None;
            }
            s.avisar(
                Tono::Bien,
                tf!("Lista puesta: {}", entradas(estado.entradas)),
            );
            s.bloqueo = Some(estado);
        }
        Err(motivo) => {
            if s.bloqueo.is_none() && s.preferencias.bloqueo != Lista::Ninguna {
                preferir(s, |p| p.bloqueo = Lista::Ninguna);
            }
            if let Some(Dialogo::ListaBloqueo { leyendo, fallo, .. }) = &mut s.dialogo {
                *leyendo = false;
                *fallo = Some(motivo);
            } else {
                s.avisar(Tono::Mal(Sujeto::llamado(t!("Conexión"))), motivo);
            }
        }
    }
}

fn entradas(n: usize) -> String {
    match n {
        1 => t!("1 entrada").to_owned(),
        n => tf!("{} entradas", formato::cantidad(n as u64)),
    }
}

/// Lo que dice Ajustes de ella.
pub fn resumen(s: &State) -> String {
    if let Some(motivo) = s.sin_clave.get(CUENTA) {
        return tf!("Ahora no se evita ninguna: no se ha podido leer su dirección, {motivo}");
    }
    let Some(estado) = &s.bloqueo else {
        return t!(
            "Direcciones con las que no se conecta nunca, ni en los torrents ni en eD2k. La \
                pones tú: Undaload no trae ninguna"
        )
        .to_owned();
    };
    let fecha = estado
        .fecha
        .and_then(|f| f.duration_since(UNIX_EPOCH).ok())
        .map(|d| formato::fecha(d.as_secs() as i64));
    match (fecha, &estado.fallo) {
        (Some(fecha), None) => tf!(
            "{}, del {fecha}. Se renueva sola cada día",
            entradas(estado.entradas)
        ),
        (Some(fecha), Some(fallo)) => tf!(
            "{}, del {fecha}. No se pudo renovar: {}",
            entradas(estado.entradas),
            en_frase(fallo)
        ),
        (None, Some(fallo)) => tf!("Sin lista todavía: {}", en_frase(fallo)),
        (None, None) => t!("Leyendo la lista").to_owned(),
    }
}

/// Para ir detrás de dos puntos.
fn en_frase(motivo: &str) -> String {
    let mut letras = motivo.chars();
    match letras.next() {
        Some(primera) => primera.to_lowercase().chain(letras).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn ajustes_dice_cuantas_de_cuando_y_si_fallo() {
        let mut s = State::default();
        assert!(resumen(&s).contains("Undaload no trae ninguna"));
        let mut estado = EstadoBloqueo {
            entradas: 12_345,
            fecha: Some(UNIX_EPOCH + Duration::from_secs(1_798_000_000)),
            fallo: None,
        };
        s.bloqueo = Some(estado.clone());
        assert_eq!(
            resumen(&s),
            format!(
                "12.345 entradas, del {}. Se renueva sola cada día",
                formato::fecha(1_798_000_000)
            )
        );
        estado.fallo = Some("Su servidor tarda demasiado".into());
        s.bloqueo = Some(estado.clone());
        assert!(resumen(&s).ends_with("No se pudo renovar: su servidor tarda demasiado"));
        estado.fecha = None;
        s.bloqueo = Some(estado);
        assert_eq!(
            resumen(&s),
            "Sin lista todavía: su servidor tarda demasiado"
        );
    }

    #[test]
    fn una_direccion_sin_cifrar_no_se_pide() {
        let mut s = State::default();
        abrir(&mut s);
        if let Some(Dialogo::ListaBloqueo { direccion, .. }) = &mut s.dialogo {
            *direccion = rune::TextEdit::new("http://ejemplo.org/lista.gz");
        }
        poner_direccion(&mut s);
        assert!(matches!(
            &s.dialogo,
            Some(Dialogo::ListaBloqueo { leyendo: false, fallo: Some(f), .. }) if f.contains("https://")
        ));
    }

    #[test]
    fn se_pone_se_guarda_y_un_fallo_no_quita_la_que_hay() {
        let mut s = State::default();
        abrir(&mut s);
        let archivo = Lista::Archivo("/tmp/lista.p2p".into());
        recibir(
            &mut s,
            archivo.clone(),
            Ok(EstadoBloqueo {
                entradas: 1,
                ..EstadoBloqueo::default()
            }),
        );
        assert!(s.dialogo.is_none());
        assert_eq!(s.preferencias.bloqueo, archivo);
        let guardada = serde_json::to_string(&s.preferencias).expect("json");
        assert!(guardada.contains(r#""bloqueo":{"archivo":"/tmp/lista.p2p"}"#));
        assert_eq!(
            serde_json::from_str::<crate::preferencias::Preferencias>("{}")
                .expect("de antes")
                .bloqueo,
            Lista::Ninguna
        );

        abrir(&mut s);
        if let Some(Dialogo::ListaBloqueo { leyendo, .. }) = &mut s.dialogo {
            *leyendo = true;
        }
        recibir(&mut s, Lista::Direccion, Err("Se cortó".into()));
        assert!(matches!(
            &s.dialogo,
            Some(Dialogo::ListaBloqueo { leyendo: false, fallo: Some(f), .. }) if f == "Se cortó"
        ));
    }
}
