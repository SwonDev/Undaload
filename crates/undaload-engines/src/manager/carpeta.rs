//! La carpeta de descargas: cambiarla sin tocar lo que hay y, si se pide, llevarse también lo de antes.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use super::EngineManager;
use super::llegada::CARPETA_ED2K;
use crate::Result;
use crate::abridor::Marcha;
use crate::directa::mover_sin_pisar;
use crate::engine::{EngineKind, EstadoDescarga};
use crate::restos::{DEJADO, por_copiar};
use crate::rqbit::Quedan;
use crate::salud;
use crate::store::Descarga;

/// La carpeta en la que se guarda lo que no pide otra. Se lee como un `Option<PathBuf>` cualquiera y se
/// cambia con la app en marcha.
pub(super) struct General(Mutex<&'static Option<PathBuf>>);

impl Default for General {
    fn default() -> Self {
        Self(Mutex::new(&None))
    }
}

impl From<Option<PathBuf>> for General {
    fn from(carpeta: Option<PathBuf>) -> Self {
        let general = Self::default();
        general.poner(carpeta);
        general
    }
}

impl Deref for General {
    type Target = Option<PathBuf>;

    fn deref(&self) -> &Option<PathBuf> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl General {
    fn poner(&self, carpeta: Option<PathBuf>) {
        // La ruta de antes la puede estar usando otro hilo. Son unos bytes cada vez que la persona cambia
        // de carpeta, que es casi nunca.
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Box::leak(Box::new(carpeta));
    }
}

const BAJANDO: &str = "aún se está descargando: acabará donde empezó";

/// Cómo ha ido llevarse lo de la carpeta de antes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Traslado {
    /// Cuántas descargas se han movido.
    pub movidas: usize,
    /// Las que siguen donde estaban, con su nombre y por qué.
    pub quedan: Vec<(String, String)>,
}

impl EngineManager {
    /// Guarda desde ahora en `nueva` lo que no pida otra carpeta. Lo que ya hay, lo que está bajando
    /// incluido, se queda donde está y sigue igual; ver [`Self::mudar`].
    ///
    /// Queda apuntada en la base hasta que quien guarde los ajustes llame a
    /// [`Store::carpeta_asentada`](crate::store::Store::carpeta_asentada): así un cierre entre las dos cosas
    /// no deja a unos con la de antes y a otros con la nueva.
    ///
    /// # Errors
    /// Si no se puede crear, no deja escribir o no se puede apuntar. Entonces no cambia nada.
    pub async fn cambiar_carpeta(&self, nueva: &Path) -> Result<()> {
        salud::crear_carpeta_segura(nueva)?;
        salud::carpeta_escribible(nueva).map_err(|c| c.mensaje_usuario(Some(nueva)))?;
        if self.inner.rqbit_carpeta.as_deref() == Some(nueva) {
            return Ok(());
        }
        // Lo de eD2k terminado se apunta con su ruta antes de que aMule cambie de carpeta: después se
        // buscaría en la nueva. Si no contesta, ya consta de la última vuelta.
        if self.inner.amule_propio.lock().await.is_some()
            && let Ok(mut filas) = self.listar_de(EngineKind::Amule).await
        {
            self.situar_ed2k(&mut filas, true)?;
        }
        let (antes, ahora) = (self.carpeta_de_ed2k(), nueva.join(CARPETA_ED2K));
        let bajando = self.lo_que_acabara_en(antes.as_deref())?;
        // Lo único que puede fallar, y es todo o nada. Desde aquí ya vale la nueva para todos.
        self.inner.store.cambiar_carpeta(nueva, &bajando, &ahora)?;
        {
            let mut cache = self.inner.rqbit_cache.write().await;
            self.inner.rqbit_carpeta.poner(Some(nueva.to_path_buf()));
            self.carpeta_elegida();
            if let Some(motor) = cache.take() {
                *cache = Some(motor.con_carpeta_base(nueva));
            }
        }
        // aMule solo lee la suya al arrancar. Mientras se pide la ID alta también se reinicia.
        if self.inner.amule_propio.lock().await.is_some() {
            let _turno = self.inner.ed2k_turno.lock().await;
            self.detener_amule().await;
            // La carpeta ya ha cambiado: que eD2k no vuelva es otra cosa, y quien llama lo mira aparte.
            let _ = self.activar_amule(|_| {}).await;
        }
        Ok(())
    }

    /// Lo de eD2k que aún baja y acabará en `carpeta`. aMule lo deja en la que tenga cuando termine: al
    /// cambiarla, irá a la nueva.
    fn lo_que_acabara_en(&self, carpeta: Option<&Path>) -> Result<Vec<String>> {
        let suyas = self.inner.store.listar()?.into_iter().filter(|d| {
            let va = d.ruta.as_deref().map(Path::new);
            let bajando = d.estado != EstadoDescarga::Completada;
            d.motor == EngineKind::Amule && bajando && va.is_some() && va == carpeta
        });
        Ok(suyas.map(|d| d.infohash).collect())
    }

    /// Las que están en `vieja` y se pueden llevar a otra carpeta, y lo que ocupan. Lo que la persona
    /// comparte suyo no se toca nunca.
    ///
    /// # Errors
    /// Si no se puede leer la lista.
    pub fn por_mudar(&self, vieja: &Path) -> Result<Vec<Descarga>> {
        let mut suyas = Vec::new();
        let de_ed2k = self.carpeta_de_ed2k();
        for mut d in self.inner.store.listar()? {
            let iba = d.ruta.as_deref().map(Path::new);
            if d.estado != EstadoDescarga::Completada && iba.is_some() && iba == de_ed2k.as_deref()
            {
                // Aún no hay nada que llevar: aMule la dejará en la que haya cuando acabe.
                continue;
            }
            if d.motor == EngineKind::Amule && d.ruta.is_none() {
                // Aún no se ha comprobado cuál es su archivo, pero se sabe dónde estaba.
                let pista = self.inner.store.pista(&d.infohash)?;
                d.ruta = pista.map(|(r, _)| r.to_string_lossy().into_owned());
            }
            let dentro = d
                .ruta
                .as_deref()
                .is_some_and(|r| Path::new(r).starts_with(vieja));
            if dentro && !self.inner.store.es_compartido_propio(&d.infohash)? {
                suyas.push(d);
            }
        }
        Ok(suyas)
    }

    /// Lleva a `nueva` lo que hay en `vieja`, cada cosa a la misma subcarpeta. Lo que no se pueda mover se
    /// queda donde estaba, entero y en marcha. `avance` recibe cuántas van y cuántas son; `marcha`, cuánto se
    /// ha copiado de la que se está llevando a otro disco.
    ///
    /// # Errors
    /// Si no se puede leer la lista. Lo de cada descarga va en [`Traslado::quedan`].
    pub async fn mudar(
        &self,
        vieja: &Path,
        nueva: &Path,
        marcha: &Arc<Marcha>,
        avance: impl Fn(usize, usize),
    ) -> Result<Traslado> {
        let suyas = self.por_mudar(vieja)?;
        let mut mudanza = Traslado::default();
        let total = suyas.len();
        let mut de_ed2k = false;
        for (van, d) in suyas.into_iter().enumerate() {
            avance(van, total);
            de_ed2k |= d.motor == EngineKind::Amule;
            marcha.empezar(0);
            let suya = Some(Arc::clone(marcha));
            match self.mudar_una(&d, vieja, nueva, suya).await {
                Ok(()) => mudanza.movidas += 1,
                Err(e) => {
                    let motivo = crate::fallos::frase(e.as_ref());
                    mudanza.quedan.push((d.nombre, motivo));
                }
            }
        }
        avance(total, total);
        if de_ed2k && let Ok(cliente) = self.amule_cliente().await {
            cliente.recargar_compartidos().await;
        }
        Ok(mudanza)
    }

    /// Lleva una directa terminada a `carpeta`, y la lista la enseña allí. Entre discos se copia y se
    /// comprueba antes de quitar la de antes.
    ///
    /// # Errors
    /// Si no ha terminado, su archivo no está o no se puede llevar. Entonces sigue donde estaba.
    pub async fn llevar_directa(&self, id: &str, carpeta: &Path) -> Result<PathBuf> {
        let esta = || -> Result<Descarga> {
            let d = self.inner.store.obtener(id)?;
            Ok(d.filter(|d| d.motor == EngineKind::Directa)
                .ok_or("esa descarga ya no está")?)
        };
        let ruta = |d: &Descarga| d.ruta.as_deref().map(PathBuf::from);
        let d = esta()?;
        let vieja = ruta(&d)
            .and_then(|r| r.parent().map(Path::to_path_buf))
            .ok_or("no se sabe dónde está")?;
        if vieja != carpeta {
            self.mudar_una(&d, &vieja, carpeta, None).await?;
        }
        ruta(&esta()?).ok_or_else(|| "no se sabe dónde está".into())
    }

    pub(super) async fn mudar_una(
        &self,
        d: &Descarga,
        vieja: &Path,
        nueva: &Path,
        marcha: Option<Arc<Marcha>>,
    ) -> Result<()> {
        let ruta = PathBuf::from(d.ruta.as_deref().ok_or("no se sabe dónde está")?);
        // De un torrent de varios archivos es su propia carpeta; de lo demás, el archivo.
        let padre = if ruta == vieja {
            vieja
        } else {
            ruta.parent().unwrap_or(vieja)
        };
        let destino = nueva.join(padre.strip_prefix(vieja)?);
        let _mudandose = self.empieza_una_mudanza();
        if d.motor == EngineKind::Amule {
            if d.estado != EstadoDescarga::Completada {
                return Err(BAJANDO.into());
            }
            return self.mudar_de_ed2k(d, ruta, &destino, marcha).await;
        }
        salud::crear_carpeta_segura(&destino)?;
        if d.motor == EngineKind::Rqbit {
            // Se llaman la una a la otra, según el motor: sin caja no tendría tamaño.
            return Box::pin(self.mover_datos_con(&d.infohash, &destino, marcha))
                .await
                .map(drop);
        }
        if d.estado != EstadoDescarga::Completada {
            return Err(BAJANDO.into());
        }
        let hay = ruta.symlink_metadata()?;
        if !hay.is_file() {
            return Err("su archivo ya no está en su sitio".into());
        }
        let (de, a) = (ruta.clone(), destino.clone());
        // Entre discos se lee y se escribe entero.
        let (puesta, copiada) = tokio::task::spawn_blocking(move || {
            let nombre = de.file_name().ok_or("no tiene nombre")?;
            llevar(&de, &a, &nombre.to_string_lossy(), marcha.as_deref())
        })
        .await??;
        let vuelta = |motivo| deshacer(&ruta, &puesta, copiada, motivo);
        self.situar_en_su_motor(d, &puesta).map_err(vuelta)?;
        let quedan = Quedan {
            ruta: Some(puesta.clone()),
            ..Quedan::default()
        };
        if let Err(e) = self.inner.store.terminar_cambio(&d.infohash, &quedan) {
            // El motor vuelve a decir lo de antes; si no puede, la lista enseña dónde está de verdad.
            let _ = self.situar_en_su_motor(d, &ruta);
            return Err(deshacer(&ruta, &puesta, copiada, e));
        }
        if copiada {
            // Ya consta la copia, comprobada: el original sobra. Si no se deja borrar, solo ocupa.
            let _ = std::fs::remove_file(&ruta);
        }
        self.que_lo_sigan(Some(ruta), Some(puesta));
        Ok(())
    }

    /// Dice a quien bajó una de una web que su archivo está ahora en `ruta`.
    pub(super) fn situar_en_su_motor(&self, d: &Descarga, ruta: &Path) -> Result<()> {
        if !self.la_lleva_su_motor(d) {
            return Ok(());
        }
        match d.motor {
            EngineKind::Directa => self
                .directas_instancia()
                .ok_or("descargas directas no configuradas")?
                .situar(&d.infohash, ruta),
            EngineKind::Video => self.videos_configurados()?.situar(&d.infohash, ruta),
            EngineKind::Amule | EngineKind::Rqbit => Ok(()),
        }
    }

    /// ¿Sabe de ella su motor? Una terminada que ha vuelto de la Papelera, o de una versión anterior, puede constar
    /// solo en la lista: es un archivo como otro cualquiera.
    pub(super) fn la_lleva_su_motor(&self, d: &Descarga) -> bool {
        let suyas = match d.motor {
            EngineKind::Directa => self.directas_instancia().map(|m| m.transferencias()),
            EngineKind::Video => self.videos_configurados().ok().map(|m| m.transferencias()),
            EngineKind::Amule | EngineKind::Rqbit => None,
        };
        suyas.is_none_or(|suyas| suyas.iter().any(|t| t.infohash == d.infohash))
    }
}

/// Pone `origen` en `carpeta` con ese nombre, sin pisar nada. Entre discos deja una copia igual y el original donde está.
/// Devuelve dónde queda y si es una copia.
/// En `marcha`, si se da, dice cuánto lleva copiado; mientras copia, se puede dejar.
pub(crate) fn llevar(
    origen: &Path,
    carpeta: &Path,
    nombre: &str,
    marcha: Option<&Marcha>,
) -> Result<(PathBuf, bool)> {
    match mover_sin_pisar(origen, carpeta, nombre) {
        Ok(ruta) => return Ok((ruta, false)),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
        Err(e) => return Err(e.into()),
    }
    let ocupa = origen.metadata()?.len();
    if salud::espacio_libre_bytes(carpeta).is_some_and(|libre| libre < ocupa) {
        return Err("no hay sitio suficiente en el disco de destino".into());
    }
    // A un nombre que no puede ser de nadie; el bueno se pone al final.
    let a_medias = crate::de_paso::sitio(carpeta, "mudanza", "")?;
    if let Some(marcha) = marcha {
        marcha.empezar(por_copiar(&origen.metadata()?));
    }
    crate::restos::copiar(origen, &a_medias, marcha)?;
    let copiar = || -> Result<PathBuf> {
        std::fs::File::open(&a_medias)?.sync_all()?;
        if marcha.is_some_and(|m| !m.rematar()) {
            return Err(DEJADO.into());
        }
        if crate::hash::sha256_archivo(origen)? != crate::hash::sha256_archivo(&a_medias)? {
            return Err("la copia no coincide con el original".into());
        }
        Ok(mover_sin_pisar(&a_medias, carpeta, nombre)?)
    };
    copiar().map(|ruta| (ruta, true)).inspect_err(|_| {
        let _ = std::fs::remove_file(&a_medias);
    })
}

/// Lo deja como estaba y devuelve por qué.
pub(super) fn deshacer(
    antes: &Path,
    puesta: &Path,
    copiada: bool,
    motivo: Box<dyn std::error::Error + Send + Sync>,
) -> Box<dyn std::error::Error + Send + Sync> {
    let _ = if copiada {
        std::fs::remove_file(puesta)
    } else {
        std::fs::rename(puesta, antes)
    };
    motivo
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directa::Directas;
    use crate::manager::pruebas::{Disco, gestor, quien_comparte};
    use crate::manager::verdad::web;

    /// Lo que baja entero de una web, ya terminado.
    async fn bajada(manager: &EngineManager, nombre: &str, bytes: usize, en: &Path) -> String {
        let (url, _) = web(bytes);
        let id = manager
            .agregar_directa(&url, Some(nombre), Some(en.to_path_buf()))
            .expect("directa");
        esperar(manager, &id).await;
        id
    }

    async fn esperar(manager: &EngineManager, id: &str) {
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let filas = manager.panorama().await.expect("panorama").filas;
            let suya = filas.iter().find(|f| f.infohash == id);
            if suya.is_some_and(|f| f.estado == EstadoDescarga::Completada) {
                return;
            }
            assert!(std::time::Instant::now() < limite, "no termina: {filas:?}");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    #[test]
    fn llevar_algo_a_otro_disco_no_toca_lo_que_haya_alli() {
        let base = std::env::temp_dir().join(format!("undaload-llevar-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        {
            let disco = Disco::montar(&base);
            let origen = base.join("obra.txt");
            std::fs::write(&origen, "obra").expect("origen");
            // Con el nombre que se usaba de paso.
            let ajeno = disco
                .0
                .join(format!(".undaload-mudanza-{}", std::process::id()));
            std::fs::write(&ajeno, "de la persona").expect("ajeno");
            let marcha = Marcha::default();
            marcha.parar();
            let dejado = llevar(&origen, &disco.0, "obra.txt", Some(&marcha)).expect_err("dejado");
            assert_eq!(dejado.to_string(), DEJADO);
            let suyos = std::fs::read_dir(&disco.0).expect("disco").flatten();
            let suyos = suyos.filter(|e| e.file_type().is_ok_and(|t| t.is_file()));
            assert_eq!(suyos.count(), 1, "no queda nada a medias");
            let marcha = Marcha::default();
            let (puesta, copiada) =
                llevar(&origen, &disco.0, "obra.txt", Some(&marcha)).expect("llevar");
            assert_eq!(marcha.parte(), Some(1.0));
            assert!(copiada);
            assert_eq!(std::fs::read(puesta).expect("obra"), b"obra");
            assert_eq!(std::fs::read(&ajeno).expect("sigue"), b"de la persona");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// B23: a otra carpeta se lleva cualquiera, no solo un torrent. Lo de eD2k dice por qué no.
    #[tokio::test(flavor = "multi_thread")]
    async fn una_directa_tambien_se_mueve_a_otra_carpeta() {
        let base = std::env::temp_dir().join(format!("undaload-mover-una-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (aqui, alli) = (base.join("aquí"), base.join("allí"));
        for c in [&aqui, &alli] {
            std::fs::create_dir_all(c).expect("carpeta");
        }
        let manager = gestor(&aqui);
        *manager.inner.directas.lock().expect("directas") =
            Some(Directas::nueva_para_pruebas(&base.join("directas")));
        let id = bajada(&manager, "obra.bin", 50_000, &aqui).await;
        manager.mover_datos(&id, &alli).await.expect("mover");
        assert!(alli.join("obra.bin").is_file() && !aqui.join("obra.bin").exists());
        let consta = manager.store().obtener(&id).expect("leer").expect("ficha");
        assert_eq!(
            consta.ruta,
            Some(alli.join("obra.bin").display().to_string())
        );
        let otra_vez = manager.mover_datos(&id, &alli).await;
        assert!(otra_vez.is_err_and(|e| e.to_string().contains("ya está")));
        assert!(alli.join("obra.bin").is_file());
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Algo de eD2k a medio bajar, que acabará en `carpeta`.
    fn bajando_de_ed2k(id: &str, carpeta: &Path) -> Descarga {
        Descarga {
            infohash: id.into(),
            nombre: id.into(),
            motor: EngineKind::Amule,
            estado: EstadoDescarga::Descargando,
            progreso: 40.0,
            tamano: None,
            ruta: Some(carpeta.to_string_lossy().into_owned()),
        }
    }

    /// Fallaba al apuntarlo y ya había cambiado para los torrents, no para eD2k.
    #[tokio::test]
    async fn si_no_se_puede_apuntar_la_carpeta_no_cambia_en_ninguna_parte() {
        let base = std::env::temp_dir().join(format!("undaload-carpeta-no-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (vieja, nueva) = (base.join("vieja"), base.join("nueva"));
        std::fs::create_dir_all(&vieja).expect("vieja");
        for corte in ["UPDATE ON downloads", "INSERT ON cambios_a_medias"] {
            let m = gestor(&vieja);
            for id in ["aa", "bb"] {
                let ficha = bajando_de_ed2k(id, &vieja.join("eD2k"));
                m.store().alta(&ficha).expect("ficha");
            }
            let rutas = || {
                let fichas = m.store().listar().expect("listar").into_iter();
                fichas.map(|d| d.ruta.expect("ruta")).collect::<Vec<_>>()
            };
            let de = |c: &Path| vec![c.join("eD2k").display().to_string(); 2];
            m.store().sin_dejar(corte);
            assert!(m.cambiar_carpeta(&nueva).await.is_err(), "{corte}");
            assert_eq!(m.carpeta_general().as_deref(), Some(&*vieja), "{corte}");
            assert_eq!(rutas(), de(&vieja), "{corte}");
            m.store().dejar();
            m.cambiar_carpeta(&nueva).await.expect("otra vez");
            assert_eq!(m.carpeta_general().as_deref(), Some(&*nueva), "{corte}");
            assert_eq!(rutas(), de(&nueva), "{corte}");
            // Mientras los ajustes no lo digan, al abrir se sabe cuál es.
            let apuntada = || m.store().carpeta_por_asentar().expect("leer");
            assert_eq!(apuntada().as_deref(), Some(&*nueva), "{corte}");
            m.store().carpeta_asentada().expect("asentada");
            assert_eq!(apuntada(), None, "{corte}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Se mueve mientras el antivirus lo está leyendo: lo de antes no vale, y se mira donde está ahora.
    #[tokio::test(flavor = "multi_thread")]
    async fn mover_algo_a_medio_analizar_obliga_a_mirarlo_en_su_sitio_nuevo() {
        use crate::escaneo_local::{EscaneoClamscan, EscaneoLocal};
        use crate::gate::Gate;
        use crate::verificacion::verificar_archivos_en;
        const MALO: &str = "vídeo.mp4.exe";
        let temporal = std::env::temp_dir().canonicalize().expect("temporal");
        let base = temporal.join(format!("undaload-mover-mira-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (aqui, alli) = (base.join("aquí"), base.join("allí"));
        for c in [&aqui, &alli] {
            std::fs::create_dir_all(c).expect("carpeta");
        }
        let m = gestor(&aqui);
        *m.inner.directas.lock().expect("directas") =
            Some(Directas::nueva_para_pruebas(&base.join("directas")));
        let id = bajada(&m, MALO, 50_000, &aqui).await;
        std::fs::write(aqui.join(MALO), b"MZ\x90\0 programa").expect("malo");
        // Tarda hasta que se le deja seguir.
        let (empieza, sigue) = (base.join("empieza"), base.join("sigue"));
        let guion = base.join("clamscan");
        std::fs::write(
            &guion,
            format!(
                "#!/bin/sh\ntouch '{}'\nwhile [ ! -e '{}' ]; do sleep 0.05; done\nexit 0\n",
                empieza.display(),
                sigue.display()
            ),
        )
        .expect("guion");
        std::fs::set_permissions(&guion, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .expect("chmod");
        let clamscan = EscaneoClamscan::nueva(guion.display().to_string()).sin_caja();
        let gate = Gate::nueva(m.store().clone(), base.join("Cuarentena"))
            .con_escaneo(EscaneoLocal::nuevo().con_clamscan(clamscan));
        let vez = m.store().vez(&id);
        let antes = aqui.join(MALO);
        // En otra tarea: el análisis ocupa su hilo mientras espera al antivirus.
        let mover = tokio::spawn({
            let (m, id, alli) = (m.clone(), id.clone(), alli.clone());
            async move {
                while !empieza.exists() {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                let movida = m.mover_datos(&id, &alli).await.map(drop);
                std::fs::write(&sigue, "").expect("seguir");
                movida.map_err(|e| e.to_string())
            }
        });
        let visto =
            verificar_archivos_en(&gate, &id, &antes, std::slice::from_ref(&antes), &aqui).await;
        mover.await.expect("tarea").expect("mover");
        let entero = visto.is_ok_and(|r| !r.parcial && r.sin_analizar.is_empty());
        assert!(!entero, "nadie lo ha leído entero");
        assert_ne!(
            m.store().vez(&id),
            vez,
            "así la app sabe que hay que mirarlo otra vez"
        );
        let puesto = alli.join(MALO);
        let visto =
            verificar_archivos_en(&gate, &id, &puesto, std::slice::from_ref(&puesto), &alli)
                .await
                .expect("otra vez");
        assert_eq!(visto.aislados, [MALO]);
        assert!(!puesto.exists());
        let apartados = m.apartados(&base.join("Cuarentena")).expect("apartados");
        let de = apartados[0].de.as_ref().expect("se sabe de cuál es");
        assert_eq!((de.infohash.as_str(), &de.origen), (id.as_str(), &puesto));
        // Ya mirado, moverlo no obliga a repetirlo.
        let otra = bajada(&m, "nota.txt", 100, &aqui).await;
        let nota = aqui.join("nota.txt");
        verificar_archivos_en(&gate, &otra, &nota, std::slice::from_ref(&nota), &aqui)
            .await
            .expect("nota");
        let vez = m.store().vez(&otra);
        let terminado = m.store().analisis(&otra).expect("leer");
        m.mover_datos(&otra, &alli).await.expect("mover");
        let acabado = terminado.is_some_and(|a| a.terminado);
        assert_eq!(m.store().vez(&otra) == vez, acabado);
        m.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Lo nuevo va a la nueva y lo que ya había sigue en su sitio, también al volver a abrir.
    #[tokio::test(flavor = "multi_thread")]
    async fn cambiar_de_carpeta_no_toca_lo_que_ya_hay_y_mudarlo_se_lo_lleva_todo() {
        let base = std::env::temp_dir().join(format!("undaload-mudanza-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (vieja, nueva) = (base.join("vieja"), base.join("nueva"));
        std::fs::create_dir_all(vieja.join("Libros")).expect("vieja");
        let (_otro, id, magnet) = quien_comparte(&base).await;
        let manager = gestor(&vieja);
        *manager.inner.directas.lock().expect("directas") =
            Some(Directas::nueva_para_pruebas(&base.join("directas")));
        let peliculas = manager
            .carpeta_para(crate::control::TipoContenido::Peliculas)
            .expect("películas");
        manager
            .agregar_en(&magnet, Some(peliculas))
            .await
            .expect("torrent");
        esperar(&manager, &id).await;
        let libro = vieja.join("Libros/quijote.epub");
        let directa = bajada(&manager, "quijote.epub", 11, &vieja.join("Libros")).await;
        // En la nueva ya hay algo de la persona con ese nombre.
        std::fs::create_dir_all(nueva.join("Libros")).expect("nueva");
        std::fs::write(nueva.join("Libros/quijote.epub"), "otra cosa").expect("suyo");

        manager.cambiar_carpeta(&nueva).await.expect("cambiar");
        assert_eq!(manager.carpeta_general().as_deref(), Some(&*nueva));
        assert!(libro.exists() && vieja.join("Películas/obra.bin").exists());
        let musica = manager.carpeta_para(crate::control::TipoContenido::Musica);
        assert_eq!(musica.expect("música"), nueva.join("Música"));

        let hecha = manager
            .mudar(&vieja, &nueva, &Arc::default(), |_, _| {})
            .await
            .expect("mudar");
        assert_eq!(
            (hecha.movidas, &hecha.quedan[..]),
            (2, &[][..]),
            "{hecha:?}"
        );
        assert!(!libro.exists() && !vieja.join("Películas/obra.bin").exists());
        assert!(nueva.join("Películas/obra.bin").exists());
        let puesto = nueva.join("Libros/quijote-2.epub");
        assert_eq!(std::fs::read(&puesto).expect("libro"), [7; 11]);
        assert_eq!(
            std::fs::read_to_string(nueva.join("Libros/quijote.epub")).expect("suyo"),
            "otra cosa",
            "lo de la persona no se pisa"
        );
        let apuntada = manager
            .store()
            .obtener(&directa)
            .expect("leer")
            .expect("ficha");
        assert_eq!(apuntada.ruta.as_deref(), puesto.to_str());
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Un modelo en partes: cada una se lleva a la misma carpeta con su nombre, y la que falla no arrastra
    /// a la que ya está.
    #[tokio::test(flavor = "multi_thread")]
    async fn las_partes_de_un_modelo_acaban_juntas_y_con_su_nombre() {
        let base = std::env::temp_dir().join(format!("undaload-partes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (espera, suya) = (base.join("espera"), base.join("lm/ola/Faro"));
        std::fs::create_dir_all(&espera).expect("espera");
        let manager = gestor(&espera);
        *manager.inner.directas.lock().expect("directas") =
            Some(Directas::nueva_para_pruebas(&base.join("directas")));
        let nombres = ["faro-00001-of-00002.gguf", "faro-00002-of-00002.gguf"];
        let una = bajada(&manager, nombres[0], 90_000, &espera.join("0")).await;
        let otra = bajada(&manager, nombres[1], 70_000, &espera.join("1")).await;
        assert_eq!(
            manager.llevar_directa(&una, &suya).await.expect("una"),
            suya.join(nombres[0])
        );
        std::fs::remove_file(espera.join("1").join(nombres[1])).expect("se pierde");
        assert!(manager.llevar_directa(&otra, &suya).await.is_err());
        let medida = |n: &str| std::fs::metadata(suya.join(n)).map(|m| m.len());
        assert_eq!(medida(nombres[0]).expect("sigue"), 90_000);
        assert!(medida(nombres[1]).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A otro disco se copia, se comprueba y solo entonces se va el original. Lo que baja no se toca.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_otro_disco_se_copia_entero_antes_de_borrar_nada() {
        let base = std::env::temp_dir().join(format!("undaload-disco-mud-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vieja = base.join("vieja");
        std::fs::create_dir_all(&vieja).expect("vieja");
        let disco = Disco::montar(&base);
        let manager = gestor(&vieja);
        *manager.inner.directas.lock().expect("directas") =
            Some(Directas::nueva_para_pruebas(&base.join("directas")));
        let (cabe, enorme) = (vieja.join("a.epub"), vieja.join("b.iso"));
        bajada(&manager, "a.epub", 100_000, &vieja).await;
        bajada(&manager, "b.iso", 12 << 20, &vieja).await;
        let a_medias = Descarga {
            infohash: "cc".into(),
            nombre: "c".into(),
            motor: EngineKind::Amule,
            estado: EstadoDescarga::Descargando,
            progreso: 40.0,
            tamano: None,
            ruta: Some(vieja.join("Cine/eD2k").to_string_lossy().into_owned()),
        };
        manager.store().alta(&a_medias).expect("ficha");
        let hecha = manager
            .mudar(&vieja, &disco.0, &Arc::default(), |_, _| {})
            .await
            .expect("mudar");
        assert_eq!(hecha.movidas, 1, "{hecha:?}");
        assert!(!cabe.exists() && disco.0.join("a.epub").exists());
        assert!(enorme.exists() && !disco.0.join("b.iso").exists());
        let mut quedan = hecha.quedan;
        quedan.sort();
        let nombres: Vec<&str> = quedan.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(nombres, ["b.iso", "c"]);
        assert!(quedan[0].1.contains("sitio"), "{quedan:?}");
        assert!(quedan[1].1.contains("donde empezó"), "{quedan:?}");
        drop(disco);
        let _ = std::fs::remove_dir_all(&base);
    }
}
