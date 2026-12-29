//! Pasar página, igual en los libros, los cómics y los PDF. Mientras hay un dedo en el trackpad o en el ratón la
//! hoja va pegada a él; al soltarla sigue con la velocidad que llevaba y acaba de pasar o vuelve, según hacia dónde
//! iba. Se puede coger al vuelo en cualquier momento.
//!
//! No sabe qué hay en las páginas: quien las tiene las pinta, y esto dice cuáles y dónde.

use std::sync::LazyLock;

use rune::{Color, El, ElementShader, Live, ShaderPending, ShaderSpec, Tx, WheelEvent, el};
use serde::{Deserialize, Serialize};

/// Rapidez del muelle de una página que se desliza, sin rebote: llega en unas tres décimas.
const DESLIZA: f32 = 17.0;
/// La de una hoja que se vuelve, que recorre el doble.
const VUELVE: f32 = 14.0;
/// De qué parte de lo que mide la página hay que pasar para que pase, contando con el impulso.
const SE_PASA: f32 = 0.28;
/// Y lo más que se pide, en una ventana muy ancha.
const COMO_MUCHO: f32 = 260.0;
/// Segundos de impulso que se cuentan al soltar: lo que recorrería sola hasta pararse.
const IMPULSO: f32 = 0.32;
/// Segundos de movimiento de los que sale la velocidad. Si se paró antes de soltar, no hay.
const RECIENTE: f64 = 0.09;
/// Lo que se resiste una página cuando no hay otra a ese lado.
const GOMA: f32 = 0.55;

/// El papel que se dobla.
pub(crate) static HOJA: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("hojear.wgsl")));

/// Cómo se ve pasar una página. Se elige una vez y vale para todo lo que se lee.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pasar {
    /// La hoja se dobla y se vuelve.
    #[default]
    Curva,
    /// Una se va y la otra entra a su lado.
    Desliza,
    /// Cambia sin más.
    Nada,
}

impl Pasar {
    pub const TODOS: [Self; 3] = [Self::Curva, Self::Desliza, Self::Nada];
    /// Lo que pone cada opción, en el orden de [`Self::TODOS`].
    pub const NOMBRES: [&'static str; 3] = ["Hoja", "Deslizar", "Sin efecto"];

    pub fn puesto(self) -> usize {
        Self::TODOS.iter().position(|p| *p == self).unwrap_or(0)
    }
}

/// Qué se está viendo pasar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Fase {
    /// Nada: solo está la que se lee.
    #[default]
    Quieta,
    /// Asoma la siguiente.
    Siguiente,
    /// Asoma la anterior.
    Anterior,
}

/// El movimiento. La página en la que se está siempre es la que manda; lo que se guarda es a qué distancia de su
/// sitio va.
#[derive(Debug)]
pub(super) struct Hojeo {
    /// Puntos que está movida de lado: negativo, hacia la izquierda.
    lejos: f32,
    velocidad: f32,
    /// Lo que hay que mover para que pase una entera.
    recorrido: f32,
    /// Lo que mide la página.
    ancho: f32,
    rapidez: f32,
    al_reves: bool,
    /// Pasa sin que se vea moverse nada.
    sin_ver: bool,
    /// Hay un dedo encima: el muelle espera.
    cogida: bool,
    muestras: Vec<(f64, f32)>,
    antes: Option<f64>,
    /// Lo que se estaba viendo pasar la última vez que se montó.
    pintada: Fase,
    /// Lo que se ve movida, para lo que se desliza.
    pub lado: Live<[f32; 2]>,
    /// Y la de al lado.
    vecina: Live<[f32; 2]>,
    /// Lo que lleva vuelta la hoja que se dobla, de cero a uno.
    vuelta: Live<f32>,
}

impl Default for Hojeo {
    fn default() -> Self {
        Self {
            lejos: 0.0,
            velocidad: 0.0,
            recorrido: 1.0,
            ancho: 1.0,
            rapidez: DESLIZA,
            al_reves: false,
            sin_ver: false,
            cogida: false,
            muestras: Vec::new(),
            antes: None,
            pintada: Fase::Quieta,
            lado: Live::new([0.0; 2]),
            vecina: Live::new([0.0; 2]),
            vuelta: Live::new(0.0),
        }
    }
}

impl Hojeo {
    /// Lo que mide la página y cómo pasa. `doble`, si se ven dos y solo se vuelve una.
    pub fn medir(&mut self, ancho: f32, pasar: Pasar, doble: bool, al_reves: bool) {
        let ancho = ancho.max(1.0);
        let (recorrido, rapidez) = match pasar {
            // El canto va de un lado a otro de la hoja y otro tanto más allá del lomo. Con dos páginas, eso es lo
            // que miden las dos.
            Pasar::Curva if !doble => (ancho * 2.0, VUELVE),
            Pasar::Curva => (ancho, VUELVE),
            _ => (ancho, DESLIZA),
        };
        if recorrido != self.recorrido {
            // Lo que estuviera a medias sigue a la misma altura.
            self.lejos *= recorrido / self.recorrido;
        }
        self.al_reves = al_reves;
        self.sin_ver = pasar == Pasar::Nada;
        (self.recorrido, self.rapidez, self.ancho) = (recorrido, rapidez, ancho);
        self.pintar();
    }

    /// Lo que se ve pasar.
    pub fn fase(&self) -> Fase {
        if self.lejos == 0.0 || self.sin_ver {
            Fase::Quieta
        } else if (self.lejos < 0.0) != self.al_reves {
            Fase::Siguiente
        } else {
            Fase::Anterior
        }
    }

    /// Lo que se ve movida la página.
    pub fn lejos(&self) -> f32 {
        self.lejos
    }

    pub fn velocidad(&self) -> f32 {
        self.velocidad
    }

    /// Sigue con lo que llevaba, después de haber cambiado de página.
    pub fn seguir(&mut self, lejos: f32, velocidad: f32) {
        (self.lejos, self.velocidad) = (lejos, velocidad);
    }

    pub fn cogida(&self) -> bool {
        self.cogida
    }

    /// Se pone el dedo. Si había una pasando, se queda donde va.
    pub fn coger(&mut self) {
        self.cogida = true;
        self.velocidad = 0.0;
        self.muestras.clear();
    }

    /// Se mueve el dedo. `hay` dice si existe la siguiente (1) o la anterior (-1).
    pub fn arrastrar(&mut self, dx: f32, ahora: f64, hay: impl Fn(i32) -> bool) {
        self.muestras.retain(|m| ahora - m.0 <= RECIENTE);
        self.muestras.push((ahora, dx));
        let a_donde = self.lejos + dx;
        let hacia = if (a_donde < 0.0) == self.al_reves {
            -1
        } else {
            1
        };
        let dx = if a_donde == 0.0 || hay(hacia) {
            dx
        } else {
            // Cuanto más lejos, menos cede.
            let cede = 1.0 + self.lejos.abs() * GOMA / self.ancho;
            dx * GOMA / (cede * cede)
        };
        self.lejos = (self.lejos + dx).clamp(-self.recorrido, self.recorrido);
        self.pintar();
    }

    /// Puntos por segundo a los que iba el dedo en el último momento.
    fn impulso(&self, ahora: f64) -> f32 {
        let hay: Vec<_> = self
            .muestras
            .iter()
            .filter(|m| ahora - m.0 <= RECIENTE)
            .collect();
        let (Some(primera), Some(ultima)) = (hay.first(), hay.last()) else {
            return 0.0;
        };
        // Lo que se movió en la primera muestra es de antes de empezar a contar.
        let mueve: f32 = hay.iter().skip(1).map(|m| m.1).sum();
        let dura = (ultima.0 - primera.0) as f32;
        if dura < 0.004 { 0.0 } else { mueve / dura }
    }

    /// Se levanta el dedo. Dice si hay que pasar a la siguiente (1) o a la anterior (-1); si no, vuelve sola.
    pub fn soltar(&mut self, ahora: f64) -> Option<i32> {
        let impulso = self.impulso(ahora);
        self.soltar_a(impulso)
    }

    /// Lo mismo, sabiendo ya a qué velocidad iba.
    pub fn soltar_a(&mut self, impulso: f32) -> Option<i32> {
        // El mismo gesto ya la ha pasado y va sola: levantar los dedos no la devuelve.
        if !self.cogida {
            return None;
        }
        self.cogida = false;
        self.muestras.clear();
        self.antes = None;
        self.velocidad = impulso;
        let acabaria = self.lejos + impulso * IMPULSO;
        let pasa = acabaria.abs() > (self.ancho * SE_PASA).min(COMO_MUCHO)
            // Un golpe hacia el otro lado la devuelve; no pasa la contraria.
            && acabaria * self.lejos > 0.0;
        pasa.then_some(if (acabaria < 0.0) == self.al_reves {
            -1
        } else {
            1
        })
    }

    /// Con una hoja a medio pasar y el dedo encima, para las escenas: `parte`, de -1 a 1.
    pub fn a_medias(&mut self, parte: f32) {
        self.lejos = self.recorrido * parte;
        self.cogida = true;
        self.pintar();
    }

    /// El sistema se ha llevado el gesto: vuelve a su sitio.
    pub fn dejar(&mut self) {
        if !self.cogida {
            return;
        }
        self.cogida = false;
        self.muestras.clear();
        self.velocidad = 0.0;
        self.antes = None;
    }

    /// Ya se ha cambiado de página: la de ahora entra desde donde se veía. `hacia` es 1 si es la siguiente.
    pub fn entrar(&mut self, hacia: i32) {
        if self.sin_ver {
            self.parar();
            return;
        }
        let lado = if (hacia > 0) == self.al_reves {
            -1.0
        } else {
            1.0
        };
        self.lejos = (self.lejos + lado * self.recorrido).clamp(-self.recorrido, self.recorrido);
        self.pintar();
    }

    /// Está en su sitio sin camino: con el teclado, con «Reducir movimiento», o al saltar lejos.
    pub fn parar(&mut self) {
        (self.lejos, self.velocidad, self.cogida) = (0.0, 0.0, false);
        self.muestras.clear();
        self.antes = None;
        self.pintar();
    }

    pub fn se_mueve(&self) -> bool {
        self.lejos != 0.0 && !self.cogida
    }

    /// Una vuelta del reloj. Dice si queda camino.
    pub fn latir(&mut self, ahora: f64) -> bool {
        if !self.se_mueve() {
            self.antes = None;
            return false;
        }
        if self.sin_ver {
            self.parar();
            return false;
        }
        let dt = self.antes.map_or(0.0, |antes| (ahora - antes) as f32);
        let sigue = self.avanzar(dt);
        self.antes = sigue.then_some(ahora);
        sigue
    }

    /// Avanza `dt` segundos. Dice si aún le queda.
    pub fn avanzar(&mut self, dt: f32) -> bool {
        if !self.se_mueve() {
            return false;
        }
        let (lejos, velocidad) = muelle(
            self.lejos,
            self.velocidad,
            self.rapidez,
            dt.clamp(0.0, 0.05),
        );
        // Al otro lado de su sitio hay otra página: no se pasa.
        let se_pasa = lejos * self.lejos <= 0.0;
        let parada = lejos.abs() < 0.4 && velocidad.abs() < 16.0;
        (self.lejos, self.velocidad) = if se_pasa || parada {
            (0.0, 0.0)
        } else {
            (lejos.clamp(-self.recorrido, self.recorrido), velocidad)
        };
        self.pintar();
        self.lejos != 0.0
    }

    /// Ha cambiado lo que hay que montar desde la última vez que se preguntó.
    pub fn cambia(&mut self) -> bool {
        let fase = self.fase();
        std::mem::replace(&mut self.pintada, fase) != fase
    }

    fn pintar(&self) {
        self.lado
            .set([if self.sin_ver { 0.0 } else { self.lejos }, 0.0]);
        // La página entra por el lado contrario a aquel hacia el que se va la otra.
        self.vecina
            .set([self.lejos - self.recorrido.copysign(self.lejos), 0.0]);
        let parte = (self.lejos.abs() / self.recorrido).min(1.0);
        self.vuelta.set(match self.fase() {
            Fase::Quieta => 0.0,
            Fase::Siguiente => parte,
            Fase::Anterior => 1.0 - parte,
        });
    }
}

/// Cuándo se movieron los dedos. En un mismo fotograma llegan varios movimientos: con la hora del fotograma un golpe
/// rápido no tendría velocidad.
pub(super) fn cuando(ev: &WheelEvent, tx: &Tx) -> f64 {
    ev.time.unwrap_or_else(|| tx.clock())
}

/// Un muelle que llega sin pasarse: a qué distancia queda y a qué velocidad va tras `dt` segundos.
pub(super) fn muelle(lejos: f32, velocidad: f32, rapidez: f32, dt: f32) -> (f32, f32) {
    let cae = (-rapidez * dt).exp();
    let suma = velocidad + rapidez * lejos;
    (
        (lejos + suma * dt) * cae,
        (velocidad - rapidez * suma * dt) * cae,
    )
}

/// Qué parte de lo que se ve a la vez.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Parte {
    Entera,
    /// La que se lee primero de las dos.
    Primera,
    Segunda,
}

/// Dónde está el papel en la ventana.
#[derive(Clone, Copy, Debug)]
pub(super) struct Marco {
    pub ventana: [f32; 2],
    /// Dónde empieza lo que se ve y lo que mide.
    pub desde: f32,
    pub ancho: f32,
    /// Hay dos páginas, y solo se vuelve la de fuera.
    pub doble: bool,
    pub papel: Color,
    pub oscuro: bool,
}

/// Lo que hay que montar ahora, de abajo arriba. Mientras pasa una hoja, nada de lo que lleva ninguna se puede pulsar
/// ni oír: lo que se señala ya no está ahí cuando se pulsa. `pinta` da cada página a tamaño de ventana y con su papel: `0`, la
/// que se lee; `1`, la siguiente; `-1`, la anterior.
pub(super) fn capas(
    h: &Hojeo,
    pasar: Pasar,
    m: &Marco,
    pinta: &dyn Fn(i32, Parte) -> Option<El>,
) -> Vec<El> {
    if h.fase() == Fase::Quieta {
        return pinta(0, Parte::Entera).into_iter().collect();
    }
    pasando(h, pasar, m, pinta)
        .into_iter()
        .map(|hoja| hoja.inert().a11y_hidden())
        .collect()
}

fn pasando(
    h: &Hojeo,
    pasar: Pasar,
    m: &Marco,
    pinta: &dyn Fn(i32, Parte) -> Option<El>,
) -> Vec<El> {
    let otra = match h.fase() {
        Fase::Quieta => return Vec::new(),
        Fase::Siguiente => 1,
        Fase::Anterior => -1,
    };
    let Some(vecina) = pinta(otra, Parte::Entera) else {
        // No hay más a ese lado: solo cede.
        return pinta(0, Parte::Entera)
            .map(|p| p.live_offset(&h.lado))
            .into_iter()
            .collect();
    };
    if pasar != Pasar::Curva {
        let a_un_lado = el()
            .key("hoja-de-al-lado")
            .absolute(0.0, 0.0)
            .size(m.ventana[0], m.ventana[1])
            .live_offset(&h.vecina)
            .child(vecina);
        return pinta(0, Parte::Entera)
            .map(|p| p.live_offset(&h.lado))
            .into_iter()
            .chain([a_un_lado])
            .collect();
    }
    // La que se vuelve es siempre la que se lee antes, vaya hacia donde vaya.
    let (antes, despues) = if otra > 0 { (0, 1) } else { (-1, 0) };
    let hoja = |cara: f32, que: El, clave: &'static str| {
        let mitad = m.ancho / 2.0;
        let (desde, ancho) = match (m.doble, h.al_reves) {
            (false, _) => (m.desde, m.ancho),
            (true, false) => (m.desde + mitad, mitad),
            (true, true) => (m.desde, mitad),
        };
        let papel = crate::transparencia::en_srgb(m.papel);
        el().key(clave)
            .absolute(0.0, 0.0)
            .size(m.ventana[0], m.ventana[1])
            .child(que)
            .shader(
                ElementShader::new(&*HOJA)
                    .pending(ShaderPending::Hidden)
                    .live_f32(&h.vuelta)
                    .uniform_f32(cara)
                    .uniform_f32(desde)
                    .uniform_f32(ancho)
                    .uniform_f32(f32::from(u8::from(h.al_reves)))
                    .uniform_f32(f32::from(u8::from(m.oscuro)))
                    .uniform_f32(papel[0])
                    .uniform_f32(papel[1])
                    .uniform_f32(papel[2]),
            )
    };
    if !m.doble {
        return pinta(despues, Parte::Entera)
            .into_iter()
            .chain(pinta(antes, Parte::Entera).map(|p| hoja(0.0, p, "hoja-que-se-vuelve")))
            .collect();
    }
    [
        pinta(antes, Parte::Primera),
        pinta(despues, Parte::Segunda),
        pinta(antes, Parte::Segunda).map(|p| hoja(1.0, p, "hoja-por-delante")),
        pinta(despues, Parte::Primera).map(|p| hoja(2.0, p, "hoja-por-detras")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAY: fn(i32) -> bool = |_| true;

    fn hojeo(pasar: Pasar) -> Hojeo {
        let mut h = Hojeo::default();
        h.medir(1000.0, pasar, false, false);
        h
    }

    /// Mueve el dedo `dx` puntos en cada una de `veces` muestras, a 120 por segundo.
    fn mover(h: &mut Hojeo, t: &mut f64, dx: f32, veces: usize) {
        for _ in 0..veces {
            *t += 1.0 / 120.0;
            h.arrastrar(dx, *t, HAY);
        }
    }

    #[test]
    fn va_pegada_al_dedo_y_espera_aunque_se_pare() {
        let (mut h, mut t) = (hojeo(Pasar::Desliza), 0.0);
        h.coger();
        mover(&mut h, &mut t, -5.0, 20);
        assert_eq!((h.lejos(), h.fase()), (-100.0, Fase::Siguiente));
        // Con el dedo quieto encima, el muelle no se la lleva.
        for n in 0..120 {
            assert!(!h.latir(t + f64::from(n) / 60.0));
        }
        assert_eq!(h.lejos(), -100.0);
    }

    #[test]
    fn soltada_a_mitad_y_parada_vuelve_sola() {
        let (mut h, mut t) = (hojeo(Pasar::Curva), 0.0);
        h.coger();
        mover(&mut h, &mut t, -5.0, 40);
        assert_eq!(h.soltar(t + 0.5), None, "se paró antes de soltarla");
        while h.avanzar(1.0 / 120.0) {
            assert!((-200.0..0.0).contains(&h.lejos()));
        }
        assert_eq!((h.lejos(), h.fase()), (0.0, Fase::Quieta));
    }

    #[test]
    fn un_golpe_corto_pasa_y_uno_hacia_atras_la_devuelve() {
        let (mut h, mut t) = (hojeo(Pasar::Desliza), 0.0);
        h.coger();
        mover(&mut h, &mut t, -12.0, 6);
        assert_eq!(h.soltar(t), Some(1), "iba a 1440 puntos por segundo");
        h.parar();
        h.coger();
        mover(&mut h, &mut t, -12.0, 30);
        mover(&mut h, &mut t, 14.0, 12);
        assert!(h.lejos() < 0.0);
        assert_eq!(h.soltar(t), None, "al final iba de vuelta");
    }

    #[test]
    fn al_pasar_sigue_desde_donde_iba_y_a_la_misma_velocidad() {
        let (mut h, mut t) = (hojeo(Pasar::Curva), 0.0);
        h.coger();
        mover(&mut h, &mut t, -20.0, 20);
        let vuelta = h.vuelta.get();
        assert!((vuelta - 0.2).abs() < 1e-4, "{vuelta}");
        assert_eq!(h.soltar(t), Some(1));
        h.entrar(1);
        // Es la misma hoja a la misma altura, contada ahora desde la página nueva.
        assert_eq!(h.fase(), Fase::Anterior);
        assert!((h.vuelta.get() - vuelta).abs() < 1e-4);
        let antes = h.vuelta.get();
        h.avanzar(1.0 / 120.0);
        let paso = (h.vuelta.get() - antes) * 2000.0;
        assert!((14.0..40.0).contains(&paso), "un tirón de {paso}");
        while h.avanzar(1.0 / 120.0) {
            assert!(h.lejos() > 0.0, "no asoma la de más allá");
        }
    }

    #[test]
    fn se_coge_al_vuelo_y_se_deshace() {
        let (mut h, mut t) = (hojeo(Pasar::Desliza), 0.0);
        h.entrar(1);
        for _ in 0..10 {
            h.avanzar(1.0 / 120.0);
        }
        let donde = h.lejos();
        h.coger();
        assert_eq!(h.lejos(), donde);
        mover(&mut h, &mut t, 20.0, 12);
        assert!(h.lejos() > donde);
        assert_eq!(h.soltar(t), Some(-1), "vuelve a la que se iba");
    }

    #[test]
    fn sin_mas_paginas_cede_y_no_pasa() {
        let (mut h, mut t) = (hojeo(Pasar::Curva), 0.0);
        h.coger();
        for _ in 0..30 {
            t += 1.0 / 120.0;
            h.arrastrar(10.0, t, |hacia| hacia > 0);
        }
        assert!((60.0..170.0).contains(&h.lejos()), "{}", h.lejos());
    }

    #[test]
    fn en_un_manga_adelante_es_hacia_la_derecha() {
        let (mut h, mut t) = (hojeo(Pasar::Curva), 0.0);
        h.medir(1000.0, Pasar::Curva, false, true);
        h.coger();
        mover(&mut h, &mut t, 20.0, 20);
        assert_eq!(h.fase(), Fase::Siguiente);
        assert_eq!(h.soltar(t), Some(1));
        h.entrar(1);
        assert_eq!(h.fase(), Fase::Anterior);
        assert!(h.lejos() < 0.0);
    }

    #[test]
    fn la_de_al_lado_va_pegada_a_la_que_se_va() {
        let (mut h, mut t) = (hojeo(Pasar::Desliza), 0.0);
        h.coger();
        mover(&mut h, &mut t, -20.0, 10);
        assert_eq!((h.lado.get()[0], h.vecina.get()[0]), (-200.0, 800.0));
        // Cambia el ancho de la ventana: siguen juntas y a la misma altura.
        h.medir(500.0, Pasar::Desliza, false, false);
        assert_eq!((h.lado.get()[0], h.vecina.get()[0]), (-100.0, 400.0));
        mover(&mut h, &mut t, 20.0, 10);
        assert_eq!((h.lado.get()[0], h.vecina.get()[0]), (100.0, -400.0));
    }

    #[test]
    fn sin_efecto_pasa_igual_y_no_se_ve_moverse() {
        let (mut h, mut t) = (hojeo(Pasar::Nada), 0.0);
        h.coger();
        mover(&mut h, &mut t, -20.0, 20);
        assert_eq!((h.fase(), h.lado.get()), (Fase::Quieta, [0.0; 2]));
        assert_eq!(h.soltar(t), Some(1));
        h.entrar(1);
        assert!(!h.se_mueve());
    }

    #[test]
    fn cancelado_por_el_sistema_no_pasa() {
        let (mut h, mut t) = (hojeo(Pasar::Desliza), 0.0);
        h.coger();
        mover(&mut h, &mut t, -30.0, 20);
        h.dejar();
        while h.avanzar(1.0 / 120.0) {}
        assert_eq!(h.fase(), Fase::Quieta);
    }
}
