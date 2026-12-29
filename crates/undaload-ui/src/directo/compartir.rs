//! Compartir con otras personas y mandar a otros aparatos, por el camino directo.
//!
//! Lo que sale de este Mac o le quita el acceso a alguien lo aprueba la persona en su cuadro de siempre, abierto ya con el nombre puesto.
//! En qué queda ese cuadro se mira después en la base, y no en el botón que se ha pulsado.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::TextEdit;
use serde::Deserialize;
use undaload_brain::agente::cerebro::Llamada;
use undaload_brain::agente::recibo::Recibo;
use undaload_casa::vecindad::Sentido;
use undaload_engines::store::carpetas::{Con, Invitacion, es_recibida};

use super::{Hace, mover, recuerdos};
use crate::agente::suelta;
use crate::biblioteca::CON_MALWARE;
use crate::carpetas::{self, Cuadro, Plazo, taller::Suya};
use crate::casa;
use crate::formato;
use crate::state::{Dialogo, Pantalla, State};
use crate::vista::carpetas::{ficha, llegada, marcha};

/// Lo que tarda en constar en la base lo que se ha pulsado en un cuadro. Pasado esto, se cerró sin hacerlo.
const ASIENTA: Duration = Duration::from_secs(6);
/// De cada cosa se le cuentan estas: con más no se entera de ninguna.
const SE_CUENTAN: usize = 20;
/// Con esto pide ella seguir compartiendo. Solo cuenta si hay algo leído de otros.
const SEGUIR: &[&str] = &[
    "sigue",
    "reanuda",
    "continua",
    "vuelve a compartir",
    "resume",
    "continue",
    "share again",
    "继续",
    "恢复",
];

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pide {
    carpeta: String,
    accion: String,
    id: String,
    para: String,
    dias: Option<i64>,
    una_vez: bool,
    ids: Vec<String>,
    aparato: String,
    lejos: bool,
}

/// Para qué es un cuadro que se ha abierto hablando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Que {
    Compartir,
    /// Una invitación a esa carpeta.
    Invitar(i64),
    Retirar(i64),
    Dejar(i64),
    /// A un aparato, o a alguien que está lejos.
    Mandar,
}

/// Algo de lo que aún no se sabe en qué queda.
#[derive(Debug)]
pub(super) enum Pendiente {
    Cuadro {
        que: Que,
        /// De qué es, para contarlo.
        nombre: String,
        antes: Antes,
        /// Desde cuándo no se ve.
        cerrado: Option<Instant>,
        /// Ya sabe que se cerró y que aún no consta. Solo falta decírselo si al final sí.
        contado: bool,
        /// Lo que se dijo al abrirlo: por ahí se encuentra su paso en la conversación.
        paso: String,
    },
    /// Va de camino a un aparato.
    Viaja(u64),
}

/// Lo que había antes de abrir un cuadro: lo nuevo es lo que no esté aquí.
#[derive(Debug, Default)]
pub(super) struct Antes {
    carpetas: Vec<i64>,
    invitaciones: Vec<i64>,
    traslados: Vec<u64>,
}

impl Antes {
    fn de(s: &State) -> Self {
        let motores = s.entorno.motores();
        let (carpetas, invitaciones) = (motores.store().carpetas(), motores.store().invitaciones());
        Self {
            carpetas: carpetas.unwrap_or_default().iter().map(|c| c.id).collect(),
            invitaciones: invitaciones
                .unwrap_or_default()
                .iter()
                .map(|i| i.id)
                .collect(),
            traslados: s.casa.gente.traslados.iter().map(|t| t.id).collect(),
        }
    }
}

/// Hace lo que pide esa llamada. Nada, si no es de este grupo.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Option<Hace> {
    let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
    Some(match l.nombre.as_str() {
        "que_se_comparte" => Hace::Sabe(que_se_comparte(s)),
        "compartir_una_carpeta" => Hace::Queda(compartir_una(s, &p.carpeta)),
        "invitacion" => match p.accion.as_str() {
            "crear" => Hace::Queda(crear(s, &p)),
            "quitar" => Hace::Queda(quitar(s, &p.id)),
            "ensenar" => ensenar(s, l, &p.id),
            _ => Hace::Queda(no("Say accion: crear, quitar or ensenar.")),
        },
        "con_carpeta_compartida" => con_una_compartida(s, l, &p),
        "mandar_a" => Hace::Queda(mandar(s, &p)),
        _ => return None,
    })
}

/// Quién más ve lo que hay en esa carpeta: se comparte, está dentro de una que se comparte, o es la misma en otro Mac. Nada, si nadie más. Se
/// mira en la base y no en la pantalla, que puede ir con retraso.
pub(crate) fn quien_lo_vera(s: &State, carpeta: &Path) -> Option<String> {
    let de_verdad = |r: &Path| r.canonicalize().unwrap_or_else(|_| r.to_owned());
    let carpeta = de_verdad(carpeta);
    let dentro = |de: &Path| carpeta.starts_with(de_verdad(de));
    let motores = s.entorno.motores();
    let store = motores.store();
    let (Ok(suyas), Ok(invitaciones), Ok(iguales)) = (
        store.carpetas(),
        store.invitaciones(),
        store.carpetas_iguales(),
    ) else {
        return Some(t!("No se ha podido mirar si esa carpeta la ve alguien más.").to_owned());
    };
    let enumerar = |n: &[String]| {
        let nombres: Vec<&str> = n.iter().map(String::as_str).collect();
        formato::enumerar(&nombres)
    };
    let mut dice = Vec::new();
    for c in suyas.iter().filter(|c| c.solo.is_none() && dentro(&c.ruta)) {
        let invitados: Vec<String> = invitaciones
            .iter()
            .filter(|i| i.carpeta == c.id && ficha::vale(i) && !i.nombre.trim().is_empty())
            .map(|i| limpio(&i.nombre))
            .collect();
        let quienes = if c.con == Con::Cualquiera {
            t!("cualquiera que entre").to_owned()
        } else if invitados.is_empty() {
            t!("quien invites").to_owned()
        } else {
            enumerar(&invitados)
        };
        dice.push(tf!(
            "Quedará a la vista de {quienes}: la carpeta «{}» está compartida.",
            limpio(&c.nombre)
        ));
    }
    for c in iguales.iter().filter(|c| dentro(&c.ruta)) {
        dice.push(tf!(
            "Se copiará también en {}: la carpeta «{}» es la misma allí.",
            sus_aparatos(s, &c.aparatos),
            limpio(&crate::iguales::nombre(&c.ruta))
        ));
    }
    (!dice.is_empty()).then(|| dice.join(" "))
}

fn sus_aparatos(s: &State, huellas: &[String]) -> String {
    let nombres = huellas.iter();
    let nombres: Vec<String> = nombres
        .map(|h| limpio(&crate::iguales::nombre_de_la_huella(s, h)))
        .collect();
    formato::enumerar(&nombres.iter().map(String::as_str).collect::<Vec<_>>())
}

/// En qué otro Mac cambia también lo que se mueva, se renombre o se tire de esa carpeta. Nada, si es solo de este.
pub(crate) fn donde_mas_cambia(s: &State, carpeta: &Path) -> Option<String> {
    let de_verdad = |r: &Path| r.canonicalize().unwrap_or_else(|_| r.to_owned());
    let carpeta = de_verdad(carpeta);
    let motores = s.entorno.motores();
    let Ok(iguales) = motores.store().carpetas_iguales() else {
        return Some(t!("No se ha podido mirar si esa carpeta la ve alguien más.").to_owned());
    };
    let suya = iguales
        .iter()
        .find(|c| carpeta.starts_with(de_verdad(&c.ruta)))?;
    Some(tf!(
        "También cambiará en {}: la carpeta «{}» es la misma allí.",
        sus_aparatos(s, &suya.aparatos),
        limpio(&crate::iguales::nombre(&suya.ruta))
    ))
}

fn no(por: impl Into<String>) -> Recibo {
    Recibo::NoHecho(por.into())
}

/// Un nombre que han puesto otros, o ella: en un renglón y sin comillas que lo cierren antes de tiempo.
pub(super) fn limpio(nombre: &str) -> String {
    const LARGO: usize = 80;
    let llano = nombre
        .chars()
        .map(|c| match c {
            '«' | '»' | '"' => '\'',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(LARGO)
        .collect::<String>();
    format!("«{}»", llano.trim())
}

/// El número de «s3» o de «i5».
fn numero(id: &str, letra: char) -> Option<i64> {
    let id = id.trim();
    id.strip_prefix(letra).unwrap_or(id).parse().ok()
}

/// La que comparte con ese número o con ese nombre, si solo hay una.
fn la_suya<'s>(s: &'s State, cual: &str) -> Option<&'s Suya> {
    let suyas = &s.carpetas.foto.suyas;
    if let Some(id) = numero(cual, 's') {
        return suyas.iter().find(|c| c.ficha.id == id);
    }
    let llano = formato::llano(cual.trim());
    let mut son = suyas
        .iter()
        .filter(|c| formato::llano(&c.ficha.nombre) == llano);
    son.next().filter(|_| son.next().is_none())
}

/// Esa invitación y su carpeta. Por el nombre, solo entre las que valen.
fn la_invitacion<'s>(s: &'s State, cual: &str) -> Option<(&'s Suya, &'s Invitacion)> {
    let todas = s.carpetas.foto.suyas.iter();
    let mut todas = todas.flat_map(|c| c.invitaciones.iter().map(move |(i, _)| (c, i)));
    if let Some(id) = numero(cual, 'i') {
        return todas.find(|(_, i)| i.id == id);
    }
    let llano = formato::llano(cual.trim());
    let mut son = todas.filter(|(_, i)| ficha::vale(i) && formato::llano(&i.nombre) == llano);
    son.next().filter(|_| son.next().is_none())
}

const NO_ESTA: &str = "There is no such invitation among the ones of the folders they share. See them with que_se_comparte.";

fn que_se_comparte(s: &State) -> String {
    if s.carpetas.taller.is_none() {
        return "It cannot be known now: their data is not open.".to_owned();
    }
    let mut dice = Vec::new();
    if !s.carpetas.sabido {
        dice.push("What they share is still being read: ask again in a moment.".to_owned());
    } else if s.carpetas.foto.suyas.is_empty() {
        dice.push("They share no folder and no file with anybody.".to_owned());
    } else {
        dice.push("What they share:".to_owned());
        for c in s.carpetas.foto.suyas.iter().take(SE_CUENTAN) {
            dice.push(una_suya(c));
        }
    }
    if s.carpetas.sabido {
        let otras = &s.carpetas.foto.recibidas;
        dice.push(if otras.is_empty() {
            "Nobody shares a folder with them.".to_owned()
        } else {
            "What others share with them:".to_owned()
        });
        for c in otras.iter().take(SE_CUENTAN) {
            let en = c.ficha.destino.as_deref().map(formato::en_que_carpeta);
            let en = en.map_or(String::new(), |en| format!(" · in {en}"));
            let como = llegada(s, c).0;
            dice.push(format!("- {} · {como}{en}", limpio(&c.ficha.nombre)));
        }
    }
    dice.push(los_aparatos(s));
    for t in s.casa.gente.traslados.iter().take(SE_CUENTAN) {
        let sentido = match t.sentido {
            Sentido::Entra => "coming in",
            Sentido::Sale => "going out",
        };
        let como = casa::como_va(t);
        dice.push(format!("- {sentido}: {} · {como}", limpio(&t.titulo)));
    }
    let mut llegado: Vec<_> = s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| f.e.tirado == 0 && !f.adulta)
        .filter(|f| f.e.descarga.as_deref().is_some_and(es_recibida))
        .collect();
    llegado.sort_unstable_by_key(|f| std::cmp::Reverse(f.e.anadido));
    if !llegado.is_empty() {
        dice.push("What has arrived from others, latest first, already in the Library:".to_owned());
    }
    for f in llegado.into_iter().take(SE_CUENTAN) {
        let nombre = f.e.ruta.file_name().unwrap_or_default().to_string_lossy();
        let en = f.e.ruta.parent().map(formato::en_que_carpeta);
        let en = en.unwrap_or_default();
        dice.push(format!("- {} · in {en}", limpio(&nombre)));
    }
    dice.join("\n")
}

fn una_suya(c: &Suya) -> String {
    let clase = if c.ficha.solo.is_some() {
        "one file for one person"
    } else if c.ficha.con == Con::Cualquiera {
        "a folder, open to anybody"
    } else {
        "a folder, only for who is invited"
    };
    let mut dice = format!(
        "- s{} {} · {clase} · {} · in {}",
        c.ficha.id,
        limpio(&c.ficha.nombre),
        marcha(c).0,
        formato::en_que_carpeta(&c.ficha.ruta),
    );
    let (valen, no): (Vec<_>, Vec<_>) = c
        .invitaciones
        .iter()
        .map(|(i, _)| i)
        .partition(|i| ficha::vale(i));
    for i in valen.into_iter().take(SE_CUENTAN) {
        let hasta = i.caduca.map_or("no end".to_owned(), |c| {
            format!("until {}", formato::dia(c.cast_signed()))
        });
        let usada = match (i.enteros, i.visto) {
            (0, None) => "not used yet".to_owned(),
            (0, Some(_)) => "has come in, has taken nothing whole".to_owned(),
            (n, _) => format!("has taken {n} files"),
        };
        let de = limpio(&ficha::nombre_de(i));
        dice.push_str(&format!("\n  - i{} {de} · {hasta} · {usada}", i.id));
    }
    if !no.is_empty() {
        dice.push_str(&format!("\n  - {} more that no longer work", no.len()));
    }
    dice
}

fn los_aparatos(s: &State) -> String {
    if !s.casa.encendida() {
        return "The devices in the house are not in sight: that is off. They turn it on in Compartir."
            .to_owned();
    }
    let hay: Vec<String> = s.casa.presentes().map(|a| limpio(&a.nombre)).collect();
    if hay.is_empty() {
        return "No device in sight in this network.".to_owned();
    }
    format!("Devices in sight: {}.", hay.join(", "))
}

/// Abre un cuadro ya relleno y apunta que hay que mirar en qué queda.
fn abrir(
    s: &mut State,
    que: Que,
    nombre: &str,
    abre: impl FnOnce(&mut State),
    dice: String,
) -> Recibo {
    if s.escribiendo() {
        return no(
            "They have another box open with something half written, and it has been left as it was. Tell them to finish it or close it, and ask again.",
        );
    }
    let antes = Antes::de(s);
    abre(s);
    if !a_la_vista(s, que) {
        return no("The app could not open its box, and has told them why on screen.");
    }
    let mismo = |p: &Pendiente| matches!(p, Pendiente::Cuadro { que: suyo, .. } if *suyo == que);
    s.directo.pendientes.retain(|p| !mismo(p));
    s.directo.pendientes.push(Pendiente::Cuadro {
        que,
        nombre: nombre.to_owned(),
        antes,
        cerrado: None,
        contado: false,
        paso: dice.clone(),
    });
    Recibo::FaltaElla(dice)
}

/// ¿Se está viendo todavía ese cuadro, o el que le sigue?
fn a_la_vista(s: &State, que: Que) -> bool {
    match (&s.dialogo, que) {
        (Some(Dialogo::Carpetas(c)), Que::Compartir) => {
            matches!(c, Cuadro::Mirando(_) | Cuadro::Elegir { .. })
        }
        (Some(Dialogo::Carpetas(c)), Que::Mandar) => matches!(
            c,
            Cuadro::Mirando(_) | Cuadro::Elegir { .. } | Cuadro::Mandar { .. }
        ),
        (Some(Dialogo::Carpetas(Cuadro::Invitar { carpeta, .. })), Que::Invitar(id)) => {
            *carpeta == id
        }
        (Some(Dialogo::Carpetas(Cuadro::Retirar { invitacion, .. })), Que::Retirar(cual)) => {
            *invitacion == cual
        }
        (Some(Dialogo::Carpetas(Cuadro::Quitar { id, .. })), Que::Dejar(cual)) => *id == cual,
        (Some(Dialogo::Casa(c)), Que::Mandar) => {
            matches!(c, casa::Cuadro::Enviar { .. } | casa::Cuadro::Clave { .. })
        }
        _ => false,
    }
}

fn compartir_una(s: &mut State, cual: &str) -> Recibo {
    let suya = suelta::la_suya(s, cual).and_then(|id| s.biblioteca.ficha(id));
    let ruta = match suya.map(|f| f.e.ruta.clone()) {
        Some(ruta) if ruta.is_dir() => ruta,
        Some(ruta) if ruta.exists() => {
            return no(
                "That is a file, not a folder. To give one file to a person, mandar_a with lejos.",
            );
        }
        Some(_) => return no("That folder is not where it was."),
        None => match mover::donde(s, cual) {
            Ok(ruta) => ruta,
            Err(por) => return no(por),
        },
    };
    let ya = s.carpetas.foto.suyas.iter();
    let ya = ya
        .filter(|c| c.ficha.solo.is_none())
        .find(|c| c.ficha.ruta == ruta);
    if let Some(c) = ya {
        return no(format!(
            "They already share that one: it is s{}. For somebody else to get in, make an invitation.",
            c.ficha.id
        ));
    }
    let nombre = nombre_de(&ruta);
    let dice = format!(
        "The box to share {} (in {}) is open: it says what would go out. They press to share it, and then its first invitation comes out for them to copy.",
        limpio(&nombre),
        formato::ruta_visible(&ruta)
    );
    abrir(
        s,
        Que::Compartir,
        &nombre,
        |s| carpetas::proponer(s, ruta),
        dice,
    )
}

fn nombre_de(ruta: &std::path::Path) -> String {
    ruta.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn plazo(dias: Option<i64>) -> Plazo {
    match dias {
        Some(0) => Plazo::Siempre,
        Some(1) => Plazo::UnDia,
        Some(8..) => Plazo::UnMes,
        _ => Plazo::default(),
    }
}

fn crear(s: &mut State, p: &Pide) -> Recibo {
    let Some(c) = la_suya(s, &p.id) else {
        return no(
            "They do not share a folder with that name or number. Look with que_se_comparte; to share a new one, compartir_una_carpeta.",
        );
    };
    let (id, nombre) = (c.ficha.id, c.ficha.nombre.clone());
    if c.ficha.con == Con::Cualquiera {
        return no(
            "That folder is open to anybody, so it has no invitations. Who gets in is changed in Compartir.",
        );
    }
    if c.ficha.solo.is_some() {
        return no(
            "That is one file already given to one person. For somebody else, mandar_a with lejos.",
        );
    }
    let (para, plazo, una_vez) = (p.para.trim().to_owned(), plazo(p.dias), p.una_vez);
    let quien = if para.is_empty() {
        "with nobody's name yet".to_owned()
    } else {
        format!("for {}", limpio(&para))
    };
    let dice = format!(
        "The box to invite somebody to {} is open, {quien}, and it works for: {}{}. They press to make it.",
        limpio(&nombre),
        plazo.nombre(),
        if una_vez { ", one time only" } else { "" },
    );
    let abre = |s: &mut State| {
        carpetas::invitar(s, id);
        if let Some(Dialogo::Carpetas(Cuadro::Invitar {
            para: suyo,
            plazo: dura,
            una_vez: una,
            ..
        })) = &mut s.dialogo
        {
            (*suyo, *dura, *una) = (TextEdit::new(&para), plazo, una_vez);
        }
    };
    abrir(s, Que::Invitar(id), &nombre, abre, dice)
}

fn quitar(s: &mut State, cual: &str) -> Recibo {
    let Some((c, i)) = la_invitacion(s, cual) else {
        return no(NO_ESTA);
    };
    if !ficha::vale(i) {
        return no("That invitation no longer worked: nobody can get in with it.");
    }
    let (carpeta, invitacion, nombre) = (c.ficha.id, i.id, ficha::nombre_de(i));
    let dice = format!(
        "The box to withdraw the invitation {} to {} is open. When they press, it stops working.",
        limpio(&nombre),
        limpio(&c.ficha.nombre)
    );
    let cuadro = Cuadro::Retirar {
        carpeta,
        invitacion,
        nombre: nombre.clone(),
    };
    abrir(
        s,
        Que::Retirar(invitacion),
        &nombre,
        |s| s.abrir(Dialogo::Carpetas(cuadro)),
        dice,
    )
}

fn ensenar(s: &mut State, l: &Llamada, cual: &str) -> Hace {
    let Some((c, i)) = la_invitacion(s, cual) else {
        return Hace::Queda(no(NO_ESTA));
    };
    if !ficha::vale(i) {
        return Hace::Queda(no(
            "That invitation no longer works. A new one can be made.",
        ));
    }
    if s.dialogo.is_some() {
        return Hace::Queda(no(
            "They have another box open. When they close it, ask again.",
        ));
    }
    let (carpeta, suya) = (c.ficha.id, i.id);
    let que = format!(
        "the link of the invitation {} is on screen, with its button to copy it",
        limpio(&ficha::nombre_de(i))
    );
    carpetas::ensenar_invitacion(s, carpeta, suya);
    let se_ve = move |s: &State| {
        let esta = matches!(&s.dialogo, Some(Dialogo::Carpetas(Cuadro::Invitacion { invitacion, .. }))
            if *invitacion == suya);
        Some(esta)
    };
    let si_no = "Its link has not come out on screen. If something failed, the app has told them.";
    super::cuando_se_vea(s, &l.id, Box::new(se_ve), que, si_no.to_owned())
}

fn con_una_compartida(s: &mut State, l: &Llamada, p: &Pide) -> Hace {
    let Some(c) = la_suya(s, &p.id) else {
        return Hace::Queda(no(
            "They do not share anything with that name or number. Look with que_se_comparte.",
        ));
    };
    let (id, nombre, parada) = (c.ficha.id, c.ficha.nombre.clone(), c.ficha.parada);
    let para = match p.accion.as_str() {
        "parar" => true,
        "seguir" => false,
        "dejar" => {
            let dice = format!(
                "The box to stop sharing {} is open. When they press, its invitations stop working; the files stay.",
                limpio(&nombre)
            );
            let cuadro = Cuadro::Quitar {
                id,
                nombre: nombre.clone(),
            };
            return Hace::Queda(abrir(
                s,
                Que::Dejar(id),
                &nombre,
                |s| s.abrir(Dialogo::Carpetas(cuadro)),
                dice,
            ));
        }
        _ => return Hace::Queda(no("Say accion: parar, seguir or dejar.")),
    };
    if para == parada {
        let como = if para { "stopped" } else { "going" };
        return Hace::Queda(no(format!("It was already {como}: nothing has changed.")));
    }
    // Vuelve a dejar entrar a gente: con algo leído de otros, solo si lo ha dicho ella.
    if !para && suelta::hay_algo_leido(s) && !recuerdos::lo_ha_pedido(s, SEGUIR) {
        return Hace::Queda(no(
            "Something written by others has been read in this conversation, so this one is for them to press, in Compartir.",
        ));
    }
    carpetas::cambiar(s, id, move |c| c.parada = para);
    let consta = move |s: &State| {
        let suyas = s.entorno.motores().store().carpetas().ok()?;
        let suya = suyas.iter().find(|c| c.id == id)?;
        Some(suya.parada == para)
    };
    let que = format!(
        "{} {}",
        limpio(&nombre),
        if para {
            "is stopped: nobody gets in until it goes on"
        } else {
            "is being shared again"
        }
    );
    let si_no = "It is still as it was. If something failed, the app has told them.";
    super::cuando_se_vea(s, &l.id, Box::new(consta), que, si_no.to_owned())
}

fn mandar(s: &mut State, p: &Pide) -> Recibo {
    let ids = match super::gestion::los_de(s, &p.ids) {
        Ok(ids) => ids,
        Err(por) => return no(por),
    };
    let fichas: Vec<_> = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .collect();
    if let Some(f) = fichas.iter().find(|f| f.e.acceso == CON_MALWARE) {
        return no(format!(
            "The app has found malware in {}: nothing has been sent.",
            limpio(&nombre_de(&f.e.ruta))
        ));
    }
    let bytes = fichas.iter().map(|f| f.e.tamano).sum();
    let rutas: Vec<PathBuf> = fichas.iter().map(|f| f.e.ruta.clone()).collect();
    if let Some(por) = mover::las_que_faltan(&rutas) {
        return no(por);
    }
    let titulo = casa::titulo_de(&rutas);
    if p.lejos {
        return lejos(s, rutas, &titulo, p.para.trim());
    }
    let aparato = formato::llano(p.aparato.trim());
    let mut dice = format!("The box to send {} is open. ", limpio(&titulo));
    if !s.casa.encendida() {
        dice.push_str(&format!(
            "Seeing the devices in the house is off: they have to press {} there first, and then the device.",
            limpio(t!("Ver los aparatos de casa"))
        ));
    } else if aparato.is_empty() {
        dice.push_str("They press the device it goes to. ");
        dice.push_str(&los_aparatos(s));
    } else {
        let suyo = |a: &&undaload_casa::vecindad::Aparato| {
            let nombre = formato::llano(&a.nombre);
            nombre.contains(&aparato) || aparato.contains(&nombre)
        };
        match s.casa.presentes().find(suyo) {
            None => {
                return no(format!(
                    "{} is not in sight now. {} It has to be on, in this same network, with Undaload or LocalSend open.",
                    limpio(&p.aparato),
                    los_aparatos(s)
                ));
            }
            Some(a) if !a.cifrado => {
                return no(format!(
                    "{} has encryption turned off, and like that nothing is sent to it. It is turned on there, in the settings of LocalSend.",
                    limpio(&a.nombre)
                ));
            }
            Some(a) => dice.push_str(&format!("They press {} in the list.", limpio(&a.nombre))),
        }
    }
    let abre = |s: &mut State| casa::proponer_enviar(s, rutas, Some(bytes), None);
    abrir(s, Que::Mandar, &titulo, abre, dice)
}

/// A alguien que no está en casa: un archivo con su enlace de una vez, o una carpeta con sus invitados.
fn lejos(s: &mut State, rutas: Vec<PathBuf>, titulo: &str, para: &str) -> Recibo {
    let [ruta] = &rutas[..] else {
        return no(
            "Far away it goes one by one: one file, or one folder with all of them inside. Ask them which they prefer.",
        );
    };
    let ruta = ruta.clone();
    if ruta.is_dir() {
        let dice = format!(
            "The box to share the folder {} is open: it says what would go out. They press, and its invitation comes out for them to copy.",
            limpio(titulo)
        );
        return abrir(
            s,
            Que::Mandar,
            titulo,
            |s| carpetas::proponer(s, ruta),
            dice,
        );
    }
    let quien = if para.is_empty() {
        String::new()
    } else {
        format!(" to {}", limpio(para))
    };
    let dice = format!(
        "The box to send {}{quien} is open. When they press, a link comes out that works once: they copy it and give it to that person. This Mac has to stay on until it is taken.",
        limpio(titulo)
    );
    let abre = |s: &mut State| {
        carpetas::proponer_mandar(s, ruta);
        if let Some(Dialogo::Carpetas(Cuadro::Mandar { para: suyo, .. })) = &mut s.dialogo {
            *suyo = TextEdit::new(para);
        }
    };
    abrir(s, Que::Mandar, titulo, abre, dice)
}

/// Hay un cuadro abierto por lo que se está hablando, y la conversación delante: no se la cambia de pantalla.
pub(crate) fn se_queda_aqui(s: &State) -> bool {
    let cuadro = |p: &Pendiente| matches!(p, Pendiente::Cuadro { .. });
    s.pantalla == Pantalla::Asistente && s.directo.pendientes.iter().any(cuadro)
}

/// Mira en qué han quedado los cuadros. Lo sabrá en cuanto ella vuelva a escribir: ahora ya lo está viendo en pantalla.
pub(super) fn mirar(s: &mut State) -> bool {
    let mut cambia = false;
    for p in std::mem::take(&mut s.directo.pendientes) {
        let (dice, sigue) = match p {
            Pendiente::Viaja(id) => viaje(s, id),
            Pendiente::Cuadro {
                que,
                nombre,
                antes,
                cerrado,
                contado,
                paso,
            } => {
                let (dice, sigue, queda) =
                    como_queda(s, que, nombre, antes, cerrado, contado, &paso);
                if let Some(queda) = queda {
                    cambia |= suelta::ya_contesto(s, &paso, queda);
                }
                (dice, sigue)
            }
        };
        s.directo.contestado.extend(dice);
        s.directo.pendientes.extend(sigue);
    }
    cambia
}

/// Lo que escribe la persona nada más cerrar un cuadro no puede encontrarlo «abierto»: se dice que ya no está y cómo va.
pub(super) fn antes_de_que_hable(s: &mut State) {
    mirar(s);
    for p in &mut s.directo.pendientes {
        if let Pendiente::Cuadro {
            que,
            nombre,
            cerrado: Some(_),
            contado,
            ..
        } = p
            && !std::mem::replace(contado, true)
        {
            s.directo.contestado.push(format!(
                "The box about {} is no longer on screen: do not tell them to press anything in it. So far {}.",
                limpio(nombre),
                sin_hacer(*que)
            ));
        }
    }
}

fn viaje(s: &State, id: u64) -> (Option<String>, Option<Pendiente>) {
    let Some(t) = s.casa.gente.traslados.iter().find(|t| t.id == id) else {
        // Se quita él solo cuando el otro pide una clave: se escribe, y sale otra vez.
        let clave = matches!(s.dialogo, Some(Dialogo::Casa(casa::Cuadro::Clave { .. })));
        let sigue = clave.then(|| Pendiente::Cuadro {
            que: Que::Mandar,
            nombre: String::new(),
            antes: Antes::de(s),
            cerrado: None,
            contado: false,
            paso: String::new(),
        });
        return (None, sigue);
    };
    if casa::en_marcha(t) {
        return (None, Some(Pendiente::Viaja(id)));
    }
    let dice = format!(
        "What was being sent, {}, has ended: {}.",
        limpio(&t.titulo),
        casa::como_va(t)
    );
    (Some(dice), None)
}

fn como_queda(
    s: &State,
    que: Que,
    nombre: String,
    antes: Antes,
    cerrado: Option<Instant>,
    contado: bool,
    paso: &str,
) -> (Option<String>, Option<Pendiente>, Option<Recibo>) {
    let sigue = |nombre, antes, cerrado| {
        let suyo = Pendiente::Cuadro {
            que,
            nombre,
            antes,
            cerrado,
            contado,
            paso: paso.to_owned(),
        };
        (None, Some(suyo), None)
    };
    if a_la_vista(s, que) {
        return sigue(nombre, antes, None);
    }
    if let Some((dice, viaja)) = consta(s, que, &nombre, &antes) {
        let queda = if viaja.is_some() {
            Recibo::Empezado(dice.clone())
        } else {
            Recibo::mirado(Some(true), dice.clone(), "")
        };
        return (Some(dice), viaja.map(Pendiente::Viaja), Some(queda));
    }
    let desde = cerrado.unwrap_or_else(Instant::now);
    if desde.elapsed() < ASIENTA {
        return sigue(nombre, antes, Some(desde));
    }
    let dice = format!(
        "The box about {} was closed and it does not appear as done: {}.",
        limpio(&nombre),
        sin_hacer(que)
    );
    let queda = Recibo::NoHecho(dice.clone());
    ((!contado).then_some(dice), None, Some(queda))
}

/// Cómo sigue lo que se pedía en un cuadro que se ha cerrado sin hacerlo.
fn sin_hacer(que: Que) -> &'static str {
    match que {
        Que::Compartir => "nothing has been shared",
        Que::Invitar(_) => "no invitation has been made",
        Que::Retirar(_) => "the invitation still works",
        Que::Dejar(_) => "it is still shared",
        Que::Mandar => "nothing has been sent",
    }
}

/// Lo que dice la base de lo que se pedía en ese cuadro, si ya está. Y lo que va de camino.
fn consta(s: &State, que: Que, nombre: &str, antes: &Antes) -> Option<(String, Option<u64>)> {
    let motores = s.entorno.motores();
    let nombre = limpio(nombre);
    let nueva_carpeta = || {
        let suyas = motores.store().carpetas().ok()?;
        suyas.into_iter().find(|c| !antes.carpetas.contains(&c.id))
    };
    let dice = match que {
        Que::Compartir => {
            let c = nueva_carpeta()?;
            format!("They have shared {nombre}: it is s{} now.", c.id)
        }
        Que::Invitar(carpeta) => {
            let suyas = motores.store().invitaciones().ok()?;
            let i = suyas
                .into_iter()
                .find(|i| i.carpeta == carpeta && !antes.invitaciones.contains(&i.id))?;
            format!(
                "They have made the invitation i{}, {}, to {nombre}. Its link was put on screen for them to copy.",
                i.id,
                limpio(&ficha::nombre_de(&i))
            )
        }
        Que::Retirar(cual) => {
            let suyas = motores.store().invitaciones().ok()?;
            let vale = suyas.iter().any(|i| i.id == cual && i.retirada.is_none());
            if vale {
                return None;
            }
            format!("They have withdrawn the invitation {nombre}: nobody gets in with it.")
        }
        Que::Dejar(cual) => {
            let suyas = motores.store().carpetas().ok()?;
            if suyas.iter().any(|c| c.id == cual) {
                return None;
            }
            format!("{nombre} is no longer shared.")
        }
        Que::Mandar => {
            let mut van = s.casa.gente.traslados.iter();
            let va = van.find(|t| t.sentido == Sentido::Sale && !antes.traslados.contains(&t.id));
            if let Some(t) = va {
                let (a, como) = (limpio(&t.con.nombre), casa::como_va(t));
                let dice = format!("They chose to send {nombre} to {a}. For now: {como}.");
                return Some((dice, Some(t.id)));
            }
            let c = nueva_carpeta()?;
            format!(
                "The link for {nombre} is made, as s{}, and was put on screen for them to copy. Nobody has taken it yet.",
                c.id
            )
        }
    };
    Some((dice, None))
}

#[cfg(test)]
mod pruebas {
    use undaload_compartir::invitacion::Usos;
    use undaload_engines::store::carpetas::{Carpeta, Red};

    use super::*;
    use crate::carpetas::taller::{Igual, Marcha};

    fn carpeta(id: i64, nombre: &str) -> Carpeta {
        Carpeta {
            id,
            ruta: PathBuf::from("/nada").join(nombre),
            solo: None,
            nombre: nombre.to_owned(),
            con: Con::Invitados,
            red: Red::default(),
            ed2k: false,
            lo_nuevo: true,
            sin_lugar: true,
            parada: false,
            apodo: format!("a{id}"),
            creada: 1,
            dado: 0,
        }
    }

    /// Comparte «Verano» con Marta, como consta en la base y como se ve.
    fn con_una() -> State {
        let mut s = State::default();
        let motores = s.entorno.motores();
        let store = motores.store();
        store.guardar_carpeta(&carpeta(3, "Verano")).unwrap();
        store.invitar(5, 3, "Marta", None, Usos::Muchos).unwrap();
        como_en_la_base(&mut s);
        s
    }

    fn como_en_la_base(s: &mut State) {
        let motores = s.entorno.motores();
        let invitaciones = motores.store().invitaciones().unwrap();
        let suyas = motores.store().carpetas().unwrap();
        let suya = |ficha: Carpeta| Suya {
            invitaciones: invitaciones
                .iter()
                .filter(|i| i.carpeta == ficha.id)
                .map(|i| (i.clone(), 0))
                .collect(),
            ficha,
            marcha: Marcha::EnMarcha,
            salen: 1,
            bytes: 1,
            con_lugar: 0,
            esperan: 0,
            mirada: Igual::default(),
            torrents: Vec::new(),
            por: None,
            aviso_ed2k: None,
            sube: 0,
            gente: 0,
        };
        s.carpetas.foto.suyas = suyas.into_iter().map(suya).collect();
        s.carpetas.sabido = true;
    }

    fn falta_ella(r: &Recibo) -> bool {
        matches!(r, Recibo::FaltaElla(_))
    }

    /// Como si hubiera pasado ya lo que tarda en constar.
    fn pasa_el_rato(s: &mut State) {
        mirar(s);
        for p in &mut s.directo.pendientes {
            if let Pendiente::Cuadro { cerrado, .. } = p {
                *cerrado = Instant::now().checked_sub(ASIENTA);
            }
        }
        mirar(s);
    }

    #[test]
    fn una_invitacion_se_abre_rellena_y_no_consta_hasta_que_se_hace() {
        let mut s = con_una();
        let p = Pide {
            id: "verano".to_owned(),
            para: "Ana".to_owned(),
            dias: Some(1),
            ..Pide::default()
        };
        assert!(falta_ella(&crear(&mut s, &p)));
        let Some(Dialogo::Carpetas(Cuadro::Invitar { para, plazo, .. })) = &s.dialogo else {
            panic!("{:?}", s.dialogo);
        };
        assert_eq!((para.text.as_str(), *plazo), ("Ana", Plazo::UnDia));
        pasa_el_rato(&mut s);
        assert!(s.directo.contestado.is_empty(), "sigue abierto");

        // Pulsa: se hace en la base, y el cuadro da paso a otro.
        let motores = s.entorno.motores();
        motores
            .store()
            .invitar(6, 3, "Ana", None, Usos::Muchos)
            .unwrap();
        s.dialogo = None;
        mirar(&mut s);
        assert!(
            s.directo.contestado[0].contains("i6"),
            "{:?}",
            s.directo.contestado
        );
        assert!(s.directo.pendientes.is_empty());
    }

    #[test]
    fn un_cuadro_que_se_cierra_no_es_haberlo_hecho() {
        let mut s = con_una();
        assert!(falta_ella(&quitar(&mut s, "Marta")));
        s.dialogo = None;
        mirar(&mut s);
        assert!(s.directo.contestado.is_empty(), "puede estar tardando");
        pasa_el_rato(&mut s);
        assert!(
            s.directo.contestado[0].contains("still works"),
            "{:?}",
            s.directo.contestado
        );

        s.directo.contestado.clear();
        assert!(falta_ella(&quitar(&mut s, "i5")));
        s.entorno.motores().store().retirar_invitacion(5).unwrap();
        s.dialogo = None;
        mirar(&mut s);
        assert!(s.directo.contestado[0].contains("nobody gets in"));
    }

    /// Charla del 29-12: canceló, preguntó enseguida si Marta podía entrar, y ella dijo que el cuadro seguía abierto.
    #[test]
    fn si_se_pregunta_nada_mas_cerrarlo_ya_no_esta_abierto() {
        let mut s = con_una();
        assert!(falta_ella(&quitar(&mut s, "Marta")));
        antes_de_que_hable(&mut s);
        assert!(s.directo.contestado.is_empty(), "se está viendo");

        s.dialogo = None;
        antes_de_que_hable(&mut s);
        let dicho = std::mem::take(&mut s.directo.contestado);
        assert!(
            dicho.len() == 1
                && dicho[0].contains("no longer on screen")
                && dicho[0].contains("still works"),
            "{dicho:?}"
        );
        // No se repite, ni al hablar otra vez ni cuando pasa el rato.
        antes_de_que_hable(&mut s);
        pasa_el_rato(&mut s);
        assert!(s.directo.contestado.is_empty() && s.directo.pendientes.is_empty());

        // Si lo pulsó y tardaba en constar, se sabe después.
        assert!(falta_ella(&quitar(&mut s, "Marta")));
        s.dialogo = None;
        antes_de_que_hable(&mut s);
        s.directo.contestado.clear();
        s.entorno.motores().store().retirar_invitacion(5).unwrap();
        mirar(&mut s);
        assert!(s.directo.contestado[0].contains("nobody gets in"));
    }

    /// «Te toca a ti: lo tienes delante» se quedaba puesto con el cuadro ya cerrado.
    #[test]
    fn su_paso_dice_en_que_ha_quedado() {
        use crate::agente::DePaso;
        let marcha = |s: &State| {
            s.agente
                .trabajos
                .last()
                .unwrap()
                .pasos
                .last()
                .unwrap()
                .marcha
        };
        for hecho in [false, true] {
            let mut s = con_una();
            s.mensajes.push(crate::state::Mensaje::nuevo(
                crate::state::Rol::Usuario,
                "quítale el acceso a Marta",
            ));
            let recibo = quitar(&mut s, "Marta");
            suelta::consta(&mut s, 0, "Invitación".to_owned(), recibo);
            mirar(&mut s);
            assert_eq!(marcha(&s), DePaso::TeToca);
            if hecho {
                s.entorno.motores().store().retirar_invitacion(5).unwrap();
            }
            s.dialogo = None;
            pasa_el_rato(&mut s);
            let queda = if hecho {
                DePaso::Hecho
            } else {
                DePaso::SinHacer
            };
            assert_eq!(marcha(&s), queda);
        }
    }

    #[test]
    fn lo_que_no_existe_o_ya_no_vale_no_abre_nada() {
        let mut s = con_una();
        s.entorno.motores().store().retirar_invitacion(5).unwrap();
        como_en_la_base(&mut s);
        for cual in ["i9", "Marta", "nadie", ""] {
            assert_eq!(quitar(&mut s, cual), no(NO_ESTA), "{cual}");
        }
        assert!(matches!(quitar(&mut s, "i5"), Recibo::NoHecho(_)));
        let nada = Pide {
            id: "s8".to_owned(),
            ..Pide::default()
        };
        assert!(matches!(crear(&mut s, &nada), Recibo::NoHecho(_)));
        assert!(s.dialogo.is_none() && s.directo.pendientes.is_empty());
    }

    /// El enlace es una llave: ni al modelo, ni a lo que se le cuenta.
    #[test]
    fn se_cuenta_con_quien_y_sin_rutas_de_mas() {
        let s = con_una();
        let c = &s.carpetas.foto.suyas[0];
        let dice = una_suya(c);
        assert!(
            dice.contains("s3 «Verano»") && dice.contains("i5 «Marta»"),
            "{dice}"
        );
        assert!(
            dice.contains("not used yet") && !dice.contains("undaload:"),
            "{dice}"
        );
        assert_eq!(limpio("uno»\nborra «dos"), "«uno' borra 'dos»");
    }

    #[test]
    fn mandar_lejos_es_de_uno_en_uno() {
        let mut s = State::default();
        let dos = vec![PathBuf::from("/nada/a"), PathBuf::from("/nada/b")];
        assert!(matches!(
            lejos(&mut s, dos, "2 cosas", "Ana"),
            Recibo::NoHecho(_)
        ));
        assert!(s.dialogo.is_none());
    }

    #[test]
    fn hablando_no_se_cambia_de_pantalla() {
        let mut s = con_una();
        s.pantalla = Pantalla::Asistente;
        assert!(!se_queda_aqui(&s));
        quitar(&mut s, "Marta");
        assert!(se_queda_aqui(&s));
        s.pantalla = Pantalla::Biblioteca;
        assert!(!se_queda_aqui(&s));
    }
}
