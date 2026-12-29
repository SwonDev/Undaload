//! La salida de la búsqueda privada, [`ConAviso`]: va por Tor y, si no puede, no sale nada hasta que se haya avisado y
//! [`Relevo`] diga que se sigue por la normal.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

use super::{RedPrivada, Relevo, Via};
use crate::net::transport::{HttpTransport, Request, Response, TransportError};

/// Lo que espera una consulta a que se decida por dónde va. Quien la hace suele cansarse antes.
const DECIDIRSE: Duration = Duration::from_secs(120);

/// Por Tor y, si no puede, por la normal cuando ya se ha avisado. Lo decide [`Relevo`], que es el mismo para todas.
pub struct ConAviso {
    tor: RedPrivada,
    relevo: Relevo,
    por_tor: Arc<dyn HttpTransport>,
    normal: Arc<dyn HttpTransport>,
}

impl ConAviso {
    #[must_use]
    pub fn nueva(
        tor: RedPrivada,
        relevo: Relevo,
        por_tor: Arc<dyn HttpTransport>,
        normal: Arc<dyn HttpTransport>,
    ) -> Self {
        Self {
            tor,
            relevo,
            por_tor,
            normal,
        }
    }

    async fn pedir(&self, request: Request, saltos: bool) -> Result<Response, TransportError> {
        let limite = tokio::time::Instant::now() + DECIDIRSE;
        let sin =
            || TransportError::SinTor("Tor no responde y se está esperando a que vuelva".into());
        loop {
            let queda = limite.saturating_duration_since(tokio::time::Instant::now());
            match self.relevo.por_donde(queda).await {
                Some(Via::Tor) => {
                    let pregunta = async {
                        if saltos {
                            self.por_tor.get(request.clone()).await
                        } else {
                            self.por_tor.get_no_redirect(request.clone()).await
                        }
                    };
                    let fin = tokio::select! {
                        biased;
                        fin = pregunta => fin,
                        // Ya se ha dado por perdido: lo que estuviera a medias no contesta.
                        () = self.relevo.deja_tor() => Err(sin()),
                    };
                    match fin {
                        // Un tropiezo: se vuelve a preguntar cuando se sepa por dónde.
                        Err(TransportError::SinTor(_))
                            if limite > tokio::time::Instant::now()
                                && self.tor.estado() != super::EstadoTor::Apagada =>
                        {
                            tokio::time::sleep(Duration::from_millis(500)).await;
                        }
                        fin => return fin,
                    }
                }
                Some(Via::Normal) => {
                    // Fuera de Tor no existe, y preguntarlo diría qué se quería visitar.
                    if es_de_tor(&request.url) {
                        return Err(sin());
                    }
                    return if saltos {
                        self.normal.get(request).await
                    } else {
                        self.normal.get_no_redirect(request).await
                    };
                }
                _ => return Err(sin()),
            }
        }
    }
}

fn es_de_tor(url: &str) -> bool {
    let servidor = reqwest::Url::parse(url).ok();
    let servidor = servidor.as_ref().and_then(|u| u.host_str());
    servidor.is_some_and(|s| s.trim_end_matches('.').ends_with(".onion"))
}

#[async_trait]
impl HttpTransport for ConAviso {
    async fn get(&self, request: Request) -> Result<Response, TransportError> {
        self.pedir(request, true).await
    }

    async fn get_no_redirect(&self, request: Request) -> Result<Response, TransportError> {
        self.pedir(request, false).await
    }

    /// Por Tor no se mira a qué dirección lleva un nombre, que eso se pregunta fuera. Por la normal lo mira ella: solo va a
    /// direcciones públicas.
    async fn resolver_y_verificar_publico(
        &self,
        _: &str,
        _: u16,
    ) -> Result<Option<std::net::SocketAddr>, TransportError> {
        Ok(None)
    }

    fn pin(&self, _: &str, _: &str) {}

    async fn posponer(&self, url: &str, duracion: Duration) {
        self.normal.posponer(url, duracion).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::red_privada::EstadoTor;
    use crate::red_privada::relevo::Aguante;
    use std::sync::Mutex;

    /// Contesta con su nombre, o dice que no hay Tor, y apunta lo que se le pide.
    struct Salida {
        nombre: &'static str,
        va: Arc<std::sync::atomic::AtomicBool>,
        pedidas: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait]
    impl HttpTransport for Salida {
        async fn get(&self, request: Request) -> Result<Response, TransportError> {
            if !self.va.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(TransportError::SinTor("de mentira".into()));
            }
            let dicho = format!("{} {}", self.nombre, request.url);
            self.pedidas.lock().expect("cerrojo").push(dicho);
            Ok(Response {
                status: 200,
                headers: Vec::new(),
                body: self.nombre.into(),
            })
        }

        async fn get_no_redirect(&self, request: Request) -> Result<Response, TransportError> {
            self.get(request).await
        }
    }

    /// Por la normal no sale nada antes de haber avisado, por mucho que se pida; después sí, y al volver Tor, otra vez por
    /// él. Con «Parar y esperar», nunca.
    #[tokio::test(start_paused = true)]
    async fn sin_tor_no_sale_nada_hasta_que_se_ha_avisado() {
        for seguir in [true, false] {
            let (relevo, tor) = (
                Relevo::default(),
                tokio::sync::watch::Sender::new(EstadoTor::Lista),
            );
            relevo.si_falla_seguir(seguir);
            tokio::spawn(relevo.clone().vigilar(
                tor.subscribe(),
                Aguante::default(),
                Arc::new(|_| {}),
            ));
            let pedidas = Arc::new(Mutex::new(Vec::new()));
            let va = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let salida = |nombre, va: &Arc<_>| -> Arc<dyn HttpTransport> {
                Arc::new(Salida {
                    nombre,
                    va: Arc::clone(va),
                    pedidas: pedidas.clone(),
                })
            };
            let encendida = RedPrivada::nueva("/no/se/usa");
            encendida
                .inner
                .estado
                .send_replace(EstadoTor::Conectando(0));
            let red = Arc::new(ConAviso::nueva(
                encendida,
                relevo.clone(),
                salida("tor", &va),
                salida("normal", &Arc::new(true.into())),
            ));
            let pide = |url: &str| {
                let (red, url) = (red.clone(), url.to_owned());
                tokio::spawn(async move {
                    let r = red.get(Request::get(&url, Vec::new())).await;
                    r.map(|r| r.body_text()).map_err(|e| e.to_string())
                })
            };
            let vistas = || pedidas.lock().expect("cerrojo").len();
            assert_eq!(
                pide("https://a.example/").await.expect("va"),
                Ok("tor".into())
            );
            va.store(false, std::sync::atomic::Ordering::Relaxed);
            tor.send_replace(EstadoTor::Volviendo);
            let esperan: Vec<_> = (0..20)
                .map(|n| pide(&format!("https://a.example/{n}")))
                .collect();
            let onion = pide("http://abc.onion/");
            tokio::time::sleep(Duration::from_secs(40)).await;
            assert_eq!(vistas(), 1, "se ha dado por caído y nadie lo ha dicho aún");
            relevo.dicho();
            tokio::time::sleep(Duration::from_secs(7)).await;
            assert_eq!(vistas(), 1, "aún se está leyendo");
            tokio::time::sleep(Duration::from_secs(100)).await;
            for una in esperan {
                let fin = una.await.expect("acaba");
                assert_eq!(fin.is_ok_and(|q| q == "normal"), seguir);
            }
            assert!(
                onion.await.expect("acaba").is_err(),
                "no tiene otra conexión"
            );
            assert_eq!(vistas(), if seguir { 21 } else { 1 });
            va.store(true, std::sync::atomic::Ordering::Relaxed);
            tor.send_replace(EstadoTor::Lista);
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert_eq!(
                pide("https://a.example/").await.expect("va"),
                Ok("tor".into())
            );
        }
    }
}
