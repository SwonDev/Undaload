//! Cerrar la app del todo, con lo que haya en marcha.

mod apuntes;

use std::time::Duration;

use rune::{QuitCleanup, Tx};

pub(crate) use apuntes::empieza;
#[cfg(test)]
pub(crate) use apuntes::por_donde_va;

use self::apuntes::Apuntes;
use crate::runtime::Entorno;
use crate::state::State;

/// Lo que se deja a cada programa que lanzó la app para cerrarse.
const GRACIA: Duration = Duration::from_millis(2_300);
/// Lo que se deja para que conste en el disco lo último bajado. Casi siempre es un momento; un disco
/// externo lento o muy ocupado puede necesitar varios segundos, y cortarlo haría bajarlo otra vez.
const GUARDADO: Duration = Duration::from_secs(11);
/// Lo que se espera a que se escriba lo último que se apuntó o se borró.
pub(crate) const APUNTADO: Duration = Duration::from_secs(2);
/// Lo que se espera a que macOS suelte el disco del modelo. Suele tardar medio segundo, y lo que no haya soltado se quita
/// al abrir.
const DESMONTADO: Duration = Duration::from_secs(2);
/// Lo que se insiste en expulsar las imágenes de disco que se estuvieran mirando o instalando.
const EXPULSADO: Duration = Duration::from_secs(4);
/// Los que no guardan nada, como los modelos, se van enseguida.
const REZAGADOS: Duration = Duration::from_millis(250);
/// Rune cierra la app pasado esto aunque algo se haya atascado.
pub const TOPE: Duration = Duration::from_millis(11_500);

/// Guarda y cierra a la vez, cada cosa con su plazo: a los programas no se les espera más porque el disco
/// vaya lento, ni al disco menos porque ellos ya se hayan ido.
async fn con_sus_plazos(
    [guardado, gracia]: [Duration; 2],
    guardar: impl Future<Output = ()>,
    cerrar: impl Future<Output = ()>,
    acabar: impl FnOnce() + Send + 'static,
) {
    let programas = async {
        let _ = tokio::time::timeout(gracia, cerrar).await;
        let _ = tokio::task::spawn_blocking(acabar).await;
    };
    let _ = tokio::join!(tokio::time::timeout(guardado, guardar), programas);
}

/// La ventana ya no se ve: se guarda y se cierra todo sin parar el hilo de la interfaz.
pub fn al_salir(s: &mut State, limpieza: QuitCleanup, _: &mut Tx) {
    crate::al_dia::cerrando();
    if let Some(recoger) = crate::despedida::al_salir(s) {
        // Ni se guarda nada ni se pone la versión nueva: volverían los datos o la app.
        s.desvelo.ajustar(false);
        std::thread::spawn(move || {
            recoger();
            limpieza.finish();
        });
        return;
    }
    let apuntes = apuntes::el_de_ahora();
    apuntes.vigilar();
    let en_la_ventana = apuntes.parte("despedirse en la ventana");
    crate::fuera::al_salir(s);
    crate::vista::undine::costumbres::al_salir(s);
    crate::conversaciones::al_salir(s);
    crate::apuntes::al_salir(s);
    // Soltarlo cierra su proceso, la tele y el Centro de control.
    let tele = crate::reproduccion::despedir_la_tele(s).map(std::thread::spawn);
    crate::reproduccion::cerrar(s);
    s.desvelo.ajustar(false);
    soltar_lo_pendiente(s);
    let quitadas = crate::quitadas::al_salir(s).map(std::thread::spawn);
    let encargos = std::mem::take(&mut s.encargos);
    // Quien pone la versión nueva espera por su cuenta a que este proceso termine: se puede lanzar ya.
    let version_nueva = s.al_dia.al_salir().map(std::thread::spawn);
    // Antes de acabar con los demás tiene que estar lanzado: lo que se usa para comprobarla también cuelga de la app.
    let cerrar = s.entorno.cierre_tras(apuntes.clone(), move || {
        if let Some(entrega) = version_nueva {
            let _ = entrega.join();
        }
    });
    drop(en_la_ventana);
    std::thread::spawn(move || {
        // Al soltarlos se expulsan las imágenes montadas.
        apuntes.durante("soltar los planes", || drop(encargos));
        cerrar();
        if let Some(tele) = tele {
            let _ = apuntes.durante("la tele", || tele.join());
        }
        if let Some(quitadas) = quitadas {
            let _ = apuntes.durante("las cuentas quitadas", || quitadas.join());
        }
        apuntes.acaba();
        limpieza.finish();
    });
}

/// Lo que estaba entrando queda apuntado para la próxima vez: que el motor se cierre con ello a medias
/// no es un fallo suyo. Va antes que los planes: pararlos cancela lo que estén añadiendo.
pub(crate) fn soltar_lo_pendiente(s: &mut State) {
    crate::altas::guardar(s);
    s.altas.clear();
    crate::encargo::parar_todo(s);
}

impl Entorno {
    /// Lo que hay que hacer para cerrar, en un hilo aparte. Al volver no queda ningún programa de los que lanzó la app, ni de
    /// los que lanzaron ellos. Menos quien pone la versión nueva, que espera justo a que la app no esté
    /// ([`undaload_sistema::ajeno::que_siga`]).
    pub fn cierre(&self) -> impl FnOnce() + Send + 'static {
        self.cierre_tras(Apuntes::default(), || ())
    }

    /// Lo mismo, y no acaba con ninguno hasta que vuelva `antes`. Lo que tarda cada cosa queda en `apuntes`.
    fn cierre_tras(
        &self,
        apuntes: Apuntes,
        antes: impl FnOnce() + Send + 'static,
    ) -> impl FnOnce() + Send + 'static {
        let asa = self.asa();
        let motores = self.motores();
        let router = self.router.clone();
        let (modelo, significado) = self.modelos();
        let su_disco = modelo.clone();
        let escrito = self.fin_de_la_fila();
        let trabajo = self.trabajo();
        move || {
            let yo = std::process::id();
            // A la vez que lo demás: nada de lo que se haya montado para mirarlo se queda puesto sin la app.
            let cierre = trabajo.map(undaload_engines::instalar::Cierre::de);
            let expulsadas = std::thread::spawn(move || cierre.inspect(|c| c.recoger(EXPULSADO)));
            // El antivirus que espera otro archivo no tiene nada que acabar.
            undaload_engines::despierto::soltar();
            // Antes de que empiecen a irse: muerto el de en medio, ya no se sabría de quién es el nieto.
            let suyos = undaload_engines::procesos::descendientes(yo);
            if let Some(significado) = significado {
                significado.apagar();
            }
            let programas = async {
                let puertos = async {
                    let _parte = apuntes.parte("los puertos del router");
                    if let Some(mapeo) = router.torrents.lock().await.take() {
                        mapeo.cerrar().await;
                    }
                };
                let asistente = async {
                    let _parte = apuntes.parte("el modelo del asistente");
                    if let Some(modelo) = modelo {
                        modelo.cerrar().await;
                    }
                };
                let procesos = async {
                    let _parte = apuntes.parte("los programas de los motores");
                    motores.cerrar_procesos().await;
                };
                tokio::join!(procesos, puertos, asistente);
            };
            let guardar = async {
                let _parte = apuntes.parte("guardar las descargas");
                motores.guardar_y_parar().await;
            };
            let despues = apuntes.clone();
            asa.block_on(con_sus_plazos(
                [GUARDADO, GRACIA],
                guardar,
                programas,
                move || {
                    // En las pruebas sueltas el proceso es de todas: colgando de él hay recorridos de otras.
                    #[cfg(test)]
                    let suyos = if crate::recorridos::dentro() {
                        suyos
                    } else {
                        return;
                    };
                    despues.durante("entregar la versión nueva", antes);
                    despues.durante("los programas rezagados", || {
                        undaload_engines::procesos::acabar_con(yo, suyos, REZAGADOS);
                    });
                    // Un disco que no contesta no impide cerrar.
                    let _ = despues.durante("escribir lo último apuntado", || {
                        escrito.recv_timeout(APUNTADO)
                    });
                    if let Some(modelo) = su_disco {
                        despues.durante("el disco del modelo", || modelo.desmontar(DESMONTADO));
                    }
                },
            ));
            let _ = apuntes.durante("expulsar las imágenes de disco", || expulsadas.join());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[tokio::test]
    async fn un_disco_lento_acaba_de_guardar_sin_que_los_programas_esperen() {
        // Lo que puede tardar en guardar la sesión de torrents, y Rune no llega a cortarlo.
        assert!(GUARDADO > Duration::from_secs(10) && GUARDADO < TOPE);
        let inicio = std::time::Instant::now();
        let guardado = Arc::new(AtomicBool::new(false));
        let acabados = Arc::new(std::sync::Mutex::new(None));
        let (g, a) = (guardado.clone(), acabados.clone());
        con_sus_plazos(
            [Duration::from_secs(20), Duration::from_millis(50)],
            async move {
                tokio::time::sleep(Duration::from_millis(1_500)).await;
                g.store(true, Ordering::SeqCst);
            },
            std::future::pending(),
            move || *a.lock().expect("candado") = Some(std::time::Instant::now()),
        )
        .await;
        assert!(guardado.load(Ordering::SeqCst), "se ha cortado el guardado");
        let programas = acabados.lock().expect("candado").expect("acabados");
        assert!(programas - inicio < Duration::from_millis(1_400));
    }
}
