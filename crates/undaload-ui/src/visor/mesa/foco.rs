//! La luz que se pone sobre una viñeta: va de una a otra con el mismo muelle que la cámara, y lo demás queda a
//! oscuras.

use rune::Live;

use super::super::hojear::muelle;
use super::camara::MUELLE;

/// Lo que se oscurece más allá del papel, que de cerca también se ve.
const MAS: f32 = 4000.0;

#[derive(Debug)]
pub(super) struct Foco {
    puesto: bool,
    destino: [f32; 4],
    ahora: [f32; 4],
    velocidad: [f32; 4],
    /// Lo oscuro: arriba, abajo, izquierda y derecha.
    pub oscuro: [Live<[f32; 4]>; 4],
    pub canto: Live<[f32; 4]>,
}

impl Default for Foco {
    fn default() -> Self {
        Self {
            puesto: false,
            destino: [0.0; 4],
            ahora: [0.0; 4],
            velocidad: [0.0; 4],
            oscuro: std::array::from_fn(|_| Live::new([0.0; 4])),
            canto: Live::new([0.0; 4]),
        }
    }
}

impl Foco {
    pub fn puesto(&self) -> bool {
        self.puesto
    }

    /// Lleva la luz a esa parte de la página, o la quita. La primera vez no hay de dónde venir.
    pub fn poner(&mut self, donde: Option<[f32; 4]>, de_golpe: bool) {
        let habia = std::mem::replace(&mut self.puesto, donde.is_some());
        let Some(donde) = donde else { return };
        self.destino = donde;
        if de_golpe || !habia {
            self.saltar();
        }
    }

    /// Ha cambiado de página: lo que se alumbraba está ahora a `dx` de donde estaba.
    pub fn trasladar(&mut self, dx: f32) {
        self.ahora[0] += dx;
        self.pintar();
    }

    pub fn saltar(&mut self) {
        (self.ahora, self.velocidad) = (self.destino, [0.0; 4]);
        self.pintar();
    }

    pub fn se_mueve(&self) -> bool {
        self.puesto && self.ahora != self.destino
    }

    pub fn avanzar(&mut self, dt: f32) {
        if !self.se_mueve() {
            return;
        }
        let mut llega = true;
        for i in 0..4 {
            let (lejos, velocidad) = muelle(
                self.ahora[i] - self.destino[i],
                self.velocidad[i],
                MUELLE,
                dt.clamp(0.0, 0.05),
            );
            llega &= lejos.abs() < 0.1 && velocidad.abs() < 6.0;
            (self.ahora[i], self.velocidad[i]) = (self.destino[i] + lejos, velocidad);
        }
        if llega {
            self.saltar();
        } else {
            self.pintar();
        }
    }

    fn pintar(&self) {
        let [x, y, w, h] = self.ahora;
        let (w, h) = (w.max(0.0), h.max(0.0));
        let todo = w + MAS * 2.0;
        for (trozo, donde) in self.oscuro.iter().zip([
            [x - MAS, y - MAS, todo, MAS],
            [x - MAS, y + h, todo, MAS],
            [x - MAS, y, MAS, h],
            [x + w, y, MAS, h],
        ]) {
            trozo.set(donde);
        }
        self.canto.set([x, y, w, h]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_luz_va_de_una_vineta_a_otra_sin_pasarse() {
        let mut f = Foco::default();
        f.poner(Some([0.0, 0.0, 100.0, 100.0]), false);
        assert!(!f.se_mueve(), "la primera sale ya puesta");
        f.poner(Some([200.0, 0.0, 50.0, 100.0]), false);
        let mut antes = 0.0;
        while f.se_mueve() {
            f.avanzar(1.0 / 60.0);
            let [x, _, w, _] = f.canto.get();
            assert!(x >= antes && x <= 200.0 && (50.0..=100.0).contains(&w));
            // Lo oscuro nunca pisa lo alumbrado ni deja un hueco al lado.
            assert!((f.oscuro[3].get()[0] - (x + w)).abs() < 1e-3);
            antes = x;
        }
        assert_eq!(f.canto.get(), [200.0, 0.0, 50.0, 100.0]);
        f.trasladar(-300.0);
        assert!(f.se_mueve() && f.canto.get()[0] == -100.0);
    }
}
