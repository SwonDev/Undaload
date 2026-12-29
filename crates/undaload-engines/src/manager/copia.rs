//! Lo de los torrents que viaja en una copia para otro Mac: su `.torrent`, cómo estaba puesto y por
//! dónde iba cada cosa. Los archivos bajados no. Lo que se lee de una copia es de fuera y no se
//! da por bueno: se comprueba antes de tocar nada.

use std::collections::HashSet;
use std::path::{Component, Path};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use super::EngineManager;
use crate::Result;
use crate::bencode;
use crate::engine::{EngineKind, EstadoDescarga};
use crate::rqbit::{LimitesTorrent, MAX_TAMANO_TORRENT, Renombres};
use crate::store::{AjustesTorrent, AltaEntera, Descarga, ReglaCompartir, Vista};

/// Un torrent guardado en una copia.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TorrentGuardado {
    /// El `.torrent`, en base64. De aquí sale su huella.
    pub torrent: String,
    /// Carpeta en la que estaban sus archivos en el otro Mac.
    pub carpeta: String,
    /// Si esa carpeta era solo suya: al traerlo se crea dentro de la que se elija.
    pub propia: bool,
    /// Nombre que se le puso a su carpeta.
    pub nombre: Option<String>,
    /// `general`, `siempre` o `propia`.
    pub regla: String,
    /// Tope de ratio de una regla propia.
    pub ratio: Option<f64>,
    /// Tope de segundos de una regla propia.
    pub tiempo: Option<u64>,
    /// Límite de bajada en bytes por segundo.
    pub bajada: Option<u32>,
    /// Límite de subida en bytes por segundo.
    pub subida: Option<u32>,
    /// Archivos elegidos; `None` es todos.
    pub elegidos: Option<Vec<usize>>,
    /// Nombres puestos dentro.
    pub renombres: Renombres,
    #[serde(default)]
    pub en_orden: bool,
}

/// Por dónde iba un archivo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VistaGuardada {
    pub infohash: String,
    pub indice: usize,
    pub segundo: f64,
    pub retraso: f64,
}

/// Lo recogido para una copia y lo que se ha quedado fuera.
#[derive(Clone, Debug, Default)]
pub struct Recogida {
    pub torrents: Vec<TorrentGuardado>,
    /// Privados, que llevan la clave del rastreador, si no se han pedido.
    pub privados: usize,
    /// Los que se ha dicho que se queden: lo de adultos, si no se ha pedido.
    pub apartados: usize,
    /// Lo que la persona comparte de sus propios archivos, que no tendría en el otro Mac.
    pub propios: usize,
    /// Los que no se han podido leer.
    pub ilegibles: usize,
}

/// Lo que pasará al traer un torrent guardado a una carpeta.
#[derive(Clone, Debug, PartialEq)]
pub struct Examinado {
    pub infohash: String,
    pub nombre: String,
    pub tamano: u64,
    /// Ya hay en la carpeta archivos con sus nombres y su tamaño: se comprueban.
    pub hay_archivos: bool,
    /// Hay algo distinto con sus nombres: irá a una carpeta nueva para no pisarlo.
    pub apartado: bool,
    bytes: Vec<u8>,
}

/// ¿Lleva en el `.torrent` algo que sirve para hacerse pasar por la persona?
pub(super) fn lleva_clave(bytes: &[u8]) -> bool {
    let secreto = |direccion: &String| undaload_sources::secreto::en_un_rastreador(direccion);
    bencode::es_privado(bytes)
        || bencode::rastreadores(bytes).is_ok_and(|lista| lista.iter().any(secreto))
}

/// Comprueba un torrent de una copia y mira qué hay ya en `carpeta`. No escribe nada.
///
/// # Errors
/// Si lo guardado no vale: no es un `.torrent`, es demasiado grande o sus datos no casan.
pub fn examinar_guardado(guardado: &TorrentGuardado, carpeta: &Path) -> Result<Examinado> {
    if guardado.torrent.len() as u64 > MAX_TAMANO_TORRENT / 3 * 4 + 4 {
        return Err("su .torrent es demasiado grande".into());
    }
    let bytes = STANDARD
        .decode(&guardado.torrent)
        .map_err(|_| "su .torrent está dañado")?;
    let meta = librqbit::torrent_from_bytes(&bytes).map_err(|_| "su .torrent no es válido")?;
    let info = meta
        .info
        .data
        .clone()
        .validate_with(librqbit::NameRules::default())
        .map_err(|_| "su .torrent no es válido")?;
    let nombre = info
        .name()
        .map_or_else(|| meta.info_hash.as_string(), |n| n.into_owned());
    let (mut hay_archivos, mut apartado, mut tamano) = (false, false, 0_u64);
    let mut archivos = 0;
    for (indice, archivo) in info.iter_file_details().enumerate() {
        if archivo.attrs().padding {
            continue;
        }
        archivos += 1;
        tamano = tamano.saturating_add(archivo.len);
        let relativa = guardado
            .renombres
            .get(&indice)
            .cloned()
            .unwrap_or_else(|| archivo.filename.to_pathbuf());
        if !dentro(&relativa) {
            return Err("trae nombres que se salen de su carpeta".into());
        }
        match carpeta.join(relativa).symlink_metadata() {
            Ok(m) if m.is_file() && m.len() == archivo.len => hay_archivos = true,
            Ok(_) => apartado = true,
            Err(_) => {}
        }
    }
    if archivos == 0 {
        return Err("su .torrent no trae archivos".into());
    }
    Ok(Examinado {
        infohash: meta.info_hash.as_string(),
        nombre,
        tamano,
        hay_archivos,
        apartado,
        bytes,
    })
}

/// Los de torrents (v1 y v2), eD2k, descargas directas y vídeos.
fn es_identificador(id: &str) -> bool {
    let huella = id
        .strip_prefix("directa:")
        .or_else(|| id.strip_prefix("video:"))
        .unwrap_or(id);
    (16..=64).contains(&huella.len()) && huella.bytes().all(|b| b.is_ascii_hexdigit())
}

fn dentro(ruta: &Path) -> bool {
    !ruta.as_os_str().is_empty() && ruta.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Lo que hay que guardar de un torrent, y su `.torrent` tal cual.
fn guardar_torrent(
    motor: &crate::rqbit::RqbitEngine,
    id: &str,
    suyo: AjustesTorrent,
) -> Result<(Vec<u8>, TorrentGuardado)> {
    let (bytes, carpeta, elegidos) = motor.para_copia(id, &suyo.publicos)?;
    let (regla, ratio, tiempo) = match suyo.regla {
        ReglaCompartir::General => ("general", None, None),
        ReglaCompartir::Siempre => ("siempre", None, None),
        ReglaCompartir::Propia { ratio, tiempo } => ("propia", ratio, tiempo),
    };
    let guardado = TorrentGuardado {
        torrent: STANDARD.encode(&bytes),
        carpeta: carpeta.to_string_lossy().into_owned(),
        propia: motor.carpeta_propia_de(id).is_some(),
        nombre: suyo.nombre,
        regla: regla.to_owned(),
        ratio,
        tiempo: tiempo.map(|t| t.as_secs()),
        bajada: suyo.limites.bajada.map(std::num::NonZeroU32::get),
        subida: suyo.limites.subida.map(std::num::NonZeroU32::get),
        elegidos,
        renombres: motor.renombres_de(id),
        en_orden: suyo.en_orden,
    };
    Ok((bytes, guardado))
}

impl EngineManager {
    /// Los torrents de la lista, para una copia. Con `con_privados`, también los que llevan la clave
    /// de la persona en su rastreador. Los de `fuera` se quedan.
    ///
    /// # Errors
    /// Si el motor de torrents no arranca o no se puede leer la lista.
    pub async fn torrents_para_copia(
        &self,
        con_privados: bool,
        fuera: &HashSet<String>,
    ) -> Result<Recogida> {
        let mut recogida = Recogida::default();
        let suyos: Vec<Descarga> = self
            .inner
            .store
            .listar()?
            .into_iter()
            .filter(|d| d.motor == EngineKind::Rqbit)
            .collect();
        if suyos.is_empty() {
            return Ok(recogida);
        }
        let motor = self.rqbit().await?;
        let ajustes = self.inner.store.todos_ajustes()?;
        for descarga in suyos {
            let id = &descarga.infohash;
            if self.inner.store.es_compartido_propio(id)? {
                recogida.propios += 1;
                continue;
            }
            if fuera.contains(id) {
                recogida.apartados += 1;
                continue;
            }
            let suyo = ajustes.get(id).cloned().unwrap_or_default();
            let Ok((bytes, guardado)) = guardar_torrent(&motor, id, suyo) else {
                recogida.ilegibles += 1;
                continue;
            };
            if !con_privados && lleva_clave(&bytes) {
                recogida.privados += 1;
                continue;
            }
            recogida.torrents.push(guardado);
        }
        Ok(recogida)
    }

    /// Un solo torrent, con lo que hace falta para volver a ponerlo donde estaba.
    ///
    /// # Errors
    /// Si no lo tiene el motor o no se puede leer.
    pub(super) async fn torrent_guardado(&self, id: &str) -> Result<TorrentGuardado> {
        let suyo = self.inner.store.ajustes_torrent(id)?;
        Ok(guardar_torrent(&self.rqbit().await?, id, suyo)?.1)
    }

    /// Por dónde iba cada cosa, para una copia.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub fn vistas_para_copia(&self) -> Result<Vec<VistaGuardada>> {
        Ok(self
            .inner
            .store
            .vistas_todas()?
            .into_iter()
            .map(|(infohash, indice, v)| VistaGuardada {
                infohash,
                indice,
                segundo: v.segundo,
                retraso: v.retraso,
            })
            .collect())
    }

    /// Apunta las posiciones de una copia que aquí no hay; devuelve cuántas.
    ///
    /// # Errors
    /// Si no se pueden guardar; entonces no se apunta ninguna.
    pub fn traer_vistas(&self, vistas: &[VistaGuardada]) -> Result<usize> {
        let validas: Vec<(String, usize, Vista)> = vistas
            .iter()
            .filter(|v| {
                es_identificador(&v.infohash)
                    && v.segundo.is_finite()
                    && v.segundo >= 0.0
                    && v.retraso.is_finite()
            })
            .map(|v| {
                let vista = Vista {
                    segundo: v.segundo,
                    retraso: v.retraso,
                };
                (v.infohash.clone(), v.indice, vista)
            })
            .collect();
        self.inner.store.poner_vistas_que_faltan(&validas)
    }

    /// ¿Está ya en la lista? Un torrent que tiene ficha y el motor no conoce se quedó a medias: traerlo
    /// otra vez lo completa.
    #[must_use]
    pub fn ya_en_la_lista(&self, infohash: &str) -> bool {
        match self.inner.store.obtener(infohash) {
            Ok(Some(d)) if d.motor == EngineKind::Rqbit => self
                .rqbit_actual()
                .is_none_or(|m| m.progreso_bytes(infohash).is_some()),
            hay => matches!(hay, Ok(Some(_))),
        }
    }

    /// Vuelve a poner un torrent de una copia en `carpeta`, en pausa y con lo que tenía. Si ya hay
    /// allí algo distinto con sus nombres, va a una carpeta nueva.
    ///
    /// # Errors
    /// Si lo guardado no vale, ya está en la lista o el motor no lo admite; no queda a medias.
    pub async fn traer_torrent(&self, guardado: &TorrentGuardado, carpeta: &Path) -> Result<()> {
        if !carpeta.is_absolute() || carpeta.components().any(|c| c == Component::ParentDir) {
            return Err("esa carpeta no vale".into());
        }
        let examinado = examinar_guardado(guardado, carpeta)?;
        let infohash = examinado.infohash.clone();
        self.estrenar_si_va_a(Some(carpeta));
        self.estrenar_red().await;
        let motor = self.rqbit().await?;
        if self.ya_en_la_lista(&infohash) || motor.progreso_bytes(&infohash).is_some() {
            return Err("ya está en la lista".into());
        }
        let carpeta = if examinado.apartado {
            crate::rqbit::subcarpeta_unica(carpeta, &examinado.nombre)?
        } else {
            carpeta.to_path_buf()
        };
        let nombre = guardado
            .nombre
            .as_deref()
            .and_then(crate::directa::nombre_elegido);
        let ficha = Descarga {
            infohash,
            nombre: nombre.clone().unwrap_or(examinado.nombre),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Pausada,
            progreso: 0.0,
            tamano: Some(examinado.tamano),
            ruta: Some(carpeta.to_string_lossy().into_owned()),
        };
        let ajustes = AjustesTorrent {
            regla: match guardado.regla.as_str() {
                "siempre" => ReglaCompartir::Siempre,
                "propia" => ReglaCompartir::Propia {
                    ratio: guardado.ratio.filter(|r| r.is_finite() && *r >= 0.0),
                    tiempo: guardado.tiempo.map(Duration::from_secs),
                },
                _ => ReglaCompartir::General,
            },
            limites: LimitesTorrent {
                bajada: guardado.bajada.and_then(std::num::NonZeroU32::new),
                subida: guardado.subida.and_then(std::num::NonZeroU32::new),
            },
            nombre,
            renombres: guardado.renombres.clone(),
            en_orden: guardado.en_orden,
            ..AjustesTorrent::default()
        };
        let alta = self
            .dar_de_alta_sobre_datos(
                &motor,
                examinado.bytes,
                &carpeta,
                AltaEntera {
                    ficha: &ficha,
                    ajustes: &ajustes,
                    elegidos: guardado.elegidos.as_deref(),
                    en_disco: None,
                },
            )
            .await;
        if alta.is_err() && examinado.apartado {
            // La que se acaba de crear para él. Si tiene algo dentro, no se va.
            let _ = std::fs::remove_dir(&carpeta);
        }
        alta
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use librqbit::TorrentFormat;

    use super::*;
    use crate::importar::ejemplo::{datos, torrent, torrent_de};
    use crate::manager::pruebas::opciones_local_aislada;
    use crate::rqbit::{AMedias, OpcionesRed, RqbitEngine};
    use crate::store::Store;

    fn carpeta(nombre: &str) -> PathBuf {
        let c =
            std::env::temp_dir().join(format!("undaload-copia-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).expect("carpeta");
        c.canonicalize().expect("ruta")
    }

    async fn gestor(raiz: &Path) -> (EngineManager, RqbitEngine) {
        let (bajadas, sesion) = (raiz.join("bajadas"), raiz.join("sesion"));
        let motor = RqbitEngine::nueva_con_opciones(&bajadas, opciones_local_aislada())
            .await
            .expect("motor");
        let gestor = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&bajadas, &sesion);
        *gestor.inner.rqbit_cache.write().await = Some(motor.clone());
        (gestor, motor)
    }

    #[tokio::test]
    async fn un_torrent_viaja_con_sus_nombres_reglas_y_por_donde_iba() {
        for formato in [TorrentFormat::V1, TorrentFormat::V2, TorrentFormat::Hybrid] {
            let raiz = carpeta(&format!("ida-{formato:?}"));
            let obra = raiz.join("Obra");
            std::fs::create_dir_all(&obra).expect("obra");
            std::fs::write(obra.join("uno.bin"), datos(40_000, 1)).expect("uno");
            std::fs::write(obra.join("dos.bin"), datos(30_000, 2)).expect("dos");
            let bytes = torrent_de(&obra, formato).await;
            let (antes, _) = gestor(&raiz.join("antes")).await;
            let mut mirado = crate::manager::TorrentMirado::leer(bytes).expect("se lee");
            mirado
                .renombrar(Path::new("uno.bin"), "Primero")
                .expect("renombrar");
            let id = antes
                .agregar_mirado(mirado, None, Some("Mi obra"))
                .await
                .expect("alta");
            antes
                .store()
                .guardar_regla(&id, ReglaCompartir::Siempre)
                .expect("regla");
            antes
                .traer_vistas(&[VistaGuardada {
                    infohash: id.clone(),
                    indice: 0,
                    segundo: 12.5,
                    retraso: 0.0,
                }])
                .expect("vista");

            let recogida = antes
                .torrents_para_copia(false, &HashSet::new())
                .await
                .expect("recoger");
            assert_eq!(recogida.torrents.len(), 1);
            let vistas = antes.vistas_para_copia().expect("vistas");
            // Sin los archivos: en la copia solo va lo que pesa el `.torrent`.
            assert!(recogida.torrents[0].torrent.len() < 4_000);

            let (despues, motor) = gestor(&raiz.join("despues")).await;
            let destino = raiz.join("despues/bajadas/Mi obra");
            despues
                .traer_torrent(&recogida.torrents[0], &destino)
                .await
                .expect("traer");
            assert_eq!(despues.traer_vistas(&vistas).expect("vistas"), 1);
            assert_eq!(despues.traer_vistas(&vistas).expect("vistas"), 0, "no pisa");
            let ficha = despues.store().obtener(&id).expect("leer").expect("ficha");
            assert_eq!(
                (ficha.estado, ficha.nombre.as_str()),
                (EstadoDescarga::Pausada, "Mi obra")
            );
            let ajustes = despues.store().ajustes_torrent(&id).expect("ajustes");
            assert_eq!(ajustes.regla, ReglaCompartir::Siempre);
            let mut nombres: Vec<_> = motor
                .archivos_de(&id)
                .expect("archivos")
                .into_iter()
                .map(|(_, r)| r)
                .collect();
            nombres.sort();
            assert_eq!(nombres, [Path::new("Primero.bin"), Path::new("dos.bin")]);
            assert!(
                despues
                    .traer_torrent(&recogida.torrents[0], &destino)
                    .await
                    .is_err(),
                "ya está"
            );
            motor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn si_no_se_puede_guardar_no_queda_a_medias_y_se_puede_repetir() {
        // Falla cada una de las escrituras.
        for que in [
            "INSERT ON ajustes_torrent",
            "INSERT ON selecciones",
            "INSERT ON downloads",
        ] {
            let raiz = carpeta(&format!("a-medias-{}", que.len()));
            let bytes = torrent(
                "obra",
                &[("a.bin", datos(20_000, 3)), ("b.bin", datos(9_000, 4))],
                false,
            );
            let guardado = TorrentGuardado {
                torrent: STANDARD.encode(&bytes),
                nombre: Some("Mi obra".into()),
                regla: "siempre".into(),
                elegidos: Some(vec![0]),
                renombres: Renombres::from([(0, PathBuf::from("uno.bin"))]),
                en_orden: false,
                ..TorrentGuardado::default()
            };
            let destino = raiz.join("bajadas");
            std::fs::create_dir_all(&destino).expect("destino");
            // Uno de los suyos ya está: se conserva pase lo que pase.
            std::fs::write(destino.join("uno.bin"), datos(20_000, 3)).expect("suyo");
            let (gestor, motor) = gestor(&raiz).await;
            gestor.store().sin_dejar(que);
            gestor
                .traer_torrent(&guardado, &destino)
                .await
                .expect_err(que);
            let id = examinar_guardado(&guardado, &destino)
                .expect("vale")
                .infohash;
            assert!(motor.progreso_bytes(&id).is_none(), "{que}: en el motor");
            assert!(gestor.store().obtener(&id).expect("leer").is_none());
            assert_eq!(
                gestor.store().ajustes_torrent(&id).expect("ajustes"),
                crate::store::AjustesTorrent::default(),
                "{que}"
            );
            assert_eq!(
                std::fs::read(destino.join("uno.bin")).expect("sigue"),
                datos(20_000, 3)
            );
            gestor.store().dejar();
            gestor
                .traer_torrent(&guardado, &destino)
                .await
                .expect("a la segunda");
            let ficha = gestor.store().obtener(&id).expect("leer").expect("ficha");
            assert_eq!(ficha.nombre, "Mi obra");
            let ajustes = gestor.store().ajustes_torrent(&id).expect("ajustes");
            assert_eq!(ajustes.regla, ReglaCompartir::Siempre);
            assert_eq!(ajustes.renombres, guardado.renombres);
            assert_eq!(
                gestor.store().seleccion(&id).expect("selección"),
                Some(vec![0])
            );
            assert_eq!(motor.ruta(&id), Some(destino.clone()), "sin otra carpeta");
            motor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }

    #[tokio::test]
    async fn si_el_motor_no_lo_admite_no_queda_ficha_ni_carpeta() {
        let raiz = carpeta("sin-motor");
        let bytes = torrent("libro", &[("libro", datos(20_000, 3))], true);
        let guardado = TorrentGuardado {
            torrent: STANDARD.encode(&bytes),
            nombre: Some("El libro".into()),
            // Uno que no tiene: el motor lo rechaza.
            elegidos: Some(vec![7]),
            ..TorrentGuardado::default()
        };
        let destino = raiz.join("bajadas");
        std::fs::create_dir_all(&destino).expect("destino");
        std::fs::write(destino.join("libro"), "el mío, otro").expect("ajeno");
        let (gestor, motor) = gestor(&raiz).await;
        gestor
            .traer_torrent(&guardado, &destino)
            .await
            .expect_err("no lo admite");
        assert!(gestor.store().listar().expect("lista").is_empty());
        assert!(!destino.join("libro (2)").exists());
        let id = examinar_guardado(&guardado, &destino)
            .expect("vale")
            .infohash;
        assert!(motor.nombre_puesto(&id).is_none());

        // Si ni eso se puede deshacer, se ve y se repite.
        gestor.store().sin_dejar("DELETE ON downloads");
        gestor
            .traer_torrent(&guardado, &destino)
            .await
            .expect_err("no lo admite");
        gestor.store().dejar();
        assert!(
            gestor.store().obtener(&id).expect("leer").is_some(),
            "se ve"
        );
        assert!(!gestor.ya_en_la_lista(&id), "y se puede repetir");
        let bueno = TorrentGuardado {
            elegidos: None,
            ..guardado
        };
        gestor
            .traer_torrent(&bueno, &destino)
            .await
            .expect("ahora sí");
        assert!(gestor.ya_en_la_lista(&id));
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[tokio::test]
    async fn lo_que_hay_en_la_carpeta_no_se_pisa() {
        let raiz = carpeta("pisar");
        let bytes = torrent("libro", &[("libro", datos(20_000, 3))], true);
        let guardado = TorrentGuardado {
            torrent: STANDARD.encode(&bytes),
            ..TorrentGuardado::default()
        };
        let destino = raiz.join("bajadas");
        std::fs::create_dir_all(&destino).expect("destino");
        std::fs::write(destino.join("libro"), "el mío, otro").expect("ajeno");
        assert!(
            examinar_guardado(&guardado, &destino)
                .expect("mirar")
                .apartado
        );
        let (gestor, motor) = gestor(&raiz).await;
        gestor
            .traer_torrent(&guardado, &destino)
            .await
            .expect("traer");
        assert_eq!(
            std::fs::read_to_string(destino.join("libro")).expect("sigue"),
            "el mío, otro"
        );
        assert!(destino.join("libro (2)").is_dir(), "lo suyo va aparte");
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    #[test]
    fn lo_que_no_vale_se_rechaza_sin_escribir_nada() {
        let destino = carpeta("hostil");
        let con = |torrent: String, renombres: Renombres| TorrentGuardado {
            torrent,
            renombres,
            ..TorrentGuardado::default()
        };
        let bueno = STANDARD.encode(torrent("a", &[("a", datos(10, 1))], true));
        assert!(examinar_guardado(&con("%%%".into(), Renombres::new()), &destino).is_err());
        assert!(
            examinar_guardado(&con(STANDARD.encode("hola"), Renombres::new()), &destino).is_err()
        );
        let enorme = "A".repeat(30 << 20);
        assert!(examinar_guardado(&con(enorme, Renombres::new()), &destino).is_err());
        for mal in ["../fuera", "/etc/passwd", ""] {
            let renombres = Renombres::from([(0, PathBuf::from(mal))]);
            assert!(
                examinar_guardado(&con(bueno.clone(), renombres), &destino).is_err(),
                "{mal:?}"
            );
        }
        assert_eq!(std::fs::read_dir(&destino).expect("leer").count(), 0);
        std::fs::remove_dir_all(destino).expect("borrar");
    }

    #[test]
    fn lo_que_lleva_la_clave_de_la_persona_se_reconoce() {
        let con = |url: &str| {
            let t = torrent("a", &[("a", datos(10, 1))], true);
            bencode::con_rastreadores(&t, &[url.to_owned()]).expect("rastreador")
        };
        assert!(!lleva_clave(&con("udp://tracker.ejemplo.org:80/announce")));
        assert!(lleva_clave(&con(
            "https://t.ejemplo.org/0123456789abcdef0123/announce"
        )));
        assert!(lleva_clave(&con(
            "https://t.ejemplo.org/announce?passkey=x"
        )));
    }

    #[tokio::test]
    async fn los_privados_no_viajan_si_no_se_piden() {
        let raiz = carpeta("privado");
        let mut privado = torrent("suyo", &[("suyo", datos(10, 4))], true);
        privado.truncate(privado.len() - 2);
        privado.extend(b"7:privatei1eee");
        let privado = bencode::con_rastreadores(
            &privado,
            &["http://t.ejemplo.org/0123456789abcdef0123/announce".to_owned()],
        )
        .expect("rastreador");
        let (gestor, motor) = gestor(&raiz).await;
        gestor
            .agregar_mirado(
                crate::manager::TorrentMirado::leer(privado).expect("se lee"),
                None,
                None,
            )
            .await
            .expect("alta");
        let nadie = HashSet::new();
        let sin = gestor
            .torrents_para_copia(false, &nadie)
            .await
            .expect("sin");
        assert_eq!((sin.torrents.len(), sin.privados), (0, 1));
        let con = gestor.torrents_para_copia(true, &nadie).await.expect("con");
        let suyo = gestor.store().listar().expect("lista")[0].infohash.clone();
        let sin_el = gestor.torrents_para_copia(true, &[suyo].into()).await;
        let sin_el = sin_el.expect("sin él");
        assert_eq!((sin_el.torrents.len(), sin_el.apartados), (0, 1));
        let bytes = STANDARD.decode(&con.torrents[0].torrent).expect("base64");
        assert!(String::from_utf8_lossy(&bytes).contains("0123456789abcdef0123"));
        assert!(es_identificador("directa:0123456789abcdef"));
        assert!(es_identificador(&"a".repeat(32)) && !es_identificador("directa:../x"));
        motor.session().stop().await;
        std::fs::remove_dir_all(raiz).expect("borrar");
    }

    /// La ficha guardada y el motor sin enterarse: lo que queda si la app se cierra entre una cosa y otra.
    #[tokio::test]
    async fn si_se_cierra_antes_de_llegar_al_motor_se_completa_al_abrir() {
        for un_archivo in [false, true] {
            let raiz = carpeta(&format!("cierre-{un_archivo}"));
            let destino = raiz.join("bajadas");
            std::fs::create_dir_all(&destino).expect("destino");
            let bytes = if un_archivo {
                std::fs::write(destino.join("libro.bin"), datos(20_000, 3)).expect("suyo");
                torrent("libro.bin", &[("libro.bin", datos(20_000, 3))], true)
            } else {
                let obra = destino.join("Mi obra");
                std::fs::create_dir_all(&obra).expect("obra");
                std::fs::write(obra.join("uno.bin"), datos(20_000, 3)).expect("suyo");
                std::fs::write(obra.join("b.bin"), datos(9_000, 4)).expect("vecino");
                torrent(
                    "obra",
                    &[("a.bin", datos(20_000, 3)), ("b.bin", datos(9_000, 4))],
                    false,
                )
            };
            let carpeta_suya = if un_archivo {
                destino.clone()
            } else {
                destino.join("Mi obra")
            };
            let id = {
                let store = Store::abrir(&raiz.join("undaload.db")).expect("store");
                let ficha = Descarga {
                    infohash: librqbit::torrent_from_bytes(&bytes)
                        .expect("torrent")
                        .info_hash
                        .as_string(),
                    nombre: "Mi obra".into(),
                    motor: EngineKind::Rqbit,
                    estado: EstadoDescarga::Pausada,
                    progreso: 0.0,
                    tamano: Some(20_000),
                    ruta: Some(carpeta_suya.display().to_string()),
                };
                let ajustes = AjustesTorrent {
                    regla: ReglaCompartir::Siempre,
                    nombre: (!un_archivo).then(|| "Mi obra".into()),
                    renombres: if un_archivo {
                        Renombres::new()
                    } else {
                        Renombres::from([(0, PathBuf::from("uno.bin"))])
                    },
                    ..AjustesTorrent::default()
                };
                store
                    .alta_por_acabar(
                        &AltaEntera {
                            ficha: &ficha,
                            ajustes: &ajustes,
                            elegidos: (!un_archivo).then_some(&[0][..]),
                            en_disco: None,
                        },
                        &serde_json::to_string(&AMedias::alta(&bytes)).expect("apunte"),
                    )
                    .expect("ficha");
                ficha.infohash
            };
            let gestor =
                EngineManager::nueva(Store::abrir(&raiz.join("undaload.db")).expect("store"))
                    .con_rqbit_persistente(&destino, &raiz.join("sesion"))
                    .con_opciones_red(OpcionesRed {
                        puerto: 0,
                        upnp: false,
                        interfaz: None,
                        ..OpcionesRed::default()
                    });
            let motor = gestor.rqbit().await.expect("abre");
            assert!(
                motor.progreso_bytes(&id).is_some(),
                "un archivo {un_archivo}: no está en el motor"
            );
            let entero =
                tokio::time::timeout(Duration::from_secs(30), motor.esperar_comprobacion(&id));
            assert!(
                entero.await.expect("a tiempo").expect("comprobar"),
                "lo que ya tenía vale"
            );
            let esperada = if un_archivo {
                destino.join("libro.bin")
            } else {
                carpeta_suya.clone()
            };
            let ficha = gestor.store().obtener(&id).expect("leer").expect("ficha");
            assert_eq!(ficha.ruta.as_deref(), esperada.to_str());
            assert_eq!(motor.ruta(&id), Some(esperada));
            assert_eq!(ficha.estado, EstadoDescarga::Pausada);
            let ajustes = gestor.store().ajustes_torrent(&id).expect("ajustes");
            assert_eq!(ajustes.regla, ReglaCompartir::Siempre);
            assert!(gestor.store().cambios_a_medias().expect("leer").is_empty());
            assert_eq!(
                std::fs::read_dir(&destino).expect("leer").count(),
                1,
                "nada de más"
            );
            motor.session().stop().await;
            std::fs::remove_dir_all(raiz).expect("borrar");
        }
    }
}
