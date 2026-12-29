//! Buscar más webs: los temas, por dónde va, la lista para elegir y lo que se dice al añadirlas.

use undaload_sources::propio::{Buscador, Forma};

use crate::fuente_nueva::{Paso, Propuesta};
use crate::mas_webs::{Fase, MasWebs, Trabajo, Vale};
use crate::state::{Pantalla, State};
use crate::webs::Hallazgo;

fn vale(tema: &str, nombre: &str, sitio: &str, titulo: &str, da: (usize, bool)) -> Vale {
    let (cuantos, archivo) = da;
    let que = if archivo {
        t!("archivo"; "lo que se baja")
    } else {
        t!("en su página")
    };
    let hallazgo = Hallazgo {
        buscador: Buscador {
            id: format!("web-{sitio}"),
            nombre: nombre.to_owned(),
            ..Buscador::de(format!("https://{sitio}/buscar?q={{}}"), Forma::Canal)
        },
        muestra: vec![(titulo.to_owned(), que)],
        cuantos,
        ojo: None,
        indexador: None,
        acceso: None,
    };
    Vale {
        tema: tema.to_owned(),
        web: Propuesta {
            id: format!("web-{sitio}"),
            nombre: nombre.to_owned(),
            sitio: sitio.to_owned(),
            que_tiene: String::new(),
            prueba: (format!("https://{sitio}/"), String::new()),
            paso: Paso::Probada(Box::new(hallazgo)),
            puesta: false,
            directa: false,
        },
        marcada: archivo,
    }
}

fn trabajo(s: &mut State, fase: Fase, hay: usize, van: usize) {
    s.pantalla = Pantalla::Fuentes;
    s.preferencias.encuentro_visto = true;
    let (partituras, mapas) = (t!("Partituras"), t!("Mapas"));
    s.mas_webs.trabajo = Some(Trabajo {
        temas: vec![partituras.to_owned(), mapas.to_owned()],
        hay,
        van,
        valen: vec![
            vale(
                partituras,
                "Partituras libres",
                "partituras.ejemplo.org",
                "Estudio n.º 1 en do mayor",
                (48, true),
            ),
            vale(
                partituras,
                "Archivo de música impresa",
                "musica.ejemplo.net",
                "Seis sonatas para flauta",
                (9, false),
            ),
            vale(
                mapas,
                "Cartoteca abierta",
                "mapas.ejemplo.org",
                "Plano de Madrid, Pedro Teixeira (1656)",
                (112, true),
            ),
        ],
        fase,
        ..Trabajo::default()
    });
}

pub(super) fn temas(s: &mut State) {
    s.pantalla = Pantalla::Fuentes;
    s.mas_webs = MasWebs {
        eligiendo: true,
        marcados: ["partituras", "mapas"].into_iter().collect(),
        ..MasWebs::default()
    };
}

pub(super) fn buscando(s: &mut State) {
    trabajo(s, Fase::Buscando, 40, 14);
}

pub(super) fn en_pausa(s: &mut State) {
    trabajo(s, Fase::EnPausa, 40, 14);
}

pub(super) fn elegir(s: &mut State) {
    trabajo(s, Fase::Acabado, 38, 38);
}

pub(super) fn puestas(s: &mut State) {
    trabajo(s, Fase::Puestas(vec!["a".into(), "b".into()]), 38, 38);
}

/// Ninguna de las que se han mirado vale.
pub(super) fn ninguna(s: &mut State) {
    trabajo(s, Fase::Acabado, 38, 38);
    if let Some(t) = &mut s.mas_webs.trabajo {
        t.valen.clear();
    }
}
