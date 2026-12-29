//! Carpetas iguales en dos Mac de la persona: elegirlas, aceptarlas y decir cómo van. Lo hace `undaload_casa::iguales`.

use std::path::Path;

use rune::Tx;
use undaload_casa::Huella;
use undaload_casa::iguales::{Igual, Marcha, NoVale};
use undaload_casa::vecindad::Vecindad;

use crate::casa::Suceso;
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::{self, Evento};
use crate::state::{State, Tono};

/// Lo que se dice de ellas, siempre igual.
pub(crate) fn que_son() -> &'static str {
    t!("Lo que pongas, cambies o quites en una pasa a la otra.")
}

/// Cómo se llama un Mac.
pub(crate) fn nombre_de(s: &State, quien: &Huella) -> String {
    nombre_de_la_huella(s, &quien.to_string())
}

pub(crate) fn nombre_de_la_huella(s: &State, suyo: &str) -> String {
    let mut todos = s.casa.recuerdo.conocidos.iter();
    todos
        .find(|c| c.huella == suyo)
        .map_or_else(|| t!("el otro Mac").to_owned(), |c| c.nombre.clone())
}

fn los_otros(s: &State, i: &Igual) -> String {
    let nombres: Vec<String> = i.con.iter().map(|h| nombre_de(s, h)).collect();
    formato::enumerar(&nombres.iter().map(String::as_str).collect::<Vec<_>>())
}

pub(crate) fn nombre(ruta: &Path) -> String {
    let nombre = ruta.file_name().unwrap_or_default();
    nombre.to_string_lossy().into_owned()
}

/// Cómo va, en una línea. Dice también si hay algo que mirar.
pub(crate) fn como_va(s: &State, i: &Igual) -> (String, bool) {
    let otros = los_otros(s, i);
    let (mut dicho, mal) = match &i.marcha {
        Marcha::Mirando => (t!("Mirando qué hay…").to_owned(), false),
        Marcha::Iguales => (tf!("Igual que en {otros}"), false),
        Marcha::Pasando { faltan: 1, bytes } => {
            (tf!("Falta un archivo, {}", formato::tamano(*bytes)), false)
        }
        Marcha::Pasando { faltan, bytes } => {
            let pesa = formato::tamano(*bytes);
            (tf!("Faltan {faltan} archivos, {pesa}"), false)
        }
        Marcha::SinAceptar => (tf!("Falta que la aceptes en {otros}"), false),
        Marcha::SinNadie if i.con.len() > 1 => {
            let dicho = t!("Ninguno de los otros está ahora. Al volver, sigue sola");
            (dicho.to_owned(), false)
        }
        Marcha::SinNadie => (tf!("{otros} no está ahora. Al volver, sigue sola"), false),
        Marcha::EnPausa => (t!("Parada").to_owned(), false),
        Marcha::NoEsta => {
            let dicho =
                t!("La carpeta no está en su sitio. Si es de otro disco, conéctalo y sigue sola");
            (dicho.to_owned(), true)
        }
        Marcha::SeQuitanMuchos { fuera, hay } => (
            tf!("En {otros} se han quitado {fuera} de sus {hay} archivos"),
            true,
        ),
        Marcha::SinSitio { faltan } => (
            tf!("No cabe lo que falta: {}", formato::tamano(*faltan)),
            true,
        ),
        Marcha::Fallo(motivo) => (formato::mayuscula(motivo), true),
    };
    match i.dobles.len() {
        0 => {}
        1 => dicho.push_str(t!(" · un archivo con dos versiones")),
        n => dicho.push_str(&tf!(" · {n} archivos con dos versiones")),
    }
    match i.no_pasan.len() {
        0 => {}
        1 => dicho.push_str(t!(" · uno se queda solo aquí")),
        n => dicho.push_str(&tf!(" · {n} se quedan solo aquí")),
    }
    (dicho, mal)
}

fn por_que_no(no: NoVale) -> &'static str {
    match no {
        NoVale::NoSePuede => t!("En esa carpeta no se puede escribir"),
        NoVale::Demasiado => {
            t!(
                "Esa no puede ser: es de macOS, un disco entero o tu carpeta personal. Elige una de dentro"
            )
        }
        NoVale::YaEsta => t!("Esa carpeta ya es igual a otra, o está dentro de una que lo es"),
        NoVale::NoEsMio => t!("Ese Mac ya no consta como tuyo"),
    }
}

/// Mira el disco y la base: fuera del hilo de la ventana. Si sale mal, se dice.
fn hacer(s: &State, que: impl FnOnce(&Vecindad) -> Result<(), NoVale> + Send + 'static) {
    let Some(vecindad) = s.casa.vecindad.clone() else {
        return;
    };
    let (asa, buzon) = (s.entorno.asa(), s.entorno.buzon());
    s.entorno.en_fila(move || {
        let _dentro = asa.enter();
        if let Err(no) = que(&vecindad) {
            buzon.enviar(Evento::DeCasa(Suceso::NoPuedeSerIgual(no)));
        }
    });
}

pub(crate) fn no_puede_ser(s: &mut State, no: NoVale) {
    s.avisar(
        Tono::Mal(Sujeto::llamado(t!("Carpetas iguales"))),
        por_que_no(no),
    );
}

/// Elige la carpeta que se tendrá igual en ese Mac.
pub(crate) fn elegir(tx: &mut Tx, con: Huella) {
    runtime::elegir_carpeta(tx, move |s, ruta| {
        let otro = nombre_de(s, &con);
        s.avisar(
            Tono::Bien,
            tf!("Ahora acéptala en {otro}: allí eliges dónde va"),
        );
        hacer(s, move |v| v.tener_igual(&con, &ruta).map(|_| ()));
    });
}

/// Elige dónde va aquí la que propone otro.
pub(crate) fn aceptar(tx: &mut Tx, id: String) {
    runtime::elegir_carpeta(tx, move |s, ruta| {
        hacer(s, move |v| v.aceptar_igual(&id, &ruta));
    });
}

pub(crate) fn no_quiero(s: &State, id: String) {
    hacer(s, move |v| {
        v.no_quiero_igual(&id);
        Ok(())
    });
}

pub(crate) fn parar(s: &State, id: String, si: bool) {
    hacer(s, move |v| {
        v.parar_igual(&id, si);
        Ok(())
    });
}

/// Cada una por su lado desde ahora. No se borra nada.
pub(crate) fn dejar(s: &mut State, id: String) {
    s.avisar(
        Tono::Bien,
        t!("Ya no son iguales. Los archivos se quedan en los dos"),
    );
    hacer(s, move |v| {
        v.dejar_igual(&id);
        Ok(())
    });
}

/// Se han quitado casi todos en el otro: aquí también, o que vuelvan allí.
pub(crate) fn quitarlos(s: &State, id: String, si: bool) {
    hacer(s, move |v| {
        v.quitarlos_tambien(&id, si);
        Ok(())
    });
}

pub(crate) fn una<'a>(s: &'a State, id: &str) -> Option<&'a Igual> {
    s.casa.iguales.carpetas.iter().find(|c| c.id == id)
}

/// La enseña en el Finder; con dos versiones de algo, enseña la que se quedó al lado.
pub(crate) fn ensenar(tx: &mut Tx, ruta: &Path) {
    if let Err(e) = tx.reveal_path(ruta) {
        undaload_sistema::diario::anotar("iguales", e);
    }
}
