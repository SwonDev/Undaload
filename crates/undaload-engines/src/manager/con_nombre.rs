//! Altas con un nombre elegido por la persona: antes hay que saber qué trae el torrent.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use super::EngineManager;
use crate::Result;
use crate::directa::nombre_elegido;
use crate::engine::EngineKind;
use crate::rqbit::{Contenido, Renombres, leer_torrent_seguro, renombrar_nodo};
use crate::store::{AjustesTorrent, AltaEntera, Descarga};

/// Lo que trae un torrent que aún no se ha añadido, sea v1, v2 o híbrido.
#[derive(Clone, Debug, PartialEq)]
pub struct TorrentMirado {
    /// Identificador que tendrá su descarga.
    pub infohash: String,
    /// Nombre con el que se comparte.
    pub nombre: String,
    /// Cuántos archivos trae, sin los de relleno.
    pub archivos: usize,
    /// Lo que ocupan.
    pub tamano: u64,
    /// ¿Se le puede cambiar el nombre a su carpeta? Con un solo archivo no tiene una.
    pub renombrable: bool,
    /// Lo que hay dentro: cada archivo con su número y con el nombre que va a tener.
    pub contenido: Vec<(usize, PathBuf)>,
    /// Lo que ocupa cada uno, en el mismo orden.
    pub tamanos: Vec<u64>,
    /// Los que se quieren, por su número; nada es todos.
    elegidos: Option<Vec<usize>>,
    /// Los que la persona ha cambiado.
    renombres: Renombres,
    bytes: Vec<u8>,
    pares: Vec<SocketAddr>,
}

impl TorrentMirado {
    /// Los rastreadores que trae.
    pub(super) fn rastreadores(&self) -> Vec<String> {
        crate::bencode::rastreadores(&self.bytes).unwrap_or_default()
    }

    /// Lee un `.torrent`.
    ///
    /// # Errors
    /// Si no lo es.
    pub fn leer(bytes: Vec<u8>) -> Result<Self> {
        const TOPE: usize = 16 * 1024 * 1024;
        if bytes.len() > TOPE {
            return Err("el archivo .torrent pasa de 16 MB, lo máximo que se admite".into());
        }
        let meta = librqbit::torrent_from_bytes(&bytes).map_err(|e| {
            format!(
                "el archivo .torrent no es válido: {}",
                crate::fallos::causa(&e)
            )
        })?;
        let contenido = Contenido::leer(&meta.info.data, librqbit::NameRules::default())?;
        crate::veto::admitir_torrent(&contenido)?;
        let infohash = meta.info_hash.as_string();
        Ok(Self {
            nombre: contenido
                .nombre
                .clone()
                .unwrap_or_else(|| format!("Torrent {}", &infohash[..8])),
            archivos: contenido.archivos.len(),
            tamano: contenido.tamano,
            renombrable: contenido.renombrable(),
            contenido: contenido.numerados(),
            tamanos: contenido.tamanos,
            elegidos: None,
            renombres: Renombres::new(),
            infohash,
            bytes,
            pares: Vec::new(),
        })
    }
}

impl TorrentMirado {
    /// Deja solo unos archivos, por su número. Los que no están en él no cuentan; con todos, o con ninguno, se
    /// baja entero.
    pub fn elegir(&mut self, indices: &[usize]) {
        let suyos: Vec<usize> = self
            .contenido
            .iter()
            .map(|(i, _)| *i)
            .filter(|i| indices.contains(i))
            .collect();
        self.elegidos = (!suyos.is_empty() && suyos.len() < self.contenido.len()).then_some(suyos);
    }

    /// Los que se quieren; nada es todos.
    #[must_use]
    pub fn elegidos(&self) -> Option<&[usize]> {
        self.elegidos.as_deref()
    }

    /// ¿Se quiere ese?
    #[must_use]
    pub fn elegido(&self, indice: usize) -> bool {
        self.elegidos.as_ref().is_none_or(|e| e.contains(&indice))
    }

    /// Lo que ocupan los que se quieren.
    #[must_use]
    pub fn tamano_elegido(&self) -> u64 {
        self.contenido
            .iter()
            .zip(&self.tamanos)
            .filter(|((i, _), _)| self.elegido(*i))
            .fold(0, |suma: u64, (_, t)| suma.saturating_add(*t))
    }

    /// Llama `nuevo` a un archivo o carpeta de dentro, antes de bajar nada.
    ///
    /// # Errors
    /// Si el nombre no vale o ya lo tiene otro.
    pub fn renombrar(&mut self, nodo: &Path, nuevo: &str) -> Result<()> {
        let cambio = renombrar_nodo(&self.contenido, nodo, nuevo)?;
        for (indice, ruta) in cambio.archivos {
            if let Some(archivo) = self.contenido.iter_mut().find(|(i, _)| *i == indice) {
                archivo.1.clone_from(&ruta);
            }
            self.renombres.insert(indice, ruta);
        }
        Ok(())
    }
}

impl EngineManager {
    /// Pide lo que trae un magnet a quienes lo comparten, sin añadirlo.
    ///
    /// # Errors
    /// Si nadie contesta a tiempo.
    pub async fn mirar_magnet(&self, enlace: &str) -> Result<TorrentMirado> {
        let (bytes, pares) = self.lo_que_trae(enlace).await?;
        Ok(TorrentMirado {
            pares,
            ..TorrentMirado::leer(bytes)?
        })
    }

    /// Lee un `.torrent` del disco, sin añadirlo.
    ///
    /// # Errors
    /// Si no se puede leer o no lo es.
    pub async fn mirar_archivo_torrent(&self, ruta: &Path) -> Result<TorrentMirado> {
        TorrentMirado::leer(leer_torrent_seguro(ruta).await?)
    }

    /// Añade un torrent ya mirado. Con `nombre`, su carpeta se llama así.
    ///
    /// # Errors
    /// Si no admite otro nombre o no se puede escribir.
    pub async fn agregar_mirado(
        &self,
        mirado: TorrentMirado,
        destino: Option<&Path>,
        nombre: Option<&str>,
    ) -> Result<String> {
        let elegido = nombre
            .map(|n| nombre_elegido(n).ok_or("ese nombre no vale para una carpeta"))
            .transpose()?;
        let TorrentMirado {
            infohash,
            bytes,
            tamano,
            renombres,
            elegidos,
            ..
        } = mirado;
        let es_nuestro = self.inner.store.obtener(&infohash)?.is_some();
        if es_nuestro && (elegido.is_some() || !renombres.is_empty()) {
            return Err("ese torrent ya está en la lista".into());
        }
        let encolar = self.debe_encolar();
        self.estrenar_si_va_a(destino);
        self.estrenar_red().await;
        let motor = self.rqbit().await?;
        let estaba = motor.progreso_bytes(&infohash).is_some();
        let suyos = crate::bencode::rastreadores(&bytes).unwrap_or_default();
        self.recolocar(&infohash).await?;
        let pares = Some(mirado.pares);
        if !es_nuestro {
            motor.recordar_renombres(&infohash, renombres.clone());
        }
        let alta = if let Some(elegido) = &elegido {
            motor
                .agregar_renombrado(bytes, destino, elegido, pares, encolar, elegidos.clone())
                .await
        } else {
            motor
                .agregar_bytes_eligiendo(
                    bytes,
                    destino,
                    es_nuestro,
                    pares,
                    encolar,
                    elegidos.clone(),
                )
                .await
        };
        if let Err(e) = alta {
            motor.recordar_renombres(&infohash, Renombres::new());
            return Err(e);
        }
        let puesto = motor.nombre_puesto(&infohash);
        let ficha = Descarga {
            infohash: infohash.clone(),
            nombre: puesto.clone().unwrap_or(mirado.nombre),
            motor: EngineKind::Rqbit,
            estado: self.estado_al_entrar(encolar),
            progreso: 0.0,
            tamano: Some(tamano),
            ruta: motor
                .ruta(&infohash)
                .map(|r| r.to_string_lossy().into_owned()),
        };
        let guardado = if es_nuestro {
            self.inner.store.alta(&ficha)
        } else {
            self.inner.store.alta_entera(&AltaEntera {
                ficha: &ficha,
                ajustes: &AjustesTorrent {
                    nombre: puesto,
                    renombres,
                    ..AjustesTorrent::default()
                },
                elegidos: elegidos.as_deref(),
                en_disco: None,
            })
        };
        if let Err(error) = guardado {
            if !es_nuestro && !estaba {
                self.sacar_del_motor(&motor, &infohash).await;
            }
            return Err(error);
        }
        self.anotar_alta(&motor, &infohash);
        if estaba {
            self.sumar_los_suyos(&motor, &infohash, &suyos).await;
        }
        if encolar {
            self.hacer_esperar(&infohash);
        }
        Ok(infohash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::importar::ejemplo::torrent_de;
    use crate::manager::pruebas::opciones_local_aislada;
    use crate::rqbit::RqbitEngine;
    use crate::store::Store;
    use librqbit::TorrentFormat;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    const FORMATOS: [TorrentFormat; 3] =
        [TorrentFormat::V1, TorrentFormat::V2, TorrentFormat::Hybrid];

    fn base_limpia(que: &str, formato: TorrentFormat) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "undaload-nombre-{que}-{formato:?}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        base.canonicalize().expect("ruta")
    }

    /// Una temporada de dos capítulos, que no son múltiplo de pieza: los híbridos llevan relleno.
    fn temporada(base: &Path) -> PathBuf {
        let origen = base.join("Serie.S01.1080p");
        std::fs::create_dir_all(&origen).expect("origen");
        for n in 1..=2 {
            std::fs::write(origen.join(format!("e{n}.mkv")), vec![n; 40_000]).expect("capítulo");
        }
        origen
    }

    /// Dónde está, cómo se enseña y cómo se llama para los demás.
    async fn mira(gestor: &EngineManager, hash: &str) -> (PathBuf, String, String) {
        let motor = gestor.rqbit().await.expect("motor");
        let (salida, _) = motor.rutas_archivos(hash).expect("está");
        let id = crate::rqbit::hash_o_id(hash).expect("id");
        let compartido = motor.session().get(id).and_then(|t| t.name());
        let compartido = compartido.expect("nombre");
        (salida, motor.listar()[0].nombre.clone(), compartido)
    }

    fn esperado(carpeta: &Path) -> (PathBuf, String, String) {
        let nombre = carpeta.file_name().expect("nombre").to_string_lossy();
        (
            carpeta.to_path_buf(),
            nombre.into_owned(),
            "Serie.S01.1080p".to_owned(),
        )
    }

    #[test]
    fn los_metadatos_de_un_torrent_no_pasan_de_16_mib() {
        let bytes = vec![0; 16 * 1024 * 1024 + 1];
        let error = TorrentMirado::leer(bytes).expect_err("se limita antes de decodificar");
        // En MB, como todos los tamaños que lee la persona.
        assert!(error.to_string().contains("16 MB"));
    }

    /// Lo que no se elige antes de añadir no se baja ni una vez reabierto, con otro nombre o con el suyo.
    #[tokio::test]
    async fn se_eligen_los_archivos_antes_de_anadirlo() {
        for (formato, nombre) in FORMATOS
            .into_iter()
            .flat_map(|f| [(f, None), (f, Some("Mi serie"))])
        {
            let base = base_limpia(if nombre.is_some() { "eligeN" } else { "elige" }, formato);
            let (bajadas, sesion) = (base.join("bajadas"), base.join("sesion"));
            for carpeta in [&bajadas, &sesion] {
                std::fs::create_dir_all(carpeta).expect("carpeta");
            }
            let bytes = torrent_de(&temporada(&base), formato).await;
            let mut mirado = TorrentMirado::leer(bytes).expect("se lee");
            let segundo = mirado.contenido[1].0;
            mirado.elegir(&[segundo, 999]);
            assert_eq!(mirado.elegidos(), Some(&[segundo][..]));
            assert_eq!((mirado.tamano, mirado.tamano_elegido()), (80_000, 40_000));
            let datos = base.join("undaload.db");
            let arrancar = || {
                EngineManager::nueva(Store::abrir(&datos).expect("store"))
                    .con_rqbit_persistente(&bajadas, &sesion)
            };
            let elegidos = |d: crate::detalle::Detalle| -> Vec<bool> {
                d.archivos.iter().map(|a| a.elegido).collect()
            };
            let gestor = arrancar();
            let hash = gestor
                .en_pausa(true)
                .agregar_mirado(mirado, None, nombre)
                .await
                .expect("se añade");
            let d = gestor.detalle(&hash).await.expect("detalle");
            assert_eq!(elegidos(d), [false, true], "{formato:?} {nombre:?}");
            let estado = gestor.store().obtener(&hash).expect("leer").expect("está");
            assert_eq!(estado.estado, crate::engine::EstadoDescarga::Pausada);
            gestor.guardar_y_parar().await;
            drop(gestor);
            let gestor = arrancar();
            let d = gestor.detalle(&hash).await.expect("detalle");
            assert_eq!(elegidos(d), [false, true], "al reabrir");
            gestor.guardar_y_parar().await;
            let _ = std::fs::remove_dir_all(base);
        }
    }

    /// Con otro nombre cambia la carpeta y nada más, y se conserva al reiniciar, al recuperar la
    /// sesión y al moverlo, en los tres formatos.
    #[tokio::test]
    async fn un_torrent_puede_llamarse_de_otra_forma_en_el_disco() {
        for formato in FORMATOS {
            let base = base_limpia("otro", formato);
            let (bajadas, sesion) = (base.join("bajadas"), base.join("sesion"));
            for carpeta in [&bajadas.join("AC-DC"), &sesion] {
                std::fs::create_dir_all(carpeta).expect("carpeta");
            }
            let origen = temporada(&base);
            let bytes = torrent_de(&origen, formato).await;
            let mirado = TorrentMirado::leer(bytes).expect("se lee");
            assert_eq!(
                (mirado.nombre.as_str(), mirado.archivos, mirado.tamano),
                ("Serie.S01.1080p", 2, 80_000),
                "{formato:?}"
            );
            let hash = mirado.infohash.clone();
            let datos = base.join("undaload.db");
            let arrancar = || {
                EngineManager::nueva(Store::abrir(&datos).expect("store"))
                    .con_rqbit_persistente(&bajadas, &sesion)
            };
            let gestor = arrancar();
            let id = gestor
                .agregar_mirado(mirado.clone(), None, Some("AC/DC"))
                .await
                .expect("se añade");
            assert_eq!(id, hash);
            // Ya había una carpeta así, que no se toca.
            let suya = bajadas.join("AC-DC (2)");
            assert_eq!(mira(&gestor, &hash).await, esperado(&suya));
            assert!(
                gestor
                    .agregar_mirado(mirado, None, Some("Otro"))
                    .await
                    .is_err()
            );
            gestor.rqbit().await.expect("motor").session().stop().await;
            drop(gestor);

            let gestor = arrancar();
            assert_eq!(mira(&gestor, &hash).await, esperado(&suya), "al reiniciar");
            // Sin nada bajado todavía: el nombre es la única pista.
            for resto in std::fs::read_dir(&suya).expect("leer").flatten() {
                std::fs::remove_file(resto.path()).expect("borrar");
            }
            gestor
                .reconstruir_sesion_rqbit(&sesion)
                .await
                .expect("reconstruir");
            assert_eq!(mira(&gestor, &hash).await, esperado(&suya), "al recuperar");

            let otra = base.join("Otro disco");
            std::fs::create_dir_all(&otra).expect("carpeta");
            let limite = Instant::now() + Duration::from_secs(10);
            while let Err(error) = gestor.mover_datos(&hash, &otra).await {
                assert!(Instant::now() < limite, "{error}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let movida = otra.join("AC-DC (2)");
            assert_eq!(mira(&gestor, &hash).await, esperado(&movida), "al moverlo");
            gestor.quitar(&hash).await.expect("quitar");
            let ajustes = gestor.store().ajustes_torrent(&hash).expect("leer");
            assert_eq!(ajustes.nombre, None);
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    /// En el Finder se ve «Sintel (2010)»; en Descargas y para los demás sigue siendo el torrent que es.
    #[tokio::test]
    async fn la_carpeta_de_uno_nuevo_se_llama_como_la_obra_y_se_reconoce_siempre() {
        const TORRENT: &str = "www.UIndex.org - Sintel.2010.1080p.WEB.H264-CLASSiCALHD";
        for formato in FORMATOS {
            let base = base_limpia("obra", formato);
            let (bajadas, sesion) = (base.join("bajadas"), base.join("sesion"));
            for carpeta in [&bajadas, &sesion] {
                std::fs::create_dir_all(carpeta).expect("carpeta");
            }
            let origen = base.join(TORRENT);
            std::fs::rename(temporada(&base), &origen).expect("nombre");
            let bytes = torrent_de(&origen, formato).await;
            let datos = base.join("undaload.db");
            let arrancar = || {
                EngineManager::nueva(Store::abrir(&datos).expect("store"))
                    .con_rqbit_persistente(&bajadas, &sesion)
            };
            let gestor = arrancar();
            let mirado = TorrentMirado::leer(bytes.clone()).expect("se lee");
            let hash = gestor
                .agregar_mirado(mirado.clone(), None, None)
                .await
                .expect("se añade");
            let como = |carpeta: &Path| {
                (
                    carpeta.to_path_buf(),
                    TORRENT.to_owned(),
                    TORRENT.to_owned(),
                )
            };
            let suya = bajadas.join("Sintel (2010)");
            assert_eq!(mira(&gestor, &hash).await, como(&suya), "{formato:?}");
            let exclusiva = gestor
                .rqbit()
                .await
                .expect("motor")
                .carpeta_exclusiva(&hash);
            assert_eq!(exclusiva.as_ref(), Some(&suya), "al tirarla se va entera");
            // Nadie le ha puesto nombre: la fila conserva la calidad que dice el suyo.
            let ajustes = gestor.store().ajustes_torrent(&hash).expect("leer");
            assert_eq!(ajustes.nombre, None);
            gestor.rqbit().await.expect("motor").session().stop().await;
            drop(gestor);

            let gestor = arrancar();
            assert_eq!(mira(&gestor, &hash).await, como(&suya), "al reiniciar");
            for resto in std::fs::read_dir(&suya).expect("leer").flatten() {
                std::fs::remove_file(resto.path()).expect("borrar");
            }
            gestor
                .reconstruir_sesion_rqbit(&sesion)
                .await
                .expect("reconstruir");
            assert_eq!(mira(&gestor, &hash).await, como(&suya), "al recuperar");
            assert!(!bajadas.join(TORRENT).exists());

            // Se pierde la ficha y solo queda el `.torrent`: los datos se encuentran donde están.
            std::fs::copy(origen.join("e1.mkv"), suya.join("e1.mkv")).expect("datos");
            let motor = gestor.rqbit().await.expect("motor");
            motor.quitar(&hash).await.expect("fuera");
            motor
                .agregar_bytes_eligiendo(bytes.clone(), None, true, None, true, None)
                .await
                .expect("vuelve");
            assert_eq!(mira(&gestor, &hash).await, como(&suya), "sin ficha");
            // Con unos subtítulos al lado sigue siendo suya; con algo de la persona, no.
            std::fs::write(suya.join("e1.es.srt"), "1").expect("subtítulos");
            assert!(motor.carpeta_exclusiva(&hash).is_some());
            let ajeno = suya.join("Mi montaje.mov");
            std::fs::write(&ajeno, "mío").expect("ajeno");
            assert_eq!(motor.carpeta_exclusiva(&hash), None);
            std::fs::remove_file(&ajeno).expect("quitar");
            std::fs::remove_file(suya.join("e1.es.srt")).expect("quitar");

            let otra = base.join("Otro disco");
            std::fs::create_dir_all(&otra).expect("carpeta");
            let limite = Instant::now() + Duration::from_secs(10);
            while let Err(error) = gestor.mover_datos(&hash, &otra).await {
                assert!(Instant::now() < limite, "{error}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let movida = otra.join("Sintel (2010)");
            assert_eq!(mira(&gestor, &hash).await, como(&movida), "al moverlo");
            // Otra versión de la misma película no pisa la primera.
            gestor.quitar(&hash).await.expect("quitar");
            std::fs::create_dir_all(bajadas.join("Sintel (2010)")).expect("ya hay una");
            gestor
                .agregar_mirado(mirado, None, None)
                .await
                .expect("otra vez");
            let segunda = bajadas.join("Sintel (2010) (2)");
            assert_eq!(mira(&gestor, &hash).await, como(&segunda));
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[tokio::test]
    async fn lo_renombrado_antes_de_bajar_llega_ya_con_su_nombre() {
        for formato in FORMATOS {
            let base = base_limpia("antes", formato);
            let origen = temporada(&base);
            let bytes = torrent_de(&origen, formato).await;
            let emisor = RqbitEngine::nueva_con_opciones(&base, opciones_local_aislada())
                .await
                .expect("emisor");
            let hash = emisor
                .agregar_bytes_en(bytes.clone(), Some(&origen), true, None)
                .await
                .expect("comparte");
            assert!(emisor.esperar_comprobacion(&hash).await.expect("entero"));
            let puerto = emisor.puerto_escucha().expect("puerto");

            let bajadas = base.join("bajadas");
            let gestor = super::super::pruebas::gestor(&bajadas);
            let motor = RqbitEngine::nueva_con_opciones(&bajadas, opciones_local_aislada())
                .await
                .expect("motor");
            *gestor.inner.rqbit_cache.write().await = Some(motor.clone());
            let mut mirado = TorrentMirado::leer(bytes).expect("se lee");
            mirado.pares = vec![SocketAddr::from(([127, 0, 0, 1], puerto))];
            mirado
                .renombrar(Path::new("e2.mkv"), "Segundo")
                .expect("renombrar");
            assert!(mirado.renombrar(Path::new("e1.mkv"), "segundo").is_err());
            gestor
                .agregar_mirado(mirado, None, Some("Mi serie"))
                .await
                .expect("se añade");
            let limite = Instant::now() + Duration::from_secs(30);
            while motor
                .progreso_bytes(&hash)
                .is_none_or(|(h, t)| h < t || t == 0)
            {
                assert!(Instant::now() < limite, "no llega");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let suya = bajadas.join("Mi serie");
            assert_eq!(
                std::fs::read(suya.join("Segundo.mkv")).expect("leer"),
                vec![2; 40_000]
            );
            assert!(suya.join("e1.mkv").is_file() && !suya.join("e2.mkv").exists());
            let ajustes = gestor.store().ajustes_torrent(&hash).expect("leer");
            assert_eq!(ajustes.renombres.len(), 1);
            motor.session().stop().await;
            emisor.session().stop().await;
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[tokio::test]
    async fn a_lo_que_compartes_tuyo_no_se_le_cambia_nada() {
        let base = base_limpia("mio", TorrentFormat::V1);
        let origen = temporada(&base);
        let gestor = super::super::pruebas::gestor(&base.join("bajadas"));
        let hash = gestor
            .compartir(&origen, crate::compartir::OpcionesCompartir::default())
            .await
            .expect("compartir")
            .infohash;
        let error = gestor
            .renombrar_en_torrent(&hash, &[("e1.mkv".into(), "otro".to_owned())], None)
            .await
            .expect_err("es suyo");
        assert!(error.to_string().contains("tuyo"), "{error}");
        assert!(origen.join("e1.mkv").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn al_tirarlo_se_va_su_carpeta_con_el_nombre_que_tenga() {
        for formato in FORMATOS {
            let base = base_limpia("tirar", formato);
            let bajadas = base.join("bajadas");
            let bytes = torrent_de(&temporada(&base), formato).await;
            let gestor = super::super::pruebas::gestor(&bajadas);
            let hash = gestor
                .agregar_mirado(
                    TorrentMirado::leer(bytes).expect("se lee"),
                    None,
                    Some("Mía"),
                )
                .await
                .expect("se añade");
            assert!(bajadas.join("Mía").is_dir());
            let _basura = crate::salud::basura::Basura::de(&base);
            gestor.quitar_con_archivos(&hash).await.expect("tirar");
            assert!(!bajadas.join("Mía").exists(), "{formato:?}");
            assert!(bajadas.is_dir());
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[tokio::test]
    async fn a_un_archivo_suelto_no_se_le_cambia_el_nombre() {
        for formato in FORMATOS {
            let base = base_limpia("suelto", formato);
            let bytes = torrent_de(&temporada(&base).join("e1.mkv"), formato).await;
            let mirado = TorrentMirado::leer(bytes).expect("se lee");
            assert!(!mirado.renombrable && mirado.archivos == 1);
            let gestor = super::super::pruebas::gestor(&base.join("bajadas"));
            let error = gestor
                .agregar_mirado(mirado, None, Some("Otro"))
                .await
                .expect_err("no se puede");
            assert!(error.to_string().contains("un solo archivo"), "{error}");
            assert!(!base.join("bajadas/Otro").exists());
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[tokio::test]
    #[ignore = "en vivo: pide «Sintel», de Blender, a quienes lo comparten"]
    async fn en_vivo_un_magnet_se_mira_y_baja_con_otro_nombre() {
        const SINTEL: &str = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel\
             &tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337&tr=udp%3A%2F%2Fexplodie.org%3A6969\
             &tr=wss%3A%2F%2Ftracker.btorrent.xyz&ws=https%3A%2F%2Fwebtorrent.io%2Ftorrents%2F";
        let base = std::env::temp_dir().join(format!("undaload-magnet-{}", std::process::id()));
        let bajadas = base.join("bajadas");
        std::fs::create_dir_all(&bajadas).expect("carpeta");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&bajadas, &base.join("sesion"));
        let antes = Instant::now();
        let mirado = manager.mirar_magnet(SINTEL).await.expect("se mira");
        println!("{} archivos en {:?}", mirado.archivos, antes.elapsed());
        assert_eq!(mirado.nombre, "Sintel");
        assert!(mirado.renombrable);
        assert!(manager.store().listar().expect("lista").is_empty());
        let id = manager
            .agregar_mirado(mirado, None, Some("Corto de Blender"))
            .await
            .expect("se añade");
        let motor = manager.rqbit().await.expect("motor");
        while motor
            .progreso_bytes(&id)
            .is_none_or(|(hechos, _)| hechos < 1 << 20)
        {
            assert!(antes.elapsed() < Duration::from_secs(100), "no baja");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        assert!(bajadas.join("Corto de Blender/Sintel.mp4").is_file());
        assert!(!bajadas.join("Sintel").exists());
        motor.session().stop().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}
