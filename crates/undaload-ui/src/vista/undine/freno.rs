//! El freno de lo que propone: pocas veces, nunca lo que ya se ha dicho que no, y nada si se le pide que calle. Lo consulta
//! ella para lo suyo y el asistente para lo que se le ocurra a él: así no hay dos cuentas.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

const HORA: i64 = 3_600;
const DIA: i64 = 24 * HORA;
/// Las que caben en un día, y lo que pasa entre dos.
const AL_DIA: usize = 3;
const ENTRE: i64 = 2 * HORA;
/// Con dos «no» de la misma clase descansa un mes; con cuatro, hasta que se pida en Ajustes.
const CANSA: usize = 2;
const HARTA: usize = 4;
const DESCANSA: i64 = 30 * DIA;
/// Lo que se guarda de cada «no» a algo concreto: las que hacen más se olvidan antes.
const CABEN: usize = 400;

/// Lo que ha pasado con una propuesta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Contesta {
    Hecha,
    Aceptada,
    Rechazada,
}

/// Cuánto habla sin que se le pregunte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Habla {
    Mucho,
    #[default]
    LoJusto,
    Nada,
}

impl Habla {
    pub(crate) const TODAS: [Self; 3] = [Self::Mucho, Self::LoJusto, Self::Nada];

    pub(crate) fn nombre(self) -> &'static str {
        match self {
            Self::Mucho => t!("Mucho"; "cuánto habla Undine"),
            Self::LoJusto => t!("Lo justo"; "cuánto habla Undine"),
            Self::Nada => t!("Nada"; "cuánto habla Undine"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Freno {
    /// Cuándo ha propuesto algo, lo del último día.
    hechas: Vec<i64>,
    /// Los «no» de cada clase.
    noes: BTreeMap<String, Vec<i64>>,
    /// Lo que se ha dicho que no, por su huella, y cuándo.
    descartado: BTreeMap<String, i64>,
    /// Lo que ya se ha aceptado, para no contarlo como un «no».
    clases_calladas: BTreeSet<String>,
}

impl Freno {
    fn descartada(&self, clase: &str, huella: &str, ahora: i64) -> bool {
        let noes = self.noes.get(clase).map_or(&[][..], Vec::as_slice);
        let descansa = noes.len() >= CANSA && noes.last().is_some_and(|u| ahora - u < DESCANSA);
        self.descartado.contains_key(huella) || self.clases_calladas.contains(clase) || descansa
    }

    /// Un aviso de algo que hace falta saber: sin tope, pero un «no» también vale.
    pub fn puede_avisar(&self, clase: &str, huella: &str, ahora: i64) -> bool {
        !self.descartada(clase, huella, ahora)
    }

    pub fn puede_proponer(&self, clase: &str, huella: &str, ahora: i64) -> bool {
        // Con el reloj del Mac hacia atrás, lo de «luego» no frena para siempre.
        let hace_poco = |d: i64| {
            self.hechas
                .iter()
                .filter(move |h| (0..d).contains(&(ahora - **h)))
        };
        !self.descartada(clase, huella, ahora)
            && hace_poco(DIA).count() < AL_DIA
            && hace_poco(ENTRE).next().is_none()
    }

    pub fn apuntar(&mut self, clase: &str, huella: String, que: Contesta, ahora: i64) {
        match que {
            Contesta::Hecha => {
                self.hechas.retain(|h| (0..DIA).contains(&(ahora - h)));
                self.hechas.push(ahora);
            }
            // Le ha venido bien: los «no» de antes ya no cuentan.
            Contesta::Aceptada => {
                self.noes.remove(clase);
            }
            Contesta::Rechazada => {
                let suyos = self.noes.entry(clase.to_owned()).or_default();
                suyos.push(ahora);
                if suyos.len() >= HARTA {
                    self.clases_calladas.insert(clase.to_owned());
                }
                self.descartado.insert(huella, ahora);
                if self.descartado.len() > CABEN
                    && let Some(vieja) = self
                        .descartado
                        .iter()
                        .min_by_key(|(_, cuando)| **cuando)
                        .map(|(h, _)| h.clone())
                {
                    self.descartado.remove(&vieja);
                }
            }
        }
    }

    /// Cuántas veces se le ha dicho que no a algo concreto.
    pub fn descartadas(&self) -> usize {
        self.descartado.len()
    }

    pub fn olvidar(&mut self) {
        (self.noes, self.descartado, self.clases_calladas) = Default::default();
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const AHORA: i64 = 1_798_200_000;

    #[test]
    fn tres_al_dia_y_una_cada_dos_horas() {
        let mut f = Freno::default();
        let mut hechas = vec![];
        // Un día entero preguntando cada minuto.
        for minuto in 0..24 * 60 {
            let ahora = AHORA + minuto * 60;
            if f.puede_proponer("olvidada", &minuto.to_string(), ahora) {
                f.apuntar("olvidada", minuto.to_string(), Contesta::Hecha, ahora);
                hechas.push(minuto);
            }
        }
        assert_eq!(hechas, [0, 120, 240]);
        assert!(f.puede_proponer("olvidada", "x", AHORA + DIA + 1));
        // Los avisos no gastan ni tienen tope.
        assert!(f.puede_avisar("otro-idioma", "x", AHORA + 241 * 60));
    }

    #[test]
    fn un_no_se_recuerda_y_varios_callan_a_toda_la_clase() {
        let mut f = Freno::default();
        let no = |f: &mut Freno, que: &str, ahora| {
            f.apuntar("olvidada", que.to_owned(), Contesta::Rechazada, ahora);
        };
        no(&mut f, "a", AHORA);
        assert!(
            !f.puede_proponer("olvidada", "a", AHORA + 400 * DIA),
            "esa, nunca"
        );
        assert!(!f.puede_avisar("olvidada", "a", AHORA + 1));
        assert!(f.puede_proponer("olvidada", "b", AHORA + 1));
        no(&mut f, "b", AHORA + DIA);
        assert!(
            !f.puede_proponer("olvidada", "c", AHORA + 20 * DIA),
            "un mes"
        );
        assert!(
            f.puede_proponer("siguiente", "c", AHORA + 20 * DIA),
            "las demás, sí"
        );
        assert!(f.puede_proponer("olvidada", "c", AHORA + 32 * DIA));
        no(&mut f, "c", AHORA + 32 * DIA);
        no(&mut f, "d", AHORA + 80 * DIA);
        assert!(!f.puede_proponer("olvidada", "e", AHORA + 900 * DIA));
        f.olvidar();
        assert!(f.puede_proponer("olvidada", "e", AHORA + 900 * DIA));
    }

    #[test]
    fn si_la_acepta_los_no_de_antes_no_cuentan() {
        let mut f = Freno::default();
        f.apuntar("cabe", "a".to_owned(), Contesta::Rechazada, AHORA);
        f.apuntar("cabe", "b".to_owned(), Contesta::Aceptada, AHORA + DIA);
        f.apuntar("cabe", "c".to_owned(), Contesta::Rechazada, AHORA + 2 * DIA);
        assert!(f.puede_proponer("cabe", "d", AHORA + 3 * DIA));
    }
}
