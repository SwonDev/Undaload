//! Lo que ha pasado al usar una herramienta que cambia, abre, manda o borra algo.
//!
//! «Hecho» no se puede escribir a mano: sale de [`Recibo::mirado`], que pide lo que se ha visto después de hacerlo. Pedirlo no es haberlo
//! hecho, y lo que no se ha podido mirar es «no se sabe».

/// Lo que consta. Por dentro no se puede hacer desde fuera de aquí.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constancia(String);

impl Constancia {
    #[must_use]
    pub fn que(&self) -> &str {
        &self.0
    }
}

/// Cómo ha quedado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recibo {
    /// Ha cambiado, y se ha mirado después.
    Hecho(Constancia),
    /// Está en marcha: se avisa al acabar.
    Empezado(String),
    /// Hay un cuadro abierto o un permiso por dar: cuál. Hasta que ella conteste no se hace nada.
    FaltaElla(String),
    /// No se ha hecho: por qué, y qué se puede hacer en su lugar.
    NoHecho(String),
    /// No se ha podido mirar cómo ha quedado.
    NoSeSabe(String),
}

impl Recibo {
    /// Con lo que se ha visto después de hacerlo: `Some(true)` si ha quedado como se quería, `Some(false)` si no, y nada si no se puede saber.
    /// `que`, lo que ha cambiado, dicho con lo que se ha visto: dónde está, qué se ha abierto, quién lo ha aceptado.
    #[must_use]
    pub fn mirado(visto: Option<bool>, que: impl Into<String>, si_no: impl Into<String>) -> Self {
        match visto {
            Some(true) => Self::Hecho(Constancia(que.into())),
            Some(false) => Self::NoHecho(si_no.into()),
            None => Self::NoSeSabe(que.into()),
        }
    }

    /// Lo que ha pasado, sin en qué ha quedado.
    #[must_use]
    pub fn dicho(&self) -> &str {
        match self {
            Self::Hecho(c) => &c.0,
            Self::Empezado(que)
            | Self::FaltaElla(que)
            | Self::NoHecho(que)
            | Self::NoSeSabe(que) => que,
        }
    }

    #[must_use]
    pub fn esta_hecho(&self) -> bool {
        matches!(self, Self::Hecho(_))
    }

    /// Para el modelo. Lo primero, en qué ha quedado: es lo que no puede contar de otra manera.
    #[must_use]
    pub fn para_el_modelo(&self) -> String {
        match self {
            Self::Hecho(c) => format!("DONE, and checked: {}", c.0),
            Self::Empezado(que) => {
                format!("STARTED, not finished: {que} You will be told when it ends.")
            }
            Self::FaltaElla(que) => format!(
                "WAITING FOR THEM, nothing has been done yet: {que} Tell them what they have to answer."
            ),
            Self::NoHecho(por) => format!("NOT DONE: {por}"),
            Self::NoSeSabe(que) => format!(
                "NOT KNOWN: it was asked for, and it has not been possible to check it. {que} Do not say it is done: say you do not know."
            ),
        }
    }

    /// Para el renglón de lo hecho en esta petición. Nada, si no ha cambiado nada.
    #[must_use]
    pub fn renglon(&self) -> Option<String> {
        match self {
            Self::Hecho(c) => Some(c.0.clone()),
            Self::Empezado(que) => Some(format!("{que} (started, not finished)")),
            Self::FaltaElla(_) | Self::NoHecho(_) | Self::NoSeSabe(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hecho_solo_sale_de_haberlo_mirado() {
        let de = |visto| Recibo::mirado(visto, "It is in «Cine».", "It is still where it was.");
        assert!(de(Some(true)).esta_hecho());
        for (visto, empieza) in [
            (Some(true), "DONE"),
            (Some(false), "NOT DONE: It is still"),
            (None, "NOT KNOWN"),
        ] {
            let dice = de(visto).para_el_modelo();
            assert!(dice.starts_with(empieza), "{dice}");
        }
        for otro in [
            de(None),
            de(Some(false)),
            Recibo::FaltaElla("The box to choose the TV is open.".to_owned()),
        ] {
            assert!(!otro.esta_hecho() && otro.renglon().is_none(), "{otro:?}");
        }
    }
}
