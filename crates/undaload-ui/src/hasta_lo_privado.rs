//! Lo que se pide a Internet con la búsqueda privada apagada vale hasta que se enciende. Al encenderla se deja lo que
//! estaba en marcha y no sale nada de lo que esperaba, tampoco los reintentos: el camino se elige al hacer el cliente, y
//! sin esto cada uno seguiría por la conexión de siempre.

use std::net::SocketAddr;
use std::sync::Arc;

use undaload_engines::engine::{EngineKind, EstadoDescarga};
use undaload_sources::cierre::Cierre;
use undaload_sources::net::{HttpTransport, Request, Response, TransportError};

use crate::errores::Aviso;
use crate::state::{State, Tono};

/// Un transporte de la conexión de siempre, que se cierra con ella.
pub(crate) struct HastaLoPrivado {
    red: Arc<dyn HttpTransport>,
    cierre: Cierre,
}

impl HastaLoPrivado {
    pub(crate) fn nuevo(red: Arc<dyn HttpTransport>, cierre: Cierre) -> Self {
        Self { red, cierre }
    }

    async fn pedir<T>(
        &self,
        tarea: impl Future<Output = Result<T, TransportError>>,
    ) -> Result<T, TransportError> {
        // Como cuando Tor no está: no cuenta como fallo de la fuente, y se vuelve a preguntar, ya por Tor.
        let cerrada = || TransportError::SinTor("se ha encendido la búsqueda privada".to_owned());
        self.cierre
            .mientras(tarea)
            .await
            .unwrap_or_else(|| Err(cerrada()))
    }
}

#[async_trait::async_trait]
impl HttpTransport for HastaLoPrivado {
    async fn get(&self, pregunta: Request) -> Result<Response, TransportError> {
        self.pedir(self.red.get(pregunta)).await
    }

    async fn posponer(&self, url: &str, rato: std::time::Duration) {
        self.red.posponer(url, rato).await;
    }

    async fn get_no_redirect(&self, pregunta: Request) -> Result<Response, TransportError> {
        self.pedir(self.red.get_no_redirect(pregunta)).await
    }

    async fn resolver_y_verificar_publico(
        &self,
        host: &str,
        puerto: u16,
    ) -> Result<Option<SocketAddr>, TransportError> {
        self.pedir(self.red.resolver_y_verificar_publico(host, puerto))
            .await
    }

    async fn lleva_a_un_bloqueo(&self, host: &str) -> bool {
        let mirar = self.red.lleva_a_un_bloqueo(host);
        self.cierre.mientras(mirar).await.unwrap_or(false)
    }

    fn pin(&self, host: &str, ip: &str) {
        self.red.pin(host, ip);
    }
}

/// Las descargas que no van por Tor y no han acabado: las que bajan, las que esperan turno y las que buscan a alguien.
fn las_que_siguen(s: &State) -> usize {
    let por_tor = s.entorno.motores().las_que_van_por_tor();
    let baja = |e| matches!(e, EstadoDescarga::Descargando | EstadoDescarga::EnCola);
    let bajan = s
        .transferencias
        .iter()
        .filter(|t| baja(t.estado) && !por_tor.contains(&t.infohash));
    let entran = s.altas.values().filter(|a| a.fallo.is_none() || a.sigue);
    bajan.count() + entran.count()
}

/// Un torrent o un eD2k enteros se siguen dando a los demás, y quien los pide ve la dirección. Parados, no.
fn se_comparte_algo(s: &State) -> bool {
    s.transferencias.iter().any(|t| {
        matches!(t.motor, EngineKind::Rqbit | EngineKind::Amule)
            && t.estado == EstadoDescarga::Completada
    })
}

/// Se acaba de encender la búsqueda privada. Lo que ya se está bajando, compartiendo o viendo no se corta, y hay que
/// decirlo: quien la enciende creería que ya va todo por Tor. Sin nada en marcha no se dice nada.
pub(crate) fn decir_lo_que_sigue(s: &mut State) {
    let puesto = s.viendo.as_ref().is_some_and(|v| v.en_linea.is_some());
    let (texto, detalle) = match (las_que_siguen(s), se_comparte_algo(s)) {
        (0, false) if !puesto => return,
        (0, false) => (
            t!("Lo que tienes puesto sigue por tu conexión normal").to_owned(),
            t!("Ciérralo si no quieres."),
        ),
        (0, true) => (
            t!("Lo que compartes sigue por tu conexión normal").to_owned(),
            t!("Páralo si no quieres."),
        ),
        (1, false) => (
            t!("Una descarga sigue por tu conexión normal hasta que acabe").to_owned(),
            t!("Párala si no quieres."),
        ),
        (1, true) => (
            t!("Una descarga y lo que compartes siguen por tu conexión normal").to_owned(),
            t!("Páralo si no quieres."),
        ),
        (n, false) => (
            tf!("{n} descargas siguen por tu conexión normal hasta que acaben"),
            t!("Páralas si no quieres."),
        ),
        (n, true) => (
            tf!("{n} descargas y lo que compartes siguen por tu conexión normal"),
            t!("Páralas si no quieres."),
        ),
    };
    let algo_mas = las_que_siguen(s) > 0 || se_comparte_algo(s);
    let detalle = if puesto && algo_mas {
        t!("Lo que tienes puesto, también. Páralo si no quieres.")
    } else {
        detalle
    };
    // Delante de lo que haya: al encenderla también se dice que el navegador se ha cerrado, y eso puede esperar.
    crate::si_tor_falla::poner(
        s,
        Aviso {
            texto,
            detalle: detalle.to_owned(),
            tono: Tono::Ojo,
            hasta: None,
            lleva: None,
        },
    );
}

#[cfg(test)]
mod tests {
    use undaload_engines::engine::Transferencia;

    use super::*;
    use crate::runtime::alternar_privada;
    use crate::state::Alta;

    fn una(id: u8, motor: EngineKind, estado: EstadoDescarga) -> Transferencia {
        Transferencia {
            infohash: format!("{id:040x}"),
            nombre: format!("Faro {id}"),
            progreso: 40.0,
            estado,
            tamano: None,
            motor,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    fn avisos(s: &State) -> Vec<(&str, &str)> {
        let todos = s.aviso.iter().chain(&s.avisos_detras);
        todos.map(|a| (&*a.texto, &*a.detalle)).collect()
    }

    /// Al encender la búsqueda privada se cuenta lo que sigue por la conexión normal, y solo si hay algo.
    #[test]
    fn al_encenderla_se_dice_lo_que_sigue_por_la_normal() {
        use EngineKind::{Amule, Directa, Rqbit};
        use EstadoDescarga::{Completada, Descargando, EnCola, Error, Pausada};
        const UNA: &str = "Una descarga sigue por tu conexión normal hasta que acabe";
        const TRES: &str = "3 descargas siguen por tu conexión normal hasta que acaben";
        const DOS_Y: &str = "2 descargas y lo que compartes siguen por tu conexión normal";
        const UNA_Y: &str = "Una descarga y lo que compartes siguen por tu conexión normal";
        const COMPARTES: &str = "Lo que compartes sigue por tu conexión normal";
        const PARALA: &str = "Párala si no quieres.";
        const PARALAS: &str = "Páralas si no quieres.";
        const PARALO: &str = "Páralo si no quieres.";
        for (hay, buscando, dice) in [
            (vec![], 0, None),
            // Un torrent entero en pausa ya no se comparte, y lo que vino de una web no se comparte nunca.
            (
                vec![(Rqbit, Pausada), (Directa, Completada), (Rqbit, Error)],
                0,
                None,
            ),
            (
                vec![(Rqbit, Descargando), (Rqbit, Pausada)],
                0,
                Some((UNA, PARALA)),
            ),
            (vec![], 1, Some((UNA, PARALA))),
            (
                vec![(Rqbit, Descargando), (Directa, EnCola)],
                1,
                Some((TRES, PARALAS)),
            ),
            (vec![(Rqbit, Completada)], 0, Some((COMPARTES, PARALO))),
            (vec![(Amule, Completada)], 0, Some((COMPARTES, PARALO))),
            (
                vec![(Rqbit, Completada), (Directa, Descargando)],
                0,
                Some((UNA_Y, PARALO)),
            ),
            (
                vec![(Rqbit, Completada), (Rqbit, Descargando), (Amule, EnCola)],
                0,
                Some((DOS_Y, PARALAS)),
            ),
        ] {
            let mut s = State::default();
            let suyas = (1..).zip(&hay);
            s.transferencias = suyas.map(|(i, (m, e))| una(i, *m, *e)).collect();
            for i in 0..buscando {
                s.altas.insert(format!("magnet-{i}"), Alta::default());
            }
            let dice = Vec::from_iter(dice);
            alternar_privada(&mut s);
            assert_eq!(avisos(&s), dice, "al encenderla: {hay:?}, {buscando}");
            s.aviso = None;
            alternar_privada(&mut s);
            assert!(avisos(&s).is_empty(), "al apagarla no: {hay:?}");
        }
    }
}
