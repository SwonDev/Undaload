//! Con qué luz pinta mpv: la de siempre, o toda la de un vídeo HDR para que la recoja la app.

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::Value;

use crate::lienzo::Formato;
use crate::luz::curva;

/// Luz lineal, con los colores de HDR, 1 en el blanco de la interfaz y sin recoger nada. Sin tramar: mpv no
/// sabe que el destino es de media precisión y dejaría las sombras en ocho bits.
const AMPLIA: &[(&str, &str)] = &[
    ("target-trc", "linear"),
    ("target-prim", "bt.2020"),
    ("target-peak", "10000"),
    ("tone-mapping", "clip"),
    ("dither-depth", "no"),
];
/// A cuánto tiene que subir el pico para volver a contarlo: en Dolby Vision cambia con cada escena.
const SUBE: f32 = 1.05;

#[derive(Debug, Default)]
struct Estado {
    /// La app sabe enseñarla.
    permitida: bool,
    /// Nits a los que llega lo que se ve, si es HDR.
    pico: Option<f32>,
    /// Se acaba de abrir algo: su pico no tiene que ver con el de antes.
    recien_abierto: bool,
    formato: Formato,
}

/// Lo comparten quien atiende a la app, quien escucha a mpv y quien pinta.
#[derive(Debug, Default)]
pub(crate) struct Exposicion {
    /// Lo que se sabe. Quien pinta no lo toca: preguntarlo no espera a ningún fotograma.
    estado: Mutex<Estado>,
    luz: Luz,
}

/// Con lo que se pinta. Quien pinta la tiene cogida mientras lo hace: los ajustes de mpv y las superficies cambian a
/// la vez, y no hay un fotograma a medias.
#[derive(Debug, Default)]
struct Luz {
    formato: Mutex<Formato>,
    /// La tiene quien espera para cambiarla, y quien pinta pasa por aquí antes de cada fotograma. Sin esto la
    /// suelta y la vuelve a coger antes de que le dé tiempo a nadie, y la espera dura segundos.
    turno: Mutex<()>,
}

impl Luz {
    fn para_pintar(&self) -> MutexGuard<'_, Formato> {
        drop(coger(&self.turno));
        coger(&self.formato)
    }

    /// En cuanto acabe el fotograma que se está pintando.
    fn para_cambiar(&self) -> MutexGuard<'_, Formato> {
        let _turno = coger(&self.turno);
        coger(&self.formato)
    }
}

fn coger<T>(que: &Mutex<T>) -> MutexGuard<'_, T> {
    que.lock().unwrap_or_else(PoisonError::into_inner)
}

/// La luz, quieta mientras se pinta.
pub(crate) struct Quieta<'a>(MutexGuard<'a, Formato>);

impl Quieta<'_> {
    pub fn formato(&self) -> Formato {
        *self.0
    }
}

/// Cambia un ajuste de mpv y espera a que esté hecho.
type Poner<'a> = &'a dyn Fn(&str, &str) -> Result<(), String>;

impl Exposicion {
    pub fn quieta(&self) -> Quieta<'_> {
        Quieta(self.luz.para_pintar())
    }

    pub fn al_abrir(&self) {
        coger(&self.estado).recien_abierto = true;
    }

    /// La app dice si la quiere. Devuelve si hay que volver a pintar.
    pub fn permitir(&self, si: bool, poner: Poner<'_>) -> Result<bool, String> {
        let mut e = coger(&self.estado);
        e.permitida = si;
        ajustar(&mut e, &self.luz, poner)
    }

    /// mpv dice cómo es la imagen. Devuelve lo que haya que contarle a la app y si hay que volver a pintar.
    pub fn de_la_imagen(
        &self,
        parametros: &str,
        poner: Poner<'_>,
    ) -> Result<(Option<Option<f32>>, bool), String> {
        let pico = pico(parametros);
        let mut e = coger(&self.estado);
        let nuevo = std::mem::take(&mut e.recien_abierto);
        let cambia = match (e.pico, pico) {
            (Some(antes), Some(ahora)) if nuevo => (antes - ahora).abs() > f32::EPSILON,
            (Some(antes), Some(ahora)) => ahora > antes * SUBE,
            (antes, ahora) => antes != ahora,
        };
        if !cambia {
            return Ok((None, false));
        }
        e.pico = pico;
        Ok((Some(pico), ajustar(&mut e, &self.luz, poner)?))
    }
}

fn ajustar(e: &mut Estado, luz: &Luz, poner: Poner<'_>) -> Result<bool, String> {
    let toca = if e.permitida && e.pico.is_some() {
        Formato::Amplio
    } else {
        Formato::DeSiempre
    };
    if toca == e.formato {
        return Ok(false);
    }
    let mut luz = luz.para_cambiar();
    for (cual, valor) in AMPLIA {
        poner(
            cual,
            if toca == Formato::Amplio {
                valor
            } else {
                "auto"
            },
        )?;
    }
    (e.formato, *luz) = (toca, toca);
    Ok(true)
}

/// Nits a los que llega una imagen, si es HDR, con lo que cuenta mpv en `video-params`. A Dolby Vision mpv ya le
/// ha aplicado lo suyo y lo da como PQ.
fn pico(parametros: &str) -> Option<f32> {
    let v: Value = serde_json::from_str(parametros).ok()?;
    let numero = |que: &str| v.get(que).and_then(Value::as_f64);
    matches!(v.get("gamma")?.as_str()?, "pq" | "hlg")
        .then(|| curva::pico(numero("max-cll"), numero("max-luma")))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    use super::*;

    const PQ: &str = r#"{"gamma":"pq","max-luma":4000.0,"max-cll":1200.0}"#;

    #[test]
    fn es_hdr_por_su_curva_y_su_pico_es_el_del_contenido() {
        assert_eq!(pico(PQ), Some(1200.0));
        assert_eq!(
            pico(r#"{"gamma":"hlg","max-luma":1000.0,"max-cll":0.0}"#),
            Some(1000.0)
        );
        assert_eq!(pico(r#"{"gamma":"pq"}"#), Some(1000.0));
        // BT.2020 sin curva de HDR no lo es.
        assert_eq!(
            pico(r#"{"gamma":"bt.1886","primaries":"bt.2020","max-luma":1000.0}"#),
            None
        );
        assert_eq!((pico(""), pico("[]")), (None, None));
    }

    #[test]
    fn solo_cambia_con_un_video_hdr_y_permiso_y_todo_a_la_vez() {
        let puestos = RefCell::new(Vec::new());
        let poner = |que: &str, valor: &str| {
            puestos.borrow_mut().push(format!("{que}={valor}"));
            Ok(())
        };
        let e = Exposicion::default();
        assert_eq!(e.permitir(true, &poner), Ok(false), "aún no hay vídeo");
        assert_eq!(
            e.de_la_imagen(r#"{"gamma":"bt.1886"}"#, &poner),
            Ok((None, false))
        );
        assert!(puestos.borrow().is_empty(), "a lo demás no se le toca nada");
        assert_eq!(e.de_la_imagen(PQ, &poner), Ok((Some(Some(1200.0)), true)));
        assert_eq!(e.quieta().formato(), Formato::Amplio);
        assert_eq!(puestos.take().len(), AMPLIA.len());
        // Lo que cambia de una escena a otra no se cuenta si no sube.
        let menos = PQ.replace("1200", "900");
        assert_eq!(e.de_la_imagen(&menos, &poner), Ok((None, false)));
        // El de otro archivo, sí.
        e.al_abrir();
        assert_eq!(
            e.de_la_imagen(&menos, &poner),
            Ok((Some(Some(900.0)), false))
        );
        assert_eq!(e.permitir(false, &poner), Ok(true));
        assert_eq!(e.quieta().formato(), Formato::DeSiempre);
        assert!(puestos.borrow().iter().all(|p| p.ends_with("=auto")));
    }

    /// En Dolby Vision, la imagen se describe de nuevo en cada fotograma: quien cuenta por dónde va el vídeo esperaba
    /// a quien pinta solo para ver que no había cambiado nada, y la barra del tiempo iba a tirones.
    #[test]
    fn lo_que_no_cambia_nada_no_espera_a_quien_pinta() {
        let e = Exposicion::default();
        let poner = |_: &str, _: &str| Ok(());
        assert_eq!(e.permitir(true, &poner), Ok(false));
        assert_eq!(e.de_la_imagen(PQ, &poner), Ok((Some(Some(1200.0)), true)));
        std::thread::scope(|hilos| {
            let pintando = e.quieta();
            let (dice, oye) = channel();
            let e = &e;
            hilos.spawn(move || {
                e.al_abrir();
                let _ = dice.send((
                    e.de_la_imagen(PQ, &|_, _| Ok(())),
                    e.permitir(true, &|_, _| Ok(())),
                ));
            });
            let dicho = oye.recv_timeout(Duration::from_secs(5));
            drop(pintando);
            assert_eq!(dicho, Ok((Ok((None, false)), Ok(false))));
        });
    }

    #[test]
    fn quien_la_cambia_solo_espera_al_fotograma_que_se_esta_pintando() {
        const FOTOGRAMA: Duration = Duration::from_millis(5);
        const CAMBIOS: u32 = 20;
        let (e, fin) = (Exposicion::default(), AtomicBool::new(false));
        let tarda = std::thread::scope(|hilos| {
            // Como quien pinta: la suelta y la vuelve a coger sin nada en medio.
            hilos.spawn(|| {
                while !fin.load(Ordering::Acquire) {
                    let _quieta = e.quieta();
                    std::thread::sleep(FOTOGRAMA);
                }
            });
            let poner = |_: &str, _: &str| Ok(());
            let puesta = e.de_la_imagen(PQ, &poner);
            let desde = Instant::now();
            let cambios: Vec<_> = (0..CAMBIOS)
                .map(|n| e.permitir(n % 2 == 0, &poner))
                .collect();
            let tarda = desde.elapsed();
            fin.store(true, Ordering::Release);
            assert_eq!(puesta, Ok((Some(Some(1200.0)), false)));
            assert!(cambios.iter().all(|c| *c == Ok(true)));
            tarda
        });
        // Con el Mac cargado, un fotograma puede durar diez veces más.
        assert!(tarda < FOTOGRAMA * CAMBIOS * 10, "{tarda:?}");
    }
}
