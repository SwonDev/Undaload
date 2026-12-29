//! La ola de la app, viva: nace del agua, corre y contesta al puntero. Preside la portada y todo lo que
//! está vacío.
//!
//! Para ponerla en un sitio basta con [`ola_viva`]. El estado va en [`OlaViva`]: solo trabaja si alguien la
//! ha dibujado, la ventana se ve y nada pide calma. Hay dos, para que ir y venir de una pantalla vacía no
//! le cambie el paso a la de la portada.

use std::cell::Cell;
use std::sync::LazyLock;

use rune::{Color, El, Live, Pixels, ShaderSpec, el};

use super::Lienzo;
use super::tinta::{Ajustes, con_tinta};
use crate::state::State;

pub(crate) static OLA: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("ola.wgsl")));

/// Sus curvas, como distancias. Lo dibuja `scripts/icono.py`.
pub(super) static MAPA: LazyLock<Pixels> = LazyLock::new(|| {
    let mapa = rune::image::png_rgba8(include_bytes!("../../../../assets/ola-mapa.png"))
        .expect("el mapa es un PNG");
    let (ancho, alto) = mapa.dimensions();
    Pixels::from_rgba(ancho, alto, mapa.into_raw())
});

/// Segundos que da de sí el bucle, el mismo que en `ola.wgsl`.
const VUELTA: f32 = 12.0;
/// Segundos que tarda en nacer.
const NACE: f32 = 1.2;
/// Alto por ancho, y qué parte de una pieza de icono es el ancho.
const FORMA: f32 = 0.95 / 1.5;
const ANCHO: f32 = 1.5;
/// Segundos que dura una onda del puntero, y los que pasan hasta que puede salir otra.
const ONDA: f32 = 2.2;
const ENTRE_ONDAS: f32 = 0.55;

/// Segundos sin que nadie la toque hasta que baja de cadencia, como el mar.
const VIGILIA: f32 = 20.0;

/// Dónde se pone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lugar {
    /// La portada de Buscar: nace una vez, al abrir la app.
    Portada,
    /// Lo que se abre y se cierra (el estreno, «Acerca de»): nace cada vez.
    Dialogo,
    /// Una pantalla sin nada, o el asistente sin empezar: nace la primera que se ve.
    Vacio,
    /// El reproductor, con algo que solo suena.
    Disco,
}

impl Lugar {
    const CUANTOS: usize = 4;

    /// La ola que se ve ahí.
    fn suya(self, s: &State) -> &OlaViva {
        match self {
            Self::Portada | Self::Dialogo => &s.ola,
            Self::Vacio | Self::Disco => &s.ola_vacia,
        }
    }

    /// ¿Hay quien la vea moverse? Detrás del reproductor o de un visor, no; y en pausa el mar se para.
    fn se_mueve(self, s: &State) -> bool {
        match self {
            Self::Portada | Self::Dialogo => true,
            Self::Vacio => !super::tapada(s),
            Self::Disco => crate::reproduccion::en_la_ventana(s).is_some_and(|v| !v.pausa),
        }
    }
}

/// Cómo va la ola.
pub struct OlaViva {
    tiempo: Live<f32>,
    /// De 0, sin nacer, a 1, entera.
    nace: Live<f32>,
    /// La onda del puntero: x, y, segundos que lleva y fuerza.
    onda: Live<[f32; 4]>,
    antes: Option<f64>,
    /// Segundos desde que nació o se la tocó.
    descanso: Cell<f32>,
    /// Dónde se ha dibujado en esta vuelta y en la anterior.
    puesta: Cell<[bool; Lugar::CUANTOS]>,
    estaba: Cell<[bool; Lugar::CUANTOS]>,
    /// Ya ha nacido fuera de un diálogo.
    conocida: Cell<bool>,
    /// El sombreador está compilado: antes no se vería nacer.
    lista: Cell<bool>,
}

impl Default for OlaViva {
    fn default() -> Self {
        Self {
            tiempo: Live::new(0.0),
            nace: Live::new(1.0),
            onda: Live::new([0.0; 4]),
            antes: None,
            descanso: Cell::new(0.0),
            puesta: Cell::default(),
            estaba: Cell::default(),
            conocida: Cell::new(false),
            lista: Cell::new(false),
        }
    }
}

impl OlaViva {
    /// Otra vez desde el agua: había alguien en su sitio. Si aún no se puede dibujar no avanza, y se quedaría sin salir.
    pub(crate) fn renacer(&self) {
        if self.lista.get() {
            self.nace.set(0.0);
            self.descanso.set(0.0);
        }
    }

    #[cfg(test)]
    pub(crate) fn naciendo(&self) -> bool {
        self.nace.get() < 1.0
    }

    /// Empieza otra vista: nadie la ha puesto todavía. `lista`, si ya se puede dibujar.
    pub(crate) fn otra_vista(&self, lista: bool) {
        self.lista.set(lista);
        self.estaba.set(self.puesta.take());
    }

    fn poner(&self, lugar: Lugar, quieta: bool) {
        let mut puesta = self.puesta.get();
        puesta[lugar as usize] = true;
        self.puesta.set(puesta);
        let nueva =
            !self.estaba.get()[lugar as usize] && (lugar == Lugar::Dialogo || !self.conocida.get());
        if lugar != Lugar::Dialogo {
            self.conocida.set(true);
        }
        if nueva {
            self.descanso.set(0.0);
        }
        if nueva && !quieta {
            self.nace.set(0.0);
        }
    }

    /// Avanza hasta `ahora`. Sin nadie que la mire, o si algo pide `calma`, no hace nada. Devuelve si
    /// hace falta otro fotograma.
    #[must_use]
    pub fn avanzar(&mut self, ahora: f64, visible: bool, calma: bool) -> bool {
        if calma && self.nace.get() < 1.0 {
            self.nace.set(1.0);
        }
        if calma || !visible || !self.lista.get() || !self.puesta.get().contains(&true) {
            self.antes = None;
            return false;
        }
        let dt = self
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        self.descanso.set(self.descanso.get() + dt);
        self.tiempo.set((self.tiempo.get() + dt) % VUELTA);
        if self.nace.get() < 1.0 {
            self.nace.set((self.nace.get() + dt / NACE).min(1.0));
        }
        let [x, y, edad, fuerza] = self.onda.get();
        if fuerza > 0.0 {
            let sigue = if edad < ONDA { fuerza } else { 0.0 };
            self.onda.set([x, y, edad + dt, sigue]);
        }
        true
    }

    /// Va al ritmo de la pantalla: acaba de nacer o se la está tocando. Si no, basta con menos.
    pub fn despierta(&self) -> bool {
        self.descanso.get() < VIGILIA
    }

    #[cfg(test)]
    pub(crate) fn con_onda(&self) -> bool {
        self.onda.get()[3] > 0.0
    }

    #[cfg(test)]
    pub(crate) fn a_la_vista(&self) -> bool {
        self.puesta.get().contains(&true)
    }

    /// El puntero pasa por ahí, en piezas de icono: sale una onda.
    fn tocar(&self, x: f32, y: f32) {
        self.descanso.set(0.0);
        let [_, _, edad, fuerza] = self.onda.get();
        if fuerza == 0.0 || edad > ENTRE_ONDAS {
            self.onda.set([x, y, 0.0, 1.0]);
        }
    }
}

/// La ola viva, de `ancho` puntos; de alto mide [`alto_de`]. No dice nada a un lector de pantalla: el
/// nombre va siempre al lado.
pub(crate) fn ola_viva(s: &State, l: &Lienzo, lugar: Lugar, ancho: f32) -> El {
    // En una captura no hay tiempo de nacer: sale ya entera.
    let hecha = s.oceano.quieto.get() || s.tranquilo || !crate::sistema::con_ventana();
    let ola = lugar.suya(s);
    if lugar.se_mueve(s) {
        ola.poner(lugar, hecha);
    }
    let alto = alto_de(ancho);
    // Unos treinta puntos de lado en la ola, en medios puntos: en Retina, píxeles enteros.
    let lado = (ancho / ANCHO / 15.0).round().max(4.0) / 2.0;
    let ajustes =
        l.tk.puntos
            .iter()
            .fold(
                Ajustes::new()
                    .live_f32(&ola.tiempo)
                    .f32(lado)
                    .f32(1.0)
                    .live_f32(&ola.nace),
                |a, tinta: &Color| a.color(*tinta),
            )
            .live_vec4(&ola.onda)
            // Sobre claro, la espuma no puede ser blanca: es la tinta entera.
            .f32(if l.tk.dark { 0.30 } else { 0.0 });
    // La clave cambia al compilarse: así se repinta aunque esté quieta.
    let pieza = el()
        .key(if ola.lista.get() {
            "ola-viva"
        } else {
            "ola-viva-compilando"
        })
        .size(ancho, alto)
        .a11y_hidden()
        .on_pointer_move_local(move |s: &mut State, ev: rune::PointerEvent, tx| {
            let pieza = ANCHO / ev.w;
            lugar
                .suya(s)
                .tocar(ev.x * pieza - 0.25, ev.y * pieza + 0.05);
            tx.live_only();
        });
    con_tinta(pieza, &OLA, ajustes, Some(&MAPA))
}

/// Lo que mide de alto con ese ancho.
pub(crate) fn alto_de(ancho: f32) -> f32 {
    (ancho * FORMA).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasar(o: &mut OlaViva, t: &mut f64, segundos: f64, calma: bool) -> bool {
        let fin = *t + segundos;
        let mut sigue = false;
        while *t < fin {
            *t += 1.0 / 60.0;
            sigue = o.avanzar(*t, true, calma);
        }
        sigue
    }

    #[test]
    fn nace_una_vez_en_la_portada_y_cada_vez_en_un_dialogo() {
        let (mut o, mut t) = (OlaViva::default(), 0.0);
        o.otra_vista(true);
        o.poner(Lugar::Portada, false);
        assert!(o.naciendo());
        assert!(pasar(&mut o, &mut t, 1.4, false));
        assert!(!o.naciendo());
        // Se sigue viendo, se deja de ver y se vuelve.
        for vista in [true, false, true] {
            o.otra_vista(true);
            if vista {
                o.poner(Lugar::Portada, false);
            }
        }
        assert!(!o.naciendo());
        o.otra_vista(true);
        o.poner(Lugar::Dialogo, false);
        assert!(o.naciendo());
        pasar(&mut o, &mut t, 1.4, false);
        o.otra_vista(true);
        o.poner(Lugar::Dialogo, false);
        assert!(!o.naciendo(), "sigue abierto");
        o.otra_vista(true);
        o.otra_vista(true);
        o.poner(Lugar::Dialogo, false);
        assert!(o.naciendo(), "se ha vuelto a abrir");
    }

    #[test]
    fn en_las_pantallas_vacias_nace_la_primera_vez_y_en_pausa_no_vuelve_a_nacer() {
        let (mut o, mut t) = (OlaViva::default(), 0.0);
        o.otra_vista(true);
        o.poner(Lugar::Vacio, false);
        assert!(o.naciendo());
        pasar(&mut o, &mut t, 1.4, false);
        for lugar in [None, Some(Lugar::Vacio), None, Some(Lugar::Disco)] {
            o.otra_vista(true);
            if let Some(lugar) = lugar {
                o.poner(lugar, false);
            }
            assert_eq!(pasar(&mut o, &mut t, 0.1, false), lugar.is_some());
            assert!(!o.naciendo(), "{lugar:?}");
        }
    }

    #[test]
    fn sin_que_se_vea_o_con_calma_no_trabaja_y_esta_entera() {
        let (mut o, mut t) = (OlaViva::default(), 0.0);
        o.otra_vista(true);
        assert!(!pasar(&mut o, &mut t, 1.0, false), "nadie la ha puesto");
        o.poner(Lugar::Portada, true);
        assert!(!o.naciendo(), "con «Reducir movimiento» sale hecha");
        assert!(!pasar(&mut o, &mut t, 1.0, true));
        assert_eq!(o.tiempo.get(), 0.0);
        assert!(!o.avanzar(t, false, false), "tapada");
        // Se pide calma a medio nacer.
        o.otra_vista(true);
        o.otra_vista(true);
        o.poner(Lugar::Dialogo, false);
        pasar(&mut o, &mut t, 0.3, false);
        assert!(o.naciendo());
        assert!(!pasar(&mut o, &mut t, 0.1, true) && !o.naciendo());
    }

    #[test]
    fn el_puntero_echa_una_onda_y_se_apaga() {
        let (mut o, mut t) = (OlaViva::default(), 0.0);
        o.otra_vista(true);
        o.poner(Lugar::Portada, true);
        o.tocar(0.5, 0.5);
        pasar(&mut o, &mut t, 0.2, false);
        o.tocar(0.9, 0.9);
        assert_eq!(o.onda.get()[0], 0.5, "la primera aún no ha crecido");
        pasar(&mut o, &mut t, 0.5, false);
        o.tocar(0.9, 0.9);
        assert_eq!(o.onda.get()[0], 0.9);
        pasar(&mut o, &mut t, 3.0, false);
        assert_eq!(o.onda.get()[3], 0.0);
        assert!(o.despierta());
        assert!(pasar(&mut o, &mut t, 20.0, false), "sigue viva");
        assert!(!o.despierta(), "pero más despacio");
        o.tocar(0.5, 0.5);
        assert!(o.despierta());
    }

    /// La ola desde que nace, fotograma a fotograma: `UNDALOAD_TIRAS=carpeta`. Con `UNDALOAD_OLA`, cuántos.
    #[test]
    #[ignore = "escribe los fotogramas donde diga UNDALOAD_TIRAS"]
    fn fotogramas_de_la_ola() {
        use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
        let salida = std::env::var("UNDALOAD_TIRAS").expect("UNDALOAD_TIRAS");
        let leer = |clave: &str, si_no: u32| {
            std::env::var(clave).map_or(si_no, |n| n.parse().expect("un número"))
        };
        let (cuantos, cada) = (leer("UNDALOAD_OLA", 240), leer("UNDALOAD_OLA_CADA", 1));
        for (tema, nombre) in [
            (crate::theme::Tema::Oscuro, "oscuro"),
            (crate::theme::Tema::Claro, "claro"),
        ] {
            let ajustes = HeadlessStepperConfig::default()
                .size(760.0, 560.0)
                .scale(leer("UNDALOAD_OLA_ESCALA", 2) as f32)
                .fps(60.0)
                .scene("inicio")
                .gpu_timestamps(false);
            let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
            visor.update(|s, _| s.tema = tema);
            visor.step_frames(2).expect("arranque");
            visor.update(|s, _| _ = s.ola.nace.set(0.0));
            for n in 0..cuantos {
                if n == 150 {
                    visor.update(|s, _| s.ola.tocar(0.35, 0.45));
                }
                if n % cada > 0 {
                    visor.step_frames(1).expect("fotograma");
                    continue;
                }
                let (f, _) = visor.step_and_read_rgba().expect("fotograma");
                let ruta = format!("{salida}/{nombre}-{n:04}.rgba");
                std::fs::write(ruta, &f.bytes).expect("guardar");
            }
        }
    }
}
