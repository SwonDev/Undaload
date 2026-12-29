//! Qué se cambia cuando un juego no arranca, y hasta cuándo. Cada vez se cambia una cosa, y lo que funcionó se guarda
//! para ese juego.

use serde::{Deserialize, Serialize};

use std::collections::BTreeSet;

use super::arreglos::Ajuste;
use super::comun::Componente;
use super::{Causa, Grafico};

/// Las veces que se abre como mucho antes de decir que no hay manera.
pub const TOPE: usize = 4;

/// Con qué se ha abierto una vez.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Receta {
    pub grafico: Option<Grafico>,
    pub componentes: Vec<Componente>,
    /// Las opciones que se le han puesto a este juego.
    pub ajustes: BTreeSet<Ajuste>,
    /// La versión del motor en la que se queda, si no es la última.
    pub version: Option<String>,
}

/// Lo que se cambia para la próxima, para contarlo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cambio {
    Poner(Componente),
    Pintar(Grafico),
    Ajustar(Ajuste),
    /// Con esa versión del motor.
    Version(String),
}

/// Lo siguiente que probar después de `probadas`, la última la de ahora. `iba_con` es la versión del motor con la que
/// arrancaba, si no es la de ahora y se guarda: es lo primero que se prueba. Nada si ya no queda qué.
#[must_use]
pub fn siguiente(
    causa: &Causa,
    probadas: &[Receta],
    iba_con: Option<&str>,
) -> Option<(Receta, Cambio)> {
    let ultima = probadas.last()?;
    if probadas.len() >= TOPE {
        return None;
    }
    if let Some(v) = iba_con
        && probadas.iter().all(|p| p.version.is_none())
    {
        let otra = Receta {
            version: Some(v.to_owned()),
            ..ultima.clone()
        };
        return Some((otra, Cambio::Version(v.to_owned())));
    }
    match causa {
        Causa::Pide(cual) => {
            // Si ya lo tenía, ponerlo otra vez no arregla nada.
            if ultima.componentes.contains(cual) || cual.paquetes().is_empty() {
                return None;
            }
            let mut otra = ultima.clone();
            otra.componentes.push(*cual);
            Some((otra, Cambio::Poner(*cual)))
        }
        // De lo que falta y no se sabe de quién es no se puede hacer nada.
        Causa::Falta(_) => None,
        Causa::SeCae | Causa::SeCierra | Causa::SinVentana => {
            let grafico = [Grafico::Dxvk, Grafico::Mullion]
                .into_iter()
                .find(|g| probadas.iter().all(|p| p.grafico != Some(*g)))?;
            let otra = Receta {
                grafico: Some(grafico),
                ..ultima.clone()
            };
            Some((otra, Cambio::Pintar(grafico)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_pone_lo_que_falta_una_sola_vez() {
        let uno = vec![Receta::default()];
        let pide = Causa::Pide(Componente::VisualCpp);
        let (otra, cambio) = siguiente(&pide, &uno, None).expect("hay qué probar");
        assert_eq!(cambio, Cambio::Poner(Componente::VisualCpp));
        assert_eq!(siguiente(&pide, &[uno[0].clone(), otra], None), None);
        assert_eq!(
            siguiente(&Causa::Falta("raro.dll".into()), &uno, None),
            None
        );
        assert_eq!(
            siguiente(&Causa::Pide(Componente::Net(7)), &uno, None),
            None
        );
    }

    #[test]
    fn se_cambia_de_motor_grafico_sin_perder_lo_puesto_y_con_tope() {
        let mut probadas = vec![Receta {
            componentes: vec![Componente::DirectX],
            ..Receta::default()
        }];
        let mut cambios = Vec::new();
        while let Some((otra, cambio)) = siguiente(&Causa::SeCae, &probadas, None) {
            assert_eq!(otra.componentes, [Componente::DirectX]);
            probadas.push(otra);
            cambios.push(cambio);
        }
        assert_eq!(
            cambios,
            [
                Cambio::Pintar(Grafico::Dxvk),
                Cambio::Pintar(Grafico::Mullion)
            ]
        );
        probadas.push(Receta::default());
        assert_eq!(
            siguiente(&Causa::Pide(Componente::VisualCpp), &probadas, None),
            None,
            "el tope"
        );
    }

    #[test]
    fn si_iba_con_otra_version_es_lo_primero_que_se_prueba() {
        let uno = vec![Receta::default()];
        let (otra, cambio) = siguiente(&Causa::SeCae, &uno, Some("1.0.0")).expect("hay qué probar");
        assert_eq!(cambio, Cambio::Version("1.0.0".into()));
        let (luego, cambio) =
            siguiente(&Causa::SeCae, &[uno[0].clone(), otra], Some("1.0.0")).expect("hay más");
        assert_eq!(cambio, Cambio::Pintar(Grafico::Dxvk));
        assert_eq!(luego.version.as_deref(), Some("1.0.0"));
    }
}
