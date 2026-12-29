//! Cuántas descargas van a la vez, cuál va antes y cuándo una atascada cede su sitio.

use std::collections::HashSet;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use super::{ColaEstado, EngineManager};
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::salud::CausaFallo;

/// Tiempo sin pares ni velocidad antes de que una descarga activa ceda su hueco en la cola.
pub(super) const UMBRAL_ATASCO: Duration = Duration::from_secs(600);

/// Por debajo de esto una descarga apenas se mueve: a este paso, 1 GB tarda más de dos días.
const LENTO: u64 = 5 * 1024;
/// Lo que se le mira antes de decidirlo.
const UMBRAL_LENTO: Duration = Duration::from_secs(120);
/// Uno que ya cedió por lento no cuenta como alguien a quien ceder hasta pasado este tiempo, ni vuelve a
/// ceder: entre varios lentos, turnarse solo haría perder a la gente conectada o volver a pedirle a la web.
const DESCANSO: Duration = Duration::from_secs(30 * 60);

/// Lo que ha bajado una descarga desde que se la mira.
#[derive(Clone, Copy, Debug)]
pub(super) struct Marcha {
    desde: Instant,
    ultima: Instant,
    bytes: f64,
}

impl Marcha {
    /// Suma lo de esta vuelta. `true` si lleva el rato entero sin moverse apenas.
    fn sumar(&mut self, ahora: Instant, velocidad: u64) -> bool {
        self.bytes += velocidad as f64 * ahora.duration_since(self.ultima).as_secs_f64();
        self.ultima = ahora;
        let rato = ahora.duration_since(self.desde);
        if rato < UMBRAL_LENTO {
            return false;
        }
        let lento = self.bytes / rato.as_secs_f64() < LENTO as f64;
        if !lento {
            // Se le vuelve a mirar desde aquí: lo que bajó hace una hora no dice cómo va ahora.
            (self.desde, self.bytes) = (ahora, 0.0);
        }
        lento
    }
}

impl ColaEstado {
    /// La primera en espera que su motor conoce y que `puede` empezar.
    fn sacar_siguiente(&mut self, puede: impl Fn(&str) -> bool) -> Option<String> {
        let posicion = self
            .orden
            .iter()
            .position(|h| !self.sin_confirmar.contains(h) && puede(h))?;
        Some(self.orden.remove(posicion))
    }
}

impl EngineManager {
    /// Fija el máximo de descargas simultáneas activas (`None` = sin límite). Lo que excede
    /// queda en estado [`EstadoDescarga::EnCola`].
    #[cfg(test)]
    pub(crate) fn maximo_activas(&self, max: Option<u32>) {
        self.inner
            .cola
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .maximo = max;
    }

    /// Coloca una descarga en primer lugar de la cola.
    pub fn primera(&self, infohash: &str) {
        let mut cola = self
            .inner
            .cola
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(pos) = cola.orden.iter().position(|h| h == infohash) {
            let item = cola.orden.remove(pos);
            cola.orden.insert(0, item);
        }
        drop(cola);
        self.guardar_turnos();
    }

    /// Las descargas que esperan, en el orden en que empezarán.
    pub(super) fn turnos(&self) -> Vec<String> {
        self.inner
            .cola
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .orden
            .clone()
    }

    /// Las que no pueden empezar conservan su turno sin quitárselo a las demás.
    fn puede_empezar(&self, infohash: &str) -> bool {
        self.hay_sitio_para(infohash) && self.tiene_malware(infohash).is_ok_and(|malo| !malo)
    }

    /// Cede el hueco de las atascadas y arranca las que caben. Un hueco no queda libre hasta que el
    /// motor confirma la pausa; devuelve lo que no se ha podido pausar, que se repite en la
    /// siguiente vuelta.
    pub(super) async fn gestionar_cola_en(
        &self,
        filas: &mut [Transferencia],
        ahora: Instant,
        umbral_atasco: Duration,
    ) -> Vec<(EngineKind, String)> {
        let mut fallos = Vec::new();
        self.mirar_la_hora();
        let sin_ceder = self.lentas_por_gusto(filas).await;
        let emisiones = self.emisiones(filas);
        let (ceden, sobran) =
            self.las_que_deben_parar(filas, ahora, umbral_atasco, &sin_ceder, &emisiones);
        let mut delante = Vec::new();
        for hash in sobran.iter().chain(&ceden) {
            let hash = hash.clone();
            let Some(fila) = filas.iter_mut().find(|f| f.infohash == hash) else {
                continue;
            };
            if let Err(e) = self.pausar_en_motor(&hash).await
                && self.en_marcha(&hash).await != Some(false)
            {
                fallos.push((
                    fila.motor,
                    format!(
                        "No se ha podido pausar «{}»: {}",
                        fila.nombre,
                        crate::fallos::frase(e.as_ref())
                    ),
                ));
                continue;
            }
            {
                let mut cola = self
                    .inner
                    .cola
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                cola.sin_pares_desde.remove(&hash);
                if sobran.contains(&hash) {
                    delante.push(hash.clone());
                } else if !cola.orden.contains(&hash) {
                    cola.orden.push(hash.clone());
                }
            }
            fila.estado = EstadoDescarga::EnCola;
            // Si no se apunta aquí, lo apunta `sincronizar` al final de la vuelta.
            let _ = self
                .inner
                .store
                .actualizar(&hash, EstadoDescarga::EnCola, fila.progreso);
        }

        self.cola().poner_delante(&delante);

        let mut a_arrancar: Vec<String> = Vec::new();
        {
            let mut cola = self
                .inner
                .cola
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            // Cuentan también las que no se han dejado pausar.
            let mut activas = filas
                .iter()
                .filter(|f| {
                    f.estado == EstadoDescarga::Descargando && !emisiones.contains(&f.infohash)
                })
                .count() as u32;
            while cola.caben().is_none_or(|max| activas < max)
                && let Some(siguiente) = cola.sacar_siguiente(|h| self.puede_empezar(h))
            {
                a_arrancar.push(siguiente);
                activas += 1;
            }
        }

        for hash in a_arrancar {
            if self.retomar_en_motor(&hash).await.is_ok()
                || self.en_marcha(&hash).await == Some(true)
            {
                if let Some(f) = filas.iter_mut().find(|f| f.infohash == hash) {
                    f.estado = EstadoDescarga::Descargando;
                }
            } else {
                self.inner
                    .cola
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .orden
                    .insert(0, hash);
            }
        }
        self.guardar_turnos();
        fallos
    }

    /// Las que han cedido su sitio por lentas y aún no han vuelto.
    pub(super) fn las_que_cedieron(&self) -> HashSet<String> {
        self.cola().cedieron.clone()
    }

    /// Las que van despacio porque la persona lo quiere o porque Undaload está dejando sitio a otros, las que
    /// está viendo y las que perderían algo al parar: no ceden su sitio.
    async fn lentas_por_gusto(&self, filas: &[Transferencia]) -> HashSet<String> {
        // Por debajo de unas veces lo que se da por lento, la culpa puede ser del límite.
        const HOLGURA: u32 = 4;
        let aprieta = |limite: Option<std::num::NonZeroU32>, entre: u32| {
            limite.is_some_and(|l| u64::from(l.get() / entre.max(1)) < LENTO * u64::from(HOLGURA))
        };
        let bajando: Vec<&Transferencia> = filas
            .iter()
            .filter(|f| f.estado == EstadoDescarga::Descargando)
            .collect();
        // El límite es el total: primero se reparte entre los motores que bajan, y luego entre los suyos.
        let motores: HashSet<EngineKind> = bajando.iter().map(|f| f.motor).collect();
        let total = self.limites_efectivos().0;
        let todas = |motor| {
            let suyas = bajando.iter().filter(|f| f.motor == motor).count();
            aprieta(total, (motores.len() * suyas) as u32)
        };
        let dejando_sitio = self.deja_sitio();
        let torrents = self.inner.rqbit_cache.read().await.clone();
        let (webs, videos) = (self.directas_instancia(), self.videos_instancia());
        let suya = |f: &Transferencia| {
            let id = &f.infohash;
            match f.motor {
                EngineKind::Rqbit => torrents
                    .as_ref()
                    .is_some_and(|m| m.se_esta_viendo(id) || aprieta(m.limites_de(id).bajada, 1)),
                EngineKind::Directa => webs.as_ref().is_some_and(|w| {
                    w.se_esta_viendo(id) || w.se_perderia(id) || aprieta(w.limite_de(id), 1)
                }),
                EngineKind::Video => videos
                    .as_ref()
                    .is_some_and(|v| !v.sabe_esperar(id) || aprieta(v.limite_de(id), 1)),
                EngineKind::Amule => false,
            }
        };
        bajando
            .iter()
            .filter(|f| dejando_sitio || todas(f.motor) || suya(f))
            .map(|f| f.infohash.clone())
            .collect()
    }

    /// Las atascadas que tienen a quién ceder el sitio y las que esperan turno pero siguen bajando y, aparte,
    /// [las que sobran](Self::las_que_sobran). De paso marca como `EnCola` las que esperan.
    fn las_que_deben_parar(
        &self,
        filas: &mut [Transferencia],
        ahora: Instant,
        umbral_atasco: Duration,
        sin_ceder: &HashSet<String>,
        emisiones: &HashSet<String>,
    ) -> (Vec<String>, Vec<String>) {
        let mut a_pausar: Vec<String> = Vec::new();
        let mut cola = self.cola();
        let sobran = Self::las_que_sobran(&mut cola, filas, emisiones);
        let presentes: HashSet<&str> = filas.iter().map(|f| f.infohash.as_str()).collect();
        let ColaEstado {
            orden,
            sin_confirmar,
            ..
        } = &mut *cola;
        // Que su motor no conteste en una vuelta no le quita el turno; que ya no esté en la lista, sí.
        orden.retain(|h| {
            presentes.contains(h.as_str()) || !matches!(self.inner.store.obtener(h), Ok(None))
        });
        *sin_confirmar = orden
            .iter()
            .filter(|h| !presentes.contains(h.as_str()))
            .cloned()
            .collect();
        let alguna_espera = orden.len() > sin_confirmar.len();
        cola.sin_pares_desde
            .retain(|h, _| presentes.contains(h.as_str()));
        cola.atascados.retain(|h, _| presentes.contains(h.as_str()));
        cola.marchas.retain(|h, _| presentes.contains(h.as_str()));
        cola.lentos.retain(|h, cuando| {
            presentes.contains(h.as_str()) && ahora.duration_since(*cuando) < DESCANSO
        });
        let ColaEstado {
            orden, cedieron, ..
        } = &mut *cola;
        // En la cola de todas o en la de su motor.
        cedieron.retain(|h| {
            orden.contains(h)
                || filas
                    .iter()
                    .any(|f| f.infohash == *h && f.estado == EstadoDescarga::EnCola)
        });

        let en_cola: HashSet<String> = cola.orden.iter().cloned().collect();
        for fila in filas.iter_mut() {
            if !en_cola.contains(&fila.infohash) {
                continue;
            }
            match fila.estado {
                EstadoDescarga::Completada => {}
                // Su pausa no llegó: sigue contando hasta que llegue.
                EstadoDescarga::Descargando => a_pausar.push(fila.infohash.clone()),
                _ => fila.estado = EstadoDescarga::EnCola,
            }
        }

        // Detecta descargas activas atascadas sin pares durante `umbral_atasco`.
        for fila in filas.iter().filter(|f| !sobran.contains(&f.infohash)) {
            if fila.estado != EstadoDescarga::Descargando {
                cola.sin_pares_desde.remove(&fila.infohash);
                cola.atascados.remove(&fila.infohash);
                cola.marchas.remove(&fila.infohash);
                continue;
            }
            if en_cola.contains(&fila.infohash) {
                continue;
            }
            let sin_pares = fila.pares == Some(0) && fila.velocidad.unwrap_or(0) == 0;
            if sin_pares {
                let desde = *cola
                    .sin_pares_desde
                    .entry(fila.infohash.clone())
                    .or_insert(ahora);
                if ahora.duration_since(desde) >= umbral_atasco {
                    if fila.motor == EngineKind::Rqbit {
                        if fila.progreso >= 99.0 {
                            cola.atascados
                                .insert(fila.infohash.clone(), CausaFallo::AtascadoUltimoTrozo);
                        } else if fila.progreso <= 0.0 && fila.tamano.is_none() {
                            cola.atascados
                                .insert(fila.infohash.clone(), CausaFallo::AtascadoMetadatos);
                        }
                    }
                    if alguna_espera {
                        a_pausar.push(fila.infohash.clone());
                    }
                }
            } else {
                cola.sin_pares_desde.remove(&fila.infohash);
                cola.atascados.remove(&fila.infohash);
            }
            // El que tiene gente, o una web que contesta, y apenas baja no es un fallo: cede el sitio y volverá a
            // probar.
            let de_fuera = matches!(fila.motor, EngineKind::Directa | EngineKind::Video);
            let hay_a_quien = cola
                .orden
                .iter()
                .any(|h| !cola.lentos.contains_key(h) && !cola.sin_confirmar.contains(h))
                // Las webs y los vídeos esperan además a los de su clase dentro de su motor.
                || de_fuera
                    && filas.iter().any(|f| {
                        f.motor == fila.motor
                            && f.estado == EstadoDescarga::EnCola
                            && !cola.lentos.contains_key(&f.infohash)
                    });
            let con_gente = fila.motor == EngineKind::Rqbit
                && fila.tamano.is_some()
                && fila.pares.is_some_and(|p| p > 0);
            if !(con_gente || de_fuera && !emisiones.contains(&fila.infohash))
                || fila.comprobando
                || !hay_a_quien
                || cola.lentos.contains_key(&fila.infohash)
                || sin_ceder.contains(&fila.infohash)
            {
                cola.marchas.remove(&fila.infohash);
                continue;
            }
            let marcha = cola.marchas.entry(fila.infohash.clone()).or_insert(Marcha {
                desde: ahora,
                ultima: ahora,
                bytes: 0.0,
            });
            if marcha.sumar(ahora, fila.velocidad.unwrap_or(0)) {
                cola.marchas.remove(&fila.infohash);
                cola.lentos.insert(fila.infohash.clone(), ahora);
                cola.cedieron.insert(fila.infohash.clone());
                a_pausar.push(fila.infohash.clone());
            }
        }
        (a_pausar, sobran)
    }

    /// Si su motor la tiene bajando o a punto, que es lo que ocupa hueco; `None` si no contesta o
    /// no la tiene.
    pub(super) async fn en_marcha(&self, infohash: &str) -> Option<bool> {
        let motor = self.motor_de(infohash).await.ok()?;
        let filas = self.listar_de(motor).await.ok()?;
        filas.iter().find(|f| f.infohash == infohash).map(|f| {
            matches!(
                f.estado,
                EstadoDescarga::Descargando | EstadoDescarga::EnCola
            )
        })
    }

    /// Intenta arrancar la primera descarga en cola si hay un hueco libre.
    pub(super) async fn promover_cola(&self) {
        let mut siguiente = None;
        {
            let mut cola = self
                .inner
                .cola
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if cola.orden.is_empty() {
                return;
            }
            // Sin saber cuántas hay en marcha no se arranca otra.
            if cola.caben().is_none_or(|max| {
                self.inner
                    .store
                    .contar_descargando()
                    .is_ok_and(|activas| activas < max)
            }) {
                siguiente = cola.sacar_siguiente(|h| self.puede_empezar(h));
            }
        }
        if let Some(hash) = siguiente {
            if self.retomar_en_motor(&hash).await.is_ok()
                || self.en_marcha(&hash).await == Some(true)
            {
                let progreso = self
                    .inner
                    .store
                    .obtener(&hash)
                    .ok()
                    .flatten()
                    .map_or(0.0, |d| d.progreso);
                // Si no se apunta aquí, lo apunta `sincronizar` en la siguiente vuelta.
                let _ = self
                    .inner
                    .store
                    .actualizar(&hash, EstadoDescarga::Descargando, progreso);
            } else {
                self.inner
                    .cola
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .orden
                    .insert(0, hash);
            }
        }
    }

    /// Devuelve `true` si una nueva descarga debe entrar en cola en vez de arrancar al instante.
    pub(super) fn debe_encolar(&self) -> bool {
        if self.en_pausa {
            return true;
        }
        let Some(limite) = self.cola().caben() else {
            return false;
        };
        // Sin saber cuántas hay en marcha, espera turno.
        self.inner
            .store
            .contar_descargando()
            .map_or(true, |activas| activas >= limite)
    }

    /// Causa de atasco detectada para una descarga activa (metadatos o último trozo).
    #[must_use]
    pub fn motivo_atasco(&self, id: &str) -> Option<CausaFallo> {
        self.inner
            .cola
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .atascados
            .get(id)
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compartir::OpcionesCompartir;
    use crate::manager::pruebas::{OTRA, UNA, fila_amule, una_y_otra_esperando};
    use crate::store::{Descarga, Store};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::Ordering;

    /// `cuantos` archivos `.torrent` distintos, sin rastreadores.
    async fn torrents(base: &Path, cuantos: u8) -> Vec<PathBuf> {
        let carpeta = base.join("torrents");
        std::fs::create_dir_all(&carpeta).expect("torrents");
        let mut hechos = Vec::new();
        for i in 0..cuantos {
            let origen = base.join(format!("archivo-{i}.bin"));
            std::fs::write(&origen, vec![i + 1; 32_768]).expect("origen");
            let generado = tokio::task::spawn_blocking(move || {
                crate::compartir::construir_torrent(
                    &origen,
                    &OpcionesCompartir {
                        nombre: None,
                        trackers: vec![],
                        privado: false,
                        en_ed2k: true,
                        ..OpcionesCompartir::default()
                    },
                )
            })
            .await
            .expect("join")
            .expect("construir");
            let ruta = carpeta.join(format!("t-{i}.torrent"));
            std::fs::write(&ruta, generado.bytes).expect("escribir");
            hechos.push(ruta);
        }
        hechos
    }

    #[tokio::test]
    async fn cola_maximo_activas_reorden_y_atasco() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-cola-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        std::fs::create_dir_all(&descargas).expect("descargas");

        let archivos_torrent = torrents(&base, 3).await;

        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &descargas.join(".sesion"));
        manager.maximo_activas(Some(1));

        let h1 = manager
            .agregar_archivo(&archivos_torrent[0])
            .await
            .expect("h1");
        let h2 = manager
            .agregar_archivo(&archivos_torrent[1])
            .await
            .expect("h2");
        let h3 = manager
            .agregar_archivo(&archivos_torrent[2])
            .await
            .expect("h3");

        assert_eq!(
            manager.store().obtener(&h1).expect("g").expect("d").estado,
            EstadoDescarga::Descargando
        );
        assert_eq!(
            manager.store().obtener(&h2).expect("g").expect("d").estado,
            EstadoDescarga::EnCola
        );
        assert_eq!(
            manager.store().obtener(&h3).expect("g").expect("d").estado,
            EstadoDescarga::EnCola
        );

        let orden = || manager.inner.cola.lock().expect("cola").orden.clone();
        assert_eq!(orden(), vec![h2.clone(), h3.clone()]);
        manager.primera(&h3);
        assert_eq!(orden(), vec![h3.clone(), h2.clone()]);

        // Simula h1 sin pares durante 10 min: cede el hueco a h3 sin perderse.
        let mut filas = vec![
            Transferencia {
                infohash: h1.clone(),
                nombre: "Uno".to_string(),
                progreso: 0.0,
                estado: EstadoDescarga::Descargando,
                tamano: Some(100),
                motor: EngineKind::Rqbit,
                velocidad: Some(0),
                restante: None,
                ruta: None,
                subida: Some(0),
                subido: Some(0),
                pares: Some(0),
                comprobando: false,
            },
            Transferencia {
                infohash: h2.clone(),
                nombre: "Dos".to_string(),
                progreso: 0.0,
                estado: EstadoDescarga::Pausada,
                tamano: Some(100),
                motor: EngineKind::Rqbit,
                velocidad: Some(0),
                restante: None,
                ruta: None,
                subida: Some(0),
                subido: Some(0),
                pares: Some(0),
                comprobando: false,
            },
            Transferencia {
                infohash: h3.clone(),
                nombre: "Tres".to_string(),
                progreso: 0.0,
                estado: EstadoDescarga::Pausada,
                tamano: Some(100),
                motor: EngineKind::Rqbit,
                velocidad: Some(0),
                restante: None,
                ruta: None,
                subida: Some(0),
                subido: Some(0),
                pares: Some(0),
                comprobando: false,
            },
        ];
        let t0 = Instant::now();
        manager
            .gestionar_cola_en(&mut filas, t0, UMBRAL_ATASCO)
            .await;
        // Antes de los 10 min h1 sigue activa.
        assert_eq!(filas[0].estado, EstadoDescarga::Descargando);

        manager
            .gestionar_cola_en(&mut filas, t0 + UMBRAL_ATASCO, UMBRAL_ATASCO)
            .await;
        assert_eq!(filas[0].estado, EstadoDescarga::EnCola);
        assert_eq!(filas[2].estado, EstadoDescarga::Descargando);
        assert!(orden().contains(&h1));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn adelantar_no_para_la_que_corre_y_decide_la_siguiente() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-turno-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        std::fs::create_dir_all(&descargas).expect("descargas");
        let archivos = torrents(&base, 3).await;
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &descargas.join(".sesion"));
        manager.maximo_activas(Some(1));
        let mut ids = Vec::new();
        for archivo in &archivos {
            ids.push(manager.agregar_archivo(archivo).await.expect("alta"));
        }
        let estado = |i: usize| {
            manager
                .store()
                .obtener(&ids[i])
                .expect("leer")
                .expect("descarga")
                .estado
        };

        manager.primera(&ids[2]);
        assert_eq!(manager.turnos(), vec![ids[2].clone(), ids[1].clone()]);
        assert_eq!(estado(0), EstadoDescarga::Descargando);

        manager.pausar(&ids[0]).await.expect("pausar");
        assert_eq!(estado(2), EstadoDescarga::Descargando);
        assert_eq!(estado(1), EstadoDescarga::EnCola);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn si_la_pausa_falla_no_se_cede_el_hueco() {
        let (manager, amule) = una_y_otra_esperando().await;
        let filas = || {
            vec![
                fila_amule(UNA, EstadoDescarga::Descargando),
                fila_amule(OTRA, EstadoDescarga::Pausada),
            ]
        };
        let estado = |id| {
            manager
                .store()
                .obtener(id)
                .expect("leer")
                .expect("fila")
                .estado
        };
        let t0 = Instant::now();
        manager
            .gestionar_cola_en(&mut filas(), t0, UMBRAL_ATASCO)
            .await;
        let mut vuelta = filas();
        manager
            .gestionar_cola_en(&mut vuelta, t0 + UMBRAL_ATASCO, UMBRAL_ATASCO)
            .await;
        assert_eq!(amule.ordenes(), ["pausar una"]);
        assert_eq!(vuelta[0].estado, EstadoDescarga::Descargando);
        assert_eq!(manager.turnos(), [OTRA]);
        assert_eq!(estado(UNA), EstadoDescarga::Descargando);

        // Se vuelve a intentar, y con la pausa confirmada entra la otra.
        amule.no_pausa.store(false, Ordering::SeqCst);
        let mut vuelta = filas();
        manager
            .gestionar_cola_en(&mut vuelta, t0 + UMBRAL_ATASCO, UMBRAL_ATASCO)
            .await;
        assert_eq!(amule.ordenes(), ["pausar una", "retomar otra"]);
        assert_eq!(vuelta[0].estado, EstadoDescarga::EnCola);
        assert_eq!(vuelta[1].estado, EstadoDescarga::Descargando);
        assert_eq!(manager.turnos(), [UNA]);
        assert_eq!(estado(UNA), EstadoDescarga::EnCola);
    }

    /// aMule corre aparte y puede faltar en una vuelta; la sesión de torrents, mientras se rehace.
    #[tokio::test]
    async fn que_un_motor_falte_una_vuelta_no_quita_el_turno() {
        for motor in [EngineKind::Amule, EngineKind::Rqbit] {
            let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
            let de = |id, estado| Transferencia {
                motor,
                ..fila_amule(id, estado)
            };
            for (id, estado) in [
                (UNA, EstadoDescarga::Descargando),
                (OTRA, EstadoDescarga::EnCola),
            ] {
                manager
                    .store()
                    .alta(&Descarga {
                        infohash: id.to_owned(),
                        nombre: "Algo".into(),
                        motor,
                        estado,
                        progreso: 10.0,
                        tamano: Some(1000),
                        ruta: None,
                    })
                    .expect("alta");
            }
            manager.maximo_activas(Some(1));
            manager.poner_en_cola(OTRA);
            let vuelta = async |mut filas: Vec<Transferencia>| {
                manager
                    .gestionar_cola_en(&mut filas, Instant::now(), UMBRAL_ATASCO)
                    .await;
                filas
            };
            vuelta(vec![]).await;
            assert_eq!(manager.turnos(), [OTRA], "{motor:?}: sigue registrada");
            let filas = vuelta(vec![
                de(UNA, EstadoDescarga::Descargando),
                de(OTRA, EstadoDescarga::Pausada),
            ])
            .await;
            assert_eq!(filas[1].estado, EstadoDescarga::EnCola, "{motor:?}");
            assert_eq!(manager.turnos(), [OTRA], "{motor:?}");

            // Lo que ya no es una descarga sí deja la cola.
            manager.store().quitar(OTRA).expect("quitar");
            vuelta(vec![]).await;
            assert!(manager.turnos().is_empty(), "{motor:?}");
        }
    }

    #[tokio::test]
    async fn lo_que_espera_turno_y_sigue_bajando_se_vuelve_a_pausar() {
        let (manager, amule) = una_y_otra_esperando().await;
        // Como tras un alta en cola cuya pausa no llegó.
        let filas = || {
            vec![
                fila_amule(UNA, EstadoDescarga::Descargando),
                fila_amule(OTRA, EstadoDescarga::Descargando),
            ]
        };
        let mut vuelta = filas();
        manager
            .gestionar_cola_en(&mut vuelta, Instant::now(), UMBRAL_ATASCO)
            .await;
        assert_eq!(amule.ordenes(), ["pausar otra"]);
        assert_eq!(
            vuelta[1].estado,
            EstadoDescarga::Descargando,
            "dice la verdad"
        );

        amule.no_pausa.store(false, Ordering::SeqCst);
        let mut vuelta = filas();
        manager
            .gestionar_cola_en(&mut vuelta, Instant::now(), UMBRAL_ATASCO)
            .await;
        assert_eq!(amule.ordenes(), ["pausar otra"]);
        assert_eq!(vuelta[1].estado, EstadoDescarga::EnCola);
    }

    #[test]
    fn sin_poder_contar_las_que_bajan_lo_nuevo_espera() {
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        manager.maximo_activas(Some(1));
        assert!(!manager.debe_encolar());
        manager.store().sin_tabla("downloads");
        assert!(manager.debe_encolar());
    }

    #[tokio::test]
    async fn una_directa_retomada_sin_poder_guardarlo_no_vuelve_a_la_cola() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-vaiven-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let estado = base.join("directas");
        std::fs::create_dir_all(&estado).expect("estado");
        let manager =
            EngineManager::nueva(Store::en_memoria().expect("store")).con_directas(&estado);
        manager.maximo_activas(Some(1));
        let directas = manager.directas_instancia().expect("directas");
        let id = directas
            .agregar("https://descarga.invalid/a.bin", None, base.join("dest"))
            .expect("agregar");
        directas.pausar(&id).expect("pausar");
        manager
            .store()
            .alta(&Descarga {
                infohash: id.clone(),
                nombre: "a".into(),
                motor: EngineKind::Directa,
                estado: EstadoDescarga::EnCola,
                progreso: 0.0,
                tamano: None,
                ruta: None,
            })
            .expect("alta");
        manager.poner_en_cola(&id);
        let cerrada = crate::guardado::SoloLectura::en(&estado);
        let mut filas = directas.transferencias();
        manager
            .gestionar_cola_en(&mut filas, Instant::now(), UMBRAL_ATASCO)
            .await;
        assert!(manager.turnos().is_empty(), "ya está en marcha");
        drop(cerrada);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Con tres torrents y sitio para uno: el que baja y los dos que esperan.
    async fn tres_en_fila(nombre: &str) -> (PathBuf, EngineManager, [String; 3]) {
        let base = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        std::fs::create_dir_all(&descargas).expect("descargas");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &descargas.join(".sesion"));
        manager.maximo_activas(Some(1));
        let mut ids = Vec::new();
        for ruta in torrents(&base, 3).await {
            ids.push(manager.agregar_archivo(&ruta).await.expect("alta"));
        }
        (base, manager, ids.try_into().expect("tres"))
    }

    /// Las filas de tres torrents, con uno bajando a esa velocidad y con gente conectada.
    fn bajando(ids: &[String; 3], cual: &str, velocidad: u64) -> Vec<Transferencia> {
        ids.iter()
            .map(|id| Transferencia {
                infohash: id.clone(),
                nombre: id.clone(),
                progreso: 30.0,
                estado: if id == cual {
                    EstadoDescarga::Descargando
                } else {
                    EstadoDescarga::Pausada
                },
                tamano: Some(1_000_000_000),
                motor: EngineKind::Rqbit,
                velocidad: Some(velocidad),
                restante: None,
                ruta: None,
                subida: None,
                subido: None,
                pares: Some(8),
                comprobando: false,
            })
            .collect()
    }

    /// Da vueltas cada cinco segundos y devuelve las filas de la última.
    async fn vueltas(
        manager: &EngineManager,
        desde: Instant,
        segundos: std::ops::Range<u64>,
        filas: impl Fn(u64) -> Vec<Transferencia>,
    ) -> Vec<Transferencia> {
        let mut ultima = Vec::new();
        for s in segundos.step_by(5) {
            ultima = filas(s);
            manager
                .gestionar_cola_en(&mut ultima, desde + Duration::from_secs(s), UMBRAL_ATASCO)
                .await;
        }
        ultima
    }

    #[tokio::test]
    async fn uno_que_apenas_se_mueve_cede_su_sitio_y_vuelve_a_intentarlo() {
        let (base, manager, ids) = tres_en_fila("lento").await;
        let [a, b, c] = &ids;
        let t0 = Instant::now();
        // Con gente, pero a 1 KB/s.
        let filas = vueltas(&manager, t0, 0..120, |_| bajando(&ids, a, 1_000)).await;
        assert_eq!(
            filas[0].estado,
            EstadoDescarga::Descargando,
            "aún es pronto"
        );
        let filas = vueltas(&manager, t0, 120..121, |_| bajando(&ids, a, 1_000)).await;
        assert_eq!(filas[0].estado, EstadoDescarga::EnCola, "ha cedido");
        assert_eq!(filas[1].estado, EstadoDescarga::Descargando);
        assert_eq!(
            manager.turnos(),
            [c.clone(), a.clone()],
            "y espera otra vez"
        );
        assert!(manager.motivo_atasco(a).is_none(), "no es un fallo");

        // Los que van bien no ceden, aunque se paren un momento.
        let filas = vueltas(&manager, t0, 200..800, |s| {
            bajando(&ids, b, if s % 60 == 0 { 0 } else { 80_000 })
        })
        .await;
        assert_eq!(filas[1].estado, EstadoDescarga::Descargando);
        assert_eq!(manager.turnos(), [c.clone(), a.clone()]);

        // Entre lentos no se turnan sin fin: el que ya cedió no hace que ceda otro.
        manager.inner.cola.lock().expect("cola").orden = vec![a.clone()];
        let filas = vueltas(&manager, t0, 800..1400, |_| bajando(&ids, b, 1_000)).await;
        assert_eq!(filas[1].estado, EstadoDescarga::Descargando);
        assert_eq!(manager.turnos(), std::slice::from_ref(a));
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn va_despacio_porque_la_persona_lo_quiere_y_no_cede() {
        let (base, manager, ids) = tres_en_fila("lento-queriendo").await;
        let [a, ..] = &ids;
        let t0 = Instant::now();
        manager.limites(std::num::NonZeroU32::new(4_000), None);
        let filas = vueltas(&manager, t0, 0..300, |_| bajando(&ids, a, 3_000)).await;
        assert_eq!(filas[0].estado, EstadoDescarga::Descargando);
        manager.limites(None, None);
        // Ni mientras comprueba el disco, ni el que lleva otro programa.
        for cambia in [
            |f: &mut Transferencia| f.comprobando = true,
            |f: &mut Transferencia| f.motor = EngineKind::Amule,
        ] {
            let filas = vueltas(&manager, t0, 300..600, |_| {
                let mut filas = bajando(&ids, a, 0);
                filas.iter_mut().for_each(cambia);
                filas
            })
            .await;
            assert_eq!(filas[0].estado, EstadoDescarga::Descargando);
        }
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// El límite es de todos los motores: a los torrents les toca solo su parte.
    #[tokio::test]
    async fn va_despacio_porque_el_limite_se_reparte_y_no_cede() {
        let (base, manager, ids) = tres_en_fila("lento-reparto").await;
        let [a, b, c] = &ids;
        let filas = |_| {
            let mut filas = bajando(&ids, a, 3_000);
            filas[1].estado = EstadoDescarga::Descargando;
            for (motor, id) in [
                (EngineKind::Directa, "directa:1"),
                (EngineKind::Amule, "ed2k"),
            ] {
                filas.push(Transferencia {
                    infohash: id.into(),
                    motor,
                    velocidad: Some(30_000),
                    ..filas[0].clone()
                });
            }
            filas
        };
        manager.maximo_activas(Some(4));
        // Hay a quién ceder el sitio.
        manager.inner.cola.lock().expect("cola").orden = vec![c.clone()];
        let t0 = Instant::now();
        manager.limites(std::num::NonZeroU32::new(100_000), None);
        let quedan = vueltas(&manager, t0, 0..300, filas).await;
        for (fila, id) in quedan.iter().zip([a, b]) {
            assert_eq!(&fila.infohash, id);
            assert_eq!(fila.estado, EstadoDescarga::Descargando);
        }
        assert_eq!(manager.turnos(), std::slice::from_ref(c));
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn detecta_atasco_en_ultimo_trozo_y_en_metadatos() {
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        let t0 = Instant::now();
        let mut filas = vec![
            Transferencia {
                infohash: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                nombre: "Ultimo".into(),
                progreso: 99.7,
                estado: EstadoDescarga::Descargando,
                tamano: Some(1000),
                motor: EngineKind::Rqbit,
                velocidad: Some(0),
                restante: None,
                ruta: None,
                subida: None,
                subido: None,
                pares: Some(0),
                comprobando: false,
            },
            Transferencia {
                infohash: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
                nombre: "Meta".into(),
                progreso: 0.0,
                estado: EstadoDescarga::Descargando,
                tamano: None,
                motor: EngineKind::Rqbit,
                velocidad: Some(0),
                restante: None,
                ruta: None,
                subida: None,
                subido: None,
                pares: Some(0),
                comprobando: false,
            },
        ];
        manager
            .gestionar_cola_en(&mut filas, t0, UMBRAL_ATASCO)
            .await;
        assert!(
            manager
                .motivo_atasco("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
                .is_none()
        );
        manager
            .gestionar_cola_en(&mut filas, t0 + UMBRAL_ATASCO, UMBRAL_ATASCO)
            .await;
        assert_eq!(
            manager.motivo_atasco("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            Some(CausaFallo::AtascadoUltimoTrozo)
        );
        assert_eq!(
            manager.motivo_atasco("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
            Some(CausaFallo::AtascadoMetadatos)
        );
    }

    #[tokio::test]
    async fn lo_que_esperaba_turno_sigue_en_cola_al_volver_a_abrir() {
        let base =
            std::env::temp_dir().join(format!("undaload-mgr-reabrir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        std::fs::create_dir_all(&descargas).expect("descargas");
        let mut torrents = Vec::new();
        for i in 0u8..3 {
            let origen = base.join(format!("archivo-{i}.bin"));
            std::fs::write(&origen, vec![i + 1; 32_768]).expect("origen");
            let bytes =
                crate::importar::ejemplo::torrent_de(&origen, librqbit::TorrentFormat::V1).await;
            let ruta = base.join(format!("t-{i}.torrent"));
            std::fs::write(&ruta, bytes).expect("torrent");
            torrents.push(ruta);
        }
        let abrir = || {
            let store = Store::abrir(&base.join("undaload.db")).expect("store");
            let manager =
                EngineManager::nueva(store).con_rqbit_persistente(&descargas, &base.join("sesion"));
            manager.maximo_activas(Some(1));
            manager
        };
        let estado = |m: &EngineManager, id: &str| {
            m.store().obtener(id).expect("leer").expect("fila").estado
        };

        let antes = abrir();
        let mut ids = Vec::new();
        for torrent in &torrents {
            ids.push(antes.agregar_archivo(torrent).await.expect("alta"));
        }
        let [bajando, espera, parada] = &ids[..] else {
            panic!("tres");
        };
        antes.pausar(parada).await.expect("pausa a mano");
        antes.listar().await.expect("listar");
        antes.cerrar().await;
        drop(antes);

        let despues = abrir();
        let filas = despues.listar().await.expect("listar al abrir");
        let en_lista = |id: &str| {
            filas
                .iter()
                .find(|f| f.infohash == id)
                .expect("fila")
                .estado
        };
        assert_eq!(en_lista(espera), EstadoDescarga::EnCola);
        assert_eq!(estado(&despues, espera), EstadoDescarga::EnCola);
        assert_eq!(estado(&despues, parada), EstadoDescarga::Pausada);

        // Al quedar libre el hueco arranca la que esperaba, no la que se paró a mano.
        despues.pausar(bajando).await.expect("libera");
        assert_eq!(estado(&despues, espera), EstadoDescarga::Descargando);
        assert_eq!(estado(&despues, parada), EstadoDescarga::Pausada);
        despues.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}
