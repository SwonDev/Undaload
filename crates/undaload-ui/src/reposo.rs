//! Cada cuánto se pregunta a los motores. Mientras algo baja, cada segundo. Sin nada en marcha y sin nadie
//! mirando, no se pregunta: despierta lo que cambie, sea una orden, la red, un disco o la ventana al volver.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::Notify;
use undaload_engines::manager::Panorama;
use undaload_engines::{EngineKind, EstadoDescarga};

/// Mientras algo baja.
const BAJANDO: Duration = Duration::from_secs(1);
/// Con la ventana a la vista y nada bajando.
const A_LA_VISTA: Duration = Duration::from_secs(5);
/// Sin nadie mirando, si algo se comparte o espera para seguir: hay límites que cumplir y reintentos que contar.
const EN_MARCHA: Duration = Duration::from_secs(60);
/// Sin nadie mirando y con eD2k encendido: hay que ver que sigue teniendo ID alta.
const CON_ED2K: Duration = Duration::from_secs(10 * 60);
/// Sin nadie mirando y sin nada en marcha: solo por si un motor se ha caído.
const DORMIDO: Duration = Duration::from_secs(60 * 60);

/// Escondida desde hace tanto y sin usarlos, los motores que no tengan nada que hacer se paran. Al buscar o añadir arrancan.
pub(crate) const SE_DUERMEN: Duration = Duration::from_secs(10 * 60);

/// ¿Está viendo alguien la app? Lo dice la interfaz y lo miran las tareas de fondo.
#[derive(Clone, Debug, Default)]
pub(crate) struct ALaVista(Arc<AtomicBool>);

impl ALaVista {
    pub(crate) fn se_ve(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    /// Lo apunta, y dice si acaba de volver. Al volver se pregunta ya.
    pub(crate) fn poner(&self, se_ve: bool, pulso: &Notify) -> bool {
        let vuelve = se_ve && !self.0.swap(se_ve, Ordering::AcqRel);
        if vuelve {
            pulso.notify_one();
        } else {
            self.0.store(se_ve, Ordering::Release);
        }
        vuelve
    }
}

/// Lo que se espera hasta la vuelta siguiente. `esperan`: alguna parada sigue sola cuando pueda.
pub(crate) fn espera(panorama: Option<&Panorama>, esperan: bool, se_ve: bool) -> Duration {
    // Sin saber cómo están no se deja de preguntar.
    let Some(p) = panorama else { return A_LA_VISTA };
    let alguna = |cuales: fn(EstadoDescarga) -> bool| p.filas.iter().any(|f| cuales(f.estado));
    if alguna(|e| e == EstadoDescarga::Descargando) {
        return BAJANDO;
    }
    let por_empezar =
        alguna(|e| e == EstadoDescarga::EnCola) || p.filas.iter().any(|f| f.comprobando);
    if se_ve || por_empezar {
        return A_LA_VISTA;
    }
    // Un torrent entero que no se comparte está en pausa.
    let comparte = p
        .filas
        .iter()
        .any(|f| f.motor == EngineKind::Rqbit && f.estado == EstadoDescarga::Completada);
    if comparte || esperan {
        EN_MARCHA
    } else if p.motores.contains(&EngineKind::Amule) {
        CON_ED2K
    } else {
        DORMIDO
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_engines::Transferencia;

    fn con(filas: &[(EngineKind, EstadoDescarga)]) -> Panorama {
        let una = |(motor, estado): &(EngineKind, EstadoDescarga)| Transferencia {
            infohash: "aa".into(),
            nombre: "Una".into(),
            progreso: 50.0,
            estado: *estado,
            tamano: None,
            motor: *motor,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        };
        Panorama {
            filas: filas.iter().map(una).collect(),
            ..Panorama::default()
        }
    }

    #[test]
    fn sin_ventana_y_sin_nada_en_marcha_no_se_pregunta() {
        use EngineKind::{Directa, Rqbit};
        use EstadoDescarga::{Completada, Descargando, EnCola, Error, Pausada};
        let quieto = con(&[(Directa, Completada), (Rqbit, Pausada), (Directa, Error)]);
        assert_eq!(espera(Some(&quieto), false, false), DORMIDO);
        assert_eq!(espera(Some(&quieto), true, false), EN_MARCHA);
        assert_eq!(espera(Some(&quieto), false, true), A_LA_VISTA);
        let mut con_ed2k = quieto.clone();
        con_ed2k.motores.push(EngineKind::Amule);
        assert_eq!(espera(Some(&con_ed2k), false, false), CON_ED2K);
        let compartiendo = con(&[(Rqbit, Completada)]);
        assert_eq!(espera(Some(&compartiendo), false, false), EN_MARCHA);
        assert_eq!(
            espera(Some(&con(&[(Rqbit, EnCola)])), false, false),
            A_LA_VISTA
        );
        assert_eq!(
            espera(Some(&con(&[(Rqbit, Descargando)])), false, false),
            BAJANDO
        );
        assert_eq!(espera(None, false, false), A_LA_VISTA);
    }

    #[tokio::test]
    async fn al_volver_la_ventana_se_pregunta_ya_y_una_sola_vez() {
        let (vista, pulso) = (ALaVista::default(), Notify::new());
        assert!(vista.poner(true, &pulso) && vista.se_ve());
        pulso.notified().await;
        assert!(!vista.poner(true, &pulso) && !vista.poner(false, &pulso));
        let nada = tokio::time::timeout(Duration::from_millis(20), pulso.notified());
        assert!(nada.await.is_err() && !vista.se_ve());
    }
}
