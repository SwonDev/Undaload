//! Dónde puede haber algo que no está en las fuentes de siempre. Son archivos, bibliotecas y catálogos libres, y aquí solo
//! consta de qué va cada uno: cómo se busca en ellos se averigua como en cualquier otra web, y se prueba antes de decirlo.

use std::sync::LazyLock;

use crate::rank::palabras_clave;

/// Un sitio que puede tenerlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Libre {
    pub direccion: &'static str,
    pub nombre: &'static str,
    pub que_tiene: &'static str,
    /// Lo pedido, como se dice allí.
    pub frase: String,
    /// Solo de qué va, por si la frase entera no da nada.
    pub tema: String,
}

struct Sitio {
    direccion: &'static str,
    nombre: &'static str,
    que_tiene: &'static str,
    /// Cómo lo dice la persona y cómo se dice allí.
    temas: Vec<(&'static str, &'static str)>,
    /// Tiene de todo.
    de_todo: bool,
}

static SITIOS: LazyLock<Vec<Sitio>> = LazyLock::new(|| {
    include_str!("../../datos/libres.tsv")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut campos = l.split('\t');
            let (direccion, nombre, que_tiene) = (campos.next()?, campos.next()?, campos.next()?);
            let temas: Vec<&str> = campos.next()?.split(' ').collect();
            Some(Sitio {
                direccion,
                nombre,
                que_tiene,
                de_todo: temas.contains(&"*"),
                temas: temas
                    .into_iter()
                    .filter(|t| *t != "*")
                    .map(|t| t.split_once('=').unwrap_or((t, t)))
                    .collect(),
            })
        })
        .collect()
});

/// «mapas» es de «mapa», y «postales» de «postal».
fn es_de(palabra: &str, tema: &str) -> bool {
    let sin_plural = |t: &str| {
        ["es", "s"]
            .iter()
            .filter_map(|p| t.strip_suffix(p))
            .any(|r| r == tema)
    };
    palabra == tema || sin_plural(palabra)
}

/// La dirección de uno, si se le ha llamado por su nombre: «Freesound», «la Memoria Chilena».
#[must_use]
pub fn por_su_nombre(nombre: &str) -> Option<&'static str> {
    let dichas = palabras_clave(nombre);
    let casa = |s: &&Sitio| {
        let suyas = palabras_clave(s.nombre);
        // Todo lo dicho está en su nombre, y no es solo «biblioteca».
        dichas.iter().all(|p| suyas.contains(p)) && dichas.iter().any(|p| p != "biblioteca")
    };
    let mut hay = SITIOS.iter().filter(casa);
    let uno = hay.next().filter(|_| !dichas.is_empty())?;
    // Si valen dos, no se elige por ella.
    hay.next().is_none().then_some(uno.direccion)
}

/// Los que pueden tener `pedido`, el que más se parece delante. Si no es de ningún tema, los que tienen de todo.
#[must_use]
pub fn candidatos(pedido: &str) -> Vec<Libre> {
    let palabras = palabras_clave(pedido);
    if palabras.is_empty() {
        return Vec::new();
    }
    let mut hallados: Vec<(usize, Libre)> = Vec::new();
    for s in SITIOS.iter() {
        let mut casan = 0;
        let mut tema = None;
        let frase: Vec<&str> = palabras
            .iter()
            .map(|p| {
                let suyo = s
                    .temas
                    .iter()
                    .find(|(dice, alli)| es_de(p, dice) || es_de(p, alli));
                if let Some((_, alli)) = suyo {
                    casan += 1;
                    tema.get_or_insert(*alli);
                    alli
                } else {
                    p.as_str()
                }
            })
            .collect();
        if casan == 0 && !s.de_todo {
            continue;
        }
        let frase = frase.join(" ");
        hallados.push((
            casan,
            Libre {
                direccion: s.direccion,
                nombre: s.nombre,
                que_tiene: s.que_tiene,
                tema: tema.map_or_else(|| frase.clone(), str::to_owned),
                frase,
            },
        ));
    }
    // A igualdad, en el orden de la lista.
    hallados.sort_by_key(|(casan, _)| std::cmp::Reverse(*casan));
    hallados.into_iter().map(|(_, l)| l).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_propone_por_lo_que_se_pide_y_se_dice_como_alli() {
        let hay = candidatos("no encuentro mapas antiguos de Lisboa");
        let leventhal = hay
            .iter()
            .find(|l| l.direccion.contains("leventhal"))
            .expect("mapas");
        assert_eq!(leventhal.tema, "map");
        assert!(leventhal.frase.contains("map") && leventhal.frase.contains("lisboa"));
        let nombres: Vec<&str> = candidatos("sonidos de lluvia")
            .iter()
            .map(|l| l.nombre)
            .collect();
        assert_eq!(nombres[0], "Freesound");
        // De lo que no es de ningún tema, los que tienen de todo.
        assert!(
            candidatos("Teixeira 1656")
                .iter()
                .all(|l| l.frase == "teixeira 1656")
        );
        assert!(!candidatos("Teixeira 1656").is_empty());
        assert!(candidatos("  ").is_empty());
    }

    #[test]
    fn por_su_nombre_solo_si_no_hay_duda() {
        assert_eq!(por_su_nombre("Freesound"), Some("https://freesound.org"));
        assert_eq!(
            por_su_nombre("la Memoria Chilena"),
            Some("https://www.memoriachilena.gob.cl")
        );
        for no in ["biblioteca", "", "una web de mapas"] {
            assert_eq!(por_su_nombre(no), None, "{no}");
        }
    }

    #[test]
    fn la_lista_esta_entera_y_todas_van_cifradas() {
        let lineas = include_str!("../../datos/libres.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'));
        assert_eq!(lineas.count(), SITIOS.len());
        let mut vistas: Vec<&str> = SITIOS.iter().map(|s| s.direccion).collect();
        assert!(vistas.iter().all(|d| d.starts_with("https://")));
        vistas.sort_unstable();
        vistas.dedup();
        assert_eq!(vistas.len(), SITIOS.len());
        assert!(
            SITIOS
                .iter()
                .all(|s| s.temas.iter().all(|(a, b)| !a.is_empty() && !b.is_empty()))
        );
    }
}
