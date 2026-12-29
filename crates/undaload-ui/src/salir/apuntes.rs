//! Cuánto tarda cada parte de cerrar la app, para el diario. Si Rune la cierra a la fuerza ya no queda quien lo cuente: por
//! eso, un poco antes del tope, se apunta lo que falta.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::TOPE;

/// Lo que se tarda en apuntarlo aunque el disco vaya lento.
const MARGEN: Duration = Duration::from_millis(700);
/// Lo que tarda menos no se nombra.
const SE_NOTA: Duration = Duration::from_millis(100);
/// Lo que se espera a que quede apuntado al acabar.
const ESCRIBIRLO: Duration = Duration::from_millis(300);

/// El cierre que está en marcha: empieza en un aviso de Rune y sigue en otro.
static AHORA: Mutex<Option<Apuntes>> = Mutex::new(None);

/// Una parte: cómo se llama, cuándo ha empezado y cuánto ha durado, si ha acabado.
type Parte = (&'static str, Instant, Option<Duration>);

#[derive(Clone)]
pub(crate) struct Apuntes {
    desde: Instant,
    partes: Arc<Mutex<Vec<Parte>>>,
    /// A quien lo apunta: por aquí se le pide que lo haga ya, y a quién decirle que está hecho.
    avisa: Arc<Mutex<Option<Sender<Sender<()>>>>>,
}

impl Default for Apuntes {
    fn default() -> Self {
        Self {
            desde: Instant::now(),
            partes: Arc::default(),
            avisa: Arc::default(),
        }
    }
}

/// La app empieza a cerrarse.
pub(crate) fn empieza() -> Apuntes {
    let nuevo = Apuntes::default();
    *AHORA.lock().unwrap_or_else(PoisonError::into_inner) = Some(nuevo.clone());
    nuevo
}

pub(super) fn el_de_ahora() -> Apuntes {
    let suyo = AHORA.lock().unwrap_or_else(PoisonError::into_inner).clone();
    suyo.unwrap_or_else(empieza)
}

/// Lo hecho y lo que falta, para la prueba que se queda esperando.
#[cfg(test)]
pub(crate) fn por_donde_va() -> String {
    el_de_ahora().dicho()
}

/// Mientras vive, esa parte sigue en marcha.
#[must_use]
pub(crate) struct EnMarcha(Arc<Mutex<Vec<Parte>>>, usize);

impl Drop for EnMarcha {
    fn drop(&mut self) {
        let mut partes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (_, desde, dura) = &mut partes[self.1];
        *dura = Some(desde.elapsed());
    }
}

impl Apuntes {
    pub(crate) fn parte(&self, cual: &'static str) -> EnMarcha {
        let mut partes = self.partes.lock().unwrap_or_else(PoisonError::into_inner);
        partes.push((cual, Instant::now(), None));
        EnMarcha(self.partes.clone(), partes.len() - 1)
    }

    pub(super) fn durante<T>(&self, cual: &'static str, hacer: impl FnOnce() -> T) -> T {
        let _parte = self.parte(cual);
        hacer()
    }

    /// Lo apunta quien se queda aquí: al acabar, o poco antes de que Rune la cierre como esté.
    pub(super) fn vigilar(&self) {
        let (avisa, espera) = channel::<Sender<()>>();
        *self.avisa.lock().unwrap_or_else(PoisonError::into_inner) = Some(avisa);
        let suyo = self.clone();
        std::thread::spawn(move || {
            let acabado = match espera.recv_timeout(TOPE - MARGEN) {
                Ok(acabado) => Some(acabado),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            undaload_sistema::diario::anotar("cierre", suyo.dicho());
            if let Some(acabado) = acabado {
                let _ = acabado.send(());
            }
        });
    }

    /// Ya está todo. Espera un momento a que conste, y no más: cerrar no depende del diario.
    pub(super) fn acaba(&self) {
        let avisa = self
            .avisa
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let (hecho, consta) = channel();
        if avisa.is_some_and(|a| a.send(hecho).is_ok()) {
            let _ = consta.recv_timeout(ESCRIBIRLO);
        }
    }

    fn dicho(&self) -> String {
        let partes = self.partes.lock().unwrap_or_else(PoisonError::into_inner);
        frase(self.desde.elapsed(), &partes)
    }
}

/// «4,2 s; guardar las descargas 3,9 s; falta la tele, desde hace 0,3 s».
fn frase(todo: Duration, partes: &[Parte]) -> String {
    let segundos = |d: Duration| format!("{:.1} s", d.as_secs_f64()).replace('.', ",");
    let mut dicho = segundos(todo);
    let mut hechas: Vec<_> = partes
        .iter()
        .filter_map(|(cual, _, dura)| dura.filter(|d| *d >= SE_NOTA).map(|d| (cual, d)))
        .collect();
    hechas.sort_by_key(|(_, dura)| std::cmp::Reverse(*dura));
    for (cual, dura) in hechas {
        dicho += &format!("; {cual} {}", segundos(dura));
    }
    for (cual, desde, _) in partes.iter().filter(|(_, _, dura)| dura.is_none()) {
        dicho += &format!("; falta {cual}, desde hace {}", segundos(desde.elapsed()));
    }
    dicho
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_dice_primero_lo_que_mas_ha_tardado_y_al_final_lo_que_falta() {
        let hace = Instant::now();
        let ms = Duration::from_millis;
        let partes = [
            ("la tele", hace, Some(ms(300))),
            ("lo que no se nota", hace, Some(ms(99))),
            ("el disco del modelo", hace, None),
            ("guardar las descargas", hace, Some(ms(3_900))),
        ];
        assert_eq!(
            frase(ms(4_200), &partes),
            "4,2 s; guardar las descargas 3,9 s; la tele 0,3 s; falta el disco del modelo, desde hace 0,0 s"
        );
        assert_eq!(frase(ms(60), &[]), "0,1 s");
    }

    /// Lo que se corta por pasarse de su plazo también acaba, y no se queda como que falta.
    #[test]
    fn una_parte_acaba_al_soltarla() {
        let apuntes = Apuntes::default();
        let una = apuntes.parte("una");
        let otra = apuntes.parte("otra");
        drop(una);
        let faltan = |a: &Apuntes| {
            let partes = a.partes.lock().expect("candado");
            let faltan = partes.iter().filter(|(_, _, dura)| dura.is_none());
            faltan.map(|(cual, _, _)| *cual).collect::<Vec<_>>()
        };
        assert_eq!(faltan(&apuntes), ["otra"]);
        drop(otra);
        assert!(faltan(&apuntes).is_empty());
        assert_eq!(apuntes.durante("tercera", || 7), 7);
        assert!(faltan(&apuntes).is_empty());
    }

    #[test]
    fn al_acabar_no_se_espera_a_un_diario_que_no_contesta() {
        let apuntes = Apuntes::default();
        // Sin nadie vigilando no hay a quien esperar.
        let inicio = Instant::now();
        apuntes.acaba();
        assert!(inicio.elapsed() < ESCRIBIRLO);
        // Con quien no contesta nunca, se deja.
        let (avisa, _atascado) = channel();
        *apuntes.avisa.lock().expect("candado") = Some(avisa);
        let inicio = Instant::now();
        apuntes.acaba();
        assert!(inicio.elapsed() >= ESCRIBIRLO);
    }
}
