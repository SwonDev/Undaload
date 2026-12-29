//! Desde dónde se mira lo que hay en la mesa: cuánto de cerca y qué parte. Se mueve con muelles que se
//! pueden coger al vuelo, y a mano va pegada al dedo.

use rune::Live;

use super::super::hojear::muelle;

/// De cuánto a cuánto se acerca, contando desde que cabe entera.
const ENTERA: f32 = 1.0;
const CERCA: f32 = 64.0;
/// Rapidez del muelle, sin rebote: llega en unas tres décimas.
pub(super) const MUELLE: f32 = 17.0;

/// Qué se ve: veces que está ampliada y qué punto de lo que hay queda en el centro de la ventana.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Encuadre {
    pub zoom: f32,
    pub centro: [f32; 2],
}

#[derive(Debug)]
pub(super) struct Camara {
    /// Ancho y alto de la ventana.
    ventana: [f32; 2],
    /// Lo que miden las páginas a su tamaño de caber.
    mide: [f32; 2],
    /// A dónde va.
    pub destino: Encuadre,
    /// Por dónde va.
    ahora: Encuadre,
    velocidad: [f32; 3],
    /// Lo que lee la vista en cada fotograma.
    pub escala: Live<f32>,
    pub sitio: Live<[f32; 2]>,
}

impl Camara {
    pub fn nueva() -> Self {
        let centrado = Encuadre {
            zoom: 1.0,
            centro: [0.0; 2],
        };
        Self {
            ventana: [1.0; 2],
            mide: [1.0; 2],
            destino: centrado,
            ahora: centrado,
            velocidad: [0.0; 3],
            escala: Live::new(1.0),
            sitio: Live::new([0.0; 2]),
        }
    }

    pub fn ventana(&self) -> [f32; 2] {
        self.ventana
    }

    /// Cambia lo que se mira o el tamaño de la ventana. Lo que estaba en el centro sigue en el centro.
    pub fn medir(&mut self, ventana: [f32; 2], mide: [f32; 2]) {
        let mide = mide.map(|n| n.max(1.0));
        let parte = [0, 1].map(|i| self.destino.centro[i] / self.mide[i]);
        (self.ventana, self.mide) = (ventana.map(|n| n.max(1.0)), mide);
        self.destino.centro = [0, 1].map(|i| parte[i] * mide[i]);
        self.saltar();
    }

    /// Como al abrir: entera y en su sitio. `arriba`, si lo que no cabe empieza por el principio.
    pub fn encajar(&mut self, arriba: bool, de_golpe: bool) {
        self.destino = Encuadre {
            zoom: 1.0,
            centro: [
                self.mide[0] / 2.0,
                if arriba {
                    self.ventana[1] / 2.0
                } else {
                    self.mide[1] / 2.0
                },
            ],
        };
        self.sujetar();
        if de_golpe {
            self.saltar();
        }
    }

    /// Acerca o aleja sin mover lo que hay bajo `punto`, que es de la ventana.
    pub fn acercar(&mut self, veces: f32, punto: [f32; 2], de_golpe: bool) {
        self.a_zoom(self.destino.zoom * veces, punto, de_golpe);
    }

    pub fn a_zoom(&mut self, zoom: f32, punto: [f32; 2], de_golpe: bool) {
        if !zoom.is_finite() {
            return;
        }
        let antes = self.destino.zoom;
        let zoom = zoom.clamp(ENTERA, CERCA);
        for i in 0..2 {
            // El punto de debajo está a esto del centro, antes y después.
            let lado = punto[i] - self.ventana[i] / 2.0;
            self.destino.centro[i] += lado / antes - lado / zoom;
        }
        self.destino.zoom = zoom;
        self.sujetar();
        if de_golpe {
            self.saltar();
        }
    }

    /// Mueve lo que se mira tantos puntos de la ventana. Dice cuánto no se ha podido mover de lado, porque se
    /// acababa.
    pub fn mover(&mut self, dx: f32, dy: f32, de_golpe: bool) -> [f32; 2] {
        let antes = self.destino.centro;
        self.destino.centro[0] -= dx / self.destino.zoom;
        self.destino.centro[1] -= dy / self.destino.zoom;
        let queria = self.destino.centro;
        self.sujetar();
        if de_golpe {
            // Solo lo que se mueve: un zoom a medias sigue su camino.
            for i in 0..2 {
                self.ahora.centro[i] += self.destino.centro[i] - antes[i];
            }
            self.pintar();
        }
        [0, 1].map(|i| (self.destino.centro[i] - queria[i]) * self.destino.zoom)
    }

    /// Lleva a la ventana una parte de lo que hay, con un poco de aire.
    pub fn llevar_a(&mut self, [x, y, w, h]: [f32; 4], hueco: [f32; 4], de_golpe: bool) {
        let [arriba, derecha, abajo, izquierda] = hueco;
        let cabe = [
            (self.ventana[0] - izquierda - derecha).max(40.0),
            (self.ventana[1] - arriba - abajo).max(40.0),
        ];
        let zoom = (cabe[0] / w.max(1.0)).min(cabe[1] / h.max(1.0));
        // Aquí sí puede quedar más pequeña que la ventana: es para que quepa entre los controles.
        let zoom = zoom.clamp(ENTERA / 4.0, CERCA);
        self.destino = Encuadre {
            zoom,
            centro: [
                x + w / 2.0 + (derecha - izquierda) / 2.0 / zoom,
                y + h / 2.0 + (abajo - arriba) / 2.0 / zoom,
            ],
        };
        if de_golpe {
            self.saltar();
        }
    }

    /// Pone un punto de lo que hay arriba del todo.
    pub fn llevar_arriba(&mut self, y: f32, de_golpe: bool) {
        self.destino.centro[1] = y + self.ventana[1] / 2.0 / self.destino.zoom;
        self.sujetar();
        if de_golpe {
            self.saltar();
        }
    }

    /// Lo que se está viendo ahora mismo, esté o no de camino.
    pub fn ahora(&self) -> Encuadre {
        self.ahora
    }

    /// Viene de ahí: el muelle lo lleva a donde iba.
    pub fn venir_de(&mut self, ahora: Encuadre) {
        self.ahora = ahora;
        self.velocidad = [0.0; 3];
        self.pintar();
    }

    /// Lo que se ve al llegar: `[x, y, ancho, alto]` de lo que hay.
    pub fn visible(&self) -> [f32; 4] {
        let e = self.destino;
        let [w, h] = self.ventana.map(|n| n / e.zoom);
        [e.centro[0] - w / 2.0, e.centro[1] - h / 2.0, w, h]
    }

    /// No se puede ir más allá de donde acaba; lo que cabe entero va centrado.
    fn sujetar(&mut self) {
        let e = &mut self.destino;
        for i in 0..2 {
            let media = self.ventana[i] / 2.0 / e.zoom;
            e.centro[i] = if media * 2.0 >= self.mide[i] {
                self.mide[i] / 2.0
            } else {
                e.centro[i].clamp(media, self.mide[i] - media)
            };
        }
    }

    /// Llega ya.
    pub fn saltar(&mut self) {
        self.ahora = self.destino;
        self.velocidad = [0.0; 3];
        self.pintar();
    }

    pub fn se_mueve(&self) -> bool {
        self.ahora != self.destino
    }

    /// Avanza `dt` segundos. Dice si aún le queda.
    pub fn avanzar(&mut self, dt: f32) -> bool {
        if !self.se_mueve() {
            return false;
        }
        let dt = dt.clamp(0.0, 0.05);
        // En logaritmos, acercarse parece ir siempre igual de deprisa.
        let de = [
            self.ahora.zoom.ln(),
            self.ahora.centro[0],
            self.ahora.centro[1],
        ];
        let a = [
            self.destino.zoom.ln(),
            self.destino.centro[0],
            self.destino.centro[1],
        ];
        let mut llega = true;
        let mut va = [0.0; 3];
        for i in 0..3 {
            let (sitio, velocidad) = muelle(de[i] - a[i], self.velocidad[i], MUELLE, dt);
            // Menos de una décima de punto no se ve.
            let nada = if i == 0 {
                1e-4
            } else {
                0.05 / self.destino.zoom
            };
            let parado = sitio.abs() < nada && velocidad.abs() < nada * 60.0;
            llega &= parado;
            va[i] = if parado { a[i] } else { a[i] + sitio };
            self.velocidad[i] = if parado { 0.0 } else { velocidad };
        }
        self.ahora = if llega {
            self.destino
        } else {
            Encuadre {
                zoom: va[0].exp(),
                centro: [va[1], va[2]],
            }
        };
        self.pintar();
        self.se_mueve()
    }

    fn pintar(&self) {
        let e = self.ahora;
        self.escala.set(e.zoom);
        self.sitio.set([
            self.ventana[0] / 2.0 - e.centro[0] * e.zoom,
            self.ventana[1] / 2.0 - e.centro[1] * e.zoom,
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camara() -> Camara {
        let mut c = Camara::nueva();
        c.medir([1000.0, 800.0], [600.0, 800.0]);
        c.encajar(false, true);
        c
    }

    /// Dónde se ve en la ventana un punto de lo que hay.
    fn se_ve(c: &Camara, p: [f32; 2]) -> [f32; 2] {
        let (k, [x, y]) = (c.escala.get(), c.sitio.get());
        [x + p[0] * k, y + p[1] * k]
    }

    #[test]
    fn se_acerca_a_lo_que_hay_bajo_el_puntero() {
        let mut c = camara();
        assert_eq!(se_ve(&c, [0.0, 0.0]), [200.0, 0.0]);
        // Lo que está a la derecha y abajo sigue bajo el puntero al acercarse.
        let punto = [650.0, 700.0];
        c.acercar(4.0, punto, true);
        let [x, y] = se_ve(&c, [450.0, 700.0]);
        assert!(
            (x - punto[0]).abs() < 0.01 && (y - punto[1]).abs() < 0.01,
            "{x} {y}"
        );
        // Alejarse del todo la deja entera y centrada, no más pequeña.
        c.acercar(0.01, punto, true);
        assert_eq!((c.escala.get(), se_ve(&c, [0.0, 0.0])), (1.0, [200.0, 0.0]));
        c.a_zoom(f32::NAN, punto, true);
        assert_eq!(c.escala.get(), 1.0);
    }

    #[test]
    fn no_se_sale_de_la_pagina_y_dice_lo_que_sobra() {
        let mut c = camara();
        c.acercar(2.0, [500.0, 400.0], true);
        let sobra = c.mover(10_000.0, 100.0, true);
        assert_eq!(se_ve(&c, [0.0, 0.0])[0], 0.0);
        assert!(sobra[0] > 9_000.0 && sobra[1] == 0.0, "{sobra:?}");
    }

    #[test]
    fn el_muelle_llega_sin_pasarse_y_se_puede_coger_al_vuelo() {
        let mut c = camara();
        c.acercar(3.0, [500.0, 400.0], false);
        let mut antes = c.escala.get();
        for _ in 0..8 {
            assert!(c.avanzar(1.0 / 120.0));
            assert!(c.escala.get() >= antes && c.escala.get() <= 3.0);
            antes = c.escala.get();
        }
        // A mitad de camino se cambia de idea: sale de donde está, sin saltos.
        c.encajar(false, false);
        c.avanzar(1.0 / 120.0);
        assert!((c.escala.get() - antes).abs() < 0.25);
        for _ in 0..240 {
            c.avanzar(1.0 / 120.0);
        }
        assert!(!c.se_mueve() && c.escala.get() == 1.0);
    }

    #[test]
    fn al_cambiar_la_ventana_se_sigue_mirando_lo_mismo() {
        let mut c = camara();
        c.acercar(4.0, [500.0, 800.0], true);
        let [_, y, _, h] = c.visible();
        let antes = (y + h / 2.0) / 800.0;
        c.medir([500.0, 400.0], [300.0, 400.0]);
        let [_, y, _, h] = c.visible();
        assert!(((y + h / 2.0) / 400.0 - antes).abs() < 1e-3);
    }

    #[test]
    fn una_vineta_llena_el_hueco_que_dejan_los_controles() {
        let mut c = camara();
        c.llevar_a([300.0, 0.0, 300.0, 200.0], [60.0, 0.0, 140.0, 0.0], true);
        let [x0, y0] = se_ve(&c, [300.0, 0.0]);
        let [x1, y1] = se_ve(&c, [600.0, 200.0]);
        assert!(x0 >= -0.1 && x1 <= 1000.1 && y0 >= 59.9 && y1 <= 660.1);
        assert!((y1 - y0 - 600.0).abs() < 0.1, "{y0} {y1}");
    }
}
