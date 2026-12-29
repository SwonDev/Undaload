//! Undine en el móvil: unos segundos de ella, en puntos, que la página repite.
//!
//! La dibuja aquí la misma figura que en la ventana y viaja lo que lleva cada punto: allí solo se pinta, con las reglas
//! de `undine.wgsl`. Cada tira se hace una vez, sin mirar a la que esté en la ventana ni gastar en su hilo.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::emocion::Emocion;
use super::trazo::TOPE;
use super::{Encuadre, Faena, Gesto, HALLA, SIENTE, Undine, siente, ultima_tarea};
use crate::modelo::Modelo;
use crate::state::{Rol, State};

/// Fotogramas por segundo. La página funde uno con otro: se ve seguido.
const RITMO: u8 = 12;
/// Los de una vuelta, y los que se funden con el principio para que no se note dónde vuelve a empezar.
const CUADROS: usize = 48;
const FUNDIDO: usize = 8;
/// El alto con el que se decide cuántos puntos lleva: el que tiene en el móvil.
const ALTO: f32 = 216.0;
/// Las que se guardan hechas.
const GUARDADAS: usize = 12;

/// Lo que hace en una tira.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Que {
    Gesto(Gesto),
    Faena(usize),
    Siente(Emocion),
}

const GESTOS: [(&str, Gesto); 6] = [
    ("quieta", Gesto::Quieta),
    ("escucha", Gesto::Escucha),
    ("consigue", Gesto::Consigue),
    ("no-puede", Gesto::NoPuede),
    ("pregunta", Gesto::Pregunta),
    ("duerme", Gesto::Duerme),
];

impl Que {
    fn nombre(self) -> String {
        match self {
            Self::Gesto(g) => {
                let suyo = GESTOS.iter().find(|(_, otro)| *otro == g);
                suyo.map_or("quieta", |(n, _)| n).to_owned()
            }
            Self::Faena(cual) => format!("faena-{}", cual % Faena::RONDA.len()),
            Self::Siente(e) => format!("siente-{}", e.nombre()),
        }
    }

    /// El de un nombre que llega de fuera: solo vale uno de los suyos.
    fn de(nombre: &str) -> Option<Self> {
        let faenas = (0..Faena::RONDA.len()).map(Self::Faena);
        let gestos = GESTOS.iter().map(|(_, g)| Self::Gesto(*g));
        let siente = Emocion::TODAS.into_iter().map(Self::Siente);
        gestos
            .chain(faenas)
            .chain(siente)
            .find(|q| q.nombre() == nombre)
    }
}

/// Cuántas veces ha hablado la persona, y cuáles son la última búsqueda y la última tarea que han acabado.
type Visto = (usize, Option<u64>, Option<(u64, bool)>);

/// Lo que dura un momento: qué se ha contado ya, y hasta cuándo se le nota.
#[derive(Debug, Default)]
pub(crate) struct Momento {
    /// Los mensajes de la persona y las cosas acabadas que ya ha visto.
    visto: Option<Visto>,
    siente: Option<(Que, Instant)>,
}

/// Lo que se le puede notar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Nota {
    /// Lo que siente y lo que hace.
    Todo,
    /// Nada: de lo que se habla no sale del Mac, y tampoco después.
    Nada,
}

/// Lo que hace ella ahora, para el móvil. Se mira lo que pasa y no a la de la ventana, que tapada no se mueve. Nada, si
/// la persona la ha quitado.
pub(crate) fn toca(s: &State, m: &mut Momento, nota: Nota) -> Option<String> {
    if !s.preferencias.undine {
        return None;
    }
    let ahora = Instant::now();
    let mut suyos = s.mensajes.iter().filter(|m| m.rol == Rol::Usuario);
    let dichos = suyos.clone().count();
    let ultimo = s.mensajes.last();
    let acabada = s.busqueda.as_ref().filter(|b| {
        ultimo.is_some_and(|m| m.busqueda == Some(b.id)) && !super::super::asistente::buscando(s)
    });
    let visto = (dichos, acabada.map(|b| b.id), ultima_tarea(s));
    let antes = m.visto.replace(visto);
    let dura = |que, segundos: f32| Some((que, ahora + Duration::from_secs_f32(segundos)));
    if nota == Nota::Nada {
        m.siente = None;
        return Some(Que::Gesto(Gesto::Quieta).nombre());
    }
    // Lo de antes de mirar ya pasó.
    if let Some(antes) = antes {
        if visto.0 > antes.0 {
            let e = suyos.next_back().and_then(|m| siente::de_texto(&m.texto));
            m.siente = e.and_then(|e| dura(Que::Siente(e), SIENTE));
        }
        if let Some(b) = acabada.filter(|_| visto.1 != antes.1) {
            let hay = ultimo
                .is_some_and(|m| !m.resultados.is_empty() || crate::encontrar::pregunta_cual(m));
            let e = siente::de_texto(&b.texto)
                .or_else(|| b.categoria.and_then(siente::de_categoria))
                .unwrap_or(Emocion::Contenta);
            m.siente = if hay {
                dura(Que::Siente(e), HALLA)
            } else {
                dura(Que::Siente(Emocion::Drama), SIENTE)
            };
        }
        if let Some((_, bien)) = visto.2.filter(|_| visto.2 != antes.2) {
            let g = if bien {
                Gesto::Consigue
            } else {
                Gesto::NoPuede
            };
            m.siente = dura(Que::Gesto(g), HALLA);
        }
    }
    m.siente = m.siente.take().filter(|(_, hasta)| *hasta > ahora);
    let ocupada = Que::Faena(dichos);
    let que = match Gesto::toca(s) {
        // Lo que espera a la persona va delante de lo que siente.
        g @ (Gesto::Pregunta | Gesto::NoPuede) => Que::Gesto(g),
        _ if m.siente.is_some() => m.siente.map_or(ocupada, |(que, _)| que),
        Gesto::Trabaja | Gesto::Piensa => ocupada,
        _ if super::super::asistente::buscando(s) => ocupada,
        _ if !s.asistente.motor_elegido
            && matches!(s.modelo, Modelo::Impedido(_) | Modelo::Fallo(_)) =>
        {
            Que::Gesto(Gesto::Duerme)
        }
        // Que en el Mac se esté escribiendo algo es cosa del Mac.
        _ => Que::Gesto(Gesto::Quieta),
    };
    Some(que.nombre())
}

/// Las que ya se han hecho, la última usada al final.
#[derive(Debug, Default)]
pub(crate) struct Hechas(VecDeque<(String, Arc<[u8]>)>);

impl Hechas {
    pub(crate) fn coger(&mut self, nombre: &str) -> Option<Arc<[u8]>> {
        let i = self.0.iter().position(|(n, _)| n == nombre)?;
        let suya = self.0.remove(i)?;
        let tira = suya.1.clone();
        self.0.push_back(suya);
        Some(tira)
    }

    pub(crate) fn guardar(&mut self, nombre: String, tira: Arc<[u8]>) {
        self.0.retain(|(n, _)| *n != nombre);
        self.0.push_back((nombre, tira));
        if self.0.len() > GUARDADAS {
            self.0.pop_front();
        }
    }
}

/// Dibuja una tira. Cuesta unas décimas de segundo: fuera del hilo de la ventana.
///
/// Empieza por columnas, filas, cuadros, ritmo y la columna de su eje (multiplicada por dos). Después va un byte por
/// punto, cuadro a cuadro: arriba, cinco bits de densidad; abajo, tres de espuma. Desde el segundo cuadro se da lo que
/// cambia respecto al anterior, que casi siempre es nada y se comprime muy bien.
pub(crate) fn dibujar(nombre: &str) -> Option<Vec<u8>> {
    let que = Que::de(nombre)?;
    let mut u = Undine::default();
    u.otra_vista(true);
    u.sitio.set(Some([0.0; 2]));
    match que {
        Que::Gesto(g) => u.fijar(g),
        Que::Faena(cual) => u.fijar_faena(cual),
        Que::Siente(e) => u.fijar_emocion(e),
    }
    let encuadre = Encuadre::Busto;
    let lado = encuadre.lado(ALTO);
    u.poner(encuadre, ALTO, lado);
    let (columnas, filas) = {
        let p = u.pizarra.borrow();
        let z = &p.as_ref()?.trazo;
        (z.columnas, z.filas)
    };
    let gesto = if let Que::Gesto(g) = que {
        g
    } else {
        Gesto::Quieta
    };
    // Los muelles van a pasos cortos, aunque solo se guarde uno de cada varios.
    const PASOS: usize = 5;
    let paso = 1.0 / f64::from(RITMO) / PASOS as f64;
    let mut ahora = 0.0;
    let mut cuadro = |u: &mut Undine| {
        for i in 1..=PASOS {
            ahora += paso;
            // Solo se dibuja el que se guarda.
            if let Some(p) = &mut *u.pizarra.borrow_mut() {
                p.cuando = if i == PASOS { f64::MIN } else { f64::MAX };
            }
            let _ = u.avanzar(ahora, true, false, gesto, None, None);
        }
        let p = u.pizarra.borrow();
        let puntos = p.as_ref().map(|p| p.trazo.imagen().2);
        puntos.unwrap_or_default()
    };
    // Lo que tarda en ponerse como va a estar.
    for _ in 0..RITMO {
        cuadro(&mut u);
    }
    let todos: Vec<Vec<u8>> = (0..CUADROS + FUNDIDO).map(|_| cuadro(&mut u)).collect();
    let mide = columnas * filas;
    let [x, _, ancho, _] = encuadre.marco();
    let eje = -x / ancho * columnas as f32;
    let mut tira = vec![
        u8::try_from(columnas).ok()?,
        u8::try_from(filas).ok()?,
        CUADROS as u8,
        RITMO,
        (eje * 2.0).round() as u8,
    ];
    let mut antes = vec![0_u8; mide];
    for i in 0..CUADROS {
        // Los primeros son el final de la vuelta deshaciéndose en el principio.
        let funde = (i < FUNDIDO).then(|| (i + 1) as f32 / (FUNDIDO + 1) as f32);
        for (n, antes) in antes.iter_mut().enumerate() {
            let de = |cuadro: usize, canal: usize| f32::from(todos[cuadro][n * 4 + canal]) / 255.0;
            let lleva = |canal| match funde {
                Some(k) => de(CUADROS + i, canal) * (1.0 - k) + de(i, canal) * k,
                None => de(i, canal),
            };
            let (densidad, espuma) = (lleva(0), lleva(1));
            let punto = ((densidad * 31.0).round() as u8) << 3 | (espuma * 7.0).round() as u8;
            // Donde no se enciende nada, la espuma da igual.
            let punto = if densidad * TOPE < 0.01 { 0 } else { punto };
            tira.push(punto.wrapping_sub(*antes));
            *antes = punto;
        }
    }
    Some(tira)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Mensaje;

    fn cuadros(tira: &[u8]) -> Vec<Vec<u8>> {
        let mide = tira[0] as usize * tira[1] as usize;
        let mut va = vec![0_u8; mide];
        tira[5..]
            .chunks(mide)
            .map(|c| {
                for (v, d) in va.iter_mut().zip(c) {
                    *v = v.wrapping_add(*d);
                }
                va.clone()
            })
            .collect()
    }

    #[test]
    fn solo_se_dibuja_lo_que_ella_sabe_hacer() {
        for malo in [
            "",
            "quieta/..",
            "siente-",
            "siente-nada",
            "faena-8",
            "Quieta",
            "faena-00",
        ] {
            assert_eq!(Que::de(malo), None, "{malo}");
        }
        for (nombre, g) in GESTOS {
            assert_eq!(Que::de(nombre), Some(Que::Gesto(g)));
        }
        for e in Emocion::TODAS {
            assert_eq!(Que::de(&Que::Siente(e).nombre()), Some(Que::Siente(e)));
        }
    }

    /// Se mueve, vuelve a empezar sin salto y cabe en lo que tarda en abrirse una foto.
    #[test]
    fn una_tira_se_mueve_y_vuelve_a_empezar_sin_salto() {
        for nombre in ["quieta", "faena-0", "siente-miedo", "consigue"] {
            let tira = dibujar(nombre).expect("la dibuja");
            let todos = cuadros(&tira);
            assert_eq!(todos.len(), CUADROS, "{nombre}");
            let encendidos = todos[0].iter().filter(|p| **p > 0).count();
            assert!(encendidos > 800, "{nombre}: {encendidos}");
            let cambia = |a: &[u8], b: &[u8]| -> f64 {
                let suma = a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b) >> 3));
                suma.sum::<f64>() / encendidos as f64
            };
            let entre: Vec<f64> = todos.windows(2).map(|w| cambia(&w[0], &w[1])).collect();
            let mayor = entre.iter().copied().fold(0.0, f64::max);
            assert!(mayor > 0.05, "{nombre} no se mueve");
            let vuelta = cambia(&todos[CUADROS - 1], &todos[0]);
            assert!(vuelta <= mayor * 1.5 + 0.2, "{nombre}: {vuelta} y {mayor}");
        }
    }

    #[test]
    fn se_le_nota_lo_que_pasa_y_no_lo_que_paso_antes_de_mirar() {
        let mut s = State {
            mensajes: vec![Mensaje::nuevo(Rol::Usuario, "una de miedo")].into(),
            ..State::default()
        };
        let mut m = Momento::default();
        assert_eq!(toca(&s, &mut m, Nota::Todo).as_deref(), Some("quieta"));
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "una película de miedo"));
        s.pensando = true;
        assert_eq!(
            toca(&s, &mut m, Nota::Todo).as_deref(),
            Some("siente-miedo")
        );
        m.siente = None;
        assert_eq!(toca(&s, &mut m, Nota::Todo).as_deref(), Some("faena-2"));
        s.pensando = false;
        // Lo que se escribe en el Mac es cosa del Mac.
        s.borrador = rune::TextEdit::new("un secreto");
        assert_eq!(toca(&s, &mut m, Nota::Todo).as_deref(), Some("quieta"));
        s.preferencias.undine = false;
        assert_eq!(toca(&s, &mut m, Nota::Todo), None);
    }
}
