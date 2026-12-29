//! Lo mismo con muchas cosas de la Biblioteca, con una sola tarjeta que dice cuántas y enseña unas pocas. Cuáles son se
//! decide al medir y se fija: lo que entre en la Biblioteca mientras se pregunta no se va detrás.

use std::collections::BTreeSet;
use std::path::PathBuf;

use rune::Tx;
use undaload_brain::acciones::casan;
use undaload_brain::agente::orden::{Cuales, DeVarias};

use super::asas::{Asas, Cosa};
use super::hacer::dentro;
use crate::biblioteca::{self, Ficha, acciones, pedir};
use crate::descarga::Que;
use crate::formato;
use crate::state::State;

const NO_CUMPLE: &str = "Ha dicho solo las que ya ha visto, o solo las que no, y a esa no le toca según lo que tiene apuntado la app. Se \
     queda donde está: díselo.";

/// Con esto el archivo se va de donde está o cambia: manda lo que ha dicho la persona, aunque el modelo dé los ids.
fn toca_el_archivo(que: DeVarias) -> bool {
    matches!(que, DeVarias::Papelera | DeVarias::Disco | DeVarias::Nombre)
}

/// Lo mismo con una suelta, que se va a tirar o a mover.
///
/// # Errors
/// Si no es de las que ha dicho. De una que no está en la Biblioteca no consta que la haya visto.
pub fn cumple(s: &State, cosa: &Cosa) -> Result<(), String> {
    let Some(visto) = super::solo_vistas(s) else {
        return Ok(());
    };
    let suyas: Vec<&Ficha> = match cosa {
        Cosa::Suya(id, _) => s.biblioteca.ficha(*id).into_iter().collect(),
        Cosa::Descarga(id, _) => s
            .biblioteca
            .fichas
            .iter()
            .filter(|f| f.e.descarga.as_ref() == Some(id))
            .map(|f| &**f)
            .collect(),
        _ => Vec::new(),
    };
    let bien = !suyas.is_empty() && suyas.iter().all(|f| entera(s, f) == visto);
    bien.then_some(()).ok_or_else(|| NO_CUMPLE.to_owned())
}

/// Las que se quedan por no ser de las que ha dicho la persona. Se le enseña a ella y se le cuenta al modelo.
fn se_quedan(cuantas: usize, visto: bool) -> String {
    match (cuantas, visto) {
        (0, _) => String::new(),
        (1, true) => t!("Una que no consta como vista se queda donde está.").to_owned(),
        (n, true) => tf!("{n} que no constan como vistas se quedan donde están."),
        (1, false) => t!("Una que ya has visto se queda donde está.").to_owned(),
        (n, false) => tf!("{n} que ya has visto se quedan donde están."),
    }
}

/// Las de la Biblioteca que son, ya fijadas, y lo que se dice de las que se quedan.
///
/// # Errors
/// Si no hay ninguna, o si una de las que se nombran ya no está.
pub fn fijar(
    s: &State,
    asas: &Asas,
    que: DeVarias,
    cuales: &Cuales,
) -> Result<(Vec<Cosa>, String), String> {
    if !s.biblioteca.cargada {
        return Err(
            "La app aún está leyendo la Biblioteca. Pídelo otra vez en un momento.".to_owned(),
        );
    }
    let mut ids = BTreeSet::new();
    for a in &cuales.ids {
        match asas.cosa(*a)? {
            Cosa::Suya(id, _) => ids.insert(*id),
            _ => return Err("Eso no es de la Biblioteca.".to_owned()),
        };
    }
    let limite = super::solo_vistas(s).filter(|_| toca_el_archivo(que));
    let visto = limite.or(cuales.visto);
    let sitio = cuales.clase.map(pedir::sitio);
    let suyas = s.biblioteca.fichas.iter().filter(|f| {
        let de_estas = ids.is_empty() || ids.contains(&f.e.id);
        let esta = f.e.tirado == 0 && !f.e.falta && !f.de_servidor();
        let suya = sitio
            .as_ref()
            .is_none_or(|sitio| pedir::es_de(sitio, s.biblioteca.sale, f));
        let casa = cuales
            .texto
            .as_ref()
            .is_none_or(|t| !casan(t, &f.llano).is_empty());
        let vista = visto.is_none_or(|v| v == entera(s, f));
        // «Todo» incluye lo de adultos si va con lo demás; si no, solo si se dice.
        let se_puede = f.con_lo_demas(s.biblioteca.sale)
            || sitio == Some(biblioteca::Sitio::Adultos)
            || sitio == Some(biblioteca::Sitio::Favoritos)
            || !ids.is_empty();
        de_estas
            && esta
            && suya
            && casa
            && vista
            && se_puede
            && crate::candado::deja_ver_la_ficha(s, f)
    });
    let suyas: Vec<Cosa> = suyas
        .map(|f| Cosa::Suya(f.e.id, f.l.titulo.clone()))
        .collect();
    // De las que nombra, las que no son de las que ha dicho ella.
    let fuera = limite.map_or(0, |v| {
        let nombradas = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
        nombradas.filter(|f| entera(s, f) != v).count()
    });
    if suyas.is_empty() {
        return Err(if fuera > 0 {
            NO_CUMPLE.to_owned()
        } else {
            "No hay ninguna que cumpla eso.".to_owned()
        });
    }
    if !ids.is_empty() && suyas.len() + fuera < ids.len() {
        return Err(
            "Alguna de esas ya no está o no cumple lo demás. Mira la lista otra vez.".to_owned(),
        );
    }
    Ok((suyas, se_quedan(fuera, limite.unwrap_or_default())))
}

fn entera(s: &State, f: &Ficha) -> bool {
    biblioteca::avance(s, f).is_some_and(|a| a >= 1.0)
}

fn fichas<'a>(s: &'a State, sobre: &[Cosa]) -> Vec<&'a Ficha> {
    let ids = sobre.iter().filter_map(|c| match c {
        Cosa::Suya(id, _) => Some(*id),
        _ => None,
    });
    ids.filter_map(|id| s.biblioteca.ficha(id)).collect()
}

/// Lo que se va a hacer, en la tarjeta: qué, unos ejemplos y qué pasa.
///
/// # Errors
/// Por qué no se puede.
pub fn contar(
    s: &State,
    que: DeVarias,
    valor: Option<&str>,
    sobre: &[Cosa],
) -> Result<(String, Vec<String>, String), String> {
    let suyas = fichas(s, sobre);
    let bytes: u64 = suyas.iter().map(|f| f.e.tamano).sum();
    let cuantas = match &suyas[..] {
        [una] => tf!("«{}»", dentro(&una.l.titulo)),
        varias => tf!("{} cosas", varias.len()),
    };
    let valor = valor.unwrap_or_default();
    let nombre = |f: &&Ficha| tf!("«{}»", dentro(&f.l.titulo));
    let nombres = || suyas.iter().map(nombre).collect::<Vec<_>>();
    // Como se enseña. Lo que se hace va con el de verdad.
    let puesto = dentro(valor);
    let se_deshace = || t!("Se puede deshacer.").to_owned();
    Ok(match que {
        DeVarias::Favoritas => (
            tf!("Marcar {cuantas} como favorito"),
            nombres(),
            se_deshace(),
        ),
        DeVarias::NoFavoritas => (
            tf!("Quitar {cuantas} de Favoritos"),
            nombres(),
            se_deshace(),
        ),
        DeVarias::Vistas => (tf!("Marcar {cuantas} como visto"), nombres(), se_deshace()),
        DeVarias::NoVistas => (
            tf!("Marcar {cuantas} como no visto"),
            nombres(),
            se_deshace(),
        ),
        DeVarias::Coleccion => (
            tf!("Poner {cuantas} en la colección «{puesto}»"),
            nombres(),
            se_deshace(),
        ),
        DeVarias::Etiqueta => (
            tf!("Ponerle a {cuantas} la etiqueta «{puesto}»"),
            nombres(),
            se_deshace(),
        ),
        DeVarias::Duplicar => {
            let pasa = t!("La copia no ocupa hasta que la cambies.").to_owned();
            (tf!("Duplicar {cuantas}"), nombres(), pasa)
        }
        DeVarias::Comprimir => {
            let pasa = tf!(
                "Queda un archivo al lado, y los originales se quedan. Son {}.",
                formato::tamano(bytes)
            );
            (tf!("Comprimir {cuantas} en «{puesto}»"), nombres(), pasa)
        }
        DeVarias::Papelera => {
            let pasa = van_a_la_papelera(s, sobre, bytes);
            (tf!("Mandar a la Papelera {cuantas}"), nombres(), pasa)
        }
        DeVarias::Disco => {
            let carpeta = en_el_disco(valor)?;
            let cabe = undaload_engines::salud::espacio_libre_bytes(&carpeta)
                .is_none_or(|libre| libre > bytes);
            if !cabe {
                return Err(format!(
                    "No caben: ocupan {} y en ese disco no hay tanto sitio. Díselo a la persona.",
                    formato::tamano(bytes)
                ));
            }
            let pasa = tf!("Son {}. Se puede deshacer.", formato::tamano(bytes));
            (tf!("Pasar {cuantas} al disco «{puesto}»"), nombres(), pasa)
        }
        DeVarias::Nombre => {
            let nuevos = con_patron(&suyas, valor, lo_pedido(s))?;
            let lineas = nuevos
                .into_iter()
                .map(|(antes, nuevo)| (dentro(&antes), dentro(&nuevo)))
                .map(|(antes, nuevo)| tf!("«{antes}» pasa a «{nuevo}»"));
            (
                tf!("Cambiar el nombre de {cuantas}"),
                lineas.collect(),
                se_deshace(),
            )
        }
        DeVarias::Lector => {
            let [una] = &suyas[..] else {
                return Err("Al lector, de uno en uno.".to_owned());
            };
            match s.biblioteca.lectores.len() {
                0 => {
                    return Err(
                        "No hay ningún Kindle ni Kobo enchufado. Que lo conecte y lo desbloquee."
                            .to_owned(),
                    );
                }
                1 => {}
                _ => {
                    return Err(
                        "Hay más de un lector enchufado: que deje solo el que quiera.".to_owned(),
                    );
                }
            }
            let nombre = biblioteca::al_lector::nombre(s, &una.e.ruta).ok_or_else(|| {
                "Ese archivo no se puede leer en el que hay enchufado.".to_owned()
            })?;
            (
                tf!("{nombre}: «{}»", dentro(&una.l.titulo)),
                Vec::new(),
                t!("El original se queda aquí.").to_owned(),
            )
        }
    })
}

/// La carpeta de Undaload en ese disco, por el nombre que ha dicho la persona.
pub(super) fn en_el_disco(nombre: &str) -> Result<PathBuf, String> {
    let buscado = formato::llano(nombre);
    let puestos = undaload_engines::volumenes::puestos();
    let suyo = puestos.into_iter().find(|v| {
        let como = v
            .punto
            .file_name()
            .map(|n| formato::llano(&n.to_string_lossy()));
        v.punto.starts_with("/Volumes") && como.is_some_and(|c| c == buscado)
    });
    suyo.map(|v| v.punto.join("Undaload")).ok_or_else(|| {
        "No hay ningún disco puesto que se llame así. Mira mirar_mac con «discos»: puede estar enchufado y sin montar."
            .to_owned()
    })
}

/// Lo último que ha escrito la persona.
fn lo_pedido(s: &State) -> &str {
    let suyo = s
        .mensajes
        .iter()
        .rfind(|m| m.rol == crate::state::Rol::Usuario);
    suyo.map_or("", |m| m.texto.as_str())
}

/// El nombre de ahora y el nuevo de cada una. Sin dos iguales.
fn con_patron(
    suyas: &[&Ficha],
    patron: &str,
    pedido: &str,
) -> Result<Vec<(String, String)>, String> {
    if let Some(no) = undaload_brain::camino::patron_distinto(pedido, patron) {
        return Err(no);
    }
    biblioteca::patron::aplicar(suyas, patron).map_err(|no| no.para_undine().to_owned())
}

/// Cómo se espera a que acabe.
pub enum Fin {
    /// Ya está, y esto se le dice.
    Ya(String),
    /// Trabaja por detrás: lo dirá la Biblioteca.
    Luego,
}

/// Lo que venía con ellas (capturas, tráileres, extras) y se va detrás. Nada si no venía nada.
fn sueltos(s: &State, sobre: &[Cosa]) -> (usize, u64) {
    let ids: Vec<i64> = fichas(s, sobre).iter().map(|f| f.e.id).collect();
    let rutas = biblioteca::junto::se_van_con(&s.biblioteca, &ids);
    let ocupa = |r: &PathBuf| std::fs::symlink_metadata(r).map_or(0, |m| m.len());
    (rutas.len(), rutas.iter().map(ocupa).sum())
}

/// Lo mismo, dicho.
pub(super) fn venian_con(s: &State, sobre: &[Cosa]) -> Option<String> {
    match sueltos(s, sobre) {
        (0, _) => None,
        (1, bytes) => Some(tf!(
            "También un archivo que venía con eso, de {}.",
            formato::tamano(bytes)
        )),
        (n, bytes) => Some(tf!(
            "También {n} archivos que venían con eso, {} en total.",
            formato::tamano(bytes)
        )),
    }
}

/// Lo que pasa al tirarlas: cuánto se va, contando lo que venía con ellas.
pub(super) fn van_a_la_papelera(s: &State, sobre: &[Cosa], bytes: u64) -> String {
    let pasa = tf!(
        "Van a la Papelera {}: se pueden recuperar hasta que la vacíes.",
        formato::tamano(bytes + sueltos(s, sobre).1)
    );
    match venian_con(s, sobre) {
        Some(mas) => format!("{pasa} {mas}"),
        None => pasa,
    }
}

/// El nombre que se le va a poner a cada una, en su orden.
pub(super) fn nombres_nuevos(
    s: &State,
    sobre: &[Cosa],
    patron: &str,
) -> Result<Vec<String>, String> {
    let con = con_patron(&fichas(s, sobre), patron, lo_pedido(s))?;
    Ok(con.into_iter().map(|(_, nuevo)| nuevo).collect())
}

/// Lo hace, con las mismas que se enseñaron y, si son nombres, con los que se enseñaron.
///
/// # Errors
/// Por qué no se ha podido empezar.
pub fn hacer(
    s: &mut State,
    que: DeVarias,
    valor: Option<&str>,
    sobre: &[Cosa],
    nombres: Vec<String>,
    tx: &mut Tx,
) -> Result<Fin, String> {
    let ids: Vec<i64> = fichas(s, sobre).iter().map(|f| f.e.id).collect();
    if ids.len() < sobre.len() {
        return Err("Alguna ya no está. Mira la lista otra vez.".to_owned());
    }
    if s.biblioteca.en_marcha.is_some() || s.biblioteca.convirtiendo.is_some() {
        return Err("La app está con otra cosa de la Biblioteca. Espera un poco.".to_owned());
    }
    let valor = valor.unwrap_or_default();
    s.biblioteca.ultimo = None;
    match que {
        DeVarias::Favoritas | DeVarias::NoFavoritas => {
            let puesto = que == DeVarias::Favoritas;
            acciones::favorito(s, &ids, puesto);
            comprobado(s, &ids, |_, f| f.e.favorito == puesto)
        }
        DeVarias::Vistas | DeVarias::NoVistas => {
            let visto = que == DeVarias::Vistas;
            crate::vistos::marcar(s, &ids, visto);
            comprobado(s, &ids, |s, f| entera(s, f) == visto)
        }
        DeVarias::Coleccion => {
            let buscada = formato::llano(valor);
            let suyas = s.biblioteca.colecciones.iter();
            let hay = suyas
                .clone()
                .find(|c| formato::llano(&c.nombre) == buscada)
                .map(|c| (c.id, c.regla.is_some()));
            match hay {
                Some((_, true)) => {
                    return Err(
                        "Esa colección se llena sola con una búsqueda: no se le puede añadir nada."
                            .to_owned(),
                    );
                }
                Some((id, _)) => acciones::a_la_coleccion(s, id, &ids),
                None => acciones::crear_coleccion(s, valor, ids.clone()),
            }
            let mut suyas = s.biblioteca.colecciones.iter();
            let suya = suyas.find(|c| formato::llano(&c.nombre) == buscada);
            if suya.is_some_and(|c| ids.iter().all(|id| c.elementos.contains(id))) {
                Ok(Fin::Ya(format!("Están las {} en la colección.", ids.len())))
            } else {
                Err("No se ha podido. La persona ve el motivo en pantalla.".to_owned())
            }
        }
        DeVarias::Etiqueta => {
            acciones::poner_etiqueta(s, &ids, valor);
            Ok(Fin::Luego)
        }
        DeVarias::Disco => {
            let carpeta = en_el_disco(valor)?;
            acciones::llevar_a_una_nueva(s, &ids, carpeta);
            Ok(Fin::Luego)
        }
        DeVarias::Nombre => {
            let rutas: Vec<PathBuf> = fichas(s, sobre).iter().map(|f| f.e.ruta.clone()).collect();
            if rutas.len() != nombres.len() {
                return Err("Alguna ya no está. Mira la lista otra vez.".to_owned());
            }
            let nuevos = rutas.into_iter().zip(nombres).collect();
            acciones::llamar_a_varias(s, nuevos);
            Ok(Fin::Luego)
        }
        DeVarias::Comprimir => {
            acciones::comprimir_en(s, &ids, valor);
            Ok(Fin::Luego)
        }
        DeVarias::Duplicar => {
            acciones::hacer(s, &ids, Que::Duplicar, tx);
            Ok(Fin::Luego)
        }
        DeVarias::Lector => {
            acciones::hacer(s, &ids, Que::Lector, tx);
            Ok(Fin::Luego)
        }
        DeVarias::Papelera => {
            acciones::tirar(s, &ids);
            Ok(Fin::Luego)
        }
    }
}

/// Mira que haya quedado como se pidió: decirlo sin mirarlo sería suponer.
fn comprobado(
    s: &State,
    ids: &[i64],
    bien: impl Fn(&State, &Ficha) -> bool,
) -> Result<Fin, String> {
    let quedan = ids
        .iter()
        .filter(|id| !s.biblioteca.ficha(**id).is_some_and(|f| bien(s, f)))
        .count();
    match quedan {
        0 => Ok(Fin::Ya(format!("Hecho con las {}.", ids.len()))),
        n if n == ids.len() => Err("No se ha podido con ninguna.".to_owned()),
        n => Ok(Fin::Ya(format!("Hecho, menos con {n}: dilo."))),
    }
}
