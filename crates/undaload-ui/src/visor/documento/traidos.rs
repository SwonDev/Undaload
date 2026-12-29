//! Los subrayados que se traen de otra app. Allí no se sabe en qué letra están de este archivo, así que se guardan por
//! libro y con lo que dicen, y al abrirlo se ponen donde esté su texto, como los de otra edición
//! ([`super::reanclar`]). Mientras no se abre, salen ya con los de todos los libros.

use std::collections::HashSet;
use std::path::Path;

use undaload_engines::de_otras::{Libro as DeAlli, Tinta};
use undaload_engines::hash::sha256_bytes;
use undaload_engines::store::Store;
use undaload_engines::taller::lectura::{Libro, Sitio};

use super::apuntes::{Apuntes, Rotulador, Subrayado};
use super::reanclar::{Obra, Parecido, llevar};
use crate::formato;
use crate::state::State;

/// Con qué empieza la clave de un libro que aún no se ha abierto aquí.
const MARCA: &str = "de-otra:";

/// Un libro de otra app, listo para guardarse.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Traido {
    pub clave: String,
    pub titulo: String,
    pub datos: String,
    /// Los de sus subrayados.
    pub ids: Vec<i64>,
    pub subrayados: usize,
    /// Trae también por dónde se iba.
    pub parte: bool,
    pub cuando: i64,
}

/// ¿Es de un libro que aún no se ha abierto aquí?
pub(crate) fn es_de_otra(clave: &str) -> bool {
    clave.starts_with(MARCA)
}

fn huella(que: &[&str]) -> i64 {
    let suya = sha256_bytes(que.join("\n").as_bytes());
    // Quince cifras caben de sobra y nunca salen con signo.
    i64::from_str_radix(&suya[..15], 16).unwrap_or_default()
}

/// Lo que hay que guardar de un libro, y cuántos de sus subrayados ya se habían traído.
pub(crate) fn preparar(
    app: &str,
    libro: &DeAlli,
    color: impl Fn(Tinta) -> usize,
    sabidos: &HashSet<i64>,
) -> (Option<Traido>, usize) {
    let suyo = formato::llano(&libro.titulo);
    let mut ids: Vec<i64> = Vec::new();
    let mut ya = 0;
    let mut subrayados = Vec::new();
    for x in &libro.subrayados {
        let id = huella(&[&suyo, &x.dice]);
        if sabidos.contains(&id) || ids.contains(&id) {
            ya += 1;
            continue;
        }
        ids.push(id);
        let sitio = Sitio {
            byte: ids.len() as u32,
            ..Sitio::default()
        };
        subrayados.push(Subrayado {
            de: sitio,
            a: sitio,
            color: Rotulador::TODOS[color(x.tinta).min(3)],
            dice: x.dice.clone(),
            nota: x.nota.clone(),
            cuando: x.cuando,
            alrededor: None,
            vino: Some(id),
        });
    }
    if ids.is_empty() && libro.parte.is_none() {
        return (None, ya);
    }
    let cuando = subrayados.iter().map(|x| x.cuando).max().unwrap_or(0);
    let apuntes = Apuntes {
        subrayados,
        obra: Some(Obra::con(&libro.titulo, &libro.autor)),
        titulo: Some(libro.titulo.clone()),
        autor: Some(libro.autor.clone()).filter(|a| !a.is_empty()),
        ruta: libro.ruta.clone(),
        parte: libro.parte.map(|p| p.clamp(0.0, 1.0)),
        ..Apuntes::default()
    };
    let Ok(datos) = serde_json::to_string(&apuntes) else {
        return (None, ya);
    };
    let de_quien = huella(&[&suyo, &formato::llano(&libro.autor)]);
    let traido = Traido {
        clave: format!("{MARCA}{app}:{de_quien:x}"),
        titulo: libro.titulo.clone(),
        datos,
        subrayados: ids.len(),
        ids,
        parte: libro.parte.is_some(),
        cuando,
    };
    (Some(traido), ya)
}

/// Guarda un libro traído. Si ya se había traído y no se ha abierto, lo nuevo va detrás de lo que hubiera: [`preparar`]
/// deja fuera lo que ya consta, y ponerlo en su lugar lo borraría.
pub(crate) fn guardar(store: &Store, x: &Traido) -> undaload_engines::Result<()> {
    let Some(habia) = store.apuntes(&x.clave)? else {
        return store.guardar_apuntes(&x.clave, Some(&x.datos), x.cuando);
    };
    // Si no se entiende lo escribió otra versión: sigue como está.
    let mut junto: Apuntes = serde_json::from_str(&habia)?;
    let nuevo: Apuntes = serde_json::from_str(&x.datos)?;
    let van = junto.subrayados.len() as u32;
    junto
        .subrayados
        .extend(nuevo.subrayados.into_iter().map(|mut s| {
            // De los de otra app, su sitio es su orden.
            s.de.byte += van;
            s.a.byte += van;
            s
        }));
    junto.parte = nuevo.parte.or(junto.parte);
    junto.ruta = nuevo.ruta.or(junto.ruta);
    store.guardar_apuntes(&x.clave, Some(&serde_json::to_string(&junto)?), x.cuando)
}

/// Los que ya se trajeron, estén ya en su libro o no. Se llama en un hilo de fondo.
pub(crate) fn sabidos(store: &Store) -> HashSet<i64> {
    con_traidos(store)
        .iter()
        .flat_map(|(_, a)| a.subrayados.iter().chain(&a.sueltos))
        .filter_map(|x| x.vino)
        .collect()
}

/// Los libros que tienen alguno.
fn con_traidos(store: &Store) -> Vec<(String, Apuntes)> {
    store
        .todos_los_apuntes()
        .inspect_err(|e| undaload_sistema::diario::anotar("visor", e))
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, datos)| datos.contains("\"vino\":"))
        .filter_map(|(clave, datos)| Some((clave, serde_json::from_str(&datos).ok()?)))
        .collect()
}

/// Quita los que se trajeron. Los que la persona ha retocado ya son suyos y no llevan de dónde vinieron: se quedan.
pub(crate) fn quitar(
    store: &Store,
    claves: &[String],
    ids: &HashSet<i64>,
) -> undaload_engines::Result<()> {
    let ahora = crate::consultor::ahora();
    for clave in claves {
        store.guardar_apuntes(clave, None, ahora)?;
    }
    for (clave, mut a) in con_traidos(store) {
        if !soltar(&mut a, ids) {
            continue;
        }
        let datos = (!a.vacio())
            .then(|| serde_json::to_string(&a).ok())
            .flatten();
        store.guardar_apuntes(&clave, datos.as_deref(), ahora)?;
    }
    Ok(())
}

/// Suelta esos subrayados. Dice si había alguno.
pub(super) fn soltar(a: &mut Apuntes, ids: &HashSet<i64>) -> bool {
    let habia = a.subrayados.len() + a.sueltos.len();
    let se_queda = |x: &Subrayado| x.vino.is_none_or(|id| !ids.contains(&id));
    a.subrayados.retain(se_queda);
    a.sueltos.retain(se_queda);
    a.subrayados.len() + a.sueltos.len() < habia
}

/// Lo mismo en el libro que se esté leyendo, que los tiene a mano.
pub(crate) fn soltar_en_el_abierto(s: &mut State, ids: &HashSet<i64>) {
    if !ids.is_empty() {
        crate::visor::llegar::<super::libro::Lector>(s, |v, s, _| v.soltar_lo_traido(s, ids));
    }
}

/// Pone en un libro los que se trajeron para él, junto a los que ya tuviera. `suyos` son los que se han leído ya, y
/// `datos`, como estaban escritos. Se llama en un hilo de fondo.
pub(super) fn al_abrir(
    store: &Store,
    clave: &str,
    libro: &Libro,
    nombre: &str,
    ruta: Option<&Path>,
    mut suyos: Apuntes,
    datos: &str,
) -> Apuntes {
    // Los escribió otra versión y no se entienden: ponerles algo sería borrarlos.
    if !datos.is_empty() && serde_json::from_str::<Apuntes>(datos).is_err() {
        return suyos;
    }
    let obra = Obra::de(libro, nombre);
    let mut parte = None;
    let mut puestas = Vec::new();
    for (otra, datos) in store.apuntes_de_libros().unwrap_or_default() {
        if !es_de_otra(&otra) {
            continue;
        }
        let Ok(alli) = serde_json::from_str::<Apuntes>(&datos) else {
            continue;
        };
        let es_este = ruta.is_some() && alli.ruta.as_deref() == ruta;
        let como = match &alli.obra {
            _ if es_este => Parecido::Mismo,
            Some(suya) => suya.parecido(&obra),
            None => Parecido::Otro,
        };
        if como == Parecido::Otro {
            continue;
        }
        let nuevos = llevar(&alli, libro);
        if como == Parecido::Quiza && nuevos.subrayados.len() <= nuevos.sueltos.len() {
            continue;
        }
        for x in nuevos.subrayados {
            suyos.subrayar(x, libro);
        }
        suyos.por_avisar += nuevos.sueltos.len();
        suyos.sueltos.extend(nuevos.sueltos);
        // Vienen de lo último a lo primero.
        parte = parte.or(alli.parte);
        puestas.push(otra);
    }
    if puestas.is_empty() {
        return suyos;
    }
    suyos.obra = Some(obra);
    let guardado = serde_json::to_string(&suyos)
        .map_err(Into::into)
        .and_then(|d| store.guardar_apuntes(clave, Some(&d), crate::consultor::ahora()));
    match guardado {
        // Ya están en el suyo: el de paso sobra.
        Ok(()) => {
            for otra in puestas {
                if let Err(e) = store.guardar_apuntes(&otra, None, 0) {
                    undaload_sistema::diario::anotar("visor", e);
                }
            }
        }
        Err(e) => undaload_sistema::diario::anotar("visor", e),
    }
    // No se guarda: solo cuenta para abrirlo ahora, si aquí no se había empezado.
    suyos.parte = parte;
    suyos
}

#[cfg(test)]
mod pruebas {
    use undaload_engines::de_otras::Subrayado as Raya;
    use undaload_engines::taller::lectura::{Bloque, Capitulo, Parrafo};

    use super::*;

    fn libro(parrafos: &[&str]) -> Libro {
        let p = |t: &&str| {
            Bloque::Parrafo(Parrafo {
                texto: (*t).to_owned(),
                ..Parrafo::default()
            })
        };
        Libro {
            titulo: Some("El faro".to_owned()),
            autores: vec!["Ana Ría".to_owned()],
            capitulos: vec![Capitulo {
                bloques: parrafos.iter().map(p).collect(),
            }],
            ..Libro::default()
        }
    }

    fn alli() -> DeAlli {
        let raya = |dice: &str, nota: &str| Raya {
            dice: dice.to_owned(),
            nota: nota.to_owned(),
            ..Raya::default()
        };
        DeAlli {
            titulo: "El faro".to_owned(),
            autor: "Ría, Ana".to_owned(),
            parte: Some(0.5),
            subrayados: vec![
                raya("la ven los que se han perdido", "qué verdad"),
                raya("esto no está en el libro de aquí", ""),
            ],
            ..DeAlli::default()
        }
    }

    const DICE: &[&str] = &[
        "La luz del faro es para todos.",
        "Solo la ven los que se han perdido, y a veces ni ellos.",
    ];

    fn guardar(store: &Store, t: &Traido) {
        super::guardar(store, t).expect("base");
    }

    /// Se trae, se sigue leyendo allí y se vuelve a traer sin haber abierto el libro aquí.
    #[test]
    fn traer_otra_vez_no_borra_lo_que_ya_se_trajo() {
        let store = Store::en_memoria().expect("base");
        let (primera, _) = preparar("KOReader", &alli(), |_| 1, &HashSet::new());
        guardar(&store, &primera.expect("algo que traer"));
        // Solo ha cambiado por dónde iba.
        let mut despues = alli();
        despues.parte = Some(0.8);
        let (segunda, ya) = preparar("KOReader", &despues, |_| 1, &sabidos(&store));
        assert_eq!(ya, 2);
        guardar(&store, &segunda.expect("la parte"));
        assert_eq!(sabidos(&store).len(), 2, "siguen los dos");
        // Y otro día hay uno nuevo.
        despues.subrayados.push(Raya {
            dice: "La luz del faro".to_owned(),
            ..Raya::default()
        });
        let (tercera, _) = preparar("KOReader", &despues, |_| 1, &sabidos(&store));
        let tercera = tercera.expect("uno nuevo");
        assert_eq!(tercera.subrayados, 1);
        guardar(&store, &tercera);
        let este = libro(DICE);
        let a = al_abrir(
            &store,
            "epub:1:1",
            &este,
            "x.epub",
            None,
            Apuntes::default(),
            "",
        );
        assert_eq!((a.subrayados.len(), a.sueltos.len()), (2, 1));
        assert_eq!(a.parte, Some(0.8));
    }

    #[test]
    fn al_abrir_el_libro_se_ponen_en_su_sitio_con_los_que_ya_tenia() {
        let store = Store::en_memoria().expect("base");
        let (traido, ya) = preparar("KOReader", &alli(), |_| 1, &HashSet::new());
        let traido = traido.expect("algo que traer");
        assert_eq!((traido.subrayados, ya), (2, 0));
        guardar(&store, &traido);
        // Traerlos otra vez no los repite.
        let sabe = sabidos(&store);
        let mut sin_parte = alli();
        sin_parte.parte = None;
        assert_eq!(preparar("calibre", &sin_parte, |_| 1, &sabe), (None, 2));

        let este = libro(DICE);
        let mut propios = Apuntes::default();
        let en = |byte: u32| Sitio {
            capitulo: 0,
            bloque: 0,
            byte,
        };
        let mio = Subrayado {
            de: en(0),
            a: en(6),
            color: Rotulador::Coral,
            dice: String::new(),
            nota: String::new(),
            cuando: 1,
            alrededor: None,
            vino: None,
        };
        propios.subrayar(mio, &este);
        let datos = serde_json::to_string(&propios).expect("json");
        let a = al_abrir(&store, "epub:1:1", &este, "x.epub", None, propios, &datos);
        let dicho: Vec<&str> = a.subrayados.iter().map(|x| x.dice.as_str()).collect();
        assert_eq!(dicho, ["La luz", "la ven los que se han perdido"]);
        assert_eq!(a.subrayados[1].nota, "qué verdad");
        assert_eq!((a.sueltos.len(), a.por_avisar, a.parte), (1, 1, Some(0.5)));
        assert_eq!(store.apuntes(&traido.clave).expect("base"), None);
        let guardado = store.apuntes("epub:1:1").expect("base").expect("se guarda");
        assert!(
            !guardado.contains("\"parte\":0.5"),
            "solo vale para abrirlo ahora"
        );
        assert_eq!(sabidos(&store).len(), 2, "se sigue sabiendo que vinieron");

        // Al quitar lo traído se quedan los propios.
        quitar(
            &store,
            &[traido.clave],
            &traido.ids.iter().copied().collect(),
        )
        .expect("base");
        let queda = store.apuntes("epub:1:1").expect("base").expect("los suyos");
        let queda: Apuntes = serde_json::from_str(&queda).expect("json");
        assert_eq!((queda.subrayados.len(), queda.sueltos.len()), (1, 0));
    }

    #[test]
    fn lo_que_se_junta_con_uno_propio_ya_es_de_quien_lee() {
        let este = libro(DICE);
        let sitio = |byte: u32| Sitio {
            capitulo: 0,
            bloque: 1,
            byte,
        };
        let raya = |de: u32, a: u32, vino| Subrayado {
            de: sitio(de),
            a: sitio(a),
            color: Rotulador::Agua,
            dice: String::new(),
            nota: String::new(),
            cuando: 1,
            alrededor: None,
            vino,
        };
        let mut a = Apuntes::default();
        a.subrayar(raya(0, 10, None), &este);
        a.subrayar(raya(5, 20, Some(7)), &este);
        assert_eq!(a.subrayados.len(), 1);
        assert_eq!(a.subrayados[0].vino, None);
    }

    #[test]
    fn de_un_libro_que_no_es_ese_no_se_pone_nada() {
        let store = Store::en_memoria().expect("base");
        let (traido, _) = preparar("Kindle", &alli(), |_| 0, &HashSet::new());
        guardar(&store, &traido.expect("algo"));
        let mut otro = libro(DICE);
        otro.titulo = Some("La ría".to_owned());
        otro.autores = vec!["Leo Mar".to_owned()];
        let a = al_abrir(
            &store,
            "epub:2:2",
            &otro,
            "ria.epub",
            None,
            Apuntes::default(),
            "",
        );
        assert!(a.sin_nada() && a.parte.is_none());
        assert_eq!(sabidos(&store).len(), 2);
    }
}
