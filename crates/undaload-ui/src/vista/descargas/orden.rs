//! En qué orden van los renglones de Descargas cuando no van por estado.

use std::cmp::Ordering;
use std::collections::HashMap;

use super::Renglon;
use crate::formato;
use crate::lista::{Orden, Segun};
use crate::reproduccion::{Trozo, natural};
use crate::state::Fila;

/// Lo que se mira de un renglón.
struct Dato {
    /// Su motor aún no la tiene: va delante, que se acaba de pedir.
    entra: bool,
    nombre: Vec<Trozo>,
    tamano: Option<u64>,
    velocidad: Option<u64>,
    cuando: Option<i64>,
}

impl Dato {
    fn de(r: &Renglon, filas: &[Fila], segun: &Segun) -> Self {
        let suyas: Vec<&Fila> = match r {
            Renglon::Fila(i) => vec![&filas[*i]],
            Renglon::Conjunto(j) => j.filas.iter().map(|i| &filas[*i]).collect(),
            Renglon::Alta(_) | Renglon::Titulo { .. } => Vec::new(),
        };
        let nombre = match r {
            Renglon::Conjunto(j) => j.nombre.clone(),
            _ => suyas.first().map(|f| f.titulo()).unwrap_or_default(),
        };
        let suma = |de: fn(&Fila) -> Option<u64>| {
            let hay: Vec<u64> = suyas.iter().filter_map(|f| de(f)).collect();
            (!hay.is_empty()).then(|| hay.iter().sum::<u64>())
        };
        // La que sigue en ello es de ahora.
        let cuando = |f: &&Fila| {
            if f.terminada() {
                segun.terminaron.get(&f.id).copied()
            } else {
                Some(i64::MAX)
            }
        };
        Self {
            entra: matches!(r, Renglon::Alta(_)),
            nombre: natural(&formato::llano(&nombre)),
            tamano: suma(|f| f.tamano),
            velocidad: suma(a_cuanto_va).filter(|v| *v > 0),
            cuando: suyas.iter().filter_map(cuando).max(),
        }
    }

    fn frente_a(&self, otro: &Self, orden: Orden, al_reves: bool) -> Ordering {
        let suyo = match orden {
            Orden::Estado => Ordering::Equal,
            Orden::Nombre if al_reves => otro.nombre.cmp(&self.nombre),
            Orden::Nombre => Ordering::Equal,
            Orden::Tamano => de_mas_a_menos(self.tamano, otro.tamano, al_reves),
            Orden::Velocidad => de_mas_a_menos(self.velocidad, otro.velocidad, al_reves),
            Orden::Fecha => de_mas_a_menos(self.cuando, otro.cuando, al_reves),
        };
        let entra = otro.entra.cmp(&self.entra);
        entra.then(suyo).then_with(|| self.nombre.cmp(&otro.nombre))
    }
}

/// A cuánto va: lo que baja o, si ya no baja, lo que sube.
pub(super) fn a_cuanto_va(f: &Fila) -> Option<u64> {
    let algo = |v: Option<u64>| v.filter(|v| *v > 0);
    algo(f.velocidad).or_else(|| algo(f.subida))
}

/// Lo que no se sabe va siempre detrás.
fn de_mas_a_menos<T: Ord>(a: Option<T>, b: Option<T>, al_reves: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) if al_reves => a.cmp(&b),
        (Some(a), Some(b)) => b.cmp(&a),
        (a, b) => b.is_some().cmp(&a.is_some()),
    }
}

/// Pone en su orden unos renglones seguidos, sin títulos entre ellos.
pub(super) fn ordenar(tramo: &mut [Renglon], filas: &[Fila], segun: &Segun) {
    let (orden, al_reves) = segun.orden;
    let datos: Vec<Dato> = tramo.iter().map(|r| Dato::de(r, filas, segun)).collect();
    let mut puestos: Vec<usize> = (0..tramo.len()).collect();
    puestos.sort_by(|a, b| datos[*a].frente_a(&datos[*b], orden, al_reves));
    if let Some(antes) = &segun.antes {
        let estaba: HashMap<&str, usize> = antes.iter().map(String::as_str).zip(0..).collect();
        let de = |i: &usize| {
            let clave = tramo[*i].clave(filas);
            estaba.get(clave.as_str()).copied().unwrap_or(usize::MAX)
        };
        if segun.sin_mover {
            puestos.sort_by_key(de);
        } else {
            con_calma(&mut puestos, &datos, de, al_reves);
        }
    }
    let nuevos: Vec<Renglon> = puestos.iter().map(|i| tramo[*i].clone()).collect();
    tramo.clone_from_slice(&nuevos);
}

/// La velocidad cambia cada segundo: una adelanta a otra solo si va bastante más deprisa. Si no, la lista no pararía quieta.
fn con_calma(
    puestos: &mut [usize],
    datos: &[Dato],
    estaba: impl Fn(&usize) -> usize,
    al_reves: bool,
) {
    let movidas = |i: &usize| !datos[*i].entra && datos[*i].velocidad.is_some();
    // Ya van seguidas: detrás de lo que entra y delante de lo parado.
    let desde = puestos.iter().take_while(|i| datos[**i].entra).count();
    let hasta = desde + puestos[desde..].iter().take_while(|i| movidas(i)).count();
    let suyas = &mut puestos[desde..hasta];
    suyas.sort_by_key(estaba);
    let va = |i: usize| datos[i].velocidad.unwrap_or_default() as f64;
    let adelanta = |a: usize, b: usize| {
        if al_reves {
            va(a) * VENTAJA < va(b)
        } else {
            va(a) > va(b) * VENTAJA
        }
    };
    loop {
        let mut cambia = false;
        for i in 1..suyas.len() {
            if adelanta(suyas[i], suyas[i - 1]) {
                suyas.swap(i, i - 1);
                cambia = true;
            }
        }
        if !cambia {
            return;
        }
    }
}

/// Cuánto más deprisa tiene que ir una para ponerse delante de otra.
const VENTAJA: f64 = 1.25;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::State;

    fn escena() -> State {
        let mut s = State::default();
        let escena = crate::escenas::ESCENAS.iter().find(|e| e.0 == "descargas");
        escena.expect("escena").1(&mut s);
        s.altas.clear();
        s
    }

    fn se_ven(s: &State) -> Vec<Fila> {
        let suya = |v: super::super::Visible| s.fila_por_id(&v.ids[0]);
        super::super::en_orden(s)
            .into_iter()
            .filter_map(suya)
            .collect()
    }

    fn por(s: &mut State, orden: Orden, al_reves: bool) {
        s.preferencias.lista_descargas.orden = orden;
        s.preferencias.lista_descargas.al_reves = al_reves;
    }

    #[test]
    fn de_fabrica_van_como_siempre_y_por_grupos() {
        let s = escena();
        assert_eq!(s.preferencias.lista_descargas.orden, Orden::Estado);
        let grupos: Vec<_> = se_ven(&s).iter().map(crate::state::Grupo::de).collect();
        assert!(grupos.windows(2).all(|w| w[0] as usize <= w[1] as usize));
    }

    #[test]
    fn cada_orden_manda_en_toda_la_lista_y_lo_que_no_se_sabe_va_detras() {
        let mut s = escena();
        s.transferencias[0].tamano = None;
        let sin = s.transferencias[0].infohash.clone();
        let todas = se_ven(&s).len();
        for al_reves in [false, true] {
            por(&mut s, Orden::Tamano, al_reves);
            let hay = se_ven(&s);
            assert_eq!(hay.len(), todas, "no se pierde ninguna");
            assert_eq!(hay.last().map(|f| f.id.as_str()), Some(&*sin));
            let pesan: Vec<u64> = hay.iter().filter_map(|f| f.tamano).collect();
            let en_orden = |w: &[u64]| if al_reves { w[0] <= w[1] } else { w[0] >= w[1] };
            assert!(pesan.windows(2).all(en_orden), "{pesan:?}");
        }
        por(&mut s, Orden::Nombre, false);
        let nombres: Vec<_> = se_ven(&s)
            .iter()
            .map(|f| natural(&formato::llano(&f.titulo())))
            .collect();
        assert!(nombres.is_sorted());
    }

    #[test]
    fn por_velocidad_no_bailan_ni_se_van_de_debajo_del_puntero() {
        let mut s = escena();
        let ids: Vec<String> = (0..2)
            .map(|i| s.transferencias[i].infohash.clone())
            .collect();
        let pon = |s: &mut State, van: [u64; 2]| {
            for t in &mut s.transferencias {
                t.subida = None;
                t.velocidad = ids.iter().position(|id| *id == t.infohash).map(|i| van[i]);
            }
        };
        let primera = |s: &State| se_ven(s)[0].id.clone();
        por(&mut s, Orden::Velocidad, false);
        pon(&mut s, [2_000_000, 1_000_000]);
        assert_eq!(primera(&s), ids[0]);
        pon(&mut s, [2_000_000, 2_200_000]);
        assert_eq!(primera(&s), ids[0], "por tan poco no se cambian");
        crate::lista::anda_el_puntero(&mut s, &ids[0], true, 0.0);
        pon(&mut s, [2_000_000, 9_000_000]);
        assert_eq!(primera(&s), ids[0], "con el puntero encima tampoco");
        crate::lista::anda_el_puntero(&mut s, &ids[0], false, 0.0);
        pon(&mut s, [2_000_000, 9_100_000]);
        assert_eq!(primera(&s), ids[1]);
    }
}
