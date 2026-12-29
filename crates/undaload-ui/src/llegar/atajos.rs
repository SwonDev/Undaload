//! Los atajos a medida. En la ayuda se pulsa uno y se escribe otro.
//!
//! Con qué se hace cada cosa se pregunta siempre aquí: el menú, la ayuda, la paleta y las teclas dicen lo mismo,
//! también después de cambiarlo. En los ajustes solo se guarda lo cambiado; vacío es que no tiene.

use rune::{Key, KeyEvent, Tx};

use crate::menus::tabla::{self, Ambito};
use crate::ordenes::{ORDENES, Orden};
use crate::preferencias::Preferencias;
use crate::reproduccion::mandos::{MANDOS, Mando, es_signo, letra};
use crate::runtime;
use crate::state::{Dialogo, State};

/// Con qué se guarda el que llama a la paleta desde cualquier app.
pub const DESDE_CUALQUIER_APP: &str = "desde-cualquier-app";

/// Lo que ya significa algo en macOS o dentro de una pantalla, y qué.
const RESERVADOS: [(&str, &str); 37] = [
    ("cmd+q", "Salir de Undaload"),
    ("shift+cmd+q", "Cerrar la sesión del Mac"),
    ("ctrl+cmd+q", "Bloquear la pantalla"),
    ("cmd+w", "Cerrar la ventana"),
    ("cmd+h", "Ocultar Undaload"),
    ("alt+cmd+h", "Ocultar las demás apps"),
    ("cmd+m", "Minimizar la ventana"),
    ("ctrl+cmd+f", "Pantalla completa"),
    ("cmd+c", "Copiar"),
    ("cmd+v", "Pegar"),
    ("cmd+x", "Cortar"),
    ("cmd+a", "Seleccionar todo"),
    ("cmd+z", "Deshacer"),
    ("shift+cmd+z", "Rehacer"),
    ("cmd+space", "Spotlight"),
    ("alt+cmd+space", "la búsqueda del Finder"),
    ("ctrl+space", "cambiar de teclado"),
    ("ctrl+cmd+space", "Emojis y símbolos"),
    ("shift+cmd+3", "hacer una captura"),
    ("shift+cmd+4", "hacer una captura"),
    ("shift+cmd+5", "hacer una captura"),
    ("cmd+`", "pasar de ventana"),
    ("cmd+j", "Ir a un minuto"),
    ("cmd+i", "la ficha en Descargas y en la Biblioteca"),
    ("cmd+y", "la vista rápida"),
    ("cmd+o", "Abrir en la Biblioteca"),
    ("alt+cmd+v", "Mover a otra carpeta en la Biblioteca"),
    ("cmd+d", "Duplicar en la Biblioteca"),
    ("cmd+l", "Favoritos en la Biblioteca"),
    ("cmd+r", "Mostrar en el Finder"),
    ("cmd+g", "Buscar el siguiente"),
    ("shift+cmd+g", "Buscar el de antes"),
    ("cmd+p", "Imprimir"),
    ("cmd+=", "Acercar"),
    ("cmd+s", "Guardar"),
    ("cmd+b", "Negrita"),
    ("cmd+t", "Tipos de letra"),
];

/// Lo que se está haciendo en la ayuda.
#[derive(Debug, Default)]
pub struct Atajos {
    /// La orden o el mando que espera su tecla.
    pub grabando: Option<&'static str>,
    /// Desde que se espera, se ha ido a otra cosa con el tabulador.
    pub movido: bool,
    /// Por qué no ha valido la última.
    pub no: Option<No>,
    /// Se enseñan también los que no tienen.
    pub todos: bool,
}

/// Por qué no vale una tecla.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct No {
    pub texto: String,
    /// Es de otra cosa a la que se le puede quitar: cuál, y qué se ha pulsado.
    pub de: Option<(&'static str, String)>,
}

impl No {
    fn porque(texto: &str) -> Self {
        Self {
            texto: texto.to_owned(),
            de: None,
        }
    }
}

/// Cómo se escribe el de una orden, o nada si no tiene.
#[must_use]
pub fn de_orden<'a>(p: &'a Preferencias, o: &Orden) -> Option<&'a str> {
    let suyo: Option<&str> = p.atajos.get(o.id).map(String::as_str);
    suyo.or(o.atajo).filter(|a| !a.is_empty())
}

/// La tecla de un mando del reproductor. Vacía si no tiene.
#[must_use]
pub fn de_mando<'a>(p: &'a Preferencias, m: &Mando) -> &'a str {
    p.atajos.get(m.id).map_or(m.tecla, String::as_str)
}

/// Con qué se hace una orden de un menú teniendo delante aquello de lo que es. En cada sitio valen unas.
#[must_use]
pub(crate) fn de_verbo<'a>(p: &'a Preferencias, donde: Ambito, id: &str) -> Option<&'a str> {
    let v = tabla::de(id).filter(|v| v.teclas_en.contains(&donde))?;
    let suyo: Option<&str> = p.atajos.get(v.id).map(String::as_str);
    suyo.or(Some(v.tecla)).filter(|a| !a.is_empty())
}

/// La orden que se hace en ese sitio con la tecla que se acaba de pulsar.
#[must_use]
pub(crate) fn verbo_de(p: &Preferencias, donde: Ambito, ev: &KeyEvent) -> Option<&'static str> {
    let pulsado = match ev.key {
        Key::Enter => con_mods(ev, "enter"),
        Key::Backspace | Key::Delete => con_mods(ev, "backspace"),
        _ => pulsado(ev)?,
    };
    tabla::VERBOS
        .iter()
        .find(|v| de_verbo(p, donde, v.id).is_some_and(|a| iguales(a, &pulsado)))
        .map(|v| v.id)
}

/// El de una orden, como se escribe en un Mac: «⇧⌘N».
#[must_use]
pub fn visible_de(p: &Preferencias, id: &str) -> Option<String> {
    let o = ORDENES.iter().find(|o| o.id == id)?;
    de_orden(p, o).map(visible)
}

/// Un atajo como se escribe en un Mac.
#[must_use]
pub fn visible(atajo: &str) -> String {
    let (mods, tecla) = partir(atajo);
    let mut fuera = String::new();
    for (puesto, signo) in mods.into_iter().zip(['⌃', '⌥', '⇧', '⌘']) {
        if puesto {
            fuera.push(signo);
        }
    }
    match tecla.as_str() {
        "space" => fuera.push_str(t!("Espacio")),
        "enter" => fuera.push('↩'),
        "backspace" => fuera.push('⌫'),
        "escape" => fuera.push_str(t!("Esc")),
        "up" => fuera.push('↑'),
        "down" => fuera.push('↓'),
        "left" => fuera.push('←'),
        "right" => fuera.push('→'),
        tecla => fuera.push_str(&tecla.to_uppercase()),
    }
    fuera
}

/// Lo contrario de [`visible`]: lo que se lee, como lo entiende Rune. Nada si no es una tecla que se pueda pulsar.
pub(crate) fn leida(dicha: &str) -> Option<rune::Shortcut> {
    let mut escrita = String::new();
    let mut resto = dicha;
    for (signo, nombre) in [
        ('⌃', "ctrl+"),
        ('⌥', "alt+"),
        ('⇧', "shift+"),
        ('⌘', "cmd+"),
    ] {
        if let Some(sigue) = resto.strip_prefix(signo) {
            escrita.push_str(nombre);
            resto = sigue;
        }
    }
    escrita.push_str(&match resto {
        dicha if dicha == undaload_idioma::texto(t!("Espacio")) => "space".to_owned(),
        "↩" => "enter".to_owned(),
        "+" => "plus".to_owned(),
        "⌫" => "backspace".to_owned(),
        "Esc" => "escape".to_owned(),
        "↑" => "up".to_owned(),
        "↓" => "down".to_owned(),
        "←" => "left".to_owned(),
        "→" => "right".to_owned(),
        otra => otra.to_lowercase(),
    });
    escrita.parse().ok()
}

/// Una tecla sola como se dice en la ayuda.
#[must_use]
pub fn sola(tecla: &str) -> String {
    if tecla == " " {
        t!("Espacio").to_owned()
    } else {
        tecla.to_owned()
    }
}

/// Los modificadores, siempre en el orden ⌃⌥⇧⌘, y la tecla.
fn partir(atajo: &str) -> ([bool; 4], String) {
    // La tecla puede ser el propio signo más.
    let (delante, tecla) = match atajo.strip_suffix("++") {
        Some(delante) => (delante, "+"),
        None => atajo.rsplit_once('+').unwrap_or(("", atajo)),
    };
    let hay: Vec<&str> = delante.split('+').collect();
    // Rune escribe «super» lo que aquí es «cmd».
    let mods = ["ctrl", "alt", "shift", "cmd"]
        .map(|m| hay.contains(&m) || m == "cmd" && hay.contains(&"super"));
    // El más se escribe con su nombre: Rune parte por él.
    let tecla = if tecla == "plus" { "+" } else { tecla };
    (mods, tecla.to_lowercase())
}

/// ¿Es el mismo, aunque esté escrito en otro orden?
fn iguales(a: &str, b: &str) -> bool {
    partir(a) == partir(b)
}

/// Lo que se ha pulsado, escrito como en la tabla. Nada si es solo ⌘, ⌥…
fn pulsado(ev: &KeyEvent) -> Option<String> {
    let tecla = match &ev.key {
        Key::Command(' ') => "space".to_owned(),
        Key::Command('+') => "plus".to_owned(),
        Key::Command(c) => c.to_lowercase().to_string(),
        Key::Text(t) if t == " " => "space".to_owned(),
        Key::Text(t) if t.chars().count() == 1 => t.to_lowercase(),
        Key::Function(n) => format!("f{n}"),
        Key::Left => "left".to_owned(),
        Key::Right => "right".to_owned(),
        Key::Up => "up".to_owned(),
        Key::Down => "down".to_owned(),
        _ => return None,
    };
    Some(con_mods(ev, &tecla))
}

fn con_mods(ev: &KeyEvent, tecla: &str) -> String {
    let mut fuera = String::new();
    let mods = [
        (ev.mods.ctrl, "ctrl+"),
        (ev.mods.alt, "alt+"),
        (ev.mods.shift, "shift+"),
        (ev.mods.cmd, "cmd+"),
    ];
    for (puesto, nombre) in mods {
        if puesto {
            fuera.push_str(nombre);
        }
    }
    fuera + tecla
}

/// La orden cuyo atajo se acaba de pulsar.
#[must_use]
pub fn orden_de(p: &Preferencias, ev: &KeyEvent) -> Option<&'static Orden> {
    let pulsado = pulsado(ev)?;
    let la_de = |pulsado: &str| {
        ORDENES
            .iter()
            .find(|o| de_orden(p, o).is_some_and(|a| iguales(a, pulsado)))
    };
    // Según el teclado, el más va solo, con mayúsculas o en la misma tecla que el igual.
    let es_el_mas = matches!(ev.key, Key::Command('+' | '='));
    la_de(&pulsado).or_else(|| {
        let solo = es_el_mas && !ev.mods.ctrl && !ev.mods.alt;
        solo.then(|| la_de("cmd+plus")).flatten()
    })
}

fn es_mando(id: &str) -> Option<&'static Mando> {
    MANDOS.iter().find(|m| m.id == id)
}

/// Con qué se hace algo ahora, y cómo se llama: de lo que sea, para mirar si choca.
fn puestos(p: &Preferencias) -> impl Iterator<Item = (&'static str, &'static str, &str)> {
    let global = (!p.atajo_global.is_empty()).then_some((
        DESDE_CUALQUIER_APP,
        t!("llamar a Undaload desde cualquier app"),
        p.atajo_global.as_str(),
    ));
    ORDENES
        .iter()
        .filter_map(|o| {
            Some((
                o.id,
                undaload_idioma::texto(o.nombre).trim_end_matches('…'),
                de_orden(p, o)?,
            ))
        })
        .chain(global)
}

/// ¿Vale ese atajo para esa orden, o para llamar a la app desde fuera? Dice por qué no.
pub(super) fn vale(p: &Preferencias, id: &str, atajo: &str) -> Result<(), No> {
    let ([ctrl, alt, _, cmd], tecla) = partir(atajo);
    let de_fuera = id == DESDE_CUALQUIER_APP;
    let funcion = tecla.len() > 1 && tecla.starts_with('f') && tecla[1..].parse::<u8>().is_ok();
    if !(cmd || ctrl || funcion || alt && de_fuera) {
        // Una letra sola, o con ⌥, es lo que se escribe: no se podría escribir más.
        return Err(No::porque(if de_fuera {
            t!("Tiene que llevar ⌘, ⌃ o ⌥: si no, no podrías escribir esa letra en ninguna app")
        } else {
            t!("Tiene que llevar ⌘ o ⌃: si no, no podrías escribir esa letra")
        }));
    }
    if matches!(tecla.as_str(), "left" | "right" | "up" | "down") && !de_fuera {
        return Err(No::porque(t!(
            "Con las flechas se mueve el cursor al escribir"
        )));
    }
    if atajo.parse::<rune::Shortcut>().is_err() {
        return Err(No::porque(t!("macOS no admite esa tecla en un atajo")));
    }
    // El suyo de serie puede ser de los reservados: hace lo mismo que ya hacía esa tecla ahí.
    let de_serie = ORDENES.iter().find(|o| o.id == id).and_then(|o| o.atajo);
    let reservado = RESERVADOS.iter().find(|(r, _)| iguales(r, atajo));
    if let Some((_, quien)) = reservado.filter(|_| !de_serie.is_some_and(|a| iguales(a, atajo))) {
        return Err(No::porque(&tf!(
            "{} ya es {}",
            visible(atajo),
            crate::formato::minuscula(undaload_idioma::texto(quien))
        )));
    }
    let otro = puestos(p).find(|(suyo, _, a)| *suyo != id && iguales(a, atajo));
    match otro {
        Some((suyo, nombre, _)) => Err(No {
            texto: tf!("{} ya es «{nombre}», que lo perdería", visible(atajo)),
            de: Some((suyo, atajo.to_owned())),
        }),
        None => Ok(()),
    }
}

/// ¿Vale esa tecla sola para un mando del reproductor?
fn vale_sola(p: &Preferencias, id: &str, tecla: &str) -> Result<(), No> {
    let otro = MANDOS
        .iter()
        .find(|m| m.id != id && de_mando(p, m).eq_ignore_ascii_case(tecla));
    match otro {
        Some(m) => Err(No {
            texto: tf!(
                "{} ya es «{}», que la perdería",
                sola(tecla),
                undaload_idioma::texto(m.nombre).trim_end_matches('…')
            ),
            de: Some((m.id, tecla.to_owned())),
        }),
        None => Ok(()),
    }
}

/// Se ha pulsado uno en la ayuda: lo siguiente que se teclee es suyo. Volver a pulsarlo lo deja estar.
pub fn grabar(s: &mut State, id: &'static str) {
    let a = &mut s.llegar.atajos;
    a.no = None;
    a.movido = false;
    a.grabando = (a.grabando != Some(id)).then_some(id);
}

/// ¿Se está esperando una tecla? Solo con su cuadro delante.
#[must_use]
pub fn esperando(s: &State) -> Option<&'static str> {
    let suyo = matches!(s.dialogo, Some(Dialogo::Ayuda))
        || matches!(
            s.dialogo,
            Some(Dialogo::Llegar(super::Cuadro::DesdeCualquierApp))
        );
    s.llegar.atajos.grabando.filter(|_| suyo)
}

/// La tecla que se esperaba. Va antes que nada: mientras se graba, ⌘N no añade una descarga.
pub(crate) fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(id) = esperando(s) else {
        // Se cerró el cuadro sin contestar.
        if s.llegar.atajos.grabando.is_some() {
            s.llegar.atajos.grabando = None;
        }
        return false;
    };
    let suelta = ev.mods == rune::Mods::default();
    match ev.key {
        Key::Escape if suelta => {
            s.llegar.atajos.grabando = None;
            s.llegar.atajos.no = None;
            return true;
        }
        // Con el tabulador se va a «Ponerlo aquí» o a lo que sea, y al volver se sigue esperando.
        Key::Tab => {
            s.llegar.atajos.movido = true;
            return false;
        }
        _ if en_otra_cosa(s, tx, id, ev) => return false,
        Key::Backspace | Key::Delete if suelta => {
            poner(s, id, String::new());
            return true;
        }
        _ => {}
    }
    let fin = if es_mando(id).is_some() {
        if ev.mods.cmd || ev.mods.ctrl {
            Err(No::porque(t!("Aquí va una tecla sola, o con ⇧")))
        } else if let Some(una) = letra(ev) {
            let con_mayusculas = ev.mods.shift && !es_signo(&una);
            let tecla = format!(
                "{}{}",
                if con_mayusculas { "⇧" } else { "" },
                una.to_uppercase()
            );
            vale_sola(&s.preferencias, id, &tecla).map(|()| tecla)
        } else if ev.key == Key::Enter {
            Err(No::porque(t!("Intro es para los menús de los discos")))
        } else {
            return true;
        }
    } else {
        let Some(atajo) = pulsado(ev) else {
            return true;
        };
        vale(&s.preferencias, id, &atajo).map(|()| atajo)
    };
    match fin {
        Ok(nuevo) => poner(s, id, nuevo),
        Err(no) => s.llegar.atajos.no = Some(no),
    }
    true
}

/// El sitio en el que se escribe el atajo de cada cosa.
#[must_use]
pub fn sitio(id: &str) -> String {
    format!("atajo-{id}")
}

/// ¿Está el foco en otra cosa del cuadro? Entonces Intro y Espacio son suyos. «Desde cualquier app» se abre ya
/// esperando y con el foco en el botón de cerrar: hasta que no se mueve, lo que se teclee es el atajo. Intro no puede
/// serlo: cierra.
fn en_otra_cosa(s: &State, tx: &Tx, id: &str, ev: &KeyEvent) -> bool {
    let fuera = tx.focus_within("dialogo") && !tx.focus_within(&sitio(id));
    fuera && (id != DESDE_CUALQUIER_APP || s.llegar.atajos.movido || ev.key == Key::Enter)
}

fn poner(s: &mut State, id: &'static str, nuevo: String) {
    s.llegar.atajos.grabando = None;
    s.llegar.atajos.no = None;
    if id == DESDE_CUALQUIER_APP {
        super::desde_fuera::poner(s, nuevo);
        return;
    }
    let de_serie = ORDENES
        .iter()
        .find(|o| o.id == id)
        .map(|o| o.atajo.unwrap_or_default())
        .or_else(|| es_mando(id).map(|m| m.tecla))
        .unwrap_or_default();
    // El suyo de siempre no es un cambio.
    let igual = nuevo == de_serie || iguales(&nuevo, de_serie);
    runtime::preferir(s, |p| {
        if igual {
            p.atajos.remove(id);
        } else {
            p.atajos.insert(id.to_owned(), nuevo);
        }
    });
}

/// Se lo quita a quien lo tiene y se lo pone a este.
pub fn quitarselo(s: &mut State) {
    let (
        Some(id),
        Some(No {
            de: Some((otro, atajo)),
            ..
        }),
    ) = (s.llegar.atajos.grabando, s.llegar.atajos.no.clone())
    else {
        return;
    };
    poner(s, otro, String::new());
    poner(s, id, atajo);
}

/// ¿Está cambiado?
#[must_use]
pub fn cambiado(p: &Preferencias, id: &str) -> bool {
    p.atajos.contains_key(id)
}

/// Vuelve al de serie, si no lo tiene ya otra cosa.
pub fn de_serie(s: &mut State, id: &'static str) {
    let suyo = match es_mando(id) {
        Some(m) => vale_sola(&s.preferencias, id, m.tecla).map(|()| m.tecla),
        None => {
            let suyo = ORDENES.iter().find(|o| o.id == id).and_then(|o| o.atajo);
            match suyo {
                Some(a) => vale(&s.preferencias, id, a).map(|()| a),
                None => Ok(""),
            }
        }
    };
    match suyo {
        Ok(suyo) => poner(s, id, suyo.to_owned()),
        Err(no) => {
            s.llegar.atajos.grabando = Some(id);
            s.llegar.atajos.no = Some(no);
        }
    }
}

/// Todos, a los de serie.
pub fn todos_de_serie(s: &mut State) {
    s.llegar.atajos.grabando = None;
    s.llegar.atajos.no = None;
    runtime::preferir(s, |p| p.atajos.clear());
}

#[cfg(test)]
mod tests {
    use rune::Mods;

    use super::*;
    use crate::state::Pantalla;

    fn con_cmd(c: char, shift: bool) -> KeyEvent {
        KeyEvent {
            key: Key::Command(c),
            mods: Mods {
                cmd: true,
                shift,
                ..Mods::default()
            },
        }
    }

    fn en_la_ayuda() -> State {
        State {
            dialogo: Some(Dialogo::Ayuda),
            ..State::default()
        }
    }

    fn teclea(s: &mut State, ev: &KeyEvent) -> bool {
        tecla(s, ev, &mut Tx::default())
    }

    #[test]
    fn los_de_serie_no_chocan_entre_si_ni_con_macos() {
        let p = Preferencias::default();
        for o in ORDENES {
            if let Some(a) = o.atajo {
                assert_eq!(vale(&p, o.id, a), Ok(()), "{}", o.id);
            }
        }
        for m in MANDOS.iter().filter(|m| !m.tecla.is_empty()) {
            assert_eq!(vale_sola(&p, m.id, m.tecla), Ok(()), "{}", m.id);
        }
        for (r, _) in RESERVADOS {
            assert!(r.parse::<rune::Shortcut>().is_ok(), "{r}");
        }
    }

    #[test]
    fn se_cambia_en_todas_partes_a_la_vez() {
        let mut s = en_la_ayuda();
        grabar(&mut s, "anadir");
        assert!(teclea(&mut s, &con_cmd('y', true)));
        assert_eq!(esperando(&s), None);
        assert_eq!(
            visible_de(&s.preferencias, "anadir").as_deref(),
            Some("⇧⌘Y")
        );
        let menu = crate::ordenes::menus(Some(&s));
        let suyo = menu.iter().find(|i| i.item_id() == "anadir").expect("está");
        assert_eq!(
            suyo.key_equivalent_shortcut(),
            Some(&"shift+cmd+y".parse().expect("vale"))
        );
        // El de antes ya no hace nada y el nuevo sí.
        s.dialogo = None;
        let mut tx = Tx::default();
        crate::vista::tecla(&mut s, &con_cmd('n', false), &mut tx);
        assert!(s.dialogo.is_none(), "⌘N sigue añadiendo");
        crate::vista::tecla(&mut s, &con_cmd('y', true), &mut tx);
        assert!(matches!(s.dialogo, Some(Dialogo::Anadir { .. })));
    }

    #[test]
    fn mientras_se_graba_no_se_hace_lo_que_dice_la_tecla() {
        let mut s = en_la_ayuda();
        grabar(&mut s, "anadir");
        assert!(teclea(&mut s, &con_cmd('3', false)));
        assert_ne!(s.pantalla, Pantalla::Descargas);
        let no = s.llegar.atajos.no.clone().expect("choca");
        assert!(no.texto.contains("Descargas"), "{}", no.texto);
        assert_eq!(esperando(&s), Some("anadir"), "se puede probar otro");
        quitarselo(&mut s);
        assert_eq!(visible_de(&s.preferencias, "anadir").as_deref(), Some("⌘3"));
        assert_eq!(visible_de(&s.preferencias, "ver-descargas"), None);
        // Devolver el suyo a quien lo perdió avisa de que ahora es de otro.
        de_serie(&mut s, "ver-descargas");
        assert!(s.llegar.atajos.no.is_some());
        todos_de_serie(&mut s);
        assert!(s.preferencias.atajos.is_empty());
        assert_eq!(
            visible_de(&s.preferencias, "ver-descargas").as_deref(),
            Some("⌘3")
        );
    }

    #[test]
    fn lo_que_no_vale_se_dice() {
        let p = Preferencias::default();
        for (atajo, dice) in [
            ("y", "⌘ o ⌃"),
            ("alt+y", "⌘ o ⌃"),
            ("cmd+q", "salir"),
            ("cmd+v", "pegar"),
            ("cmd+left", "flechas"),
        ] {
            let no = vale(&p, "anadir", atajo).expect_err(atajo);
            assert!(no.texto.contains(dice), "{atajo}: {}", no.texto);
        }
        assert_eq!(vale(&p, DESDE_CUALQUIER_APP, "alt+space"), Ok(()));
        assert!(vale(&p, DESDE_CUALQUIER_APP, "a").is_err());
    }

    #[test]
    fn un_mando_del_reproductor_lleva_una_tecla_sola() {
        let mut s = en_la_ayuda();
        let letra = |c: &str, shift| KeyEvent {
            key: Key::Text(c.into()),
            mods: Mods {
                shift,
                ..Mods::default()
            },
        };
        grabar(&mut s, "cine-silencio");
        assert!(teclea(&mut s, &letra("f", false)));
        assert!(s.llegar.atajos.no.is_some(), "la F es la pantalla completa");
        assert!(teclea(&mut s, &letra("w", false)));
        assert_eq!(s.preferencias.atajos["cine-silencio"], "W");
        // Borrar lo deja sin ninguna.
        grabar(&mut s, "cine-silencio");
        assert!(teclea(&mut s, &KeyEvent::from(Key::Backspace)));
        assert_eq!(s.preferencias.atajos["cine-silencio"], "");
        // Escribir otra vez la suya no es un cambio.
        grabar(&mut s, "cine-silencio");
        assert!(teclea(&mut s, &letra("m", false)));
        assert!(!cambiado(&s.preferencias, "cine-silencio"));
    }

    #[test]
    fn cerrar_la_ayuda_deja_de_esperar() {
        let mut s = en_la_ayuda();
        grabar(&mut s, "anadir");
        s.dialogo = None;
        assert!(!teclea(&mut s, &con_cmd('y', true)));
        assert!(s.preferencias.atajos.is_empty() && s.llegar.atajos.grabando.is_none());
    }
}
