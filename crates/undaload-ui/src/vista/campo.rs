//! El campo de buscar de donde se está. Lo apunta quien lo pinta, y a él va ⌘F.

use rune::{El, TextEdit};

use crate::llegar::atajos;
use crate::state::State;

/// El campo que hay a la vista: su clave y si está vacío.
pub(crate) type DeAqui = Option<(&'static str, bool)>;

/// Le pone su clave, lo apunta como el de aquí y dice con qué tecla se va a él. `mas` es lo que cuente además.
pub(super) fn de_aqui(
    s: &State,
    campo: El,
    clave: &'static str,
    escrito: &TextEdit,
    mas: Option<&str>,
) -> El {
    s.campo_de_aqui
        .set(Some((clave, escrito.text.trim().is_empty())));
    let tecla = atajos::visible_de(&s.preferencias, "buscar-todo");
    let tecla = tecla.map(|t| tf!("Buscar ({t})"));
    let dicho: Vec<&str> = tecla.as_deref().into_iter().chain(mas).collect();
    let campo = campo.key(clave);
    if dicho.is_empty() {
        campo
    } else {
        campo.help(dicho.join("\n"))
    }
}
