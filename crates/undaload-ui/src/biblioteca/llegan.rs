//! Ha llegado algo que ya se tenía: se dice, y dónde ver las dos. No se tira nada solo.

use std::collections::HashSet;

use super::{Clase, Ficha, Sitio, formato};
use crate::errores::{Aviso, Lleva};
use crate::seguidos::{self, Mejora};
use crate::state::{State, Tono};

/// Por debajo, dos archivos que miden igual no son por fuerza el mismo.
const GRANDE: u64 = 10_000_000;

/// Los que llegan ahora de una descarga y ya se tenían: la que llega y la que estaba. Lo de adultos, solo si va con lo demás.
pub(super) fn repetidas<'a, F: AsRef<Ficha>>(
    s: &'a State,
    llegan: &'a [F],
) -> Vec<(&'a Ficha, &'a Ficha)> {
    let b = &s.biblioteca;
    let sigue = |f: &Ficha| f.e.tirado == 0 && !f.e.falta && f.con_lo_demas(b.sale);
    let nuevas: Vec<&Ficha> = llegan
        .iter()
        .map(AsRef::as_ref)
        .filter(|f| f.e.bajado && sigue(f) && b.ficha(f.e.id).is_none())
        .collect();
    if nuevas.is_empty() {
        return Vec::new();
    }
    // Cambiar una copia por otra mejor es cosa de la app: la de antes se va sola.
    let cambios: HashSet<String> = seguidos::abrir(&s.entorno.seguidos)
        .episodios
        .values()
        .filter_map(|e| match &e.mejora {
            Mejora::EnCurso(c) => c.id.clone(),
            _ => None,
        })
        .collect();
    nuevas
        .into_iter()
        // Tenerlo también en el servidor no es haberlo bajado dos veces.
        .filter(|f| !f.de_servidor())
        .filter(|f| f.e.descarga.as_ref().is_none_or(|d| !cambios.contains(d)))
        .filter_map(|f| {
            let habia = b.fichas.iter().map(|x| &**x);
            let otra = habia
                .filter(|x| sigue(x) && !x.de_servidor())
                .find(|x| es_lo_mismo(f, x))?;
            Some((f, otra))
        })
        .collect()
}

fn es_lo_mismo(a: &Ficha, b: &Ficha) -> bool {
    if a.e.descarga.is_some() && a.e.descarga == b.e.descarga {
        return false;
    }
    let de_cine = matches!(a.l.clase, Clase::Peliculas | Clase::Series);
    match (&a.obra, &b.obra) {
        (Some(x), Some(y)) if de_cine => x.clave == y.clave && a.parte == b.parte,
        _ => a.l.clase == b.l.clase && a.e.tamano >= GRANDE && a.e.tamano == b.e.tamano,
    }
}

/// Lo que se dice, y la obra en la que están las dos si es una sola.
#[derive(Debug)]
pub(super) struct Dicho {
    texto: String,
    detalle: String,
    obra: Option<String>,
}

/// Lo que se dice de ellas. Nada si no hay ninguna.
pub(super) fn dicho(hay: &[(&Ficha, &Ficha)]) -> Option<Dicho> {
    match hay {
        [] => None,
        [(llega, estaba)] => Some(Dicho {
            texto: tf!("Ya tenías «{}»", llega.l.titulo),
            detalle: tf!(
                "Ha llegado otra copia: {}. La que tenías: {}",
                como_es(llega),
                como_es(estaba)
            ),
            obra: llega.obra.as_ref().map(|o| o.clave.clone()),
        }),
        varias => Some(Dicho {
            texto: tf!("Ya tenías {} de los que han llegado", varias.len()),
            detalle: t!("Están las dos copias de cada uno, hasta que quites la que sobre")
                .to_owned(),
            obra: None,
        }),
    }
}

/// «4K · 12 GB».
fn como_es(f: &Ficha) -> String {
    let mut partes = f.l.como.clone();
    partes.push(formato::tamano(f.e.tamano));
    partes.join(" · ")
}

pub(super) fn avisar(s: &mut State, dicho: Option<Dicho>) {
    let Some(Dicho {
        texto,
        detalle,
        obra,
    }) = dicho
    else {
        return;
    };
    s.biblioteca.repetida = obra;
    s.poner_aviso(Aviso {
        texto,
        detalle,
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(Lleva::Repetidos),
    });
}

/// Lleva a las dos copias o, si son varias o no son de una obra, a lo repetido.
pub fn ver(s: &mut State) {
    match s.biblioteca.repetida.take() {
        Some(obra) => super::entrar_en_obra(s, &obra),
        None => super::ir(s, Sitio::Espacio),
    }
}

#[cfg(test)]
mod pruebas {
    use std::path::Path;
    use std::sync::Arc;

    use undaload_engines::store::Elemento;

    use super::*;
    use crate::biblioteca::Lectura;

    fn ficha(id: i64, ruta: &str, descarga: Option<&str>, tamano: u64) -> Arc<Ficha> {
        let ruta = Path::new("/yo").join(ruta);
        let l = Lectura::de(&ruta, false, &["/yo".into()]);
        let e = Elemento {
            id,
            ruta,
            tamano,
            bajado: descarga.is_some(),
            descarga: descarga.map(str::to_owned),
            ..Elemento::default()
        };
        Arc::new(Ficha::nueva(e, l))
    }

    #[test]
    fn se_dice_lo_que_ya_se_tenia_y_nada_mas() {
        let mut s = State::default();
        let habia = [
            ficha(
                1,
                "Películas/Metropolis (1927) 1080p.mkv",
                None,
                4_000_000_000,
            ),
            ficha(2, "Series/Silo/Silo.S01E01.mkv", None, 900_000_000),
            ficha(3, "Otros/cosas.zip", None, 50_000_000),
        ];
        s.biblioteca
            .poner_fichas(Arc::new(habia.iter().map(|f| Ficha::clone(f)).collect()));
        let sale = |llega: Arc<Ficha>| {
            let mut todas = habia.to_vec();
            todas.push(llega);
            let hay = repetidas(&s, &todas);
            hay.first().map(|(_, estaba)| estaba.e.id)
        };
        let gb = 1_000_000_000;
        assert_eq!(
            sale(ficha(9, "Metropolis.1927.2160p.mkv", Some("aa"), 12 * gb)),
            Some(1)
        );
        assert_eq!(
            sale(ficha(9, "Silo.S01E01.2160p.mkv", Some("aa"), 3 * gb)),
            Some(2)
        );
        assert_eq!(
            sale(ficha(9, "Silo.S01E02.mkv", Some("aa"), 900_000_000)),
            None
        );
        assert_eq!(
            sale(ficha(9, "otro nombre.zip", Some("aa"), 50_000_000)),
            Some(3)
        );
        assert_eq!(
            sale(ficha(9, "Metropolis (1927).mkv", None, gb)),
            None,
            "no se ha bajado"
        );
        assert_eq!(
            sale(ficha(1, "Metropolis (1927).mkv", Some("aa"), gb)),
            None,
            "ya estaba"
        );
        assert_eq!(
            sale(ficha(9, "Adultos/cosas.zip", Some("aa"), 50_000_000)),
            None
        );
        let otra = ficha(9, "Metropolis.1927.2160p.mkv", Some("aa"), 12 * gb);
        let Dicho {
            texto,
            detalle,
            obra,
        } = dicho(&[(&otra, &habia[0])]).unwrap();
        assert_eq!(obra.as_deref(), Some("cine:metropolis:1927"));
        assert!(texto.starts_with("Ya tenías «Metropolis"), "{texto}");
        assert!(
            detalle.contains("12 GB") && detalle.contains("4 GB"),
            "{detalle}"
        );
    }
}
