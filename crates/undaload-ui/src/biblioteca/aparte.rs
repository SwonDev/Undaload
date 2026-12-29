//! Lo que es de la persona y no sale en la Biblioteca: cuánto es y dónde está. Sin decir de qué se trata.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::Path;

use undaload_engines::manager::EnDisco;

use super::{Filtro, Sitio};
use crate::state::{Pantalla, State};

/// Por qué no sale.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aparte {
    /// Tiene su sección.
    Adultos,
    /// Lo apartó el análisis.
    Apartado,
    Papelera,
    /// En un disco que no está conectado.
    OtroDisco(String),
    /// Terminó de bajar y no está donde se guardó.
    NoEsta,
    /// Acaba de terminar: aún se mira qué trae.
    Mirando,
}

impl Aparte {
    /// «3 en la sección Adultos», «1 en el disco «Cine»».
    pub fn dicho(&self, n: usize) -> String {
        let cuantos = crate::formato::cantidad(n as u64);
        match self {
            Self::Adultos => tf!("{cuantos} en la sección Adultos"),
            Self::Apartado => tf!("{cuantos} en cuarentena"),
            Self::Papelera => tf!("{cuantos} en la Papelera"),
            Self::OtroDisco(disco) => tf!("{cuantos} en el disco «{disco}», desconectado"),
            Self::NoEsta if n == 1 => t!("1 que ya no está en su carpeta").to_owned(),
            Self::NoEsta => tf!("{cuantos} que ya no están en su carpeta"),
            Self::Mirando if n == 1 => t!("1 recién descargado, comprobándose").to_owned(),
            Self::Mirando => tf!("{cuantos} recién descargados, comprobándose"),
        }
    }

    /// Lleva a donde está, o a donde se arregla.
    pub fn abrir(&self, s: &mut State) {
        match self {
            Self::Adultos => super::ir(s, Sitio::Adultos),
            Self::Papelera => super::ir(s, Sitio::Papelera),
            Self::Apartado => crate::cuarentena::abrir(s),
            Self::OtroDisco(_) | Self::NoEsta | Self::Mirando => s.ir_a(Pantalla::Descargas),
        }
    }
}

/// Lo que no sale, contado una vez cada cosa. Nada si lo que se ve es un apartado o una búsqueda: ahí no se
/// espera encontrarlo.
pub fn lo_que_no_sale(s: &State) -> Vec<(Aparte, usize)> {
    let b = &s.biblioteca;
    let entera = b.cargada
        && b.sitio == Sitio::Todo
        && b.dentro.is_none()
        && b.filtro == Filtro::Todo
        && b.buscar.text.trim().is_empty();
    if !entera {
        return Vec::new();
    }
    [
        (
            Aparte::Adultos,
            if b.sale == crate::adultos::Sale::EnSuSitio {
                b.cuentas.adultos
            } else {
                0
            },
        ),
        (Aparte::Apartado, s.apartados.as_ref().map_or(0, Vec::len)),
        (Aparte::Papelera, b.papelera.len()),
    ]
    .into_iter()
    .chain(b.sin_ficha.iter().map(|(a, n)| (a.clone(), *n)))
    .filter(|(_, n)| *n > 0)
    .collect()
}

/// Mira qué descargas terminadas no están en el índice, y por qué.
pub(crate) fn contar(s: &mut State) {
    let b = &s.biblioteca;
    if !b.cargada {
        return;
    }
    let mut sin_ficha: BTreeMap<Aparte, usize> = BTreeMap::new();
    for d in &s.registro {
        if !d.terminada()
            || b.rutas.descargas().contains(&d.infohash)
            || s.propias.contains(&d.infohash)
            // Se cuenta con lo que apartó el análisis.
            || crate::reproduccion::con_malware(s, &d.infohash)
            // Sale algo de esa ruta, aunque no conste que sea de la descarga.
            || d.ruta.as_deref().is_some_and(|r| b.rutas.hay_en(Path::new(r)))
        {
            continue;
        }
        let por_que = match s.en_disco.get(&d.infohash) {
            Some(EnDisco::SinDisco(disco)) => Aparte::OtroDisco(disco.clone()),
            Some(EnDisco::Falta | EnDisco::SinPoderMirar(_)) => Aparte::NoEsta,
            Some(EnDisco::Buscando) | None => Aparte::Mirando,
        };
        *sin_ficha.entry(por_que).or_default() += 1;
    }
    s.biblioteca.sin_ficha = sin_ficha;
}

/// Ha cambiado la lista de descargas: si ha terminado, se ha movido o ha vuelto alguna, que entre en el
/// índice sin esperar a reabrir la app.
pub(crate) fn al_listar(s: &mut State) {
    let mut resumen = DefaultHasher::new();
    for d in s.registro.iter().filter(|d| d.terminada()) {
        (&d.infohash, &d.ruta, s.en_disco.get(&d.infohash)).hash(&mut resumen);
    }
    let resumen = resumen.finish();
    let cambia = s.biblioteca.terminadas.replace(resumen) != Some(resumen);
    if cambia && let Some(obrero) = &s.biblioteca.obrero {
        obrero.descargas();
    }
    contar(s);
}
