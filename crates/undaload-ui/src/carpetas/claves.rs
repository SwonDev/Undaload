//! Las claves de una carpeta, en el Llavero: la de su servicio, la sal de sus sellos y la semilla de cada
//! invitación. Una entrada por carpeta: al quitarla se va todo de una vez.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rune::credentials::Credentials;
use undaload_compartir::invitacion::{Invitacion, Secreto};
use undaload_engines::fallos::Diciendo as _;

use crate::runtime::LLAVERO;

textos! { const NO_GUARDA: &str = t!("No se han podido guardar las claves en el Llavero"); }
textos! { const NO_LEE: &str = t!("El Llavero no deja leer las claves de esta carpeta"); }

/// Lo secreto de una carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Claves {
    pub servicio: Secreto,
    pub sal: Sal,
    pub semillas: BTreeMap<i64, Secreto>,
}

/// No es una clave, pero con ella se sabría de qué archivo habla un sello.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sal(pub [u8; 16]);

impl std::fmt::Debug for Sal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sal(…)")
    }
}

fn cuenta(carpeta: i64) -> String {
    format!("carpeta-{carpeta}")
}

fn cuenta_recibida(recibida: i64) -> String {
    format!("invitacion-{recibida}")
}

impl Claves {
    pub fn nuevas() -> Self {
        let mut sal = [0; 16];
        sal.copy_from_slice(&Secreto::al_azar().0[..16]);
        Self {
            servicio: Secreto::al_azar(),
            sal: Sal(sal),
            semillas: BTreeMap::new(),
        }
    }

    /// El enlace de una invitación, si aún existe.
    pub fn invitacion(&self, id: i64) -> Option<Invitacion> {
        let semilla = self.semillas.get(&id)?.clone();
        let servicio = undaload_compartir::cebolla::publica(&self.servicio);
        Some(Invitacion::nueva(servicio, semilla))
    }

    fn escribir(&self) -> String {
        let semillas: serde_json::Map<String, serde_json::Value> = self
            .semillas
            .iter()
            .map(|(id, s)| (id.to_string(), STANDARD.encode(s.0).into()))
            .collect();
        serde_json::json!({
            "servicio": STANDARD.encode(self.servicio.0),
            "sal": STANDARD.encode(self.sal.0),
            "invitaciones": semillas,
        })
        .to_string()
    }

    fn leer(texto: &[u8]) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_slice(texto).ok()?;
        let bytes = |v: &serde_json::Value| STANDARD.decode(v.as_str()?).ok();
        let secreto = |v: &serde_json::Value| Some(Secreto(bytes(v)?.try_into().ok()?));
        Some(Self {
            servicio: secreto(&v["servicio"])?,
            sal: Sal(bytes(&v["sal"])?.try_into().ok()?),
            semillas: v["invitaciones"]
                .as_object()?
                .iter()
                .map(|(id, s)| Some((id.parse().ok()?, secreto(s)?)))
                .collect::<Option<_>>()?,
        })
    }
}

/// Guarda las de una carpeta. El Llavero puede preguntar algo: nunca en el hilo de la interfaz.
pub(crate) fn guardar(llavero: &Credentials, carpeta: i64, claves: &Claves) -> Result<(), String> {
    llavero
        .write_account(LLAVERO, &cuenta(carpeta), claves.escribir().as_bytes())
        .diciendo("llavero", *NO_GUARDA)
}

pub(crate) fn leer(llavero: &Credentials, carpeta: i64) -> Result<Claves, String> {
    let guardado = llavero
        .read_account(LLAVERO, &cuenta(carpeta))
        .diciendo("llavero", *NO_LEE)?;
    guardado
        .and_then(|g| Claves::leer(&g.secret))
        .ok_or_else(|| (*NO_LEE).to_owned())
}

pub(crate) fn borrar(llavero: &Credentials, carpeta: i64) -> Result<(), String> {
    llavero
        .delete_account(LLAVERO, &cuenta(carpeta))
        .map(drop)
        .diciendo(
            "llavero",
            t!("No se han podido borrar sus claves del Llavero"),
        )
}

/// El enlace de una carpeta que han compartido con la persona: quien lo tenga entra.
pub(crate) fn guardar_enlace(llavero: &Credentials, id: i64, enlace: &str) -> Result<(), String> {
    llavero
        .write_account(LLAVERO, &cuenta_recibida(id), enlace.as_bytes())
        .diciendo("llavero", *NO_GUARDA)
}

pub(crate) fn leer_enlace(llavero: &Credentials, id: i64) -> Result<Invitacion, String> {
    let guardado = llavero
        .read_account(LLAVERO, &cuenta_recibida(id))
        .diciendo("llavero", t!("El Llavero no deja leer esta invitación"))?;
    guardado
        .and_then(|g| std::str::from_utf8(&g.secret).ok()?.parse().ok())
        .ok_or_else(|| t!("La invitación ya no está en el Llavero: vuelve a pegarla").to_owned())
}

pub(crate) fn borrar_enlace(llavero: &Credentials, id: i64) -> Result<(), String> {
    llavero
        .delete_account(LLAVERO, &cuenta_recibida(id))
        .map(drop)
        .diciendo(
            "llavero",
            t!("No se ha podido borrar la invitación del Llavero"),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn van_y_vuelven_del_llavero_y_al_borrarlas_no_queda_nada() {
        let llavero = Credentials::memory();
        let mut claves = Claves::nuevas();
        claves.semillas.insert(8, Secreto::al_azar());
        assert_ne!(claves, Claves::nuevas());
        guardar(&llavero, 3, &claves).unwrap();
        assert_eq!(leer(&llavero, 3).unwrap(), claves);
        assert!(claves.invitacion(8).is_some() && claves.invitacion(9).is_none());
        let dicho = format!("{claves:?}");
        assert!(
            dicho.contains("Secreto(…)") && dicho.contains("Sal(…)"),
            "{dicho}"
        );
        borrar(&llavero, 3).unwrap();
        assert!(leer(&llavero, 3).is_err());

        let enlace = claves.invitacion(8).unwrap().enlace();
        guardar_enlace(&llavero, 1, &enlace).unwrap();
        assert_eq!(leer_enlace(&llavero, 1).unwrap().enlace(), enlace);
        borrar_enlace(&llavero, 1).unwrap();
        assert!(leer_enlace(&llavero, 1).is_err());
    }
}
