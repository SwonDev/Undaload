//! El asistente proponiendo fuentes: antes de probarlas, con lo que han dado, con cuenta, añadidas y sin suerte.

use undaload_sources::propio::{Buscador, Forma};

use crate::fuente_nueva::{self as nueva, Paso, Propuesta};
use crate::state::State;
use crate::webs::{Estado, Hallazgo};

fn hallazgo(nombre: &str, sitio: &str, muestra: &[(&str, &'static str)], n: usize) -> Hallazgo {
    Hallazgo {
        buscador: Buscador {
            id: format!("web-{sitio}"),
            nombre: nombre.to_owned(),
            ..Buscador::de(format!("https://{sitio}/buscar?q={{}}"), Forma::Canal)
        },
        muestra: muestra
            .iter()
            .map(|(t, que)| ((*t).to_owned(), *que))
            .collect(),
        cuantos: n,
        ojo: None,
        indexador: None,
        acceso: None,
    }
}

fn una(nombre: &str, sitio: &str, que_tiene: &str, paso: Paso) -> Propuesta {
    Propuesta {
        id: format!("web-{sitio}"),
        directa: false,
        nombre: nombre.to_owned(),
        sitio: sitio.to_owned(),
        que_tiene: que_tiene.to_owned(),
        prueba: (
            format!("https://{sitio}/buscar?q=mapas"),
            "mapas antiguos".to_owned(),
        ),
        paso,
        puesta: false,
    }
}

fn cartoteca() -> Hallazgo {
    let archivo = t!("archivo"; "lo que se baja");
    hallazgo(
        "Cartoteca abierta",
        "mapas.ejemplo.org",
        &[
            ("Plano de Madrid, Pedro Teixeira (1656)", archivo),
            ("Carta náutica del Mediterráneo occidental (1780)", archivo),
            ("Atlas geográfico de España, Tomás López (1804)", archivo),
        ],
        48,
    )
}

fn biblioteca() -> Hallazgo {
    let pagina = t!("en su página");
    Hallazgo {
        ojo: Some(t!("El archivo se busca en su página al pedirlo").to_owned()),
        ..hallazgo(
            "Biblioteca de la universidad",
            "biblioteca.ejemplo.edu",
            &[
                ("Mapas del camino de Santiago, siglo XVIII", pagina),
                ("Planos de puertos y bahías", pagina),
            ],
            9,
        )
    }
}

fn tres(s: &mut State, pasos: [Paso; 3]) {
    super::agente::pide(s, "No encuentro mapas antiguos");
    let [a, b, c] = pasos;
    let fuentes = vec![
        una(
            "Cartoteca abierta",
            "mapas.ejemplo.org",
            "Mapas y planos digitalizados",
            a,
        ),
        una(
            "Biblioteca de la universidad",
            "biblioteca.ejemplo.edu",
            "Libros, mapas y láminas",
            b,
        ),
        una(
            "Archivo de cartografía",
            "archivo.ejemplo.net",
            "Mapas de los siglos XVI a XIX",
            c,
        ),
    ];
    let dice = "En estos tres sitios hay mapas antiguos. He buscado «mapas antiguos» en ellos:";
    nueva::proponer(s, dice.to_owned(), fuentes);
}

pub(super) fn probando(s: &mut State) {
    let va = Paso::Probada(Box::new(cartoteca()));
    tres(s, [va, Paso::Probando, Paso::Probando]);
}

pub(super) fn propuestas(s: &mut State) {
    let entrar = Paso::Entrar("https://archivo.ejemplo.net/entrar".to_owned());
    tres(
        s,
        [
            Paso::Probada(Box::new(cartoteca())),
            Paso::Probada(Box::new(biblioteca())),
            entrar,
        ],
    );
}

/// La primera se añadió desde aquí y la segunda ya se tenía.
pub(super) fn puestas(s: &mut State) {
    propuestas(s);
    s.preferencias.webs = vec![cartoteca().buscador, biblioteca().buscador];
    let suyas = s.mensajes.last_mut().and_then(|m| m.fuentes.as_mut());
    if let Some(primera) = suyas.and_then(|f| f.fuentes.first_mut()) {
        primera.puesta = true;
    }
}

/// La que dice la persona no contesta.
pub(super) fn falla(s: &mut State) {
    super::agente::pide(s, "Añade mapas.ejemplo.org");
    let motivo = "esa web tarda demasiado en contestar";
    let suya = una(
        "mapas.ejemplo.org",
        "mapas.ejemplo.org",
        "",
        Paso::MasTarde {
            motivo: motivo.to_owned(),
            van: 0,
            espera: 0,
        },
    );
    nueva::proponer(
        s,
        "No he podido añadirla: la he probado y no responde.".to_owned(),
        vec![suya],
    );
}

/// La que no quiere programas: se abre su web.
pub(super) fn en_su_web(s: &mut State) {
    super::agente::pide(s, "Añade mapas.ejemplo.org");
    let suya = una(
        "mapas.ejemplo.org",
        "mapas.ejemplo.org",
        "",
        Paso::EnSuWeb {
            donde: "https://mapas.ejemplo.org/".to_owned(),
            motivo: "Esa web no deja que un programa busque en ella".to_owned(),
        },
    );
    nueva::proponer(
        s,
        "Esa web no deja que se busque desde aquí. Ábrela y busca tú, o dime qué necesitas y miro en otros sitios.".to_owned(),
        vec![suya],
    );
}

/// Buscando en la web dónde lo hay.
pub(super) fn investigando(s: &mut State) {
    super::agente::pide(s, "Busca una web con partituras de guitarra");
    let id = nueva::buscando(
        s,
        "Busco webs que tengan «partituras de guitarra».".to_owned(),
    );
    nueva::van(s, id, 8, 3);
}

/// Ninguna lo tiene: se dice por qué, y dónde puede mirar ella.
pub(super) fn sin_encontrar(s: &mut State) {
    super::agente::pide(s, "Busca una web con partituras de guitarra");
    let cuenta = una(
        "partituras.ejemplo.net",
        "partituras.ejemplo.net",
        "Partituras de guitarra clásica",
        Paso::Entrar("https://partituras.ejemplo.net/".to_owned()),
    );
    let buscador = una(
        "DuckDuckGo",
        "",
        "",
        Paso::EnSuWeb {
            donde: "https://duckduckgo.com/?q=partituras+de+guitarra".to_owned(),
            motivo: t!("Busca lo mismo en toda la web").to_owned(),
        },
    );
    nueva::proponer(
        s,
        "He probado 7 y ninguna lo tiene: 4 no dan nada con eso, 1 pide cuenta, 2 no dejan buscar a un programa. Si conoces alguna, dame su dirección y la pruebo.".to_owned(),
        vec![cuenta, buscador],
    );
}

/// Larga y con letras de otro alfabeto: tiene que leerse entera y como es de verdad.
const LARGA: &str = "https://сartoteca.mapas-y-planos-historicos-de-ciudades.ejemplo.net/";

/// La que da la persona dice que se ha mudado a otro dominio: lo decide ella.
pub(super) fn se_muda(s: &mut State) {
    super::agente::pide(s, "Añade mapas.ejemplo.org");
    let suya = una(
        "mapas.ejemplo.org",
        "mapas.ejemplo.org",
        "",
        Paso::SeMuda(LARGA.to_owned()),
    );
    nueva::proponer(
        s,
        "Esa web dice que se ha mudado. Tú decides.".to_owned(),
        vec![suya],
    );
}

/// En Fuentes, lo que les pasa a las webs de la persona: una se muda, otra pide entrar y otra se arregló sola.
pub(super) fn lo_que_les_pasa(s: &mut State) {
    s.pantalla = crate::state::Pantalla::Fuentes;
    let web = |nombre: &str, sitio: &str| Buscador {
        id: format!("web-{sitio}"),
        nombre: nombre.to_owned(),
        ..Buscador::de(format!("https://{sitio}/buscar?q={{}}"), Forma::Canal)
    };
    let antes = web("Biblioteca de la universidad", "biblioteca.ejemplo.edu");
    let arreglada = Buscador {
        cambio: Some(Box::new(undaload_sources::propio::Cambio {
            que: undaload_sources::propio::Arreglo::PorSuInterfaz,
            cuando: crate::consultor::ahora() / 1_000,
            antes: antes.clone(),
        })),
        ..antes
    };
    s.preferencias.webs = vec![
        web("Cartoteca abierta", "mapas.ejemplo.org"),
        web("Partituras libres", "partituras.ejemplo.net"),
        arreglada,
    ];
    let vivas = s.entorno.infra.vivas();
    vivas.poner_estado("web-mapas.ejemplo.org", Estado::SeMuda(LARGA.to_owned()));
    vivas.poner_estado("web-partituras.ejemplo.net", Estado::PideEntrar);
}

/// La que da la persona no deja buscar: se puede seguir.
pub(super) fn solo_lo_ultimo(s: &mut State) {
    super::agente::pide(s, "Añade noticias.ejemplo.org");
    let suya = una(
        "noticias.ejemplo.org",
        "noticias.ejemplo.org",
        "",
        Paso::Seguir("https://noticias.ejemplo.org/feed".to_owned()),
    );
    nueva::proponer(
        s,
        "No se puede buscar en ella, pero sí seguirla.".to_owned(),
        vec![suya],
    );
}

/// Con lo más largo de todo.
pub(super) fn larga(s: &mut State) {
    super::agente::pide(s, "Añade la biblioteca del instituto");
    let nombre = "Biblioteca digital del Instituto Geográfico y Catastral de la Península y sus Islas Adyacentes";
    let sitio = "fondo-antiguo.biblioteca-digital.instituto-geografico.ejemplo.org";
    let largo = "Descripción_geográfica_histórica_y_estadística_de_todos_los_pueblos_con_sus_mapas_y_planos_tomo_XVI";
    let mut h = hallazgo(
        nombre,
        sitio,
        &[(largo, t!("en su página")), ("Λ", t!("en su página"))],
        1_204,
    );
    h.ojo = biblioteca().ojo;
    let suya = una(
        nombre,
        sitio,
        "Mapas, planos, vistas, láminas, atlas y descripciones de todas las provincias desde 1501",
        Paso::Probada(Box::new(h)),
    );
    nueva::proponer(s, "La he probado y funciona:".to_owned(), vec![suya]);
}
