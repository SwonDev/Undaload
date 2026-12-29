//! Cuando ella nombra una app que tiene en este Mac, se le dice al modelo antes de que busque: su nombre también puede ser el de una serie.

use undaload_brain::agente::cerebro::Dicho;

/// Con lo que empieza el aviso de que ha nombrado una app suya.
const ES_UNA_APP: &str = "The name of an app they have on this Mac is in their next message: ";

/// Lo que acaba de escribir ella, si aún no se ha mirado si nombra una app suya.
pub(super) fn sin_mirar(dichos: &[Dicho]) -> Option<String> {
    let i = dichos.iter().rposition(|d| !matches!(d, Dicho::App(_)))?;
    let Dicho::Persona(dicho) = &dichos[i] else {
        return None;
    };
    let ya = matches!(dichos[..i].last(), Some(Dicho::App(d)) if d.starts_with(ES_UNA_APP));
    (!ya).then(|| dicho.clone())
}

/// Va delante de lo que ha escrito: así lo sabe antes de buscar nada.
pub(super) fn avisar(dichos: &mut Vec<Dicho>, app: &str) {
    let suyo = |d: &Dicho| matches!(d, Dicho::Persona(_));
    let Some(i) = dichos.iter().rposition(suyo) else {
        return;
    };
    let dice = format!(
        "{ES_UNA_APP}«{app}». What is in it, or doing something with it, goes through the group otras_apps, not through a search. If they mean a work with that name, or to download the program, go on as always."
    );
    dichos.insert(i, Dicho::App(dice));
}
