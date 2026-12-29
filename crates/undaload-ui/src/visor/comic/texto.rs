//! Lo que pone en los bocadillos, para quien no los ve: los renglones que reconoce macOS, juntos por bocadillo y en
//! el orden en que se leen.

use undaload_engines::taller::Leido;

/// Un bocadillo: lo que dice y dónde, de cero a uno en su página.
pub(in crate::visor) type Bocadillo = (String, [f32; 4]);

/// Junta los renglones de cada bocadillo. Con las viñetas de la página se va de una en una; sin ellas, de arriba
/// abajo y, a la misma altura, hacia donde se lee.
pub(in crate::visor) fn bocadillos(
    renglones: &[Leido],
    vinetas: &[[f32; 4]],
    al_reves: bool,
) -> Vec<Bocadillo> {
    let mut hay: Vec<(usize, Bocadillo)> = Vec::new();
    let mut por_leer: Vec<&Leido> = renglones
        .iter()
        .filter(|r| !r.texto.trim().is_empty())
        .collect();
    por_leer.sort_by(|a, b| a.caja[1].total_cmp(&b.caja[1]));
    for r in por_leer {
        let en = vineta_de(r.caja, vinetas);
        let suyo = hay
            .iter_mut()
            .rev()
            .find(|(otra, (_, caja))| *otra == en && sigue(*caja, r.caja));
        match suyo {
            Some((_, (dice, caja))) => {
                juntar(dice, r.texto.trim());
                *caja = union(*caja, r.caja);
            }
            None => hay.push((en, (r.texto.trim().to_owned(), r.caja))),
        }
    }
    hay.sort_by(|(en_a, (_, a)), (en_b, (_, b))| {
        en_a.cmp(en_b).then_with(|| {
            let (medio_a, medio_b) = (a[1] + a[3] / 2.0, b[1] + b[3] / 2.0);
            let misma_altura = (medio_a - medio_b).abs() < a[3].min(b[3]) * 0.5;
            if misma_altura {
                let lado = a[0].total_cmp(&b[0]);
                if al_reves { lado.reverse() } else { lado }
            } else {
                a[1].total_cmp(&b[1])
            }
        })
    });
    hay.into_iter().map(|(_, b)| b).collect()
}

/// En qué viñeta cae; fuera de todas, detrás de la última que queda por encima.
fn vineta_de([x, y, w, h]: [f32; 4], vinetas: &[[f32; 4]]) -> usize {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    vinetas
        .iter()
        .position(|v| (v[0]..v[0] + v[2]).contains(&cx) && (v[1]..v[1] + v[3]).contains(&cy))
        .unwrap_or_else(|| {
            vinetas
                .iter()
                .rposition(|v| v[1] + v[3] / 2.0 < cy)
                .unwrap_or(0)
        })
}

/// El renglón va justo debajo de lo que ya hay y centrado con ello.
fn sigue([x, y, w, h]: [f32; 4], [rx, ry, rw, rh]: [f32; 4]) -> bool {
    let hueco = ry - (y + h);
    let pisa = (x + w).min(rx + rw) - x.max(rx);
    hueco < rh * 0.9 && hueco > -rh * 0.6 && pisa > w.min(rw) * 0.35
}

fn union([x, y, w, h]: [f32; 4], [rx, ry, rw, rh]: [f32; 4]) -> [f32; 4] {
    let (x0, y0) = (x.min(rx), y.min(ry));
    let (x1, y1) = ((x + w).max(rx + rw), (y + h).max(ry + rh));
    [x0, y0, x1 - x0, y1 - y0]
}

/// Una palabra partida al final de un renglón se dice entera.
fn juntar(dice: &mut String, mas: &str) {
    let partida = dice.ends_with('-') && mas.chars().next().is_some_and(char::is_alphabetic);
    if partida {
        dice.pop();
    } else {
        dice.push(' ');
    }
    dice.push_str(mas);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(texto: &str, caja: [f32; 4]) -> Leido {
        Leido {
            texto: texto.to_owned(),
            caja,
            palabras: Vec::new(),
        }
    }

    #[test]
    fn cada_bocadillo_se_dice_entero_y_en_su_orden() {
        // Dos bocadillos a la misma altura y uno en la viñeta de abajo.
        let renglones = [
            r("¿QUIÉN", [0.62, 0.10, 0.12, 0.02]),
            r("¡EL FA-", [0.10, 0.10, 0.12, 0.02]),
            r("RO!", [0.13, 0.125, 0.06, 0.02]),
            r("ANDA AHÍ?", [0.60, 0.125, 0.16, 0.02]),
            r("Nadie.", [0.30, 0.70, 0.10, 0.02]),
        ];
        let dichos = |vinetas: &[[f32; 4]], al_reves| {
            bocadillos(&renglones, vinetas, al_reves)
                .into_iter()
                .map(|b| b.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            dichos(&[], false),
            ["¡EL FARO!", "¿QUIÉN ANDA AHÍ?", "Nadie."]
        );
        assert_eq!(
            dichos(&[], true),
            ["¿QUIÉN ANDA AHÍ?", "¡EL FARO!", "Nadie."]
        );
        // Mandan las viñetas: en un manga vienen ya de derecha a izquierda.
        let vinetas = [
            [0.5, 0.0, 0.5, 0.5],
            [0.0, 0.0, 0.5, 0.5],
            [0.0, 0.5, 1.0, 0.5],
        ];
        assert_eq!(
            dichos(&vinetas, false),
            ["¿QUIÉN ANDA AHÍ?", "¡EL FARO!", "Nadie."]
        );
        assert!(bocadillos(&[r("  ", [0.0; 4])], &[], false).is_empty());
    }
}
