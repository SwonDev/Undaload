//! Abrir los datos cuando tarda. Lo normal es que estén antes del primer fotograma, y entonces nada de esto se
//! ve. Rehacer una base dañada puede llevar más: la ventana sale igual, dice qué está pasando, y lo que se pida
//! mientras tanto se hace al acabar.
//!
//! Con los datos ya abiertos queda poner la app en marcha, que son muchas cosas pequeñas. Con la ventana a la vista se
//! hacen a ratos, entre un fotograma y otro: seguidas la paraban un tercio de segundo.

use std::time::{Duration, Instant};

use rune::{Tx, Waker};

use crate::percances::{Percance, Salida};
use crate::runtime::{self, PorAbrir};
use crate::state::{Dialogo, State};

/// Lo que se espera sin enseñar nada: menos que esto no se nota.
pub(crate) const AL_MOMENTO: Duration = Duration::from_millis(400);
/// Cada cuánto se mira si ha acabado.
const RONDA: Duration = Duration::from_millis(100);
/// Lo que se puede tardar en cada fotograma: con esto queda sitio para pintarlo.
const RATO: Duration = Duration::from_millis(6);

type Pedido = Box<dyn FnOnce(&mut State, &mut Tx)>;

/// Los datos, que se están abriendo.
pub struct Abriendo {
    va: Va,
    /// Con qué se pone en marcha la app cuando estén.
    despertador: Option<Waker>,
    pedidos: Vec<Pedido>,
    /// Ya se ha dicho que se está rehaciendo la base.
    dicho: bool,
}

enum Va {
    /// Esperando a los datos.
    Datos(PorAbrir),
    /// Poniendo la app en marcha: cuántas cosas de [`runtime::PUESTA`] van hechas.
    Puesta(usize),
}

pub(crate) fn percance(rehaciendo: bool) -> Percance {
    let (titulo, texto) = if rehaciendo {
        (
            t!("Arreglando tu lista de descargas"),
            t!(
                "Estaba dañada. Se está salvando todo lo que se puede leer, y la dañada se guarda aparte. Los \
             archivos que has descargado no se tocan."
            ),
        )
    } else {
        (
            t!("Abriendo tus datos"),
            t!("El disco está tardando más de lo normal en contestar."),
        )
    };
    Percance {
        titulo,
        texto: texto.to_owned(),
        copia: None,
        salida: Salida::Esperar,
    }
}

/// Sigue abriéndolos con la ventana ya puesta.
pub(crate) fn empezar(s: &mut State, por: PorAbrir) {
    let dicho = por.rehaciendo();
    s.percances.insert(0, percance(dicho));
    s.abriendo = Some(Abriendo {
        va: Va::Datos(por),
        despertador: None,
        pedidos: Vec::new(),
        dicho,
    });
}

/// La app arranca. Dice si tiene que esperar a los datos.
pub(crate) fn al_arrancar(s: &mut State, despertador: &Waker) -> bool {
    let Some(a) = &mut s.abriendo else {
        return false;
    };
    a.despertador = Some(despertador.clone());
    true
}

/// Hace algo que necesita los datos: ahora, o en cuanto estén.
pub(crate) fn con_datos(
    s: &mut State,
    tx: &mut Tx,
    hacer: impl FnOnce(&mut State, &mut Tx) + 'static,
) {
    match &mut s.abriendo {
        Some(a) => a.pedidos.push(Box::new(hacer)),
        None => hacer(s, tx),
    }
}

/// Una vuelta. Nada si los datos ya están; si no, si ha cambiado algo que se ve.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) -> Option<bool> {
    let a = s.abriendo.as_mut()?;
    let hechas = match &mut a.va {
        Va::Puesta(hechas) => *hechas,
        Va::Datos(por) => {
            let Some(abierta) = por.esperar(Duration::ZERO) else {
                crate::reloj::Reloj::Abriendo.en(tx, RONDA);
                let cambia = por.rehaciendo() && !a.dicho;
                if cambia {
                    a.dicho = true;
                    s.percances[0] = percance(true);
                }
                return Some(cambia | crate::percances::ensenar(s));
            };
            crate::vigilante::paso("los datos recién abiertos");
            let Va::Datos(por) = std::mem::replace(&mut a.va, Va::Puesta(0)) else {
                unreachable!("se acaba de mirar");
            };
            let despertador = a.despertador.take();
            crate::poner_entorno(s, por.acabar(abierta));
            crate::vigilante::paso("el icono de la app");
            crate::icono::al_arrancar(crate::icono::Icono::de(s));
            match despertador {
                // Con la primera va por dónde se sale a la red: antes no puede preguntar nadie.
                Some(despertador) => {
                    runtime::conectar(s, despertador);
                    seguir(s, 0, Duration::ZERO)
                }
                None => runtime::PUESTA.len(),
            }
        }
    };
    let rato = if tx.window_visible() {
        RATO
    } else {
        // Nadie está esperando un fotograma.
        Duration::MAX
    };
    let hechas = seguir(s, hechas, rato);
    if hechas < runtime::PUESTA.len() {
        if let Some(a) = &mut s.abriendo {
            a.va = Va::Puesta(hechas);
        }
        tx.wake_after(Duration::ZERO);
        return Some(crate::percances::ensenar(s));
    }
    let a = s.abriendo.take()?;
    quitar_el_velo(s);
    crate::poniendose::recoger(s, tx);
    for pedido in a.pedidos {
        pedido(s, tx);
    }
    tx.request_poll();
    Some(true)
}

/// Pone en marcha lo que quepa en ese rato, y al menos una cosa. Devuelve cuántas van.
///
/// El aviso de que se están abriendo los datos se aparta mientras: para lo que se pone en marcha no hay nada delante, como
/// cuando se abren al momento. Se queda hasta el final porque tapa los botones, y hasta entonces no hay nada que pulsar.
fn seguir(s: &mut State, desde: usize, rato: Duration) -> usize {
    let empieza = Instant::now();
    let (velo, aviso) = quitar_el_velo(s);
    let mut hechas = desde;
    for (que, hacer) in &runtime::PUESTA[desde.min(runtime::PUESTA.len())..] {
        crate::vigilante::paso(que);
        hacer(s);
        hechas += 1;
        if empieza.elapsed() >= rato {
            break;
        }
    }
    if let Some(aviso) = aviso {
        s.percances.insert(0, aviso);
    }
    if velo && s.dialogo.is_none() {
        s.dialogo = Some(Dialogo::Percance);
    }
    hechas
}

/// Quita el aviso de que se están abriendo los datos. Dice si se estaba viendo, y cuál era.
fn quitar_el_velo(s: &mut State) -> (bool, Option<Percance>) {
    let suyo = |p: &Percance| p.salida == Salida::Esperar;
    let Some(donde) = s.percances.iter().position(suyo) else {
        return (false, None);
    };
    let velo = donde == 0 && matches!(s.dialogo, Some(Dialogo::Percance));
    if velo {
        s.dialogo = None;
    }
    (velo, Some(s.percances.remove(donde)))
}

/// Mientras no está todo en marcha no se guarda dónde estaba la persona: aún no se ha puesto, y sería perderlo.
pub(crate) fn a_medias(s: &State) -> bool {
    s.abriendo.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn mientras_se_rehace_la_base_se_dice_y_lo_pedido_espera() {
        let base = std::env::temp_dir().join(format!("undaload-abriendo-{}", std::process::id()));
        let rehaciendo = Arc::new(AtomicBool::new(false));
        let (envia, recibe) = std::sync::mpsc::channel();
        let (datos, bajadas) = (base.join("datos"), base.join("bajadas"));
        let mut por = PorAbrir::de_prueba(recibe, rehaciendo.clone());
        assert!(por.esperar(Duration::ZERO).is_none());

        let (mut s, mut tx) = (State::default(), Tx::default());
        empezar(&mut s, por);
        assert_eq!(latir(&mut s, &mut tx), Some(true));
        assert_eq!(s.percances[0].titulo, "Abriendo tus datos");
        assert!(s.dialogo.is_some());
        rehaciendo.store(true, Ordering::Release);
        assert_eq!(latir(&mut s, &mut tx), Some(true));
        assert!(s.percances[0].titulo.starts_with("Arreglando"));
        assert_eq!(latir(&mut s, &mut tx), Some(false));
        con_datos(&mut s, &mut tx, |s, _| {
            s.pantalla = crate::state::Pantalla::Ajustes;
        });
        assert_ne!(s.pantalla, crate::state::Pantalla::Ajustes);

        envia
            .send(runtime::Entorno::en(&datos, &bajadas))
            .expect("abierta");
        assert_eq!(latir(&mut s, &mut tx), Some(true));
        assert!(s.abriendo.is_none() && s.dialogo.is_none() && s.percances.is_empty());
        assert_eq!(s.pantalla, crate::state::Pantalla::Ajustes);
        assert!(s.entorno.descargas.is_some(), "los datos son los de verdad");
        assert_eq!(latir(&mut s, &mut tx), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    crate::recorridos::recorrido!(
        /// Lo que se pone en marcha se reparte: la ventana sigue pintando, el aviso no se va hasta el final, y cerrarla a
        /// la mitad no guarda como sitio de la persona uno que aún no se ha puesto.
        con_la_ventana_a_la_vista_se_pone_en_marcha_a_ratos,
        || {
            let aviso = |s: &State| matches!(s.dialogo, Some(Dialogo::Percance));
            assert_eq!(crate::al_dia::preparar(), crate::al_dia::Arranque::Sigue);
            let desde = Instant::now();
            let mut por = PorAbrir::de_recorrido().expect("carpetas");
            println!(
                "arranque · en la ventana, pedir los datos: {:?}",
                desde.elapsed()
            );
            let abierta = por.esperar(Duration::MAX).expect("abierta");
            println!(
                "arranque · en su hilo, datos y motores: {:?}",
                desde.elapsed()
            );
            let entorno = por.acabar(abierta).expect("entorno");
            let fuentes = crate::state::Pantalla::Fuentes;
            let mut s = State {
                preferencias: crate::preferencias::Preferencias {
                    seccion: fuentes.id().to_owned(),
                    ..entorno.preferencias()
                },
                entorno,
                ..State::default()
            };
            s.percances.insert(0, percance(false));
            s.dialogo = Some(Dialogo::Percance);
            s.abriendo = Some(Abriendo {
                va: Va::Puesta(0),
                despertador: None,
                pedidos: Vec::new(),
                dicho: false,
            });
            let desde = Instant::now();
            runtime::conectar(&mut s, Arc::new(|| {}));
            println!("arranque · conectar: {:?}", desde.elapsed());
            for (van, (paso, _)) in runtime::PUESTA.iter().enumerate() {
                let desde = Instant::now();
                assert_eq!(seguir(&mut s, van, Duration::ZERO), van + 1, "{paso}");
                println!("arranque · {paso}: {:?}", desde.elapsed());
                assert!(aviso(&s) && s.percances.len() == 1, "{paso}");
                crate::disposicion::guardar_ya(&mut s);
                assert_eq!(s.preferencias.seccion, fuentes.id(), "{paso}");
            }
            assert_eq!(s.pantalla, fuentes);
            s.abriendo.as_mut().expect("sigue").va = Va::Puesta(runtime::PUESTA.len());
            assert_eq!(latir(&mut s, &mut Tx::default()), Some(true));
            assert!(s.abriendo.is_none() && !aviso(&s) && s.percances.is_empty());
        }
    );
}
