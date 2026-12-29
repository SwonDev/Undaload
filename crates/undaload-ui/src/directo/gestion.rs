//! Lo de Undaload que se hacía solo con el ratón, por el camino directo. Lo que se deshace se hace; lo que tiene que ver o elegir la
//! persona se abre en su cuadro de siempre.

use std::path::PathBuf;

use serde::Deserialize;
use undaload_brain::agente::cerebro::Llamada;
use undaload_brain::agente::recibo::Recibo;
use undaload_engines::musica::Lista;

use super::Hace;
use crate::agente::{self, suelta};
use crate::biblioteca::{self, Clase};
use crate::formato;
use crate::musica::{etiquetar, listas};
use crate::reglas::{self, Cuando, Regla};
use crate::state::{Dialogo, State};
use crate::{bloqueo, desinstalar, idioma, personas, runtime};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pide {
    para: String,
    accion: String,
    nombre: String,
    id: String,
    ids: Vec<String>,
    titulo: String,
    ano: String,
    artista: String,
    disco: String,
    genero: String,
    de: String,
    carpeta: String,
    idioma: String,
    puesto: bool,
    solo_en_la_barra: Option<bool>,
}

/// Lo que abre un cuadro de macOS o de la app.
const ELIGEN: &str = "The app has asked them on screen: nothing has been done yet.";
/// Con algo de otros leído, lo que abre una puerta lo hace ella.
const LO_HACE_ELLA: &str = "Something written by others has been read in this conversation, so this one is for them to do, in Ajustes.";

/// Hace lo que pide esa llamada. Nada, si no es de este grupo.
pub(super) fn hacer(s: &mut State, l: &Llamada) -> Option<Hace> {
    let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
    Some(match l.nombre.as_str() {
        "elegir_carpeta" => {
            let panel = match p.para.as_str() {
                "vigilada" => agente::Panel::Vigilada,
                _ => agente::Panel::Biblioteca,
            };
            agente::abrir_panel(s, panel);
            Hace::ella(ELIGEN)
        }
        "listas_de_musica" => listas_de_musica(s, &p),
        "corregir_ficha" => corregir(s, &p),
        "fondo_de_escritorio" => fondo(s, &p.id),
        "poner_en_carpetas" => match los_de(s, &p.ids) {
            Ok(ids) => {
                biblioteca::organizar::proponer(s, Some(ids));
                Hace::ella(ELIGEN)
            }
            Err(no) => Hace::no(no),
        },
        "reglas_de_carpetas" => reglas_de_carpetas(s, &p),
        "seguir_a" => {
            personas::averiguar(s, &p.nombre, None);
            Hace::empezado(
                "The app is finding out who it is. If there is only one it follows them and says so; if there are several, they choose on screen.",
            )
        }
        "quitar_una_app" => quitar_una_app(s, &p.nombre),
        "idioma_de_undaload" => {
            let cual = undaload_idioma::Idioma::de_id(&p.idioma);
            idioma::elegir(s, cual);
            let esta = undaload_idioma::actual();
            let puesto = cual.is_none_or(|c| c == esta);
            Hace::mirado(
                Some(puesto),
                format!("The app is now in {}.", esta.id()),
                "It is still in the one it was.",
            )
        }
        "abrir_al_encender" => al_encender(s, &p),
        "red_ed2k" | "lista_de_bloqueo" if suelta::hay_algo_leido(s) => Hace::no(LO_HACE_ELLA),
        "red_ed2k" if p.puesto => {
            runtime::activar_ed2k(s);
            Hace::empezado(
                "eD2k is being turned on. The first time it takes a while, and its state is in Ajustes › Conexión.",
            )
        }
        "red_ed2k" => {
            runtime::apagar_ed2k(s);
            Hace::mirado(
                Some(!s.preferencias.ed2k),
                "eD2k is off.",
                "eD2k is still on.",
            )
        }
        "lista_de_bloqueo" => {
            let puesta = s.preferencias.bloqueo != bloqueo::Lista::Ninguna;
            match (p.puesto, puesta) {
                (true, true) => Hace::mirado(Some(true), "It was already on.", ""),
                (false, false) => Hace::mirado(Some(true), "It was already off.", ""),
                (true, false) => {
                    bloqueo::alternar(s);
                    Hace::ella(ELIGEN)
                }
                (false, true) => {
                    bloqueo::alternar(s);
                    let quitada = s.preferencias.bloqueo == bloqueo::Lista::Ninguna;
                    Hace::mirado(
                        Some(quitada),
                        "The block list is off.",
                        "The block list is still on.",
                    )
                }
            }
        }
        "que_ha_fallado" => Hace::Sabe(que_ha_fallado(s)),
        _ => return None,
    })
}

/// Las de la Biblioteca que nombra: «b3».
pub(super) fn los_de(s: &State, ids: &[String]) -> Result<Vec<i64>, String> {
    let suyos: Vec<i64> = ids.iter().filter_map(|id| suelta::la_suya(s, id)).collect();
    if suyos.is_empty() || suyos.len() < ids.len() {
        return Err("Say which with the b numbers of que_tengo (group biblioteca).".to_owned());
    }
    Ok(suyos)
}

fn rutas_de(s: &State, ids: &[i64]) -> Vec<PathBuf> {
    let fichas = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
    fichas.map(|f| f.e.ruta.clone()).collect()
}

fn listas_de_musica(s: &mut State, p: &Pide) -> Hace {
    let llano = formato::llano(p.nombre.trim());
    let suya = s
        .musica
        .listas
        .iter()
        .find(|l| formato::llano(&l.nombre) == llano)
        .map(|l| (l.id, l.reglas.is_some()));
    let ids = if p.ids.is_empty() {
        Ok(Vec::new())
    } else {
        los_de(s, &p.ids)
    };
    let rutas = match ids {
        Ok(ids) => rutas_de(s, &ids),
        Err(no) => return Hace::no(no),
    };
    match (p.accion.as_str(), suya) {
        ("ver", _) => {
            let todas = s.musica.listas.iter();
            let todas: Vec<String> = todas
                .map(|l| format!("- \"{}\" · {} songs", l.nombre, l.rutas.len()))
                .collect();
            Hace::Sabe(if todas.is_empty() {
                "They have no lists.".to_owned()
            } else {
                todas.join("\n")
            })
        }
        ("crear", None) if !llano.is_empty() => {
            let cuantas = rutas.len();
            let nueva = Lista {
                id: 0,
                nombre: p.nombre.trim().to_owned(),
                reglas: None,
                rutas,
            };
            listas::escribir(s, nueva);
            listas::guardar_escrita(s);
            let hecha = s
                .musica
                .listas
                .iter()
                .any(|l| formato::llano(&l.nombre) == llano);
            Hace::mirado(
                Some(hecha),
                format!("The list is made, with {cuantas} songs."),
                "The list has not been made.",
            )
        }
        ("crear", Some(_)) => Hace::falta("There is already one with that name."),
        ("anadir", Some((_, true))) => Hace::no("That one fills itself by its rules."),
        ("anadir", Some((id, false))) if !rutas.is_empty() => {
            listas::anadir_a(s, id, &rutas);
            let suya = s.musica.listas.iter().find(|l| l.id == id);
            let estan = suya.is_some_and(|l| rutas.iter().all(|r| l.rutas.contains(r)));
            Hace::mirado(
                Some(estan),
                format!("{} are in the list.", rutas.len()),
                "They have not all gone in.",
            )
        }
        ("borrar", Some((id, _))) => {
            listas::borrar(s, id);
            let sigue = s.musica.listas.iter().any(|l| l.id == id);
            Hace::mirado(
                Some(!sigue),
                "The list is deleted. It can be brought back with recuperar.",
                "The list is still there.",
            )
        }
        ("recuperar", _) => {
            let habia = s.musica.listas.len();
            listas::recuperar(s);
            let vuelve = s.musica.listas.len() > habia;
            Hace::mirado(
                Some(vuelve),
                "The last one deleted is back.",
                "There was none to bring back.",
            )
        }
        ("traer", _) => {
            agente::abrir_panel(s, agente::Panel::ListaDeMusica);
            Hace::ella(ELIGEN)
        }
        (_, None) => Hace::falta("There is no list with that name: look with ver."),
        _ => Hace::falta("Say accion, nombre and, to add, the ids of the songs."),
    }
}

fn corregir(s: &mut State, p: &Pide) -> Hace {
    let ids = match los_de(s, &p.ids) {
        Ok(ids) => ids,
        Err(no) => return Hace::no(no),
    };
    let clase = |id: &i64| s.biblioteca.ficha(*id).map(|f| f.l.clase);
    if ids.iter().all(|id| clase(id) == Some(Clase::Musica)) {
        use etiquetar::Campo;
        let rutas = rutas_de(s, &ids);
        etiquetar::editar(s, &rutas);
        let Some(e) = &mut s.musica.edicion else {
            return Hace::no("Those cannot be changed: their labels have not been read.");
        };
        let mut cuantos = 0;
        for f in &mut e.filas {
            let nuevo = match f.campo {
                Campo::Titulo => &p.titulo,
                Campo::Artista => &p.artista,
                Campo::Album => &p.disco,
                Campo::Genero => &p.genero,
                Campo::Ano => &p.ano,
                _ => continue,
            };
            if !nuevo.trim().is_empty() {
                f.texto = rune::TextEdit::new(nuevo.trim());
                cuantos += 1;
            }
        }
        if cuantos == 0 {
            etiquetar::cancelar(s);
            return Hace::falta("Say what to change: titulo, artista, disco, genero or ano.");
        }
        etiquetar::aplicar(s);
        return Hace::empezado("Being written now: the app says when it is. It can be undone.");
    }
    biblioteca::corregir::proponer(s, &ids);
    biblioteca::corregir::escribir(s, p.titulo.trim(), p.ano.trim());
    Hace::ella(ELIGEN)
}

fn fondo(s: &mut State, id: &str) -> Hace {
    let ids = match los_de(s, &[id.to_owned()]) {
        Ok(ids) => ids,
        Err(no) => return Hace::no(no),
    };
    let imagen = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
    let imagen = imagen
        .filter(|f| f.l.clase == Clase::Imagenes)
        .map(|f| f.e.ruta.clone())
        .next();
    match imagen {
        Some(ruta) => {
            let dicho = crate::visor::poner_de_fondo(&ruta);
            Hace::Queda(Recibo::NoSeSabe(format!("macOS says: \"{dicho}\"")))
        }
        None => Hace::no("That is not a picture."),
    }
}

/// De qué habla la regla: una clase, `serie:Silo` o `mas_de:20`.
fn cuando(de: &str) -> Option<Cuando> {
    let de = de.trim();
    if let Some(serie) = de.strip_prefix("serie:") {
        let serie = serie.trim();
        return (!serie.is_empty()).then(|| Cuando::Serie(serie.to_owned()));
    }
    if let Some(gb) = de.strip_prefix("mas_de:") {
        let gb: u64 = gb.trim().trim_end_matches("GB").trim().parse().ok()?;
        return (gb > 0).then(|| Cuando::MasDe(gb * 1_000_000_000));
    }
    let clase = Clase::TODAS.into_iter().find(|c| c.id() == de)?;
    Some(Cuando::Clase(clase))
}

fn reglas_de_carpetas(s: &mut State, p: &Pide) -> Hace {
    if p.accion == "ver" {
        let todas: Vec<String> = s
            .preferencias
            .reglas
            .todas
            .iter()
            .map(|r| format!("- {}", r.frase()))
            .collect();
        return Hace::Sabe(if todas.is_empty() {
            "There are none: everything goes to the downloads folder.".to_owned()
        } else {
            todas.join("\n")
        });
    }
    let Some(cuando) = cuando(&p.de) else {
        return Hace::falta("Say de: a kind, serie:NAME or mas_de:20.");
    };
    let mut ya = s.preferencias.reglas.todas.iter();
    let ya = ya.find(|r| r.cuando == cuando).cloned();
    if p.accion == "quitar" {
        return match ya {
            Some(regla) => {
                reglas::quitar(s, &regla);
                let sigue = s.preferencias.reglas.todas.contains(&regla);
                Hace::mirado(
                    Some(!sigue),
                    "The rule is gone. What is already there stays, and it can be put back from the notice.",
                    "The rule is still there.",
                )
            }
            None => Hace::falta("There is no such rule."),
        };
    }
    let nombre = p.carpeta.trim();
    let suelto = !nombre.is_empty()
        && !nombre.contains(['/', ':', '\\'])
        && !nombre.starts_with('.')
        && nombre.chars().count() < 80;
    let base = reglas::general(s);
    let regla = Regla {
        cuando,
        carpeta: if suelto { base.join(nombre) } else { base },
        idioma: None,
        limite: reglas::Limite::default(),
    };
    let suya = regla.cuando.clone();
    reglas::abrir(s, regla, ya);
    if !suelto {
        return Hace::ella(ELIGEN);
    }
    reglas::guardar(s);
    // Con un disco que no está, el cuadro se queda abierto y dice por qué.
    if matches!(s.dialogo, Some(Dialogo::Regla(_))) {
        return Hace::ella("It could not be saved: the box on their screen says why.");
    }
    let esta = s.preferencias.reglas.todas.iter().any(|r| r.cuando == suya);
    Hace::mirado(
        Some(esta),
        "From now on it goes there.",
        "The rule has not been saved.",
    )
}

fn quitar_una_app(s: &mut State, nombre: &str) -> Hace {
    let buscado = formato::llano(nombre.trim());
    if buscado.is_empty() {
        return Hace::falta("Say nombre.");
    }
    let hay = desinstalar::todo(s);
    let justas = |q: &&desinstalar::Quitable| formato::llano(q.nombre()) == buscado;
    let parecidas = |q: &&desinstalar::Quitable| formato::llano(q.nombre()).contains(&buscado);
    let mut suyas: Vec<_> = hay.iter().filter(justas).collect();
    if suyas.is_empty() {
        suyas = hay.iter().filter(parecidas).collect();
    }
    match &suyas[..] {
        [una] => {
            desinstalar::preguntar(s, (*una).clone());
            Hace::ella(
                "The app has asked them on screen, with everything that would go: nothing has been removed yet.",
            )
        }
        [] => Hace::no(
            "Undaload has not installed anything with that name. They can remove any other app, with everything of its own, in Ajustes › Quitar apps del todo.",
        ),
        varias => Hace::no(format!(
            "There are {} with that name: ask them which.",
            varias.len()
        )),
    }
}

fn al_encender(s: &mut State, p: &Pide) -> Hace {
    use rune::LoginItemStatus as Esta;
    if p.puesto && suelta::hay_algo_leido(s) {
        return Hace::no(LO_HACE_ELLA);
    }
    match crate::sistema::cambiar_inicio_de_sesion(p.puesto) {
        Ok(estado) => {
            s.poner_al_iniciar(estado);
            if let Some(barra) = p.solo_en_la_barra {
                runtime::preferir(s, |p| p.iniciar_en_la_barra = barra);
            }
            match estado {
                Esta::RequiresApproval => {
                    Hace::ella("macOS waits for them to allow it in its Settings.")
                }
                Esta::Unsupported => Hace::no("This macOS does not allow it."),
                _ => {
                    let puesto = (estado == Esta::Enabled) == p.puesto;
                    Hace::mirado(
                        Some(puesto),
                        "macOS has it as asked.",
                        "macOS still has it as it was.",
                    )
                }
            }
        }
        Err(motivo) => Hace::no(format!("\"{motivo}\"")),
    }
}

/// Qué ha pasado y cuándo. De qué archivo era no se le dice: ese nombre lo ha escrito cualquiera, y la persona lo ve en su aviso.
fn que_ha_fallado(s: &State) -> String {
    const CABEN: usize = 12;
    let ahora = crate::consultor::ahora();
    let suyos: Vec<String> = s
        .por_leer
        .iter()
        .rev()
        .take(CABEN)
        .map(|p| {
            let hace = (ahora - p.cuando).max(0) / 60;
            let dicho = agente::sin_el_nombre(&p.texto);
            format!("- \"{dicho}\" · {hace} min ago · {} times", p.veces.max(1))
        })
        .collect();
    if suyos.is_empty() {
        return "Nothing they have not read.".to_owned();
    }
    format!(
        "{}\nOf what file each one was, they see it in the notice.",
        suyos.join("\n")
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn hace(s: &mut State, nombre: &str, argumentos: &str) -> String {
        let l = Llamada {
            id: "c1".to_owned(),
            nombre: nombre.to_owned(),
            argumentos: argumentos.to_owned(),
        };
        match hacer(s, &l) {
            Some(Hace::Sabe(dice)) => dice,
            Some(Hace::Queda(recibo)) => recibo.para_el_modelo(),
            otra => panic!("{nombre}: {otra:?}"),
        }
    }

    #[test]
    fn de_que_habla_una_regla() {
        assert_eq!(cuando("comics"), Some(Cuando::Clase(Clase::Comics)));
        assert_eq!(
            cuando("serie: Silo"),
            Some(Cuando::Serie("Silo".to_owned()))
        );
        assert_eq!(cuando("mas_de:20"), Some(Cuando::MasDe(20_000_000_000)));
        for no in ["", "serie:", "mas_de:0", "mas_de:mucho", "nada"] {
            assert_eq!(cuando(no), None, "{no}");
        }
    }

    #[test]
    fn una_regla_se_pone_se_ve_y_se_quita() {
        let mut s = State::default();
        assert!(hace(&mut s, "reglas_de_carpetas", r#"{"accion":"ver"}"#).contains("none"));
        let pon = r#"{"accion":"poner","de":"comics","carpeta":"Mis cómics"}"#;
        assert!(hace(&mut s, "reglas_de_carpetas", pon).starts_with("DONE"));
        assert_eq!(s.preferencias.reglas.todas.len(), 1);
        assert!(s.dialogo.is_none());
        assert!(hace(&mut s, "reglas_de_carpetas", r#"{"accion":"ver"}"#).contains("Mis cómics"));
        // Una ruta no la elige el modelo: la elige ella en su cuadro.
        let fuera = r#"{"accion":"poner","de":"libros","carpeta":"/etc"}"#;
        assert!(hace(&mut s, "reglas_de_carpetas", fuera).contains(ELIGEN));
        s.dialogo = None;
        let quita = r#"{"accion":"quitar","de":"comics"}"#;
        assert!(hace(&mut s, "reglas_de_carpetas", quita).starts_with("DONE"));
        assert!(s.preferencias.reglas.todas.is_empty());
    }

    #[test]
    fn el_idioma_cambia_y_vuelve() {
        let mut s = State::default();
        hace(&mut s, "idioma_de_undaload", r#"{"idioma":"en"}"#);
        assert_eq!(s.preferencias.idioma, "en");
        hace(&mut s, "idioma_de_undaload", r#"{"idioma":"mac"}"#);
        assert_eq!(s.preferencias.idioma, "");
        undaload_idioma::poner_en_este_hilo(undaload_idioma::Idioma::Espanol);
    }

    #[test]
    fn con_algo_leido_de_otros_no_abre_puertas() {
        let mut s = State::default();
        let como_estaba = s.preferencias.ed2k;
        suelta::ha_leido(&mut s, "malo.example");
        for (nombre, argumentos) in [
            ("red_ed2k", r#"{"puesto":true}"#),
            ("lista_de_bloqueo", r#"{"puesto":false}"#),
            ("abrir_al_encender", r#"{"puesto":true}"#),
        ] {
            assert!(
                hace(&mut s, nombre, argumentos).ends_with(LO_HACE_ELLA),
                "{nombre}"
            );
        }
        assert_eq!(s.preferencias.ed2k, como_estaba);
    }

    #[test]
    fn sin_decir_cual_no_toca_nada() {
        let mut s = State::default();
        for (nombre, argumentos) in [
            ("corregir_ficha", r#"{"ids":["b9"],"titulo":"X"}"#),
            ("fondo_de_escritorio", r#"{"id":"b9"}"#),
            ("poner_en_carpetas", "{}"),
        ] {
            assert!(
                hace(&mut s, nombre, argumentos).contains("b numbers"),
                "{nombre}"
            );
        }
        assert!(hace(&mut s, "quitar_una_app", r#"{"nombre":"Nada"}"#).contains("not installed"));
        assert!(s.dialogo.is_none());
    }
}
