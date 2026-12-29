//! El teclado y los paneles de un visor: entra en el que se abre con él y, al cerrarlo, vuelve a donde estaba.

use rune::{El, Tx};

/// Dónde estaba el teclado al abrir un panel.
#[derive(Debug, Default)]
pub(crate) struct Regreso {
    desde: Option<String>,
    panel: Option<&'static str>,
}

impl Regreso {
    /// Se acaba de abrir ese panel. Con el ratón el teclado se queda donde esté: las flechas siguen pasando página.
    pub(crate) fn abrir(&mut self, tx: &mut Tx, panel: &'static str) {
        // De un panel a otro, se vuelve a donde se estaba antes del primero.
        if !self.panel.is_some_and(|antes| tx.focus_within(antes)) {
            self.desde = Some(tx.focused().unwrap_or("visor").to_owned());
        }
        self.panel = Some(panel);
        if tx.by_keys() {
            tx.focus_next_in(panel, true);
        }
    }

    /// Como [`Self::abrir`], en uno de los que llevan arriba su botón de cerrar: se entra por lo que hay debajo.
    pub(crate) fn abrir_por_dentro(&mut self, tx: &mut Tx, panel: &'static str) {
        self.abrir(tx, panel);
        if tx.by_keys() {
            tx.focus_next_in(format!("{panel}-dentro"), true);
        }
    }

    /// Al quitarse ese panel, se vuelve.
    pub(crate) fn en(&self, panel: El) -> El {
        match &self.desde {
            // La página no es un control: sin decir nada, el teclado vuelve al visor, que es donde estaba.
            Some(desde) if desde != "visor" => panel.focus_return(desde.clone()),
            _ => panel,
        }
    }
}
