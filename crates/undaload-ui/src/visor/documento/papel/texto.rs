//! El texto de una página de un PDF: qué letra hay debajo del puntero, qué renglones coge un tramo y dónde está
//! lo que se busca.

use std::ops::Range;
use std::sync::Arc;

use undaload_engines::taller::PaginaPdf;
pub(in crate::visor::documento) use undaload_engines::taller::parrafos::Trozo;
pub(super) use undaload_engines::taller::parrafos::{lengua, trozos};

use super::super::libro::{alrededor, en_texto, llanas};

/// Un sitio en el que está lo que se busca.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hallazgo {
    pub pagina: u32,
    /// Qué letras.
    pub tramo: Range<usize>,
    pub frase: String,
    pub en: Range<usize>,
}

const MAX: usize = 2000;

/// La letra que hay en un sitio; si no hay ninguna, la más cercana de su renglón. Lejos de todo, nada.
pub(super) fn tramo_en(t: &PaginaPdf, [x, y]: [f32; 2]) -> Option<usize> {
    /// De alto, lo que se perdona al apuntar entre dos renglones.
    const CERCA: f32 = 0.02;
    let mut mejor: Option<(f32, usize)> = None;
    for (i, [cx, cy, w, h]) in t.letras.iter().copied().enumerate() {
        if w <= 0.0 {
            continue;
        }
        let fuera = |v: f32, desde: f32, mide: f32| (desde - v).max(v - desde - mide).max(0.0);
        let (dx, dy) = (fuera(x, cx, w), fuera(y, cy, h));
        if dy > CERCA {
            continue;
        }
        // Subir de renglón cuesta más que ir de lado.
        let lejos = dx + dy * 8.0;
        if mejor.is_none_or(|m| lejos < m.0) {
            mejor = Some((lejos, i));
        }
    }
    mejor.map(|m| m.1)
}

/// La palabra en la que está una letra.
pub(super) fn palabra(t: &PaginaPdf, i: usize) -> Range<usize> {
    let letras: Vec<char> = t.texto.chars().collect();
    let suya = |c: &char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-');
    if !letras.get(i).is_some_and(suya) {
        return i..(i + 1).min(letras.len());
    }
    let de = letras[..i]
        .iter()
        .rposition(|c| !suya(c))
        .map_or(0, |n| n + 1);
    let a = letras[i..]
        .iter()
        .position(|c| !suya(c))
        .map_or(letras.len(), |n| i + n);
    de..a
}

/// El renglón en el que está una letra.
pub(super) fn renglon_de(t: &PaginaPdf, i: usize) -> Range<usize> {
    let letras: Vec<char> = t.texto.chars().collect();
    let i = i.min(letras.len().saturating_sub(1));
    let de = letras[..i]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |n| n + 1);
    let a = letras[i..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(letras.len(), |n| i + n);
    de..a.max(de)
}

/// Dónde dice eso una página: donde estaba o, si no, lo más cerca que haya.
pub(super) fn donde_dice(t: &PaginaPdf, dice: &str, estaba: Range<usize>) -> Option<Range<usize>> {
    let primera = dice.chars().next()?;
    let largo = estaba.len();
    t.texto
        .chars()
        .enumerate()
        // Pudo cogerse con el espacio de delante, que no consta en lo que dice.
        .filter(|(_, c)| *c == primera || c.is_whitespace())
        .map(|(i, _)| i..i + largo)
        .filter(|r| r.end <= t.letras.len() && seguido(t, r) == dice)
        .min_by_key(|r| r.start.abs_diff(estaba.start))
}

/// Una caja por renglón de un tramo.
pub(super) fn renglones(t: &PaginaPdf, tramo: &Range<usize>) -> Vec<[f32; 4]> {
    let mut hay: Vec<[f32; 4]> = Vec::new();
    for [x, y, w, h] in t.letras.iter().skip(tramo.start).take(tramo.len()).copied() {
        if w <= 0.0 {
            continue;
        }
        match hay.last_mut() {
            // El mismo renglón: se pisan de alto y no se vuelve atrás.
            Some(r) if y < r[1] + r[3] * 0.6 && y + h > r[1] + r[3] * 0.4 && x + w > r[0] => {
                let (x0, y0) = (r[0].min(x), r[1].min(y));
                let (x1, y1) = ((r[0] + r[2]).max(x + w), (r[1] + r[3]).max(y + h));
                *r = [x0, y0, x1 - x0, y1 - y0];
            }
            _ => hay.push([x, y, w, h]),
        }
    }
    hay
}

/// El texto de un tramo como lo escribiría quien lo copia: los renglones de un párrafo, seguidos, y las palabras
/// partidas, enteras.
pub(super) fn seguido(t: &PaginaPdf, tramo: &Range<usize>) -> String {
    let crudo: Vec<char> = t
        .texto
        .chars()
        .skip(tramo.start)
        .take(tramo.len())
        .collect();
    let mut sale = String::new();
    for (i, c) in crudo.iter().copied().enumerate() {
        if c != '\n' {
            if c != '\u{ad}' {
                sale.push(c);
            }
            continue;
        }
        let (antes, sigue) = (sale.chars().next_back(), crudo.get(i + 1));
        let minuscula = sigue.is_some_and(|c| c.is_lowercase());
        if antes == Some('-') && minuscula {
            sale.pop();
        } else if antes.is_some_and(|c| matches!(c, '.' | ':' | '?' | '!')) && !minuscula {
            sale.push('\n');
        } else if antes.is_some_and(|c| !c.is_whitespace()) {
            sale.push(' ');
        }
    }
    sale.trim().to_owned()
}

pub(super) fn buscar(paginas: &[(&u32, &Arc<PaginaPdf>)], que: &str) -> Vec<Hallazgo> {
    let que = llanas(que);
    let mut hay = Vec::new();
    let mut suyos = Vec::new();
    for (pagina, t) in paginas {
        suyos.clear();
        en_texto(&t.texto, &que, &mut suyos);
        for r in &suyos {
            let (frase, en) = alrededor(&t.texto, r);
            let de = t.texto[..r.start].chars().count();
            hay.push(Hallazgo {
                pagina: **pagina,
                tramo: de..de + t.texto[r.clone()].chars().count(),
                frase,
                en,
            });
            if hay.len() >= MAX {
                return hay;
            }
        }
    }
    hay
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Una página con esos renglones, a cien letras por ancho.
    pub(super) fn pagina(renglones: &[&str]) -> PaginaPdf {
        let mut p = PaginaPdf::default();
        for (n, r) in renglones.iter().enumerate() {
            if n > 0 {
                p.texto.push('\n');
                p.letras.push([0.0; 4]);
            }
            for (i, c) in r.chars().enumerate() {
                p.texto.push(c);
                p.letras.push(if c == ' ' {
                    [0.0; 4]
                } else {
                    [0.1 + i as f32 * 0.01, 0.1 + n as f32 * 0.03, 0.009, 0.02]
                });
            }
        }
        p
    }

    #[test]
    fn se_apunta_se_coge_y_se_copia() {
        let p = pagina(&["La mar en cal-", "ma y el camión.", "Otra frase"]);
        let i = tramo_en(&p, [0.135, 0.11]).expect("hay letra");
        assert_eq!(palabra(&p, i), 3..6);
        assert_eq!(renglon_de(&p, i), 0..14);
        // Más allá del final de un renglón, su última letra; en el margen de abajo, nada.
        assert_eq!(tramo_en(&p, [0.9, 0.11]), Some(13));
        assert_eq!(tramo_en(&p, [0.2, 0.9]), None);
        assert_eq!(
            seguido(&p, &(0..p.letras.len())),
            "La mar en calma y el camión.\nOtra frase"
        );
        let r = renglones(&p, &(3..20));
        assert_eq!(r.len(), 2);
        assert!((r[0][0] - 0.13).abs() < 1e-4 && (r[1][0] - 0.1).abs() < 1e-4);
        assert!(renglones(&p, &(2..3)).is_empty());
        assert_eq!(palabra(&p, 2), 2..3);
    }

    #[test]
    fn los_parrafos_salen_enteros_y_se_sabe_cual_es_el_titulo() {
        let mut p = pagina(&[
            "El faro",
            "La mar estaba en cal-",
            "ma aquella noche.",
            "Nadie la oyó. Ni el",
            "farero.",
        ]);
        // El título, al doble; y un renglón en blanco antes del último párrafo.
        for c in &mut p.letras[..7] {
            c[3] *= 2.0;
            c[1] -= 0.03;
        }
        let ultimo = p.texto.chars().take_while(|c| *c != 'N').count();
        for c in &mut p.letras[ultimo..] {
            c[1] += 0.03;
        }
        let hay = trozos(&p);
        let dichos: Vec<_> = hay.iter().map(|t| (t.dice.as_str(), t.titulo)).collect();
        assert_eq!(
            dichos,
            [
                ("El faro", true),
                ("La mar estaba en calma aquella noche.", false),
                ("Nadie la oyó. Ni el farero.", false),
            ]
        );
        // «calma» va partida en dos renglones, y se ilumina en los dos.
        let calma = hay[1].dice.find("calma").expect("está");
        let letras = hay[1].letras(&(calma..calma + 5));
        assert_eq!(renglones(&p, &letras).len(), 2);
        // Un byte de más no se sale de la página.
        assert!(hay[2].letras(&(0..9_999)).end <= p.letras.len());
        assert!(trozos(&PaginaPdf::default()).is_empty());
    }

    #[test]
    fn se_sabe_en_que_lengua_esta() {
        let es =
            "El mar y los barcos del norte, con una luz para las noches como esta, por si acaso.";
        let en = "The sea and the ships of the north, with a light for the nights that are long.";
        assert_eq!((lengua(es), lengua(en)), (Some("es"), Some("en")));
        assert_eq!(lengua("1234 5678"), None);
        assert_eq!(lengua("Faro"), None);
    }

    #[test]
    fn se_busca_en_todas_y_se_sabe_que_letras_son() {
        let (a, b) = (
            Arc::new(pagina(&["Año y camión"])),
            Arc::new(pagina(&["un", "CAMION"])),
        );
        let hay = buscar(&[(&0, &a), (&4, &b)], "camión");
        assert_eq!(hay.len(), 2);
        assert_eq!((hay[0].pagina, hay[0].tramo.clone()), (0, 6..12));
        assert_eq!((hay[1].pagina, hay[1].tramo.clone()), (4, 3..9));
        assert_eq!(&hay[1].frase[hay[1].en.clone()], "CAMION");
    }
}
