//! Los subtítulos que son imágenes, los de Blu-ray y DVD, durante un salto.
//!
//! Al saltar hacia atrás, mpv vacía los que tenía; si justo entonces se vuelve a pintar el fotograma de antes, se
//! queda con su hora y tira por pasado el rótulo de donde se llega, que ya no sale hasta el siguiente. Sin enseñarlos
//! mientras dura el salto, nadie le da esa hora.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::mpv::Mpv;

/// Lo que se espera a que acabe un salto que quizá no llegue a hacerse.
pub(crate) const SI_LLEGA: Duration = Duration::from_secs(1);
/// Lo que se espera a uno pedido: en una web lenta tarda, y sin rótulos no se queda nadie.
pub(crate) const HASTA_LLEGAR: Duration = Duration::from_secs(10);

/// Por qué no se ven ahora.
#[derive(Debug, Default)]
struct Vista {
    /// Hay una frase de muestra en su lugar.
    muestra: bool,
    /// El salto que está en marcha.
    salto: Option<u64>,
    saltos: u64,
}

impl Vista {
    fn salta(&mut self) -> u64 {
        self.saltos += 1;
        self.salto = Some(self.saltos);
        self.saltos
    }

    /// Ha acabado ese salto, o el que hubiera. Dice si con eso vuelven.
    fn llega(&mut self, cual: Option<u64>) -> bool {
        let era = self.salto.is_some() && cual.is_none_or(|n| self.salto == Some(n));
        if era {
            self.salto = None;
        }
        era
    }

    fn los_primeros(&self) -> &'static str {
        si_o_no(!self.muestra && self.salto.is_none())
    }

    fn los_segundos(&self) -> &'static str {
        si_o_no(self.salto.is_none())
    }
}

fn si_o_no(v: bool) -> &'static str {
    if v { "yes" } else { "no" }
}

fn es_imagen(codec: &str) -> bool {
    matches!(
        codec,
        "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" | "xsub"
    )
}

/// Lo comparten quien atiende a la app y quien escucha a mpv.
pub(crate) struct Rotulos {
    mpv: &'static Mpv,
    vista: Mutex<Vista>,
}

impl Rotulos {
    pub fn nuevos(mpv: &'static Mpv) -> Self {
        Self {
            mpv,
            vista: Mutex::default(),
        }
    }

    fn vista(&self) -> MutexGuard<'_, Vista> {
        self.vista.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn todos(&self, vista: &Vista) -> Result<(), String> {
        self.mpv
            .ordenar(&["set", "sub-visibility", vista.los_primeros()])?;
        self.mpv
            .ordenar(&["set", "secondary-sub-visibility", vista.los_segundos()])
    }

    /// Una frase de muestra ocupa su sitio, o se lo devuelve.
    pub fn con_muestra(&self, si: bool) -> Result<(), String> {
        let mut vista = self.vista();
        vista.muestra = si;
        self.mpv
            .ordenar(&["set", "sub-visibility", vista.los_primeros()])
    }

    /// Justo antes de pedir un salto. Los de texto se quedan como están.
    pub fn al_saltar(&'static self, como_mucho: Duration) -> Result<(), String> {
        let de_imagen = ["current-tracks/sub/codec", "current-tracks/sub2/codec"]
            .iter()
            .any(|cual| self.mpv.leer(cual).is_some_and(|c| es_imagen(&c)));
        if !de_imagen {
            return Ok(());
        }
        let numero = {
            let mut vista = self.vista();
            let numero = vista.salta();
            self.todos(&vista)?;
            numero
        };
        std::thread::spawn(move || {
            std::thread::sleep(como_mucho);
            let _ = self.volver(Some(numero));
        });
        Ok(())
    }

    /// Ya se ve donde se quería llegar.
    pub fn al_llegar(&self) -> Result<(), String> {
        self.volver(None)
    }

    fn volver(&self, cual: Option<u64>) -> Result<(), String> {
        let mut vista = self.vista();
        if vista.llega(cual) {
            self.todos(&vista)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_van_al_saltar_y_vuelven_al_llegar_sin_pisar_la_muestra() {
        let mut v = Vista::default();
        assert_eq!((v.los_primeros(), v.los_segundos()), ("yes", "yes"));
        assert!(!v.llega(None), "sin salto no hay nada que devolver");
        v.salta();
        assert_eq!((v.los_primeros(), v.los_segundos()), ("no", "no"));
        assert!(v.llega(None));
        assert_eq!((v.los_primeros(), v.los_segundos()), ("yes", "yes"));
        v.muestra = true;
        v.salta();
        assert!(v.llega(None));
        assert_eq!((v.los_primeros(), v.los_segundos()), ("no", "yes"));
    }

    /// Con la flecha apretada, el plazo del primer salto no los enseña a mitad del segundo.
    #[test]
    fn el_plazo_de_un_salto_no_vale_para_el_siguiente() {
        let mut v = Vista::default();
        let primero = v.salta();
        let segundo = v.salta();
        assert!(!v.llega(Some(primero)));
        assert_eq!(v.los_primeros(), "no");
        assert!(v.llega(Some(segundo)));
        assert_eq!(v.los_primeros(), "yes");
    }

    #[test]
    fn solo_los_que_son_imagenes() {
        assert!(es_imagen("hdmv_pgs_subtitle") && es_imagen("dvd_subtitle"));
        assert!(!es_imagen("ass") && !es_imagen("subrip") && !es_imagen("mov_text"));
    }
}
