//! Lo que ya estuvo entero no se vuelve a escribir solo. El motor de torrents, al abrir la app, al comprobar
//! y al reparar, deja en el disco lo que dice el torrent: recorta lo que ha crecido, crea lo que falta y
//! baja encima lo que ha cambiado. Con algo terminado, eso es deshacer lo que ha hecho la persona.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use librqbit::dht::Id20;
use librqbit::{FileGuard, OneFile, OwnFiles};

use super::EngineManager;
use super::por_torrent::EnLaBase;
use crate::Result;
use crate::detalle::Archivo;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::rqbit::RqbitEngine;
use crate::store::Store;

/// Qué le ha pasado a algo que estaba en el disco.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Tocado {
    /// Mide más de lo que dice el torrent: el motor nunca escribe más allá del final.
    Crecido(PathBuf),
    /// Mide menos, y estaba entero.
    Encogido(PathBuf),
    /// Estaba entero y no está.
    Falta(PathBuf),
}

/// Lo que se ve sin leerlo. Con su disco sin conectar no se sabe nada.
fn tocado(elegidos: &[(PathBuf, u64)], estuvo_entera: bool) -> Option<Tocado> {
    let (primero, _) = elegidos.first()?;
    if crate::salud::volumen_ausente(primero).is_some() {
        return None;
    }
    let mut hallado = None;
    for (ruta, mide) in elegidos {
        match ruta.metadata() {
            Ok(m) if m.len() > *mide => return Some(Tocado::Crecido(ruta.clone())),
            Ok(m) if estuvo_entera && m.len() < *mide => {
                hallado.get_or_insert_with(|| Tocado::Encogido(ruta.clone()));
            }
            Err(e) if estuvo_entera && e.kind() == std::io::ErrorKind::NotFound => {
                hallado.get_or_insert_with(|| Tocado::Falta(ruta.clone()));
            }
            _ => {}
        }
    }
    hallado
}

/// De uno que estaba a medias no queda ni un archivo: se ha movido su carpeta. El motor los crearía vacíos y empezaría
/// de cero.
fn se_ha_quedado_sin_nada(store: &Store, infohash: &str, elegidos: &[(PathBuf, u64)]) -> bool {
    let llevaba = |d: &crate::store::Descarga| d.progreso > 0.0;
    no_queda_nada(elegidos) && matches!(store.obtener(infohash), Ok(Some(d)) if llevaba(&d))
}

fn no_queda_nada(elegidos: &[(PathBuf, u64)]) -> bool {
    let falta = |(ruta, _): &(PathBuf, u64)| matches!(ruta.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    let hay_disco = elegidos
        .first()
        .is_some_and(|(r, _)| crate::salud::volumen_ausente(r).is_none());
    hay_disco && elegidos.iter().all(falta)
}

fn lo_tocado(store: &Store, infohash: &str, elegidos: &[(PathBuf, u64)]) -> Option<Tocado> {
    let estuvo = store.estuvo_entera(infohash).unwrap_or(true);
    tocado(elegidos, estuvo).or_else(|| {
        let (primero, _) = elegidos.first()?;
        se_ha_quedado_sin_nada(store, infohash, elegidos).then(|| Tocado::Falta(primero.clone()))
    })
}

/// Lo que el motor pregunta antes de tocar unos archivos. Si no se puede saber, se quedan como están.
struct Guarda(Store);

impl FileGuard for Guarda {
    fn only_read(&self, info_hash: &Id20, chosen: &[(PathBuf, u64)]) -> bool {
        self.0
            .es_compartido_propio(&info_hash.as_string())
            .unwrap_or(true)
            || lo_tocado(&self.0, &info_hash.as_string(), chosen).is_some()
    }

    fn was_complete(&self, info_hash: &Id20) -> bool {
        self.0.estuvo_entera(&info_hash.as_string()).unwrap_or(true)
    }

    fn at_hand(&self, folder: &Path) -> std::result::Result<(), String> {
        // Como lo dice `crear_carpeta_segura`: con esas palabras se reconoce.
        match crate::salud::volumen_ausente(folder) {
            Some(disco) => Err(format!("volumen externo desconectado: {disco}")),
            None => Ok(()),
        }
    }

    fn were_one_file(&self, info_hash: &Id20, folder: &Path, files: &[OneFile]) -> bool {
        let id = info_hash.as_string();
        // Sin ficha es uno nuevo: si ahí hay algo con ese nombre, es de la persona.
        let Ok(Some(ficha)) = self.0.obtener(&id) else {
            return false;
        };
        if self.0.es_compartido_propio(&id).unwrap_or(true) {
            return false;
        }
        // Constaba entero sin estarlo: se lee otra vez, se baja lo que falte y se analiza al acabar. También si separarlos
        // se quedó a medias por un corte o falla ahora: lo que hay deja de darse por bueno.
        let estado = match ficha.estado {
            EstadoDescarga::Completada => EstadoDescarga::Descargando,
            otro => otro,
        };
        let hecho = self
            .0
            .olvidar_analisis(&id)
            .and_then(|()| self.0.apuntar_enteras(&[], &[&id]))
            .and_then(|()| self.0.actualizar(&id, estado, 0.0))
            .and_then(|()| separar(folder, files));
        if let Err(e) = hecho {
            undaload_sistema::diario::anotar("torrents", e);
        }
        true
    }
}

/// Separa los que la versión de antes escribía en un mismo archivo. Lo que hay va entero a los dos, y luego cada uno se
/// queda con su medida: ningún trozo se pierde, y al leerlos se sabe cuáles valen para cada uno.
fn separar(carpeta: &Path, juntos: &[OneFile]) -> Result<()> {
    let mut hecho = false;
    let hay = |ruta: &Path| ruta.symlink_metadata().is_ok();
    for par in juntos {
        let (primero, otro) = (carpeta.join(&par.first.0), carpeta.join(&par.other.0));
        let es_archivo = primero.symlink_metadata().is_ok_and(|m| m.is_file());
        if !es_archivo || hay(&otro) {
            continue;
        }
        // En el mismo disco es un clon: no ocupa más.
        if let Err(e) = std::fs::copy(&primero, &otro) {
            let _ = std::fs::remove_file(&otro);
            return Err(e.into());
        }
        recortar(&otro, par.other.1)?;
        hecho = true;
    }
    if !hecho {
        return Ok(());
    }
    for par in juntos {
        let primero = carpeta.join(&par.first.0);
        let suyos = juntos.iter().filter(|p| p.first.0 == par.first.0);
        let mayor = suyos.map(|p| p.other.1).max().unwrap_or_default();
        // Si mide otra cosa, ha crecido por su cuenta: eso no es del torrent.
        if primero.metadata().is_ok_and(|m| m.len() == mayor) {
            recortar(&primero, par.first.1)?;
        }
    }
    Ok(())
}

fn recortar(ruta: &Path, mide: u64) -> Result<()> {
    if ruta.metadata()?.len() > mide {
        std::fs::File::options()
            .write(true)
            .open(ruta)?
            .set_len(mide)?;
    }
    Ok(())
}

fn nombre(ruta: &Path) -> String {
    ruta.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn ha_crecido(ruta: &Path) -> String {
    format!(
        "«{}» ahora ocupa más y ya no es el del torrent. Está como lo dejaste. Para descargar otra vez el original, llévate antes el tuyo a otra carpeta",
        nombre(ruta)
    )
}

impl EngineManager {
    /// Para el motor: lo que comparte la persona y lo que ha cambiado desde que estuvo entero.
    pub(super) fn lo_que_no_se_toca(&self) -> OwnFiles {
        Arc::new(Guarda(self.inner.store.clone()))
    }

    fn tocado(&self, motor: &RqbitEngine, infohash: &str) -> Option<Tocado> {
        let elegidos = motor.elegidos_y_medidas(infohash);
        lo_tocado(&self.inner.store, infohash, &elegidos)
    }

    /// ¿Es un torrent que se paró, en vez de bajar encima, porque lo del disco ya no es lo suyo?
    pub(super) fn parada_por_tocarla(&self, infohash: &str) -> bool {
        self.rqbit_actual().is_some_and(|m| m.no_coincide(infohash))
            && matches!(self.inner.store.es_compartido_propio(infohash), Ok(false))
    }

    /// Lo que se cuenta de uno así, y cómo se sale.
    pub(super) fn motivo_de_tocarla(&self, infohash: &str) -> Option<String> {
        if !self.parada_por_tocarla(infohash) {
            return None;
        }
        let motor = self.rqbit_actual()?;
        Some(match self.tocado(&motor, infohash) {
            Some(Tocado::Crecido(ruta)) => ha_crecido(&ruta),
            Some(Tocado::Falta(ruta))
                if !self.inner.store.estuvo_entera(infohash).unwrap_or(true) =>
            {
                format!(
                    "«{}» ya no está en su sitio, y sin lo que llevaba no sigue. Devuélvelo, señala dónde \
                     está o pulsa Reintentar para empezar de cero",
                    nombre(&ruta)
                )
            }
            Some(Tocado::Falta(ruta)) => format!(
                "«{}» ya no está en su sitio, y así no se comparte. Devuélvelo o pulsa Reintentar para \
                 descargarlo otra vez",
                nombre(&ruta)
            ),
            Some(Tocado::Encogido(_)) | None => {
                "Ha cambiado desde que se descargó y ya no se comparte. Está como lo dejaste. Reintentar lo \
                 sustituye por el original"
                    .to_owned()
            }
        })
    }

    /// La persona quiere otra vez lo del torrent, aunque sea encima de lo que hay.
    ///
    /// # Errors
    /// Si algo mide más de lo suyo, tiene malware o el motor no lo admite. Entonces no se toca nada.
    pub(super) async fn pedir_el_original(&self, infohash: &str) -> Result<()> {
        if self.tiene_malware(infohash)? {
            return Err("el análisis encontró malware en esta descarga: no se continúa".into());
        }
        let motor = self.propio(infohash).await?;
        if let Some(Tocado::Crecido(ruta)) = self.tocado(&motor, infohash) {
            return Err(ha_crecido(&ruta).into());
        }
        let store = &self.inner.store;
        store.olvidar_analisis(infohash)?;
        store.apuntar_enteras(&[], &[infohash])?;
        // Se empieza de cero: que no parezca que se ha perdido lo que llevaba.
        store.actualizar(infohash, EstadoDescarga::Descargando, 0.0)?;
        let hecho = {
            let _cambio = self.inner.cambio.lock().await;
            let apuntes = EnLaBase(store, infohash);
            motor.empezar_otra_vez(infohash, &apuntes).await
        };
        if let Err(e) = hecho {
            store.apuntar_enteras(&[infohash], &[])?;
            return Err(e);
        }
        // Lo que se baje ahora se marca otra vez como de Internet.
        self.inner.cuarentenados.lock().await.remove(infohash);
        Ok(())
    }

    /// En la revisión: si es de estos, no se repara. Dice si lo es. Cuando vuelve a haber lo que había, se
    /// lee otra vez y sigue.
    pub(super) async fn respetar_lo_tocado(
        &self,
        motor: &RqbitEngine,
        infohash: &str,
        arreglar: bool,
    ) -> bool {
        let tocado = self.tocado(motor, infohash);
        let parada = motor.no_coincide(infohash);
        if !parada && tocado.is_none() {
            return false;
        }
        // Se ha parado al ir a leerlo: que se abra sin tocarlo. O ya se paró, y puede haber vuelto.
        let otra_vez = if parada {
            tocado.is_none() && (self.ha_vuelto_a_cambiar(infohash) || motor.solo_lee(infohash))
        } else {
            true
        };
        if arreglar && otra_vez {
            let _cambio = self.inner.cambio.lock().await;
            let apuntes = EnLaBase(&self.inner.store, infohash);
            if let Err(e) = motor.comprobar_datos(infohash, &apuntes).await {
                undaload_sistema::diario::anotar("torrents", e);
            }
        }
        true
    }

    /// Un torrent terminado del que no queda nada en su sitio sigue siendo uno terminado: así se ofrece
    /// bajarlo otra vez, como en los demás motores. El motor diría que está a medias.
    pub(super) fn ensenar_lo_borrado(&self, filas: &mut [Transferencia]) {
        let Some(motor) = self.rqbit_actual() else {
            return;
        };
        for fila in filas {
            let parado = matches!(fila.estado, EstadoDescarga::Error | EstadoDescarga::Pausada);
            if fila.motor != EngineKind::Rqbit || !parado || fila.comprobando || fila.terminada() {
                continue;
            }
            let id = &fila.infohash;
            let store = &self.inner.store;
            if store.es_compartido_propio(id).unwrap_or(true) {
                continue;
            }
            let elegidos = motor.elegidos_y_medidas(id);
            if !store.estuvo_entera(id).unwrap_or(false) {
                // Lo que llevaba sigue siendo lo que llevaba: por ahí se sabe, al volver a abrir, que se ha movido.
                if se_ha_quedado_sin_nada(store, id, &elegidos)
                    && let Ok(Some(d)) = store.obtener(id)
                {
                    fila.progreso = d.progreso;
                }
                continue;
            }
            if no_queda_nada(&elegidos) {
                fila.estado = EstadoDescarga::Completada;
                fila.progreso = 100.0;
            }
        }
    }

    /// Los que estaban a medias y se han quedado sin sus archivos. Los terminados los mira [`Self::lo_que_falta`].
    pub(super) fn a_medias_sin_nada(&self, filas: &[Transferencia]) -> Vec<String> {
        let parada = |f: &&Transferencia| {
            f.motor == EngineKind::Rqbit
                && f.estado == EstadoDescarga::Error
                && !f.terminada()
                && self.parada_por_tocarla(&f.infohash)
        };
        let Some(motor) = self.rqbit_actual() else {
            return Vec::new();
        };
        filas
            .iter()
            .filter(parada)
            .filter(|f| no_queda_nada(&motor.elegidos_y_medidas(&f.infohash)))
            .map(|f| f.infohash.clone())
            .collect()
    }

    /// Los torrents con un archivo delante de los demás: al motor solo se le ha pedido ese, y acabarlo no es
    /// acabar. Se lee antes de quitarles la preferencia.
    pub(super) fn a_trozos(&self) -> Result<HashSet<String>> {
        let todas = self.inner.store.todas_prioridades_archivo()?;
        Ok(todas.into_iter().map(|(id, _, _)| id).collect())
    }

    /// Recuerda qué torrents están enteros, también para cuando dejen de estarlo. Solo lo olvida quien pide
    /// bajar algo más: que uno aparezca bajando no dice que se haya pedido.
    pub(super) fn apuntar_lo_entero(
        &self,
        filas: &[Transferencia],
        a_trozos: &HashSet<String>,
    ) -> Result<()> {
        let enteras: Vec<&str> = filas
            .iter()
            .filter(|f| f.motor == EngineKind::Rqbit && !f.comprobando && f.terminada())
            .map(|f| f.infohash.as_str())
            .filter(|id| !a_trozos.contains(*id))
            .collect();
        self.inner.store.apuntar_enteras(&enteras, &[])
    }

    /// Se van a elegir más archivos: lo que falta de ellos se tiene que bajar.
    ///
    /// # Errors
    /// Si en el sitio de uno hay otro más grande, que no es el suyo.
    pub(super) fn va_a_bajar_mas(
        &self,
        motor: &RqbitEngine,
        infohash: &str,
        antes: &[Archivo],
        indices: &[usize],
    ) -> Result<()> {
        let mut mas = false;
        for a in antes
            .iter()
            .filter(|a| !a.elegido && indices.contains(&a.indice))
        {
            mas = true;
            if let Some(ruta) = motor.donde_esta(infohash, a.indice)
                && ruta.metadata().is_ok_and(|m| m.len() > a.tamano)
            {
                return Err(format!(
                    "ya hay otro «{}» en su carpeta, y no es el de este torrent. Llévatelo antes a otra",
                    nombre(&ruta)
                )
                .into());
            }
        }
        if mas {
            self.inner.store.apuntar_enteras(&[], &[infohash])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use librqbit::OneFile;

    use super::separar;
    use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
    use crate::manager::en_disco::EnDisco;
    use crate::manager::pruebas::opciones_local_aislada;
    use crate::manager::{EngineManager, Panorama};
    use crate::rqbit::RqbitEngine;
    use crate::store::{Descarga, Store};

    const LARGO: usize = 200_000;

    struct Banco {
        base: PathBuf,
        m: EngineManager,
        id: String,
        torrent: Vec<u8>,
    }

    impl Banco {
        /// Un torrent de dos archivos, entero, como si se hubiera traído de otro programa.
        async fn nuevo(nombre: &str) -> Self {
            let base = std::env::temp_dir()
                .join(format!("undaload-enteras-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            for c in ["bajadas/Obra", "otro/Obra"] {
                std::fs::create_dir_all(base.join(c)).expect("carpetas");
                std::fs::write(base.join(c).join("uno.bin"), vec![7; LARGO]).expect("uno");
                std::fs::write(base.join(c).join("dos.bin"), vec![8; LARGO]).expect("dos");
            }
            let obra = base.join("bajadas/Obra");
            let torrent =
                crate::importar::ejemplo::torrent_de(&obra, librqbit::TorrentFormat::V1).await;
            let m = Self::abrir(&base);
            let motor = m.rqbit().await.expect("motor");
            let id = motor
                .agregar_sobre_datos(torrent.clone(), &obra, None)
                .await
                .expect("alta");
            let ficha = Descarga {
                infohash: id.clone(),
                nombre: "Obra".into(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Pausada,
                progreso: 0.0,
                tamano: Some(2 * LARGO as u64),
                ruta: Some(obra.display().to_string()),
            };
            m.store().alta(&ficha).expect("ficha");
            let b = Self {
                base,
                m,
                id,
                torrent,
            };
            b.hasta("estar entera", |f, _| f.terminada()).await;
            b.m.retomar(&b.id).await.expect("compartir");
            b
        }

        fn abrir(base: &Path) -> EngineManager {
            EngineManager::nueva(Store::abrir(&base.join("datos.sqlite")).expect("store"))
                .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"))
        }

        async fn reabrir(&mut self) {
            self.m.cerrar().await;
            self.m = Self::abrir(&self.base);
            self.hasta("mirarlo", |f, _| !f.comprobando).await;
        }

        fn uno(&self) -> PathBuf {
            self.base.join("bajadas/Obra/uno.bin")
        }

        fn dos(&self) -> PathBuf {
            self.base.join("bajadas/Obra/dos.bin")
        }

        async fn hasta(&self, que: &str, vale: impl Fn(&Transferencia, &Panorama) -> bool) {
            let limite = Instant::now() + Duration::from_secs(20);
            loop {
                let p = self.m.panorama().await.expect("panorama");
                let fila = p.filas.iter().find(|f| f.infohash == self.id);
                if fila.is_some_and(|f| vale(f, &p)) {
                    return;
                }
                assert!(
                    Instant::now() < limite,
                    "{que}: {fila:?} {:?} {:?}",
                    p.en_disco,
                    self.m.motivo_fallo(&self.id)
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }

        /// Alguien que tiene lo de antes, entero, y lo ofrece; y dos segundos para que lo intente, con la
        /// reparación de cada minuto de por medio.
        async fn con_quien_lo_tiene(&self) -> RqbitEngine {
            let otro = self.quien_lo_tiene().await;
            for vuelta in 0..40 {
                self.m.panorama().await.expect("panorama");
                if vuelta % 15 == 5 {
                    self.m.reparar().await;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            otro
        }

        async fn quien_lo_tiene(&self) -> RqbitEngine {
            let suya = self.base.join("otro/Obra");
            let otro = RqbitEngine::nueva_con_opciones(&suya, opciones_local_aislada())
                .await
                .expect("otro");
            let aqui = self.m.puerto_escucha().expect("puerto");
            let gente = Some(vec![([127, 0, 0, 1], aqui).into()]);
            otro.agregar_bytes_en(self.torrent.clone(), Some(&suya), true, gente)
                .await
                .expect("alta");
            otro
        }

        async fn acabar(self) {
            self.m.cerrar().await;
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    /// Dos nombres que para el disco son uno se escribían en el mismo archivo, y la versión de antes lo daba por entero.
    /// Al abrirla con esta, cada uno tiene el suyo y se baja lo que se había perdido.
    #[tokio::test(flavor = "multi_thread")]
    async fn uno_bajado_con_dos_nombres_en_un_archivo_se_separa_y_se_acaba() {
        let base =
            std::env::temp_dir().join(format!("undaload-enteras-uno-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let datos = |cuanto: usize, semilla: u8| crate::importar::ejemplo::datos(cuanto, semilla);
        let trae = [
            ("Léeme.txt", datos(20_000, 1)),
            ("LÉEME.txt", datos(50_000, 2)),
        ];
        let torrent = crate::importar::ejemplo::torrent("Obra", &trae, false);
        let separados = ["Léeme.txt", "LÉEME (2).txt"];
        for c in ["bajadas/Obra", "otro/Obra"] {
            std::fs::create_dir_all(base.join(c)).expect("carpetas");
            for (nombre, (_, suyo)) in separados.iter().zip(&trae) {
                std::fs::write(base.join(c).join(nombre), suyo).expect("archivo");
            }
        }
        let obra = base.join("bajadas/Obra");
        let m = Banco::abrir(&base);
        let motor = m.rqbit().await.expect("motor");
        let alta = motor.agregar_sobre_datos(torrent.clone(), &obra, None);
        let id = alta.await.expect("alta");
        let ficha = Descarga {
            infohash: id.clone(),
            nombre: "Obra".into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Pausada,
            progreso: 0.0,
            tamano: Some(70_000),
            ruta: Some(obra.display().to_string()),
        };
        m.store().alta(&ficha).expect("ficha");
        drop(motor);
        let mut b = Banco {
            base,
            m,
            id,
            torrent,
        };
        b.hasta("estar entera", |f, _| f.terminada()).await;
        b.m.retomar(&b.id).await.expect("compartir");
        b.hasta("compartir", |f, _| f.estado == EstadoDescarga::Completada)
            .await;
        assert!(b.m.store().estuvo_entera(&b.id).expect("leer"));
        b.m.cerrar().await;

        // Como la dejaba la de antes: un solo archivo, con lo último que escribió cada uno, y sin nombres apuntados.
        let mut revuelto = trae[1].1.clone();
        revuelto[..16_384].copy_from_slice(&trae[0].1[..16_384]);
        std::fs::remove_file(obra.join(separados[1])).expect("uno solo");
        std::fs::write(obra.join(separados[0]), &revuelto).expect("revuelto");
        let lista = b.base.join("sesion/session.json");
        let antes = std::fs::read(&lista).expect("sesión");
        let mut antes: serde_json::Value = serde_json::from_slice(&antes).expect("json");
        let torrents = antes["torrents"].as_object_mut().expect("torrents");
        for t in torrents.values_mut() {
            assert!(!t["renames"].as_object().expect("nombres").is_empty());
            t["renames"] = serde_json::json!({});
        }
        std::fs::write(&lista, antes.to_string()).expect("sesión");

        b.m = Banco::abrir(&b.base);
        b.hasta("mirarlo", |f, _| !f.comprobando && f.progreso < 100.0)
            .await;
        assert!(
            b.m.motivo_fallo(&b.id).is_none(),
            "no es cosa de la persona"
        );
        let otro = b.quien_lo_tiene().await;
        b.hasta("acabarlo", |f, _| f.terminada()).await;
        for (nombre, (_, suyo)) in separados.iter().zip(&trae) {
            let queda = std::fs::read(obra.join(nombre)).expect("está");
            assert!(queda == *suyo, "{nombre}: {} bytes", queda.len());
        }
        otro.session().stop().await;

        // Y ya no se vuelve a tocar: si luego quita uno, es cosa suya.
        b.m.panorama().await.expect("apuntarlo");
        std::fs::remove_file(obra.join(separados[1])).expect("lo quita ella");
        b.reabrir().await;
        assert!(!obra.join(separados[1]).exists(), "no vuelve solo");
        b.acabar().await;
    }

    /// Separarlos no puede perder nada: ni lo que ha crecido por su cuenta ni con el disco lleno.
    #[test]
    fn separar_dos_archivos_que_eran_uno_no_pierde_nada() {
        let base = std::env::temp_dir().join(format!("undaload-separar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        let par = |a: u64, b: u64| OneFile {
            first: ("a.txt".into(), a),
            other: ("A (2).txt".into(), b),
        };
        let pon = |que: &str| {
            let _ = std::fs::remove_file(base.join("A (2).txt"));
            std::fs::write(base.join("a.txt"), que).expect("archivo");
        };
        let queda = |que: &str| std::fs::read_to_string(base.join(que)).expect("está");
        separar(&base, &[par(3, 5)]).expect("uno nuevo");
        assert!(!base.join("A (2).txt").exists(), "no se inventa nada");
        pon("12345");
        separar(&base, &[par(3, 5)]).expect("el segundo, mayor");
        assert_eq!(
            (queda("a.txt"), queda("A (2).txt")),
            ("123".into(), "12345".into())
        );
        std::fs::write(base.join("a.txt"), "abcde").expect("archivo");
        separar(&base, &[par(3, 5)]).expect("otra vez");
        assert_eq!(
            (queda("a.txt"), queda("A (2).txt")),
            ("abcde".into(), "12345".into()),
            "ya estaban separados: no se toca"
        );
        pon("12345");
        separar(&base, &[par(5, 3)]).expect("el primero, mayor");
        assert_eq!(
            (queda("a.txt"), queda("A (2).txt")),
            ("12345".into(), "123".into())
        );
        // Con algo añadido por la persona no se recorta el suyo.
        pon("12345 y lo mío");
        separar(&base, &[par(3, 5)]).expect("crecido");
        assert_eq!(queda("a.txt"), "12345 y lo mío");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// La persona ha añadido algo al final y ha cambiado algo del principio.
    fn crecido() -> Vec<u8> {
        let mut nuevo = vec![7; LARGO + 30_000];
        nuevo[1_000..1_020].fill(9);
        nuevo
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn lo_que_ha_crecido_no_se_recorta_al_comprobarlo_ni_al_abrir() {
        let mut b = Banco::nuevo("crece").await;
        std::fs::write(b.uno(), crecido()).expect("cambiar");
        assert!(!b.m.comprobar_datos(&b.id).await.expect("comprobar"));
        let otro = b.con_quien_lo_tiene().await;
        assert!(
            std::fs::read(b.uno()).expect("leer") == crecido(),
            "al comprobar"
        );
        drop(otro);
        for vez in 1..3 {
            b.reabrir().await;
            let _otro = b.con_quien_lo_tiene().await;
            let hay = std::fs::read(b.uno()).expect("leer");
            assert!(hay == crecido(), "al abrir, vez {vez}: {} bytes", hay.len());
        }
        b.acabar().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn lo_borrado_con_la_app_cerrada_no_se_baja_solo() {
        let mut b = Banco::nuevo("borrado").await;
        b.m.cerrar().await;
        std::fs::remove_dir_all(b.base.join("bajadas/Obra")).expect("borrar");
        for vez in 1..3 {
            b.reabrir().await;
            let _otro = b.con_quien_lo_tiene().await;
            assert!(!b.uno().exists() && !b.dos().exists(), "vez {vez}");
            b.hasta("echarlo en falta", |f, p| {
                f.terminada() && p.en_disco.get(&f.infohash) == Some(&EnDisco::Falta)
            })
            .await;
        }
        b.m.bajar_otra_vez(&b.id).await.expect("otra vez");
        let _otro = b.quien_lo_tiene().await;
        b.hasta("bajarlo", |f, p| f.terminada() && p.en_disco.is_empty())
            .await;
        assert!(std::fs::read(b.uno()).expect("leer") == vec![7; LARGO]);
        b.acabar().await;
    }

    /// Mide lo mismo y no es lo mismo: solo se nota leyéndolo.
    #[tokio::test(flavor = "multi_thread")]
    async fn lo_retocado_se_respeta_hasta_que_se_pide_el_original() {
        let mut b = Banco::nuevo("retocado").await;
        let mut retocado = vec![7; LARGO];
        retocado[..100_000].fill(5);
        b.m.cerrar().await;
        std::fs::write(b.uno(), &retocado).expect("retocar");
        b.reabrir().await;
        assert!(!b.m.comprobar_datos(&b.id).await.expect("comprobar"));
        let otro = b.con_quien_lo_tiene().await;
        assert!(std::fs::read(b.uno()).expect("leer") == retocado);
        drop(otro);
        b.hasta("decirlo", |f, _| f.estado == EstadoDescarga::Error)
            .await;
        let motivo = b.m.motivo_fallo(&b.id).expect("motivo");
        assert!(motivo.contains("Reintentar"), "{motivo}");
        b.m.retomar(&b.id).await.expect("pedir el original");
        let _otro = b.quien_lo_tiene().await;
        b.hasta("repararlo", |f, _| f.terminada()).await;
        assert!(std::fs::read(b.uno()).expect("leer") == vec![7; LARGO]);
        b.acabar().await;
    }

    /// Con un archivo delante, la vuelta que ve que ha acabado es la que le quita la preferencia: contarlo
    /// como entero dejaría lo demás sin bajar si la app se cierra ahí.
    #[tokio::test(flavor = "multi_thread")]
    async fn acabar_el_que_va_primero_no_es_acabar() {
        let base = std::env::temp_dir().join(format!("undaload-primero-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let obra = base.join("bajadas/Obra");
        std::fs::create_dir_all(&obra).expect("carpeta");
        for (n, byte) in [("uno.bin", 7), ("dos.bin", 8)] {
            std::fs::write(obra.join(n), vec![byte; LARGO]).expect("archivo");
        }
        let torrent =
            crate::importar::ejemplo::torrent_de(&obra, librqbit::TorrentFormat::V1).await;
        // Solo está el que va primero.
        std::fs::write(obra.join("dos.bin"), "").expect("vaciar");
        let m = Banco::abrir(&base);
        let motor = m.rqbit().await.expect("motor");
        let id = motor
            .agregar_sobre_datos(torrent, &obra, None)
            .await
            .expect("alta");
        let archivos = motor.detalle(&id).expect("detalle").archivos;
        let uno = archivos.iter().find(|a| a.ruta.ends_with("uno.bin"));
        let uno = uno.expect("uno").indice;
        motor.esperar_comprobacion(&id).await.expect("comprobar");
        m.store()
            .guardar_prioridad_archivo(&id, &[uno], None)
            .expect("primero");
        motor.elegir_archivos(&id, &[uno]).await.expect("solo ese");
        let ficha = Descarga {
            infohash: id.clone(),
            nombre: "Obra".into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Descargando,
            progreso: 50.0,
            tamano: Some(2 * LARGO as u64),
            ruta: Some(obra.display().to_string()),
        };
        m.store().alta(&ficha).expect("ficha");
        for _ in 0..4 {
            m.panorama().await.expect("panorama");
            assert!(!m.store().estuvo_entera(&id).expect("leer"));
        }
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Mide lo mismo y no se comprueba: con la app abierta, compartiéndose, y al abrirla otra vez, que solo
    /// mira una muestra.
    #[tokio::test(flavor = "multi_thread")]
    async fn retocarlo_mientras_se_comparte_no_lo_deshace() {
        let mut b = Banco::nuevo("retoque").await;
        let mut retocado = vec![7; LARGO];
        retocado[90_000..90_020].fill(9);
        std::fs::write(b.uno(), &retocado).expect("retocar");
        for vez in 0..3 {
            // Uno que lo pide todo, y otro que lo tiene como era.
            let suya = b.base.join(format!("pide-{vez}"));
            let pide = RqbitEngine::nueva_con_opciones(&suya, opciones_local_aislada())
                .await
                .expect("quien pide");
            let aqui = b.m.puerto_escucha().expect("puerto");
            let gente = Some(vec![([127, 0, 0, 1], aqui).into()]);
            pide.agregar_bytes_en(b.torrent.clone(), Some(&suya), false, gente)
                .await
                .expect("alta");
            let _otro = b.con_quien_lo_tiene().await;
            let hay = std::fs::read(b.uno()).expect("leer");
            assert!(hay == retocado, "vez {vez}");
            assert!(b.m.store().estuvo_entera(&b.id).expect("leer"), "vez {vez}");
            b.reabrir().await;
        }
        b.acabar().await;
    }

    /// «Continuar todas» no es decir que se sustituya lo que ha cambiado.
    #[tokio::test(flavor = "multi_thread")]
    async fn continuarlas_todas_no_trae_el_original() {
        for maximo in [None, Some(1)] {
            let b = Banco::nuevo(&format!("todas-{}", maximo.unwrap_or(0))).await;
            b.m.maximo_activas(maximo);
            let retocado = vec![5; LARGO];
            std::fs::write(b.uno(), &retocado).expect("retocar");
            assert!(!b.m.comprobar_datos(&b.id).await.expect("comprobar"));
            let pegas = b.m.retomar_varias(std::slice::from_ref(&b.id)).await;
            assert_eq!(pegas.expect("todas").len(), 1);
            let _otro = b.con_quien_lo_tiene().await;
            assert!(std::fs::read(b.uno()).expect("leer") == retocado);
            b.acabar().await;
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn si_vuelve_a_su_sitio_se_comparte_otra_vez() {
        let mut b = Banco::nuevo("vuelve").await;
        b.m.cerrar().await;
        let aparte = b.base.join("aparte.bin");
        std::fs::rename(b.uno(), &aparte).expect("apartar");
        b.reabrir().await;
        b.hasta("decirlo", |f, _| f.estado == EstadoDescarga::Error)
            .await;
        b.m.reparar().await;
        let motivo = b.m.motivo_fallo(&b.id).expect("motivo");
        assert!(motivo.contains("uno.bin"), "{motivo}");
        assert!(!b.uno().exists());
        std::fs::rename(&aparte, b.uno()).expect("devolver");
        b.m.reparar().await;
        b.hasta("compartirse", |f, _| f.estado == EstadoDescarga::Completada)
            .await;
        b.acabar().await;
    }
}
