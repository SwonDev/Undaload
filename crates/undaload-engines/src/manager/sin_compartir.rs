//! Las de eD2k terminadas que aMule ha dejado de compartir sin que nadie se lo pida: se le vuelven a decir solas, y
//! solo se cuenta la que no hay manera de que recoja.
//!
//! En eD2k no se puede dejar de compartir una terminada, así que si falta entre lo compartido es que aMule la ha
//! perdido de vista: su carpeta no se le dijo, o su lista se quedó vieja.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::EngineManager;
use super::llegada::CARPETA_ED2K;
use crate::Result;
use crate::amule::Compartido;
use crate::amuled::sin_enlaces;
use crate::detalle::EnEd2k;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::store::Descarga;

/// Lo que se espera antes de cada vez. Recién abierto o recién llegada, aMule aún puede estar leyéndola; la última
/// se repite.
const ENTRE_VECES: [Duration; 5] = [
    Duration::from_secs(2 * 60),
    Duration::from_secs(10 * 60),
    Duration::from_secs(30 * 60),
    Duration::from_secs(30 * 60),
    Duration::from_secs(6 * 3600),
];

/// Tras cuántas veces sin que la recoja se cuenta.
const SE_CUENTA: usize = 3;

/// Lo que se le ha insistido con una.
#[derive(Clone, Copy, Debug)]
struct Falta {
    veces: usize,
    desde: Instant,
}

/// Las que faltan entre lo compartido, con la app abierta.
#[derive(Debug)]
pub(super) struct SinCompartir {
    faltan: HashMap<String, Falta>,
    /// Lo que se espera antes de cada vez.
    esperas: [Duration; 5],
    /// De las que no recoge, las que aún no se han contado.
    por_contar: Vec<String>,
}

impl Default for SinCompartir {
    fn default() -> Self {
        Self {
            faltan: HashMap::new(),
            esperas: ENTRE_VECES,
            por_contar: Vec::new(),
        }
    }
}

impl SinCompartir {
    /// Apunta que faltan `ahora` y devuelve a cuáles les toca insistir.
    fn repasar(&mut self, ahora: &[String], ya: Instant) -> Vec<String> {
        self.faltan.retain(|id, _| ahora.contains(id));
        self.por_contar.retain(|id| ahora.contains(id));
        let mut toca = Vec::new();
        for id in ahora {
            let falta = self.faltan.entry(id.clone()).or_insert(Falta {
                veces: 0,
                desde: ya,
            });
            let espera = self.esperas[falta.veces.min(self.esperas.len() - 1)];
            if ya.saturating_duration_since(falta.desde) < espera {
                continue;
            }
            // Ha pasado su rato desde la última y sigue sin recogerla.
            if falta.veces == SE_CUENTA {
                self.por_contar.push(id.clone());
            }
            falta.veces += 1;
            falta.desde = ya;
            toca.push(id.clone());
        }
        toca
    }
}

impl EngineManager {
    fn sin_compartir(&self) -> MutexGuard<'_, SinCompartir> {
        self.inner
            .sin_compartir
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Las de eD2k que se ha intentado volver a compartir y no hay manera. Cada una se da una vez.
    pub(super) fn las_que_no_recoge(&self) -> Vec<String> {
        std::mem::take(&mut self.sin_compartir().por_contar)
    }

    /// aMule no ha contestado: que tenga otra vez su rato para leerlas.
    pub(super) fn aun_no_se_sabe_que_comparte(&self) {
        let mut suyas = self.sin_compartir();
        let ya = Instant::now();
        for falta in suyas.faltan.values_mut() {
            falta.desde = ya;
        }
    }

    /// Vuelve a decirle las terminadas que no están en `lista`, lo que aMule comparte.
    pub(super) fn recompartir_las_que_faltan(&self, lista: &[Compartido], filas: &[Transferencia]) {
        let compartidas: HashSet<&str> = lista.iter().map(|c| c.hash.as_str()).collect();
        // Si no se puede leer, en la vuelta siguiente.
        let Ok(todas) = self.inner.store.listar() else {
            return;
        };
        let mut faltan = HashMap::new();
        for d in todas {
            if compartidas.contains(d.infohash.as_str())
                || filas
                    .iter()
                    .any(|f| f.infohash == d.infohash && !f.terminada())
            {
                continue;
            }
            if let Ok(Some(carpeta)) = self.debe_compartirse(&d) {
                faltan.insert(d.infohash, carpeta);
            }
        }
        let ids: Vec<String> = faltan.keys().cloned().collect();
        let toca = self.sin_compartir().repasar(&ids, Instant::now());
        let carpetas: HashSet<PathBuf> = toca.iter().filter_map(|id| faltan.remove(id)).collect();
        if carpetas.is_empty() {
            return;
        }
        let gestor = self.clone();
        tokio::spawn(async move {
            for carpeta in carpetas {
                // La de una categoría que no se le dijo no la comparte.
                if carpeta.ends_with(CARPETA_ED2K)
                    && let Err(e) = gestor.carpeta_y_categoria(Some(&carpeta)).await
                {
                    undaload_sistema::diario::anotar("eD2k", crate::fallos::causa(&e));
                }
            }
            if let Ok(cliente) = gestor.amule_cliente().await {
                cliente.recargar_compartidos().await;
            }
        });
    }

    /// La carpeta desde la que aMule tendría que compartir una terminada; nada si no le toca: es de la persona, está
    /// apartada, su archivo no está o se ha llevado a donde eD2k no comparte.
    fn debe_compartirse(&self, d: &Descarga) -> Result<Option<PathBuf>> {
        if d.motor != EngineKind::Amule
            || d.estado != EstadoDescarga::Completada
            || self.inner.store.es_compartido_propio(&d.infohash)?
            || self.tiene_malware(&d.infohash)?
            || crate::veto::alguno([d.nombre.as_str()])
        {
            return Ok(None);
        }
        // La ruta solo consta con su huella comprobada.
        let Some(ruta) = d.ruta.as_deref().map(Path::new).filter(|r| r.is_file()) else {
            return Ok(None);
        };
        let suya = ruta.parent().map(sin_enlaces);
        Ok(suya.filter(|c| self.la_comparte_ed2k(c)))
    }

    /// ¿Comparte eD2k lo que hay en esa carpeta?
    fn la_comparte_ed2k(&self, carpeta: &Path) -> bool {
        carpeta.ends_with(CARPETA_ED2K)
            || self
                .carpetas_en_ed2k()
                .iter()
                .any(|c| sin_enlaces(c) == carpeta)
    }

    /// Si una terminada de eD2k se está compartiendo ahora, y si no, por qué. Nada si no es de compartir o su archivo
    /// no está, que ya se dice aparte.
    pub(super) async fn como_se_comparte(&self, d: &Descarga) -> Option<EnEd2k> {
        if d.motor != EngineKind::Amule
            || d.estado != EstadoDescarga::Completada
            || self.inner.store.es_compartido_propio(&d.infohash).ok()?
            || self.tiene_malware(&d.infohash).ok()?
        {
            return None;
        }
        let Ok(cliente) = self.amule_cliente().await else {
            return Some(EnEd2k::SinRed);
        };
        if let Some(suya) = cliente.quien_la_pide(&d.infohash).await.ok()? {
            let dentro = cliente.conexion().await.is_ok_and(|c| c.dentro());
            return Some(if dentro { suya } else { EnEd2k::SinRed });
        }
        let ruta = d.ruta.as_deref().map(Path::new).filter(|r| r.is_file())?;
        if !self.la_comparte_ed2k(&sin_enlaces(ruta.parent()?)) {
            return Some(EnEd2k::Fuera);
        }
        let veces = self
            .sin_compartir()
            .faltan
            .get(&d.infohash)
            .map_or(0, |f| f.veces);
        Some(if veces > SE_CUENTA {
            EnEd2k::NoLaRecoge
        } else {
            EnEd2k::Volviendo
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::compartir::hash_ed2k;
    use crate::manager::pruebas::{con_ed2k_en, leer_peticion};
    use crate::store::Store;

    /// Un aMule que comparte lo que haya en `lista`, y lo que se le ha pedido.
    #[derive(Clone, Default)]
    struct DeMentira {
        lista: Arc<Mutex<Vec<String>>>,
        /// Lo que pasa a compartir cuando se le dice que vuelva a mirar.
        recoge: Arc<Mutex<Vec<String>>>,
        recargas: Arc<Mutex<usize>>,
        conectado: Arc<Mutex<bool>>,
    }

    impl DeMentira {
        fn contesta(&self, peticion: &str) -> (&'static str, serde_json::Value) {
            let lista = self.lista.lock().expect("lista").clone();
            let fila = |hash: &String| {
                serde_json::json!({
                    "hash": hash, "name": "mio.mp4", "size_bytes": 6, "incomplete": false,
                    "uploading_client_count": 2, "upload_queue_count": 7,
                    "request_count_total": 37, "accepted_request_count_total": 12,
                })
            };
            let bien = "200 OK";
            if peticion.contains("/api/v1/shared_reload") {
                *self.recargas.lock().expect("recargas") += 1;
                let nuevas = self.recoge.lock().expect("recoge").clone();
                self.lista.lock().expect("lista").extend(nuevas);
                ("202 Accepted", serde_json::json!({}))
            } else if let Some((_, resto)) = peticion.split_once("GET /api/v1/shared/") {
                match lista.iter().find(|h| resto.starts_with(h.as_str())) {
                    Some(hash) => (bien, fila(hash)),
                    None => (
                        "404 Not Found",
                        serde_json::json!({ "error": { "code": "not_found", "message": "no shared file" } }),
                    ),
                }
            } else if peticion.contains("/api/v1/shared") {
                let filas: Vec<_> = lista.iter().map(fila).collect();
                (bien, serde_json::json!({ "shared": filas }))
            } else if peticion.contains("/api/v1/status") {
                let estado = if *self.conectado.lock().expect("conectado") {
                    "connected"
                } else {
                    "disconnected"
                };
                (
                    bien,
                    serde_json::json!({ "ed2k": { "state": estado, "high_id": true } }),
                )
            } else if peticion.contains("/api/v1/downloads?") {
                (bien, serde_json::json!({ "downloads": [] }))
            } else {
                (bien, serde_json::json!({ "status": "ok", "ok": true }))
            }
        }

        fn escuchar(&self) -> u16 {
            let oyente = TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("bind");
            let puerto = oyente.local_addr().expect("addr").port();
            let suyo = self.clone();
            std::thread::spawn(move || {
                for mut flujo in oyente.incoming().flatten() {
                    let Some(peticion) = leer_peticion(&mut flujo) else {
                        continue;
                    };
                    let (estado, cuerpo) = suyo.contesta(&peticion);
                    let cuerpo = cuerpo.to_string();
                    let _ = write!(
                        &mut flujo,
                        "HTTP/1.1 {estado}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    );
                }
            });
            puerto
        }

        fn recargas(&self) -> usize {
            *self.recargas.lock().expect("recargas")
        }
    }

    struct Banco {
        base: PathBuf,
        m: EngineManager,
        amule: DeMentira,
        id: String,
    }

    impl Banco {
        /// Una terminada, comprobada, en `carpeta`; aMule está conectado y no la comparte.
        async fn nuevo(nombre: &str, carpeta: &str) -> Self {
            let base = std::env::temp_dir().join(format!(
                "undaload-compartir-{nombre}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join(carpeta)).expect("base");
            let base = base.canonicalize().expect("base");
            let archivo = base.join(carpeta).join("mio.mp4");
            std::fs::write(&archivo, b"lo mio").expect("archivo");
            let id = hash_ed2k(&archivo).expect("huella");
            let amule = DeMentira::default();
            *amule.conectado.lock().expect("conectado") = true;
            let store = Store::en_memoria().expect("store");
            let m = EngineManager::nueva(store).con_directas(&base);
            let m = con_ed2k_en(m, amule.escuchar()).await;
            m.store()
                .alta(&Descarga {
                    infohash: id.clone(),
                    nombre: "mio.mp4".into(),
                    motor: EngineKind::Amule,
                    estado: EstadoDescarga::Completada,
                    progreso: 100.0,
                    tamano: Some(6),
                    ruta: Some(archivo.display().to_string()),
                })
                .expect("alta");
            m.sin_compartir().esperas = [Duration::ZERO; 5];
            Self { base, m, amule, id }
        }

        /// Una vuelta de la app; con `insiste`, hasta que aMule recibe lo que se le dice.
        async fn vuelta(&self, insiste: bool) -> Vec<String> {
            let antes = self.amule.recargas();
            let lista = self.m.amule_cliente().await.expect("amule");
            let lista = lista.compartidos().await.expect("lista");
            self.m.recompartir_las_que_faltan(&lista, &[]);
            for _ in 0..500 {
                if !insiste || self.amule.recargas() > antes {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert_eq!(self.amule.recargas() > antes, insiste);
            self.m.las_que_no_recoge()
        }

        async fn como(&self) -> Option<EnEd2k> {
            let d = self.m.store().obtener(&self.id).expect("leer");
            self.m.como_se_comparte(&d.expect("ficha")).await
        }
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[tokio::test]
    async fn la_que_ed2k_deja_de_compartir_vuelve_sola() {
        let b = Banco::nuevo("vuelve", "eD2k").await;
        assert_eq!(b.como().await, Some(EnEd2k::Volviendo));
        *b.amule.recoge.lock().expect("recoge") = vec![b.id.clone()];
        assert!(b.vuelta(true).await.is_empty(), "no hay nada que contar");
        let compartida = EnEd2k::Compartida {
            pedida: 37,
            enviando: 2,
            esperan: 5,
        };
        assert_eq!(b.como().await, Some(compartida));
        assert!(b.vuelta(false).await.is_empty(), "ya no se le insiste");
        *b.amule.conectado.lock().expect("conectado") = false;
        assert_eq!(b.como().await, Some(EnEd2k::SinRed));
    }

    #[tokio::test]
    async fn la_que_no_recoge_se_cuenta_una_vez() {
        let b = Banco::nuevo("no-recoge", "eD2k").await;
        for _ in 0..SE_CUENTA {
            assert!(b.vuelta(true).await.is_empty(), "aún se le insiste");
            assert_eq!(b.como().await, Some(EnEd2k::Volviendo));
        }
        assert_eq!(b.vuelta(true).await, std::slice::from_ref(&b.id));
        assert_eq!(b.como().await, Some(EnEd2k::NoLaRecoge));
        assert!(b.vuelta(true).await.is_empty(), "no se repite");
    }

    /// Lo que la persona se ha llevado a otra carpeta no se publica: con ella iría todo lo que hay al lado.
    #[tokio::test]
    async fn la_que_esta_fuera_de_ed2k_no_se_comparte_ni_se_avisa() {
        let b = Banco::nuevo("fuera", "Mis cosas").await;
        for _ in 0..=SE_CUENTA {
            assert!(b.vuelta(false).await.is_empty());
        }
        assert_eq!(b.como().await, Some(EnEd2k::Fuera));
    }

    #[test]
    fn se_insiste_cada_vez_menos() {
        let mut s = SinCompartir::default();
        let ids = ["aa".to_owned()];
        let inicio = Instant::now();
        let minutos: Vec<u64> = (0..=24 * 60)
            .filter(|m| {
                !s.repasar(&ids, inicio + Duration::from_secs(m * 60))
                    .is_empty()
            })
            .collect();
        assert_eq!(minutos, [2, 12, 42, 72, 432, 792, 1152]);
        assert_eq!(s.por_contar, ids);
        assert!(s.repasar(&[], inicio).is_empty() && s.por_contar.is_empty());
    }
}
