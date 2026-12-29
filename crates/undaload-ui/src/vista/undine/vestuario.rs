//! Qué prenda le toca. La que haya elegido la persona; si no, la del día grande, la de lo que está haciendo, la de la hora o
//! la de la estación. El día que no toca nada va como siempre, que es lo más frecuente: si la llevara siempre, dejaría de
//! verse.

use undaload_sistema::celebradas::{Estacion, Fiesta};

use super::adornos::Adorno;
use super::trajes::Traje;
use crate::state::State;

/// Segundos que sigue con la prenda de lo que estaba haciendo: no se la pone y se la quita a cada paso.
const SIGUE: f64 = 90.0;

/// Lo que hace y tiene su prenda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Oficio {
    /// Busca a fondo.
    Bucea,
    /// Averigua por qué algo no va.
    Averigua,
    Ordena,
    Repara,
    Reparte,
}

impl Oficio {
    const fn traje(self) -> Traje {
        match self {
            Self::Bucea => Traje::Escafandra,
            Self::Averigua => Traje::Detective,
            Self::Ordena => Traje::Biblioteca,
            Self::Repara => Traje::Taller,
            Self::Reparte => Traje::Cartera,
        }
    }
}

textos! {
    /// Las que se pueden elegir: cómo se guarda, cómo se llama y cuál es.
    pub(crate) const PRENDAS: [(&str, &str, Option<Traje>); 12] = [
        ("", t!("La que ella quiera"), None),
        ("suyo", t!("Solo su vestido"), Some(Traje::Suyo)),
        ("abrigo", t!("Bufanda y manoplas"), Some(Traje::Abrigo)),
        ("flor", t!("Una flor en el pelo"), Some(Traje::Verano)),
        ("lluvia", t!("Gorro de lluvia"), Some(Traje::Lluvia)),
        ("dormir", t!("Gorro de dormir"), Some(Traje::Dormir)),
        ("escafandra", t!("Escafandra"), Some(Traje::Escafandra)),
        ("detective", t!("Gorra de detective"), Some(Traje::Detective)),
        ("biblioteca", t!("Gafas y lápiz en el moño"), Some(Traje::Biblioteca)),
        ("taller", t!("Gafas de taller"), Some(Traje::Taller)),
        ("cartera", t!("Gorra y bolsa de cartera"), Some(Traje::Cartera)),
        ("cascos", t!("Cascos al cuello"), Some(Traje::Cascos)),
    ];
}

/// Cuál es la elegida, por su sitio en la lista. Una que ya no exista es como no elegir.
pub(crate) fn elegida(s: &State) -> usize {
    let suya = &s.preferencias.traje;
    PRENDAS
        .iter()
        .position(|(id, ..)| id == suya)
        .unwrap_or_default()
}

/// ¿Se puede guardar? Vacío es la que ella quiera.
pub(crate) fn se_puede_elegir(id: &str) -> bool {
    PRENDAS.iter().any(|(suyo, ..)| *suyo == id)
}

/// La del día grande.
const fn de_fiesta(fiesta: Fiesta) -> Option<Traje> {
    let adorno = match fiesta {
        Fiesta::AñoNuevo | Fiesta::Uvas | Fiesta::Nochevieja | Fiesta::SanPatricio => {
            Adorno::Fiesta
        }
        Fiesta::VisperaDeReyes | Fiesta::Reyes => Adorno::Corona,
        Fiesta::Carnaval => Adorno::Parche,
        Fiesta::Midsommar => Adorno::Laurel,
        Fiesta::Halloween => Adorno::Bruja,
        Fiesta::SanNicolas | Fiesta::Nochebuena | Fiesta::Navidad => Adorno::Navidad,
        Fiesta::SanValentin => Adorno::Lazo,
        _ => return None,
    };
    Some(Traje::Fiesta(adorno))
}

/// Un número que depende solo del día: así la prenda dura el día entero y al abrir otra vez es la misma.
const fn dado(dia: i64, caras: u64) -> u64 {
    let mut n = (dia as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    n ^= n >> 31;
    n = n.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (n ^ (n >> 29)) % caras
}

/// La del tiempo que hace, sin mirarlo: la de la estación, algunos días.
fn de_temporada(estacion: Option<Estacion>, dia: i64) -> Traje {
    match estacion {
        Some(Estacion::Invierno) if dado(dia, 5) < 2 => Traje::Abrigo,
        Some(Estacion::Verano) if dado(dia, 5) < 2 => Traje::Verano,
        Some(Estacion::Otoño) if dado(dia, 5) == 0 => Traje::Lluvia,
        _ => Traje::Suyo,
    }
}

/// La que toca ahora. `oficio`, lo último que ha hecho y tiene su prenda, y a qué hora.
pub(super) fn toca(s: &State, oficio: Option<(Oficio, f64)>, ahora: f64) -> Traje {
    let (_, _, elegida) = PRENDAS[elegida(s)];
    if let Some(t) = elegida {
        return t;
    }
    // En las escenas y en las pruebas, solo si dicen qué día es.
    if s.entorno.mudo && s.celebra.hoy.is_none() {
        return Traje::Suyo;
    }
    let dia = crate::celebra::dia_de_hoy(s);
    if crate::celebra::es_su_cumple(s, dia) {
        return Traje::Fiesta(Adorno::Fiesta);
    }
    if let Some(t) = crate::celebra::fiesta(s, dia).and_then(de_fiesta) {
        return t;
    }
    if let Some((oficio, _)) = oficio.filter(|(_, desde)| ahora - desde < SIGUE) {
        return oficio.traje();
    }
    if crate::musica::sonando(s) {
        return Traje::Cascos;
    }
    if s.celebra.hora() < 6 {
        return Traje::Dormir;
    }
    de_temporada(crate::celebra::estacion(s, dia), dia)
}

/// Lo que se está haciendo ahora mismo y tiene su prenda.
pub(super) fn oficio(s: &State) -> Option<Oficio> {
    let a_fondo = s
        .mas_webs
        .trabajo
        .as_ref()
        .is_some_and(|t| t.fase == crate::mas_webs::Fase::Buscando);
    a_fondo.then_some(Oficio::Bucea)
}

/// La prenda que lleva, y cuánto se la ha puesto.
#[derive(Clone, Copy, Debug, Default)]
pub struct Percha {
    pub puesto: Traje,
    pub cuanto: f32,
    pub quiere: Traje,
}

impl Percha {
    /// Se quita una y se pone la otra: nunca dos a la vez. Con algo que no deje sitio, se la quita mientras.
    pub fn vestir(&mut self, adorno: Adorno, dt: f32) {
        let quiere = if self.quiere.cabe_con(adorno) {
            self.quiere
        } else {
            Traje::Suyo
        };
        if self.puesto == quiere {
            self.cuanto = (self.cuanto + dt * 3.0).min(1.0);
            return;
        }
        self.cuanto -= dt * 6.0;
        if self.cuanto <= 0.0 || self.puesto == Traje::Suyo {
            (self.puesto, self.cuanto) = (quiere, 0.0);
        }
    }

    /// ¿Lleva otra cosa que la que toca?
    pub fn desfasada(&self, adorno: Adorno) -> bool {
        let quiere = if self.quiere.cabe_con(adorno) {
            self.quiere
        } else {
            Traje::Suyo
        };
        self.puesto != quiere || self.cuanto < 1.0 && quiere != Traje::Suyo
    }

    /// Sin verla vestirse.
    pub fn ya(&mut self, adorno: Adorno) {
        self.vestir(adorno, 1.0);
        self.vestir(adorno, 1.0);
    }
}

#[cfg(test)]
mod pruebas {
    use undaload_sistema::calendario::dias;

    use super::*;

    fn en(pais: &str, dia: (i64, u32, u32), hora: u32) -> State {
        let mut s = State::default();
        s.celebra.pais = Some(pais.to_owned());
        s.celebra.hoy = Some(dia);
        s.celebra.hora = Some(hora);
        s
    }

    #[test]
    fn cada_dia_grande_lleva_lo_suyo_y_manda_lo_que_elija_la_persona() {
        for (pais, dia, traje) in [
            ("ES", (2027, 1, 6), Traje::Fiesta(Adorno::Corona)),
            ("MX", (2027, 10, 31), Traje::Fiesta(Adorno::Bruja)),
            ("GB", (2027, 12, 25), Traje::Fiesta(Adorno::Navidad)),
        ] {
            let mut s = en(pais, dia, 12);
            assert_eq!(toca(&s, None, 0.0), traje, "{pais}");
            "taller".clone_into(&mut s.preferencias.traje);
            assert_eq!(toca(&s, None, 0.0), Traje::Taller);
            "una que ya no está".clone_into(&mut s.preferencias.traje);
            assert_eq!(toca(&s, None, 0.0), traje);
            s.preferencias.traje.clear();
            s.preferencias.sin_celebrar = true;
            assert!(!matches!(toca(&s, None, 0.0), Traje::Fiesta(_)));
        }
        assert!(!matches!(
            toca(&en("SA", (2027, 12, 25), 12), None, 0.0),
            Traje::Fiesta(_)
        ));
    }

    /// Dos días de cada cinco, y en cada mitad del mundo cuando es su invierno.
    #[test]
    fn la_bufanda_sale_algunos_dias_de_su_invierno() {
        let cuantos = |pais: &str, desde: i64| {
            let abrigada = |d: &i64| {
                let s = en(pais, undaload_sistema::calendario::fecha(*d), 12);
                toca(&s, None, 0.0) == Traje::Abrigo
            };
            (desde..desde + 60).filter(abrigada).count()
        };
        let (enero, julio) = (dias(2027, 1, 8), dias(2027, 6, 25));
        assert!((14..=34).contains(&cuantos("ES", enero)));
        assert!((14..=34).contains(&cuantos("CL", julio)));
        assert_eq!((cuantos("ES", julio), cuantos("CL", enero)), (0, 0));
        assert_eq!(cuantos("CO", enero), 0, "donde no hay invierno, nunca");
    }

    #[test]
    fn la_de_lo_que_hace_dura_un_rato_y_se_le_pasa() {
        let s = en("ES", (2027, 4, 14), 12);
        let suya = Some((Oficio::Averigua, 100.0));
        assert_eq!(toca(&s, suya, 110.0), Traje::Detective);
        assert_ne!(toca(&s, suya, 100.0 + SIGUE + 1.0), Traje::Detective);
        assert_eq!(toca(&en("ES", (2027, 4, 14), 3), None, 0.0), Traje::Dormir);
    }

    /// Nunca lleva dos cosas en la cabeza.
    #[test]
    fn se_la_quita_para_ponerse_otra_cosa_y_se_la_vuelve_a_poner() {
        let mut p = Percha {
            quiere: Traje::Detective,
            ..Percha::default()
        };
        p.ya(Adorno::Nada);
        assert_eq!((p.puesto, p.cuanto), (Traje::Detective, 1.0));
        let mut antes = p.cuanto;
        for _ in 0..60 {
            p.vestir(Adorno::Corona, 1.0 / 60.0);
            assert!(p.puesto == Traje::Suyo || p.cuanto < antes);
            antes = p.cuanto;
        }
        assert_eq!(p.puesto, Traje::Suyo);
        p.ya(Adorno::Libro);
        assert_eq!(p.puesto, Traje::Detective, "un libro no estorba");
    }
}
