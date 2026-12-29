//! Otra ventana la tapa entera menos una rendija. macOS la da por visible mientras asome un solo punto, que es lo que
//! pasa con dos ventanas ampliadas a la vez; así que se movía el agua entera para que se viera un borde.
//!
//! Y también la da por visible si la de encima es de cristal, o si solo asoman las esquinas. Ahí lo que
//! se mueve sigue vivo, pero como mucho se adivina: se dibuja a [`Cadencia::TrasCristal`].
//!
//! [`Cadencia::TrasCristal`]: crate::vista::marea::Cadencia::TrasCristal

use std::cell::RefCell;
use std::collections::HashSet;
use std::time::{Duration, Instant};

use rune::Tx;
use undaload_manos::ax::Marco;

use crate::reloj::Reloj;
use crate::vista::Oceano;

/// Lo que puede asomar por un borde sin que cuente, en puntos.
const RENDIJA: f64 = 4.0;
/// Cada cuánto se mira, y cada cuánto si está tapada: al destaparla tiene que volver a moverse enseguida.
const MIRAR: Duration = Duration::from_secs(1);
const TAPADA: Duration = Duration::from_millis(500);
/// Tras un cristal, en cada fotograma: al quitarlo de delante, el siguiente ya va a su ritmo.
const CRISTAL: Duration = Duration::from_millis(100);

/// Si la ventana está tapada, menos por una rendija.
#[derive(Debug, Default)]
pub(crate) struct Rendija(RefCell<Mirada>);

#[derive(Debug, Default)]
struct Mirada {
    cuando: Option<Instant>,
    tapada: bool,
    tras_cristal: bool,
    /// La tapaba entera y aun así macOS la daba por visible.
    sospecha: Option<i64>,
    /// Las que dejan ver lo de detrás.
    traslucidas: HashSet<i64>,
}

/// ¿Está `dentro` entera en `fuera`, sin contar `borde` puntos por cada lado?
fn tapa(fuera: [f64; 4], dentro: [f64; 4], borde: f64) -> bool {
    let [x, y, ancho, alto] = dentro;
    fuera[0] <= x + borde
        && fuera[1] <= y + borde
        && fuera[0] + fuera[2] >= x + ancho - borde
        && fuera[1] + fuera[3] >= y + alto - borde
}

impl Mirada {
    /// macOS dice que se ve. Una que la tapa entera y la deja ver es de cristal: a través de ella el agua se mueve.
    fn mirar(&mut self, ella: Marco, delante: &[Marco]) {
        let entera = delante
            .iter()
            .find(|m| tapa(m.sitio, ella.sitio, 0.0) && !self.traslucidas.contains(&m.numero))
            .map(|m| m.numero);
        // A la segunda: recién puesta encima, macOS aún no lo ha contado.
        if let Some(cual) = entera.filter(|_| entera == self.sospecha) {
            self.traslucidas.insert(cual);
        }
        self.sospecha = entera;
        let mut casi = delante
            .iter()
            .filter(|m| tapa(m.sitio, ella.sitio, RENDIJA));
        self.tapada = casi
            .clone()
            .any(|m| !tapa(m.sitio, ella.sitio, 0.0) && !self.traslucidas.contains(&m.numero));
        self.tras_cristal = !self.tapada && casi.any(|m| self.traslucidas.contains(&m.numero));
    }
}

impl Rendija {
    /// ¿La tapa otra ventana, menos por una rendija? Lo que se sabía la última vez que se miró.
    pub(crate) fn tapada(&self) -> bool {
        self.0.borrow().tapada
    }

    #[cfg(test)]
    pub(crate) fn tapar(&self, tapada: bool) {
        self.0.borrow_mut().tapada = tapada;
    }

    /// ¿Se ve algo más que una rendija? Con ella delante no hace falta mirarlo.
    /// Al agua le dice si se ve a través de otra ventana.
    pub(crate) fn se_ve(&self, agua: &Oceano, tx: &mut Tx) -> bool {
        // Sin ventana, en las pruebas, no hay nada que mirar.
        if !crate::sistema::con_ventana() {
            return true;
        }
        let mut m = self.0.borrow_mut();
        if agua.en_foco.get() {
            (m.cuando, m.tapada, m.tras_cristal, m.sospecha) = (None, false, false, None);
            agua.tras_cristal.set(false);
            return true;
        }
        let cada = if m.tapada {
            TAPADA
        } else if m.tras_cristal {
            CRISTAL
        } else {
            MIRAR
        };
        if m.cuando.is_none_or(|c| c.elapsed() >= cada) {
            m.cuando = Some(Instant::now());
            match crate::sistema::por_delante() {
                Some((ella, delante)) => m.mirar(ella, &delante),
                None => (m.tapada, m.tras_cristal) = (false, false),
            }
            agua.tras_cristal.set(m.tras_cristal);
        }
        if m.tapada {
            // Quieta no hay fotogramas que vuelvan a mirarlo.
            Reloj::Rendija.en(tx, TAPADA);
        }
        !m.tapada
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ELLA: Marco = Marco {
        numero: 1,
        sitio: [0.0, 33.0, 1512.0, 866.0],
    };

    fn con(sitio: [f64; 4]) -> Marco {
        Marco { numero: 2, sitio }
    }

    #[test]
    fn una_rendija_no_cuenta_y_un_trozo_si() {
        let mut m = Mirada::default();
        for (sitio, tapada) in [
            ([0.0, 33.0, 1512.0, 865.0], true),
            ([3.0, 35.0, 1506.0, 861.0], true),
            ([0.0, 33.0, 1512.0, 850.0], false),
            ([296.0, 134.0, 920.0, 464.0], false),
            ([6.0, 33.0, 1512.0, 866.0], false),
        ] {
            m.mirar(ELLA, &[con(sitio)]);
            assert_eq!(m.tapada, tapada, "{sitio:?}");
            assert!(!m.tras_cristal, "{sitio:?}");
        }
        m.mirar(ELLA, &[]);
        assert!(!m.tapada);
    }

    /// Cada cifra que cambiaba montaba y pintaba la app entera para que se viera un punto de ella.
    #[test]
    fn lo_que_cambia_con_la_ventana_tapada_se_pinta_al_destaparla() {
        let mut s = crate::state::State::default();
        let vuelta = |s: &mut crate::state::State| crate::runtime::poll(s, 0.0, &mut Tx::default());
        vuelta(&mut s);
        s.rendija.tapar(true);
        s.por_pintar = true;
        assert!(!vuelta(&mut s) && s.por_pintar, "tapada, espera");
        s.rendija.tapar(false);
        assert!(
            vuelta(&mut s) && !s.por_pintar,
            "al verse, se pinta una vez"
        );
    }

    #[test]
    fn a_traves_de_una_ventana_de_cristal_se_sigue_moviendo() {
        let mut m = Mirada::default();
        let encima = con([0.0, 30.0, 1512.0, 880.0]);
        m.mirar(ELLA, &[encima]);
        assert!(
            !m.tapada && !m.tras_cristal && m.traslucidas.is_empty(),
            "macOS aún no lo sabe"
        );
        m.mirar(ELLA, &[encima]);
        assert!(!m.tapada && m.tras_cristal);
        // Aunque luego deje una rendija.
        m.mirar(ELLA, &[con([0.0, 33.0, 1512.0, 865.0])]);
        assert!(!m.tapada && m.tras_cristal);
        // Lo que asoma de verdad se ve sin nada delante.
        m.mirar(ELLA, &[con([0.0, 33.0, 1512.0, 700.0])]);
        assert!(!m.tapada && !m.tras_cristal);
        m.mirar(ELLA, &[]);
        assert!(!m.tras_cristal, "al quitarla vuelve a su ritmo");
    }
}
