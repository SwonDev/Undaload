//! La onda de lo que suena, lista para pintar, y el mar que se mueve con ella.

use std::path::{Path, PathBuf};

use rune::{Live, LiveText, Pixels};
use undaload_engines::onda::{Golpe, Onda, TRAMOS};

/// Dónde está el puntero sobre la onda.
#[derive(Debug)]
pub struct Senal {
    /// Está encima.
    pub encima: bool,
    /// En qué parte, de 0 a 1; menos de cero, en ninguna.
    pub parte: Live<f32>,
    /// Lo mismo, en puntos.
    pub en: Live<[f32; 2]>,
    /// Y dicho: qué segundo es ahí.
    pub dicho: LiveText,
}

impl Default for Senal {
    fn default() -> Self {
        Self {
            encima: false,
            parte: Live::new(-1.0),
            en: Live::new([0.0; 2]),
            dicho: LiveText::new(""),
        }
    }
}

/// La de lo que suena.
#[derive(Debug, Default)]
pub struct Puesta {
    ruta: Option<PathBuf>,
    onda: Option<Onda>,
    /// Los picos en una tira de un punto de alto, para el sombreador.
    tira: Option<Pixels>,
    /// Se está mirando.
    pub mirando: bool,
}

impl Puesta {
    pub(super) fn quitar(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn esperar(&mut self, ruta: &Path) {
        *self = Self {
            ruta: Some(ruta.to_owned()),
            mirando: true,
            ..Self::default()
        };
    }

    /// Llega la de esa canción. Si ya suena otra, no vale.
    pub(crate) fn poner(&mut self, ruta: &Path, onda: Option<Onda>) {
        if self.ruta.as_deref() != Some(ruta) {
            return;
        }
        self.mirando = false;
        self.tira = onda.as_ref().map(|o| {
            let puntos = o.picos.iter().flat_map(|p| [*p, *p, *p, 255]).collect();
            Pixels::from_rgba(TRAMOS as u32, 1, puntos)
        });
        self.onda = onda;
    }

    pub(super) fn puesta(&self) -> Option<&Onda> {
        self.onda.as_ref()
    }

    /// Para dibujarla.
    pub fn tira(&self) -> Option<&Pixels> {
        self.tira.as_ref()
    }
}

/// El mar de la música. Cada parte del sonido mueve una cosa: los graves levantan la ola, los medios la
/// encrespan y los agudos la hacen brillar. Sin música no se mueve.
#[derive(Debug)]
pub struct Marejada {
    /// Tiempo propio del agua.
    pub tiempo: Live<f32>,
    /// Graves, medios, agudos y fuerza, suavizados.
    pub golpe: Live<[f32; 4]>,
    va: [f32; 4],
    antes: Option<f64>,
}

impl Default for Marejada {
    fn default() -> Self {
        Self {
            tiempo: Live::new(31.0),
            golpe: Live::new([0.0; 4]),
            va: [0.0; 4],
            antes: None,
        }
    }
}

/// Lo que se mueve el agua si suena algo de lo que aún no se sabe cómo es: lo justo para que esté viva.
const A_CIEGAS: Golpe = Golpe {
    fuerza: 0.35,
    graves: 0.3,
    medios: 0.3,
    agudos: 0.2,
};

impl Marejada {
    /// Con la mar movida y quieta, para las escenas.
    pub(crate) fn de_muestra(&mut self) {
        self.va = [0.62, 0.55, 0.4, 0.7];
        self.golpe.set(self.va);
    }

    /// Avanza hasta `ahora`. `suena` es nada en pausa, y si suena, lo que hace el sonido en este momento.
    /// Devuelve si sigue moviéndose.
    pub(super) fn avanzar(
        &mut self,
        ahora: f64,
        suena: Option<Option<Golpe>>,
        quieto: bool,
    ) -> bool {
        if quieto {
            self.antes = None;
            return false;
        }
        let parado = suena.is_none() && self.va.iter().all(|v| *v < 0.004);
        if parado {
            self.antes = None;
            return false;
        }
        let dt = self
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.15)) as f32;
        let g = match suena {
            Some(g) => g.unwrap_or(A_CIEGAS),
            None => Golpe::default(),
        };
        let meta = [g.graves, g.medios, g.agudos, g.fuerza];
        for (va, meta) in self.va.iter_mut().zip(meta) {
            // Sube con el golpe y baja como el agua. En pausa se calma en medio segundo.
            let viveza = if suena.is_none() {
                7.0
            } else if meta > *va {
                14.0
            } else {
                3.2
            };
            *va += (meta - *va) * (1.0 - (-viveza * dt).exp());
        }
        self.golpe.set(self.va);
        // En pausa se para del todo: el paso del agua también depende de lo que suena.
        let ritmo = self.va[3].sqrt() * 1.1 + self.va[0] * 0.5;
        self.tiempo.set(self.tiempo.get() + ritmo * dt);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasar(m: &mut Marejada, t: &mut f64, segundos: f64, suena: Option<Option<Golpe>>) -> bool {
        let fin = *t + segundos;
        let mut sigue = false;
        while *t < fin {
            *t += 1.0 / 30.0;
            sigue = m.avanzar(*t, suena, false);
        }
        sigue
    }

    #[test]
    fn el_mar_sigue_a_la_musica_y_en_pausa_se_queda_quieto() {
        let (mut m, mut t) = (Marejada::default(), 0.0);
        assert!(!pasar(&mut m, &mut t, 1.0, None), "sin haber sonado");
        let fuerte = Golpe {
            fuerza: 1.0,
            graves: 1.0,
            medios: 0.2,
            agudos: 0.0,
        };
        assert!(pasar(&mut m, &mut t, 1.0, Some(Some(fuerte))));
        let [graves, medios, agudos, _] = m.golpe.get();
        assert!(graves > 0.9 && medios < 0.3 && agudos < 0.05);
        assert!(pasar(&mut m, &mut t, 1.0, Some(Some(Golpe::default()))));
        assert!(m.golpe.get()[0] < 0.1, "un silencio también se ve");
        pasar(&mut m, &mut t, 0.5, Some(Some(fuerte)));
        assert!(!pasar(&mut m, &mut t, 2.0, None));
        let parado = m.tiempo.get();
        pasar(&mut m, &mut t, 1.0, None);
        assert_eq!(m.tiempo.get(), parado);
        assert!(
            !m.avanzar(t, Some(Some(fuerte)), true),
            "con movimiento reducido"
        );
    }

    #[test]
    fn la_onda_de_otra_cancion_no_vale() {
        let mut p = Puesta::default();
        p.esperar(Path::new("/a"));
        p.poner(Path::new("/b"), Some(Onda::de_muestra()));
        assert!(p.tira().is_none() && p.mirando);
        p.poner(Path::new("/a"), Some(Onda::de_muestra()));
        assert!(p.tira().is_some() && !p.mirando);
    }
}
