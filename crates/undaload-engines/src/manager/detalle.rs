//! La ficha de una descarga: sus archivos, cuáles se bajan y cuáles antes, y verlos.

use crate::fallos::HaFallado as _;
use crate::video::{EnLinea, LISTA_EN_LINEA};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::EngineManager;
use crate::Result;
use crate::detalle::{Archivo, Detalle};
use crate::emision::{Emision, Fuente};
use crate::engine::{EngineKind, EstadoDescarga};
use crate::rqbit::RqbitEngine;
use crate::store::VeredictoMalware;

/// Lo que se ve o se oye sin estar descargado. Al soltarlo se deja de traer.
#[derive(Debug)]
pub struct Viendose {
    /// Dónde lo lee el reproductor.
    pub emision: Emision,
    /// Su sonido, si va aparte.
    pub sonido: Option<Emision>,
    /// Lo que se sabe de ello mientras se ve.
    pub enlinea: EnLinea,
}

/// Lo más que se tiene en memoria de algo que solo se prueba.
const MAX_TROZO: usize = 16 * 1024 * 1024;

/// ¿Son los primeros bytes los de un archivo con esa extensión?
fn empieza_como(bytes: &[u8], extension: &str) -> bool {
    match extension {
        "mp4" | "m4v" | "mov" | "m4a" => bytes.get(4..8) == Some(b"ftyp"),
        "webm" => bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
        "ogv" | "ogg" => bytes.starts_with(b"OggS"),
        "flac" => bytes.starts_with(b"fLaC"),
        "wav" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE"),
        "mp3" => {
            bytes.starts_with(b"ID3")
                || bytes
                    .get(..2)
                    .is_some_and(|cabecera| cabecera[0] == 0xff && cabecera[1] & 0xe0 == 0xe0)
        }
        _ => false,
    }
}

impl EngineManager {
    /// Comprueba si algún archivo priorizado ya terminó y restaura la selección anterior.
    pub async fn revisar_prioridades(&self) {
        let Some(rq) = self.rqbit_actual() else {
            return;
        };
        let pendientes = self
            .inner
            .store
            .todas_prioridades_archivo()
            .unwrap_or_default();
        for (hash, _, _) in pendientes {
            if rq
                .restaurar_prioridad_si_completa(&hash)
                .await
                .unwrap_or(false)
            {
                // Si no se borra, la siguiente vuelta la restaura otra vez, sin efecto.
                let _ = self.inner.store.quitar_prioridad_archivo(&hash);
            }
        }
        for (hash, _) in self.inner.store.todos_al_final().unwrap_or_default() {
            // Si aún no se sabe qué trae o no se puede apuntar, en la siguiente vuelta.
            let _ = self.turno_del_resto(&rq, &hash).await.ha_fallado("motor");
        }
    }

    /// Con algo dejado para el final y nada por delante, van primero todos los demás. Cuando ya están, le toca.
    async fn turno_del_resto(&self, rq: &RqbitEngine, infohash: &str) -> Result<()> {
        let store = &self.inner.store;
        let al_final = store.al_final(infohash)?;
        if al_final.is_empty() || store.prioridad_archivo(infohash)?.is_some() {
            return Ok(());
        }
        let Ok(detalle) = rq.detalle(infohash) else {
            return Ok(());
        };
        let (suyos, resto): (Vec<&Archivo>, Vec<&Archivo>) = detalle
            .archivos
            .iter()
            .filter(|a| a.elegido)
            .partition(|a| al_final.contains(&a.indice));
        let falta = |cuales: &[&Archivo]| cuales.iter().any(|a| a.bajado < a.tamano);
        // Mientras se comprueba el disco, lo que lleva cada uno no es lo que tiene.
        if detalle.comprobando.is_some() {
            return Ok(());
        }
        if !falta(&suyos) || !falta(&resto) {
            return store.dejar_al_final(infohash, &[]);
        }
        let resto: Vec<usize> = resto.iter().map(|a| a.indice).collect();
        self.poner_delante(rq, infohash, &resto).await
    }

    /// Deja unos archivos para cuando estén los demás de su torrent. Es la lista entera: el que no esté en ella vuelve a
    /// su turno. Lo que ya fuera primero sigue siéndolo, menos lo que ahora se deja para el final.
    ///
    /// # Errors
    /// Si no es un torrent o no se puede guardar.
    pub async fn dejar_al_final(&self, infohash: &str, indices: &[usize]) -> Result<()> {
        if self.motor_de(infohash).await? != EngineKind::Rqbit {
            return Err("esta descarga no tiene archivos que dejar para el final".into());
        }
        let rq = self.rqbit().await?;
        let mut antes = rq.detalle(infohash)?;
        self.decir_el_orden(infohash, &mut antes)?;
        let delante: Vec<usize> = antes
            .archivos
            .iter()
            .filter(|a| a.prioritario && !indices.contains(&a.indice))
            .map(|a| a.indice)
            .collect();
        self.inner.store.dejar_al_final(infohash, indices)?;
        // Sin nadie delante a propósito, lo que hubiera era el resto de antes.
        if self.inner.store.prioridad_archivo(infohash)?.is_some() {
            self.poner_delante(&rq, infohash, &delante).await?;
        }
        self.turno_del_resto(&rq, infohash).await
    }

    /// Al motor se le pide el resto como si fuera primero. Para la persona, eso es que lo otro va al final.
    fn decir_el_orden(&self, infohash: &str, detalle: &mut Detalle) -> Result<()> {
        let al_final = self.inner.store.al_final(infohash)?;
        if al_final.is_empty() {
            return Ok(());
        }
        let es_del_resto = |a: &Archivo| a.elegido && !al_final.contains(&a.indice);
        let archivos = &mut detalle.archivos;
        if archivos.iter().all(|a| a.prioritario == es_del_resto(a)) {
            archivos.iter_mut().for_each(|a| a.prioritario = false);
        }
        detalle.al_final = al_final;
        Ok(())
    }

    pub(super) async fn restaurar_prioridades_en(&self, rq: &RqbitEngine) {
        let pendientes = self
            .inner
            .store
            .todas_prioridades_archivo()
            .unwrap_or_default();
        for (hash, indices, previa) in pendientes {
            match rq.aplicar_prioridad_archivo(&hash, &indices, previa).await {
                Ok(true) => {}
                Ok(false) => {
                    // Si no se borra, se vuelve a mirar en la siguiente apertura.
                    let _ = self.inner.store.quitar_prioridad_archivo(&hash);
                }
                Err(_) => {
                    // Si el torrent aún no está listo o ya no existe, conservamos la fila.
                }
            }
        }
    }

    /// Detalle (archivos, pares, trackers, magnet y ratio) de una descarga.
    pub async fn detalle(&self, infohash: &str) -> Result<Detalle> {
        let mut detalle = self.detalle_del_motor(infohash).await?;
        if detalle.carpeta.is_some() {
            self.decir_el_orden(infohash, &mut detalle)?;
            let ajustes = self.inner.store.ajustes_torrent(infohash)?;
            // El motor cuenta lo subido desde que arrancó; lo que se enseña es lo de siempre.
            if let Some(motor) = self.rqbit_actual()
                && let Some((hecho, _)) = motor.progreso_bytes(infohash)
                && hecho > 0
            {
                let de_siempre = ajustes.subido as f64 / hecho as f64;
                detalle.ratio = Some(detalle.ratio.map_or(de_siempre, |r| r.max(de_siempre)));
            }
            detalle.ajustes = Some(ajustes);
            // Lo que se comparte desde donde lo tenía la persona es su original.
            if self.inner.store.es_compartido_propio(infohash)? {
                for archivo in &mut detalle.archivos {
                    archivo.recuperable = None;
                }
            }
        }
        Ok(detalle)
    }

    /// Pasa por los archivos que se bajan de cada torrent propio, sin calcular su detalle.
    pub fn recorrer_archivos(
        &self,
        visita: impl FnMut(&str, &mut dyn Iterator<Item = (usize, &Path, u64)>),
    ) {
        match self.rqbit_actual() {
            Some(rqbit) => rqbit.recorrer_archivos(visita),
            None => self.recorrer_en_el_disco(visita),
        }
    }

    /// ¿Es un torrent de un sitio privado? Con el motor apagado no consta.
    #[must_use]
    pub fn es_privado(&self, infohash: &str) -> bool {
        self.rqbit_actual()
            .is_some_and(|motor| motor.es_privado(infohash))
    }

    /// Los archivos de un torrent que está en `ruta`, que puede ser una carpeta con más cosas. Nada si su
    /// motor aún no lo sabe o dice que está en otro sitio.
    #[must_use]
    pub fn archivos_en(&self, infohash: &str, ruta: &Path) -> Option<Vec<PathBuf>> {
        let (_, archivos) = self.rqbit_actual()?.rutas_archivos(infohash).ok()?;
        let suyos = !archivos.is_empty() && archivos.iter().all(|a| a.starts_with(ruta));
        suyos.then_some(archivos)
    }

    /// Los torrents terminados cuyos archivos están sueltos en una carpeta con cosas de otros, y cuáles son
    /// los suyos: lo que se haga con ellos no puede ser con la carpeta.
    #[must_use]
    pub fn sueltos(&self) -> HashMap<String, Vec<PathBuf>> {
        let motor = self.rqbit_actual();
        let mut sueltos = HashMap::new();
        for d in self.inner.store.listar().unwrap_or_default() {
            let Some(ruta) = d.ruta.as_deref().map(Path::new) else {
                continue;
            };
            if d.motor != EngineKind::Rqbit || !d.terminada() || !ruta.is_dir() {
                continue;
            }
            let suya = match &motor {
                Some(m) => m.carpeta_exclusiva(&d.infohash).is_some(),
                None => crate::rqbit::es_su_carpeta(ruta, &d.nombre),
            };
            if suya {
                continue;
            }
            // Lo que la persona comparte suyo es la carpeta que eligió.
            if self
                .inner
                .store
                .es_compartido_propio(&d.infohash)
                .unwrap_or(true)
            {
                continue;
            }
            if let Ok(archivos) = self.archivos_en_el_disco(&d.infohash) {
                let rutas = archivos.into_iter().map(|a| a.ruta).collect();
                sueltos.insert(d.infohash, rutas);
            }
        }
        sueltos
    }

    /// Dónde tendría que estar en el disco un archivo de una descarga. Nada si su motor aún no lo sabe.
    #[must_use]
    pub fn donde_esta(&self, infohash: &str, indice: usize) -> Option<PathBuf> {
        if let Some(ruta) = self
            .rqbit_actual()
            .and_then(|rqbit| rqbit.donde_esta(infohash, indice))
        {
            return Some(ruta);
        }
        let descarga = self.inner.store.obtener(infohash).ok()??;
        (descarga.motor != EngineKind::Rqbit)
            .then_some(descarga.ruta)
            .flatten()
            .map(PathBuf::from)
    }

    /// Lo contrario: el número que da el motor de una descarga al archivo que está en esa ruta. Nada si no es
    /// suyo, o si su motor aún no lo sabe.
    #[must_use]
    pub fn puesto_de(&self, infohash: &str, ruta: &Path) -> Option<usize> {
        if let Some(puesto) = self
            .rqbit_actual()
            .and_then(|rqbit| rqbit.puesto_de(infohash, ruta))
        {
            return Some(puesto);
        }
        let descarga = self.inner.store.obtener(infohash).ok()??;
        let es_ella = descarga.motor != EngineKind::Rqbit
            && descarga.ruta.as_deref().map(Path::new) == Some(ruta);
        es_ella.then_some(0)
    }

    /// ¿Se tiene ya lo que hay en esa parte de un archivo, de 0 a 1? De lo que no es un torrent, siempre:
    /// solo se ve entero.
    #[must_use]
    pub fn hay_en(&self, infohash: &str, indice: usize, parte: f64) -> bool {
        self.rqbit_actual()
            .and_then(|rqbit| rqbit.hay_en(infohash, indice, parte))
            .unwrap_or(true)
    }

    async fn detalle_del_motor(&self, infohash: &str) -> Result<Detalle> {
        let motor = self.motor_de(infohash).await?;
        match motor {
            EngineKind::Rqbit => self.rqbit().await?.detalle(infohash),
            EngineKind::Amule => self.detalle_amule(infohash).await,
            EngineKind::Directa | EngineKind::Video => self.detalle_directa(infohash),
        }
    }

    async fn detalle_amule(&self, hash: &str) -> Result<Detalle> {
        let reg = self.inner.store.obtener(hash)?;
        let api_detalle = match self.amule_cliente().await {
            Ok(cliente) => match cliente.detalle(hash).await {
                // No la tiene: tampoco sabe con qué nombres anda.
                Ok(det) if det.archivos.is_empty() => Some(det),
                Ok(mut det) => {
                    (det.nombres, det.opiniones) = cliente.que_dicen(hash).await;
                    Some(det)
                }
                Err(_) => None,
            },
            Err(_) => None,
        };
        let mut detalle = match (api_detalle, reg) {
            (Some(mut det), Some(d)) => {
                if det.archivos.is_empty() {
                    let tam = d.tamano.unwrap_or(0);
                    let baj = (d.progreso.clamp(0.0, 100.0) / 100.0 * tam as f64) as u64;
                    det.archivos.push(Archivo {
                        indice: 0,
                        ruta: PathBuf::from(&d.nombre),
                        tamano: tam,
                        bajado: baj,
                        elegido: true,
                        prioritario: false,
                        recuperable: None,
                    });
                } else {
                    if det.archivos[0].ruta.as_os_str().is_empty() && !d.nombre.is_empty() {
                        det.archivos[0].ruta = PathBuf::from(&d.nombre);
                    }
                    if det.archivos[0].tamano == 0
                        && let Some(t) = d.tamano
                    {
                        det.archivos[0].tamano = t;
                    }
                }
                if det.magnet.is_empty()
                    && (!det.archivos[0].ruta.as_os_str().is_empty() || det.archivos[0].tamano > 0)
                {
                    let nombre = det.archivos[0].ruta.to_string_lossy();
                    det.magnet =
                        crate::amule::construir_enlace_ed2k(&nombre, det.archivos[0].tamano, hash);
                }
                det
            }
            (Some(det), None) => det,
            (None, Some(d)) => {
                let tam = d.tamano.unwrap_or(0);
                let baj = (d.progreso.clamp(0.0, 100.0) / 100.0 * tam as f64) as u64;
                let magnet = if !d.nombre.is_empty() || tam > 0 {
                    crate::amule::construir_enlace_ed2k(&d.nombre, tam, hash)
                } else {
                    String::new()
                };
                Detalle {
                    archivos: vec![Archivo {
                        indice: 0,
                        ruta: PathBuf::from(d.nombre),
                        tamano: tam,
                        bajado: baj,
                        elegido: true,
                        prioritario: false,
                        recuperable: None,
                    }],
                    pares: Vec::new(),
                    rastreadores: Vec::new(),
                    magnet,
                    ratio: None,
                    ..Detalle::default()
                }
            }
            (None, None) => Detalle::default(),
        };
        if let Some(d) = self.inner.store.obtener(hash)? {
            detalle.en_ed2k = self.como_se_comparte(&d).await;
        }
        if detalle.archivos.len() == 1 {
            detalle.archivos[0].prioritario = false;
        }
        Ok(detalle)
    }

    fn detalle_directa(&self, id: &str) -> Result<Detalle> {
        let t = self
            .directas_instancia()
            .map(|d| d.transferencias())
            .into_iter()
            .chain(self.videos_instancia().map(|v| v.transferencias()))
            .flatten()
            .find(|f| f.infohash == id);
        let reg = self.inner.store.obtener(id)?;
        let (nombre, ruta_opt, tamano, bajado) = if let Some(f) = t {
            let tam = f.tamano.unwrap_or(0);
            let baj = if f.estado == EstadoDescarga::Completada {
                tam
            } else {
                (f.progreso.clamp(0.0, 100.0) / 100.0 * tam as f64) as u64
            };
            (f.nombre, f.ruta, tam, baj)
        } else if let Some(d) = reg {
            let tam = d.tamano.unwrap_or(0);
            let baj = (d.progreso.clamp(0.0, 100.0) / 100.0 * tam as f64) as u64;
            (d.nombre, d.ruta.map(PathBuf::from), tam, baj)
        } else {
            return Err("esa descarga ya no está en la lista".into());
        };
        let ruta_archivo = ruta_opt
            .as_deref()
            .and_then(Path::file_name)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(nombre));
        Ok(Detalle {
            archivos: vec![Archivo {
                indice: 0,
                ruta: ruta_archivo,
                tamano,
                bajado,
                elegido: true,
                prioritario: false,
                recuperable: None,
            }],
            pares: Vec::new(),
            rastreadores: Vec::new(),
            magnet: String::new(),
            ratio: None,
            tira: self
                .directas_instancia()
                .map(|d| d.tira(id))
                .unwrap_or_default(),
            limite: Some(
                self.directas_instancia()
                    .and_then(|d| d.limite_de(id))
                    .or_else(|| self.videos_instancia()?.limite_de(id)),
            ),
            ..Detalle::default()
        })
    }

    /// Selecciona qué archivos descargar de un torrent (vacío = error).
    pub async fn elegir_archivos(&self, infohash: &str, indices: &[usize]) -> Result<()> {
        if indices.is_empty() {
            return Err("elige al menos un archivo".into());
        }
        let motor = self.motor_de(infohash).await?;
        match motor {
            EngineKind::Rqbit => {
                let motor = self.rqbit().await?;
                let antes = motor
                    .detalle(infohash)
                    .map(|d| d.archivos)
                    .unwrap_or_default();
                // Lo que se baje ahora no lo ha mirado nadie. Se olvida antes de pedirlo: si después
                // fallara, llegaría dado por limpio.
                if antes
                    .iter()
                    .any(|a| !a.elegido && a.bajado < a.tamano && indices.contains(&a.indice))
                {
                    self.inner.store.olvidar_analisis(infohash)?;
                    self.inner.cuarentenados.lock().await.remove(infohash);
                }
                self.va_a_bajar_mas(&motor, infohash, &antes, indices)?;
                let previa = motor.seleccion_actual(infohash)?;
                motor.elegir_archivos(infohash, indices).await?;
                if let Err(error) = self.inner.store.elegir(infohash, indices) {
                    let previa = previa.unwrap_or_else(|| antes.iter().map(|a| a.indice).collect());
                    // Si tampoco se puede, la lista enseña lo que hay elegido de verdad.
                    let _ = motor.elegir_archivos(infohash, &previa).await;
                    return Err(error);
                }
                Ok(())
            }
            otro => {
                Err(format!("el motor {otro:?} no permite elegir archivos individuales").into())
            }
        }
    }

    /// Manda a la Papelera un solo archivo de un torrent y deja de bajarlo. Los demás siguen igual y se
    /// siguen compartiendo. Si falla, vuelve a quedar elegido lo que lo estaba.
    ///
    /// # Errors
    /// Si no es un torrent de varios archivos, es el único elegido, lo comparte la persona desde su
    /// carpeta o el disco no permite guardar solo una parte.
    pub async fn quitar_archivo(&self, infohash: &str, indice: usize) -> Result<PathBuf> {
        if self.motor_de(infohash).await? != EngineKind::Rqbit {
            return Err("esta descarga no tiene archivos que quitar por separado".into());
        }
        let archivos = self.detalle(infohash).await?.archivos;
        if !archivos
            .iter()
            .any(|a| a.indice == indice && a.recuperable.is_some())
        {
            return Err("ese archivo no se puede quitar él solo".into());
        }
        let elegidos: Vec<usize> = archivos
            .iter()
            .filter(|a| a.elegido)
            .map(|a| a.indice)
            .collect();
        let sin_el: Vec<usize> = elegidos.iter().copied().filter(|i| *i != indice).collect();
        self.elegir_archivos(infohash, &sin_el).await?;
        let fin = self.rqbit().await?.quitar_archivo(infohash, indice).await;
        if fin.is_err() {
            self.elegir_archivos(infohash, &elegidos).await?;
        }
        fin
    }

    /// Baja unos archivos antes que los demás limitando temporalmente la selección en `librqbit`; al
    /// completarse se restaura la anterior. Sin ninguno, se quita la prioridad de inmediato.
    ///
    /// En Directa y aMule devuelve un error claro.
    pub async fn priorizar_archivos(&self, infohash: &str, indices: &[usize]) -> Result<()> {
        let motor = self.motor_de(infohash).await?;
        match motor {
            EngineKind::Rqbit => {
                let store = &self.inner.store;
                let mut al_final = store.al_final(infohash)?;
                let habia = al_final.len();
                al_final.retain(|i| !indices.contains(i));
                if al_final.len() < habia {
                    store.dejar_al_final(infohash, &al_final)?;
                }
                let rq = self.rqbit().await?;
                self.poner_delante(&rq, infohash, indices).await
            }
            EngineKind::Directa => Err(
                "las descargas directas tienen un solo archivo y no admiten prioridad de archivos"
                    .into(),
            ),
            EngineKind::Video => {
                Err("los vídeos tienen un solo archivo y no admiten prioridad de archivos".into())
            }
            EngineKind::Amule => Err("aMule no admite prioridad de archivos individuales".into()),
        }
    }

    async fn poner_delante(
        &self,
        rq: &RqbitEngine,
        infohash: &str,
        indices: &[usize],
    ) -> Result<()> {
        match indices {
            [_, ..] => {
                let anterior = self.inner.store.prioridad_archivo(infohash)?;
                let previa = match &anterior {
                    Some((_, guardada)) => guardada.clone(),
                    None => rq.seleccion_actual(infohash)?,
                };
                self.inner.store.apuntar_enteras(&[], &[infohash])?;
                // Antes de limitar la selección: sin saber la de antes no se podría volver a
                // ella, y lo demás se quedaría sin bajar.
                self.inner
                    .store
                    .guardar_prioridad_archivo(infohash, indices, previa.as_deref())?;
                match rq
                    .aplicar_prioridad_archivo(infohash, indices, previa)
                    .await
                {
                    Ok(true) => {}
                    // Si no se borra, la siguiente revisión repone lo que ya hay.
                    Ok(false) => {
                        let _ = self
                            .inner
                            .store
                            .quitar_prioridad_archivo(infohash)
                            .ha_fallado("motor");
                    }
                    Err(error) => {
                        // Sigue la que hubiera, con la selección a la que hay que volver.
                        let _ = match &anterior {
                            Some((antes, previa)) => self.inner.store.guardar_prioridad_archivo(
                                infohash,
                                antes,
                                previa.as_deref(),
                            ),
                            None => self.inner.store.quitar_prioridad_archivo(infohash),
                        };
                        return Err(error);
                    }
                }
            }
            [] => {
                let previa = self
                    .inner
                    .store
                    .prioridad_archivo(infohash)?
                    .and_then(|(_, p)| p);
                rq.quitar_prioridad_archivo(infohash, previa).await?;
                self.inner.store.quitar_prioridad_archivo(infohash)?;
            }
        }
        Ok(())
    }

    /// Sirve a este Mac un archivo de una descarga, para verlo aunque aún esté bajando: de un
    /// torrent se piden antes el principio y el final, que es lo que hace falta para empezar. Es el
    /// único camino hacia el reproductor y hacia la tele, y no da nada marcado como malware.
    ///
    /// # Errors
    /// Si tiene malware, el motor no sabe servir lo que aún está bajando o el archivo ya no está.
    pub async fn emitir(&self, infohash: &str, indice: usize) -> Result<Emision> {
        self.sin_malware(infohash)?;
        let motor = self.motor_de(infohash).await?;
        if motor != EngineKind::Rqbit {
            if let Some(emision) = self.emitir_llegando(infohash, motor).await? {
                return Ok(emision);
            }
            let fuente = self.terminada_en_disco(infohash)?;
            return self.inner.emisor.emitir(fuente, || {}).await;
        }
        let rqbit = match self.rqbit().await {
            Ok(rqbit) => rqbit,
            // Con la VPN caída no hay motor, pero lo terminado está en el disco.
            Err(motivo) => {
                let archivos = self.archivos_en_el_disco(infohash).map_err(|_| motivo)?;
                let suyo = archivos.into_iter().find(|a| a.indice == indice);
                let suyo = suyo.ok_or("ese archivo ya no está en su carpeta")?;
                let fuente = Fuente::disco(&suyo.ruta)?;
                return self.inner.emisor.emitir(fuente, || {}).await;
            }
        };
        let fuente = rqbit.fuente(infohash, indice)?;
        if fuente.pequena() {
            return self.inner.emisor.emitir(fuente, || {}).await;
        }
        rqbit.prioridad_inicio(infohash, indice).await?;
        let id = infohash.to_owned();
        let soltar = rqbit.clone();
        self.inner
            .emisor
            .emitir(fuente, move || soltar.limpiar_prioridad(&id, indice))
            .await
    }

    /// Sirve a este Mac una publicación de una plataforma mientras llega, sin guardarla. Se deja de
    /// traer al soltar lo que devuelve.
    ///
    /// # Errors
    /// Si los vídeos no están configurados o la página no deja verlo.
    pub async fn ver_publicacion(&self, url: &str) -> Result<Viendose> {
        self.servir_en_linea(self.videos_configurados()?.ver(url).await?)
            .await
    }

    /// Lo mismo, de las que solo se pueden ir trayendo, traída desde ese segundo.
    ///
    /// # Errors
    /// Como [`Self::ver_publicacion`].
    pub async fn ver_publicacion_desde(&self, url: &str, segundo: u32) -> Result<Viendose> {
        let videos = self.videos_configurados()?;
        self.servir_en_linea(videos.ver_desde(url, segundo).await?)
            .await
    }

    async fn servir_en_linea(&self, enlinea: EnLinea) -> Result<Viendose> {
        let (fuente, aparte) = match enlinea.servida() {
            Some((imagen, sonido)) => (Fuente::de_una_web(imagen), sonido.map(Fuente::de_una_web)),
            None => {
                let carpeta = enlinea.carpeta().ok_or("no se sabe dónde llega")?;
                (Fuente::trozos(carpeta, LISTA_EN_LINEA)?, None)
            }
        };
        let emision = self.inner.emisor.emitir(fuente, || {}).await?;
        let sonido = match aparte {
            Some(fuente) => Some(self.inner.emisor.emitir(fuente, || {}).await?),
            None => None,
        };
        Ok(Viendose {
            emision,
            sonido,
            enlinea,
        })
    }

    /// Lo mismo con un sonido, por su dirección: una emisora de radio o, si `se_acaba`, un episodio de un pódcast.
    /// `en_claro`: la persona ya ha aceptado que no cifra.
    ///
    /// # Errors
    /// Con un texto para la persona: no contesta, o ahí no hay una emisora.
    pub async fn oir(&self, url: &str, se_acaba: bool, en_claro: bool) -> Result<Viendose> {
        crate::veto::admitir_enlace(url, None)?;
        let videos = self.videos_configurados()?;
        let directas = self
            .directas_instancia()
            .ok_or(crate::manager::SIN_CARPETAS)?;
        directas.con_interfaz(self.salida_de_la_app());
        let directas = directas.en_claro(en_claro);
        let emisora = if se_acaba {
            directas.abrir_sonido(url).await?
        } else {
            directas.abrir_emisora(url).await?
        };
        self.servir_en_linea(videos.oir(emisora).await?).await
    }

    /// Sirve algo que la app ha sacado de una descarga: lo descomprimido, lo ordenado o lo convertido. También lo que
    /// es de la persona: un archivo suyo, o algo de su servidor de casa.
    ///
    /// # Errors
    /// Si la descarga tiene malware, el archivo ya no está o el servidor no contesta.
    pub async fn emitir_hecho(&self, infohash: &str, ruta: &Path) -> Result<Emision> {
        if crate::servidores::es_de_servidor(ruta) {
            let fuente = self.fuente_de_servidor(ruta).await?;
            return self.inner.emisor.emitir(fuente, || {}).await;
        }
        self.sin_malware(infohash)?;
        self.inner.emisor.emitir(Fuente::disco(ruta)?, || {}).await
    }

    /// Sirve al reproductor un archivo de la propia app, que no es de ninguna descarga.
    ///
    /// # Errors
    /// Si no es un archivo normal o no se puede servir.
    pub async fn emitir_archivo(&self, ruta: &Path) -> Result<Emision> {
        self.inner.emisor.emitir(Fuente::disco(ruta)?, || {}).await
    }

    /// Sirve el principio de un audio o de un vídeo desde la memoria: no se escribe en ninguna parte.
    ///
    /// # Errors
    /// Si no es lo que dice su extensión, es demasiado grande o no se puede escuchar en este Mac.
    pub async fn emitir_trozo(&self, bytes: Vec<u8>, extension: &str) -> Result<Emision> {
        if bytes.len() > MAX_TROZO || !empieza_como(&bytes, extension) {
            return Err("no parece un audio ni un vídeo".into());
        }
        let nombre = format!("trozo.{extension}");
        self.inner
            .emisor
            .emitir(Fuente::memoria(bytes.into(), nombre), || {})
            .await
    }

    /// Sirve unos subtítulos que están junto al vídeo de una descarga y no vienen en ella.
    ///
    /// # Errors
    /// Si la descarga tiene malware o el archivo no es de subtítulos.
    pub async fn emitir_sueltos(&self, infohash: &str, ruta: &Path) -> Result<Emision> {
        self.sin_malware(infohash)?;
        if !crate::sueltos::es_de_subtitulos(ruta) {
            return Err("no son subtítulos".into());
        }
        if !crate::sueltos::va_tal_cual(ruta) {
            let ruta = ruta.to_owned();
            let leidos = tokio::task::spawn_blocking(move || crate::sueltos::leer(&ruta, None));
            return self.emitir_leidos(leidos.await??).await;
        }
        self.inner.emisor.emitir(Fuente::disco(ruta)?, || {}).await
    }

    /// Sirve unos subtítulos que ya se han leído, desde la memoria.
    ///
    /// # Errors
    /// Si no se puede escuchar en este Mac.
    pub async fn emitir_leidos(&self, leidos: crate::sueltos::Leidos) -> Result<Emision> {
        let nombre = format!("subtitulos.{}", leidos.extension);
        let fuente = Fuente::memoria(leidos.texto.into_bytes().into(), nombre);
        self.inner.emisor.emitir(fuente, || {}).await
    }

    /// Sirve un sonido de otro archivo, para oírlo con un vídeo.
    ///
    /// # Errors
    /// Si no es de sonido, ya no está o no se puede servir.
    pub async fn emitir_sonido(&self, ruta: &Path) -> Result<Emision> {
        let suena = crate::formatos::de(ruta)
            .is_some_and(|f| f.familia == crate::formatos::Familia::Musica);
        if !suena {
            return Err("ese archivo no es de sonido".into());
        }
        self.inner.emisor.emitir(Fuente::disco(ruta)?, || {}).await
    }

    pub(super) fn tiene_malware(&self, infohash: &str) -> Result<bool> {
        let veredictos = self.inner.store.veredictos(infohash)?;
        Ok(veredictos
            .iter()
            .any(|v| v.resultado == VeredictoMalware::Malware))
    }

    fn sin_malware(&self, infohash: &str) -> Result<()> {
        if self.tiene_malware(infohash)? {
            return Err(
                "El análisis apartó algo sospechoso en esta descarga: no se puede ver".into(),
            );
        }
        Ok(())
    }

    fn terminada_en_disco(&self, id: &str) -> Result<Fuente> {
        let descarga = self
            .inner
            .store
            .obtener(id)?
            .ok_or("esa descarga ya no está en la lista")?;
        if descarga.estado != EstadoDescarga::Completada {
            return Err("Se podrá ver cuando termine de descargarse".into());
        }
        let ruta = descarga.ruta.ok_or("no se sabe dónde está el archivo")?;
        Fuente::disco(Path::new(&ruta))
            .map_err(|e| format!("No se puede abrir: {}", crate::fallos::causa(&e)).into())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::compartir::OpcionesCompartir;
    use crate::engine::Transferencia;
    use crate::manager::pruebas::{con_ed2k_en, leer_peticion, opciones_local_aislada};
    use crate::store::{Descarga, Store};
    use std::time::Duration;

    #[test]
    fn un_trozo_empieza_como_dice_su_extension() {
        for (extension, bytes) in [
            ("mp4", b"\0\0\0\x18ftypisom".as_slice()),
            ("webm", b"\x1a\x45\xdf\xa3webm".as_slice()),
            ("ogg", b"OggS0000".as_slice()),
            ("flac", b"fLaC0000".as_slice()),
            ("mp3", b"ID3\0\0\0".as_slice()),
        ] {
            assert!(empieza_como(bytes, extension), "{extension}");
        }
        assert!(!empieza_como(b"<html>no</html>", "mp4"));
        assert!(!empieza_como(b"fLaC0000", "exe"));
    }

    #[tokio::test]
    async fn lo_que_se_deja_para_el_final_espera_a_lo_demas_y_despues_baja_solo() {
        let base = std::env::temp_dir().join(format!("undaload-al-final-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (pack, sesion, destino) = (base.join("pack"), base.join("sesion"), base.join("llega"));
        for c in [&pack, &sesion, &destino] {
            std::fs::create_dir_all(c).expect("carpeta");
        }
        for (i, nombre) in ["a.bin", "b.bin", "c.bin"].into_iter().enumerate() {
            std::fs::write(pack.join(nombre), vec![i as u8 + 1; 50_000]).expect("archivo");
        }
        let emisor = RqbitEngine::nueva_con_opciones(&base.join("da"), opciones_local_aislada())
            .await
            .expect("emisor");
        let da = emisor.session().listen_addr().expect("dirección");
        let opciones = OpcionesCompartir {
            trackers: vec![],
            ..OpcionesCompartir::default()
        };
        let comp = emisor.compartir(&pack, &sesion, opciones).await;
        let comp = comp.expect("compartir");
        let rq = RqbitEngine::nueva_con_opciones(&destino, opciones_local_aislada())
            .await
            .expect("receptor");
        let store = Store::en_memoria().expect("store");
        let m = EngineManager::nueva(store.clone()).con_rqbit_persistente(&destino, &sesion);
        *m.inner.rqbit_cache.write().await = Some(rq.clone());
        let bytes = std::fs::read(&comp.torrent).expect("bytes");
        let hash = rq
            .agregar_bytes_con_pausa(bytes, None, false, Some(vec![da]), true)
            .await
            .expect("agregar");
        store
            .alta(&Descarga {
                infohash: hash.clone(),
                nombre: "pack".to_owned(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Pausada,
                progreso: 0.0,
                tamano: Some(150_000),
                ruta: None,
            })
            .expect("alta");
        let suyo = rq
            .session()
            .get(crate::rqbit::hash_o_id(&hash).expect("id"))
            .expect("torrent");
        suyo.wait_until_initialized().await.expect("mirado");
        let se_piden = || {
            let mut v = suyo.only_files().unwrap_or_else(|| vec![0, 1, 2]);
            v.sort_unstable();
            v
        };

        m.dejar_al_final(&hash, &[1]).await.expect("al final");
        assert_eq!(se_piden(), [0, 2]);
        let d = m.detalle(&hash).await.expect("ficha");
        assert_eq!(d.al_final, [1]);
        assert!(d.archivos.iter().all(|a| a.elegido && !a.prioritario));

        m.priorizar_archivos(&hash, &[0]).await.expect("delante");
        assert_eq!(se_piden(), [0]);
        let d = m.detalle(&hash).await.expect("ficha");
        assert!(d.archivos[0].prioritario && d.al_final == [1]);

        // Ponerlo delante lo quita del final, y dejar de ponerlo los pide todos.
        m.priorizar_archivos(&hash, &[1]).await.expect("delante");
        assert!(store.al_final(&hash).expect("nada").is_empty());
        m.priorizar_archivos(&hash, &[]).await.expect("a su turno");
        assert_eq!(se_piden(), [0, 1, 2]);

        // Lo que no se ha elegido no lo elige nadie por cambiar el orden.
        m.elegir_archivos(&hash, &[0, 1]).await.expect("dos");
        m.dejar_al_final(&hash, &[1]).await.expect("al final");
        m.dejar_al_final(&hash, &[]).await.expect("a su turno");
        assert_eq!(se_piden(), [0, 1]);

        m.dejar_al_final(&hash, &[1]).await.expect("al final");
        rq.retomar(&hash).await.expect("seguir");
        let tope = tokio::time::Instant::now() + Duration::from_secs(40);
        while std::fs::read(destino.join("pack/b.bin")).ok() != Some(vec![2; 50_000]) {
            assert!(tokio::time::Instant::now() < tope, "no llega");
            m.revisar_prioridades().await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        m.revisar_prioridades().await;
        assert!(
            store.al_final(&hash).expect("nada").is_empty(),
            "ya le ha tocado"
        );
        assert_eq!(se_piden(), [0, 1]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn elegir_archivos_vacio_y_motores_no_admitidos() {
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        let hash = "1dd620e2cdeca6965c93d1cc4eabc92a";
        manager
            .store()
            .alta(&Descarga {
                infohash: hash.to_string(),
                nombre: "ubuntu".to_string(),
                motor: EngineKind::Amule,
                estado: EstadoDescarga::Descargando,
                progreso: 10.0,
                tamano: Some(100),
                ruta: None,
            })
            .expect("alta");

        let err = manager.elegir_archivos(hash, &[]).await.expect_err("vacío");
        assert!(err.to_string().contains("elige al menos un archivo"));

        let err = manager.elegir_archivos(hash, &[0]).await.expect_err("uno");
        assert!(err.to_string().contains("archivos individuales"));

        let sin_emision = manager.emitir(hash, 0).await.expect_err("sin terminar");
        assert!(sin_emision.to_string().contains("eD2k no está en marcha"));
    }

    #[tokio::test]
    async fn prioridad_inicio_abre_filestream_en_rqbit() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-prio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");

        let archivo = base.join("pelicula");
        std::fs::create_dir(&archivo).expect("carpeta");
        std::fs::write(archivo.join("a.mkv"), vec![5u8; 9 << 20]).expect("vídeo");
        std::fs::write(archivo.join("b.srt"), vec![5u8; 2_000]).expect("subtítulos");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base, &base.join(".sesion"));
        let comp = manager
            .compartir(
                &archivo,
                OpcionesCompartir {
                    nombre: None,
                    trackers: vec![],
                    privado: false,
                    en_ed2k: true,
                    ..OpcionesCompartir::default()
                },
            )
            .await
            .expect("compartir");
        let mut trae = Vec::new();
        manager.recorrer_archivos(|id, archivos| {
            assert_eq!(id, comp.infohash);
            trae.extend(archivos.map(|(i, ruta, tamano)| (i, ruta.to_owned(), tamano)));
        });
        assert_eq!(
            trae,
            [(0, "a.mkv".into(), 9 << 20), (1, "b.srt".into(), 2_000)]
        );
        let rq = manager.rqbit().await.expect("rq");
        let emision = manager.emitir(&comp.infohash, 0).await.expect("emitir");
        assert_eq!(rq.flujos_prioritarios_activos(), 1);
        drop(emision);
        assert_eq!(rq.flujos_prioritarios_activos(), 0, "al cerrar se suelta");
        let mut emision = manager.emitir(&comp.infohash, 0).await.expect("emitir");
        emision.empezada();
        assert_eq!(rq.flujos_prioritarios_activos(), 0, "y al empezar también");
        // Cada lectura abierta le quita una al motor: los subtítulos no se quedan ninguna.
        let _suyos = manager.emitir(&comp.infohash, 1).await.expect("subtítulos");
        assert_eq!(rq.flujos_prioritarios_activos(), 0);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn detalle_amule_devuelve_archivo_fuentes_y_respaldo_store() {
        let listener = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("bind");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            for flujo in listener.incoming() {
                let Ok(mut sock) = flujo else { continue };
                let Some(req) = leer_peticion(&mut sock) else {
                    continue;
                };
                let (status, cuerpo) = if req.contains("GET /api/v1/health") {
                    ("200 OK", r#"{"ok":true}"#)
                } else if req.contains("GET /api/v1/downloads/aaaa") {
                    (
                        "200 OK",
                        r#"{"hash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":"libro.pdf","size_bytes":500,"completed_bytes":250,"clients":[{"ip":"198.51.100.7","port":4662,"client_software":"aMule 3.2.0"}]}"#,
                    )
                } else if req.contains("GET /api/v1/downloads/bbbb") {
                    ("404 Not Found", r#"{"code":"not_found"}"#)
                } else if req.contains("GET /api/v1/downloads?status=all") {
                    ("200 OK", r#"{"downloads":[]}"#)
                } else {
                    ("404 Not Found", r#"{}"#)
                };
                let _ = std::io::Write::write_all(
                    &mut sock,
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    )
                    .as_bytes(),
                );
            }
        });

        let hash_a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let hash_b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        let manager = con_ed2k_en(manager, port).await;
        manager
            .store()
            .alta(&Descarga {
                infohash: hash_a.to_string(),
                nombre: "libro.pdf".to_string(),
                motor: EngineKind::Amule,
                estado: EstadoDescarga::Descargando,
                progreso: 50.0,
                tamano: Some(500),
                ruta: None,
            })
            .expect("alta a");
        manager
            .store()
            .alta(&Descarga {
                infohash: hash_b.to_string(),
                nombre: "faltante.iso".to_string(),
                motor: EngineKind::Amule,
                estado: EstadoDescarga::Descargando,
                progreso: 25.0,
                tamano: Some(1000),
                ruta: None,
            })
            .expect("alta b");

        let det_a = manager.detalle(hash_a).await.expect("detalle a");
        assert_eq!(det_a.archivos.len(), 1);
        assert_eq!(det_a.archivos[0].ruta, Path::new("libro.pdf"));
        assert_eq!(det_a.archivos[0].tamano, 500);
        assert_eq!(det_a.archivos[0].bajado, 250);
        assert!(!det_a.archivos[0].prioritario);
        assert_eq!(det_a.pares.len(), 1);
        assert!(det_a.magnet.starts_with("ed2k://|file|libro.pdf|500|"));

        // Respaldo al store si la API falla/no encuentra la descarga.
        let det_b = manager.detalle(hash_b).await.expect("detalle b");
        assert_eq!(det_b.archivos.len(), 1);
        assert_eq!(det_b.archivos[0].ruta, Path::new("faltante.iso"));
        assert_eq!(det_b.archivos[0].tamano, 1000);
        assert_eq!(det_b.archivos[0].bajado, 250);
        assert!(det_b.pares.is_empty());
        assert!(det_b.magnet.starts_with("ed2k://|file|faltante.iso|1000|"));
    }

    #[tokio::test]
    async fn priorizar_archivo_errores_claros_y_cuarentena_en_rqbit_y_amule() {
        let base = std::env::temp_dir().join(format!(
            "undaload-manager-prio-cuarentena-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let descargas = base.join("descargas");
        let sesion = base.join("sesion");
        let origen = base.join("origen");
        let emisor_dir = base.join("emisor");
        let amule_dir = base.join("amule");
        std::fs::create_dir_all(&descargas).expect("descargas");
        std::fs::create_dir_all(&sesion).expect("sesion");
        std::fs::create_dir_all(&origen).expect("origen");
        std::fs::create_dir_all(&emisor_dir).expect("emisor_dir");
        std::fs::create_dir_all(&amule_dir).expect("amule_dir");

        // Errores claros en Directa y Amule.
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&descargas, &sesion);
        manager
            .store()
            .alta(&Descarga {
                infohash: "directa:111".to_string(),
                nombre: "doc.pdf".to_string(),
                motor: EngineKind::Directa,
                estado: EstadoDescarga::Descargando,
                progreso: 0.0,
                tamano: Some(10),
                ruta: None,
            })
            .expect("alta directa");
        manager
            .store()
            .alta(&Descarga {
                infohash: "cccccccccccccccccccccccccccccccc".to_string(),
                nombre: "script.sh".to_string(),
                motor: EngineKind::Amule,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(20),
                ruta: None,
            })
            .expect("alta amule");
        let err_dir = manager
            .priorizar_archivos("directa:111", &[0])
            .await
            .expect_err("directa rechaza");
        assert!(err_dir.to_string().contains("directas"), "{err_dir}");
        let err_am = manager
            .priorizar_archivos("cccccccccccccccccccccccccccccccc", &[0])
            .await
            .expect_err("amule rechaza");
        assert!(err_am.to_string().contains("aMule"), "{err_am}");

        // Cuarentena + sin +x en descarga completada de Amule.
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::PermissionsExt;
            let suya = descargas.join(crate::manager::CARPETA_ED2K);
            std::fs::create_dir_all(&suya).expect("carpeta de eD2k");
            let archivo_amule = suya.join("script.sh");
            std::fs::write(&archivo_amule, b"#!/bin/sh\necho x\n").expect("escribir amule");
            std::fs::set_permissions(&archivo_amule, std::fs::Permissions::from_mode(0o755))
                .expect("chmod amule");
            let fila_amule = Transferencia {
                infohash: "cccccccccccccccccccccccccccccccc".to_string(),
                nombre: "script.sh".to_string(),
                progreso: 100.0,
                estado: EstadoDescarga::Completada,
                tamano: Some(17),
                motor: EngineKind::Amule,
                velocidad: None,
                restante: None,
                ruta: None,
                subida: None,
                subido: None,
                pares: None,
                comprobando: false,
            };
            manager.asegurar_cuarentena_completadas(&[fila_amule]).await;
            let marca = crate::cuarentena::Cuarentena::nueva(&descargas)
                .marca(&archivo_amule)
                .expect("marca");
            assert!(marca.is_some_and(|m| m.starts_with("0083;") && m.ends_with(";undaload")));
            assert_eq!(
                std::fs::metadata(&archivo_amule)
                    .expect("meta")
                    .permissions()
                    .mode()
                    & 0o111,
                0
            );
        }

        // Cuarentena + sin +x en descarga completada de rqbit (y NO en compartición propia).
        let pack = origen.join("pack_q");
        std::fs::create_dir_all(&pack).expect("pack");
        std::fs::write(pack.join("a.bin"), vec![1u8; 8_000]).expect("a");
        std::fs::write(pack.join("b.bin"), vec![2u8; 8_000]).expect("b");
        let emisor = RqbitEngine::nueva_con_opciones(&emisor_dir, opciones_local_aislada())
            .await
            .expect("emisor");
        let addr_emisor = emisor.session().listen_addr().expect("addr");
        let comp = emisor
            .compartir(
                &pack,
                &sesion,
                OpcionesCompartir {
                    nombre: None,
                    trackers: vec![],
                    privado: false,
                    en_ed2k: true,
                    ..OpcionesCompartir::default()
                },
            )
            .await
            .expect("compartir");
        emisor
            .session()
            .get(crate::rqbit::hash_o_id(&comp.infohash).expect("id"))
            .expect("handle")
            .wait_until_completed()
            .await
            .expect("emisor ok");

        // Receptor con persistencia de prioridad en SQLite.
        let ruta_db = base.join("store.sqlite");
        let store1 = Store::abrir(&ruta_db).expect("store1");
        let manager1 =
            EngineManager::nueva(store1.clone()).con_rqbit_persistente(&descargas, &sesion);
        let rq1 = RqbitEngine::nueva_con_opciones(&descargas, opciones_local_aislada())
            .await
            .expect("rq1");
        *manager1.inner.rqbit_cache.write().await = Some(rq1.clone());

        let torrent_bytes = std::fs::read(&comp.torrent).expect("bytes");
        let hash = rq1
            .agregar_bytes_con_pausa(
                torrent_bytes.clone(),
                None,
                false,
                Some(vec![addr_emisor]),
                true,
            )
            .await
            .expect("agregar");
        store1
            .alta(&Descarga {
                infohash: hash.clone(),
                nombre: "pack_q".to_string(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Pausada,
                progreso: 0.0,
                tamano: Some(16_000),
                ruta: None,
            })
            .expect("alta rq");

        manager1
            .priorizar_archivos(&hash, &[1])
            .await
            .expect("priorizar");
        assert_eq!(
            store1.prioridad_archivo(&hash).expect("prio store"),
            Some((vec![1], None))
        );
        // Simulamos reinicio: un segundo gestor abre el mismo SQLite y restaura la prioridad.
        let store2 = Store::abrir(&ruta_db).expect("store2");
        let manager2 = EngineManager::nueva(store2).con_rqbit_persistente(&descargas, &sesion);
        let rq2 = RqbitEngine::nueva_con_opciones(&base.join("desc2"), opciones_local_aislada())
            .await
            .expect("rq2");
        rq2.agregar_bytes_con_pausa(torrent_bytes, None, false, Some(vec![addr_emisor]), true)
            .await
            .expect("reagregar");
        manager2.restaurar_prioridades_en(&rq2).await;
        *manager2.inner.rqbit_cache.write().await = Some(rq2.clone());
        let h2 = rq2
            .session()
            .get(crate::rqbit::hash_o_id(&hash).expect("id"))
            .expect("h2");
        let lim_init = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < lim_init {
            manager2.revisar_prioridades().await;
            if h2.only_files() == Some(vec![1]) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(h2.only_files(), Some(vec![1]));
        let det = manager2
            .detalle(&hash)
            .await
            .expect("detalle tras reinicio");
        assert!(!det.archivos[0].prioritario);
        assert!(det.archivos[1].prioritario);

        // Quitamos prioridad con None y dejamos completar para probar cuarentena de rqbit.
        manager2
            .priorizar_archivos(&hash, &[])
            .await
            .expect("quitar prioridad");
        assert!(
            manager2
                .store()
                .prioridad_archivo(&hash)
                .expect("sin prio")
                .is_none()
        );
        rq2.retomar(&hash).await.expect("retomar");
        let handle = rq2
            .session()
            .get(crate::rqbit::hash_o_id(&hash).expect("id"))
            .expect("h");
        tokio::time::timeout(Duration::from_secs(20), handle.wait_until_completed())
            .await
            .expect("timeout rq")
            .expect("ok rq");

        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::PermissionsExt;
            let a_path = base.join("desc2/pack_q/a.bin");
            let b_path = base.join("desc2/pack_q/b.bin");
            std::fs::set_permissions(&a_path, std::fs::Permissions::from_mode(0o755))
                .expect("chmod a");
            let fila_rq = Transferencia {
                infohash: hash.clone(),
                nombre: "pack_q".to_string(),
                progreso: 100.0,
                estado: EstadoDescarga::Completada,
                tamano: Some(16_000),
                motor: EngineKind::Rqbit,
                velocidad: None,
                restante: None,
                ruta: None,
                subida: None,
                subido: None,
                pares: None,
                comprobando: false,
            };
            manager2.asegurar_cuarentena_completadas(&[fila_rq]).await;
            let c = crate::cuarentena::Cuarentena::nueva(base.join("desc2/pack_q"));
            for p in [a_path, b_path] {
                let marca = c.marca(&p).expect("marca");
                assert!(marca.is_some_and(|m| m.starts_with("0083;") && m.ends_with(";undaload")));
                assert_eq!(
                    std::fs::metadata(&p).expect("meta").permissions().mode() & 0o111,
                    0
                );
            }
        }

        // Un archivo propio compartido NO debe recibir cuarentena ni perder +x.
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::PermissionsExt;
            let propio = origen.join("herramienta.sh");
            std::fs::write(&propio, b"#!/bin/sh\necho ok\n").expect("propio");
            std::fs::set_permissions(&propio, std::fs::Permissions::from_mode(0o755))
                .expect("chmod propio");
            let comp_p = manager2
                .compartir(
                    &propio,
                    OpcionesCompartir {
                        nombre: None,
                        trackers: vec![],
                        privado: true,
                        en_ed2k: true,
                        ..OpcionesCompartir::default()
                    },
                )
                .await
                .expect("compartir propio");
            let fila_p = Transferencia {
                infohash: comp_p.infohash.clone(),
                nombre: comp_p.nombre.clone(),
                progreso: 100.0,
                estado: EstadoDescarga::Completada,
                tamano: Some(comp_p.tamano),
                motor: EngineKind::Rqbit,
                velocidad: None,
                restante: None,
                ruta: Some(propio.clone()),
                subida: None,
                subido: None,
                pares: None,
                comprobando: false,
            };
            manager2.asegurar_cuarentena_completadas(&[fila_p]).await;
            assert_ne!(
                std::fs::metadata(&propio)
                    .expect("meta propio")
                    .permissions()
                    .mode()
                    & 0o100,
                0,
                "un archivo propio compartido no debe perder +x"
            );
            assert_eq!(
                crate::cuarentena::Cuarentena::nueva(&origen)
                    .marca(&propio)
                    .expect("marca propio"),
                None
            );
        }

        let _ = std::fs::remove_dir_all(&base);
    }
    /// Un torrent bajado, de tres archivos que comparten piezas, ya completo.
    pub(in crate::manager) async fn con_obra(base: &Path) -> (EngineManager, String, PathBuf) {
        // Todas las pruebas comparten la Papelera: cada obra, con sus nombres.
        static VECES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let vez = VECES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(base);
        let (bajadas, sesion) = (base.join("bajadas"), base.join("sesion"));
        let carpeta = bajadas.join("Obra");
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        std::fs::create_dir_all(&sesion).expect("sesion");
        for (i, mide) in [40_000_usize, 400_000, 40_000].into_iter().enumerate() {
            let nombre = format!("{i}-undaload-gestor-{}-{vez}.bin", std::process::id());
            let datos: Vec<u8> = (0..mide).map(|n| (n * (i + 3) % 251) as u8 + 1).collect();
            std::fs::write(carpeta.join(nombre), datos).expect("archivo");
        }
        let origen = carpeta.clone();
        let generado = tokio::task::spawn_blocking(move || {
            crate::compartir::construir_torrent(&origen, &OpcionesCompartir::default())
        })
        .await
        .expect("join")
        .expect("construir");
        let store = Store::abrir(&base.join("undaload.db")).expect("almacén");
        store
            .alta(&Descarga {
                infohash: generado.infohash.clone(),
                nombre: "Obra".to_string(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(480_000),
                ruta: Some(carpeta.to_string_lossy().into_owned()),
            })
            .expect("alta");
        let manager = EngineManager::nueva(store).con_rqbit_persistente(&bajadas, &sesion);
        manager
            .rqbit()
            .await
            .expect("motor")
            .agregar_bytes_eligiendo(generado.bytes, Some(&carpeta), true, None, false, None)
            .await
            .expect("alta en el motor");
        entera(&manager, &generado.infohash).await;
        (manager, generado.infohash, carpeta)
    }

    pub(in crate::manager) async fn entera(manager: &EngineManager, hash: &str) {
        for _ in 0..200 {
            let motor = manager.rqbit().await.expect("motor");
            if matches!(motor.progreso_bytes(hash), Some((h, t)) if h == t && t > 0)
                && !motor.listar()[0].comprobando
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no se completa");
    }

    fn quien_queda(detalle: &Detalle) -> Vec<(bool, bool)> {
        let archivos = detalle.archivos.iter();
        archivos
            .map(|a| (a.elegido, a.recuperable.is_some()))
            .collect()
    }

    #[tokio::test]
    async fn si_no_se_puede_quitar_un_archivo_todo_queda_como_estaba() {
        let base = std::env::temp_dir().join(format!("undaload-quitar-no-{}", std::process::id()));
        let (manager, hash, carpeta) = con_obra(&base).await;
        let grande = manager.detalle(&hash).await.expect("detalle").archivos[1].clone();
        let ruta = carpeta.join(&grande.ruta);
        let antes = std::fs::read(&ruta).expect("leer");
        let marcar = |marca: &str| {
            let fin = std::process::Command::new("/usr/bin/chflags")
                .arg(marca)
                .arg(&ruta)
                .status();
            assert!(fin.expect("chflags").success());
        };
        // Bloqueado en el Finder: macOS no deja llevarlo a la Papelera.
        marcar("uchg");
        let fin = manager.quitar_archivo(&hash, 1).await;
        marcar("nouchg");
        fin.expect_err("está bloqueado");
        assert!(std::fs::read(&ruta).expect("leer") == antes);
        assert_eq!(std::fs::read_dir(&carpeta).expect("carpeta").count(), 3);
        entera(&manager, &hash).await;
        let despues = manager.detalle(&hash).await.expect("detalle");
        assert_eq!(quien_queda(&despues), [(true, true); 3]);
        assert_eq!(despues.archivos[1], grande);
        assert!(!manager.rqbit().await.expect("motor").listar()[0].comprobando);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn un_archivo_quitado_sigue_quitado_aunque_se_rehaga_la_sesion() {
        let base = std::env::temp_dir().join(format!("undaload-quitar-si-{}", std::process::id()));
        let (manager, hash, carpeta) = con_obra(&base).await;
        manager.store().olvidar_analisis(&hash).expect("análisis");
        let grande = manager.detalle(&hash).await.expect("detalle").archivos[1].clone();
        assert!(grande.recuperable.is_some_and(|b| b > 300_000));
        manager.quitar_archivo(&hash, 1).await.expect("quitar");
        let papelera = crate::salud::basura::papelera();
        std::fs::remove_file(papelera.join(&grande.ruta)).expect("estaba en la Papelera");
        let queda = [(true, true), (false, false), (true, true)];
        let detalle = manager.detalle(&hash).await.expect("detalle");
        assert_eq!(quien_queda(&detalle), queda);
        assert_eq!(
            manager.store().seleccion(&hash).expect("leer"),
            Some(vec![0, 2])
        );
        manager
            .quitar_archivo(&hash, 1)
            .await
            .expect_err("ya no está");
        manager
            .quitar_archivo(&hash, 9)
            .await
            .expect_err("no existe");

        // El análisis no se detiene en lo que queda de él.
        let restos = carpeta.join(&grande.ruta).metadata().expect("resto");
        assert!(crate::restos::es_resto(&restos));

        std::fs::write(base.join("sesion/session.json"), b"{roto").expect("romper");
        assert!(manager.reparar().await.iter().any(|a| a.arreglada));
        entera(&manager, &hash).await;
        let detalle = manager.detalle(&hash).await.expect("detalle");
        assert_eq!(quien_queda(&detalle), queda);

        // Al quitarlo entero, el resto no va a la Papelera: se borra.
        let movidas = manager
            .quitar_con_archivos(&hash)
            .await
            .expect("quitar todo");
        assert_eq!(movidas.len(), 2);
        assert!(!carpeta.exists());
        for m in movidas {
            let _ = std::fs::remove_file(papelera.join(m.file_name().expect("nombre")));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Tirar entero uno del que ya se había quitado un archivo. Si falla a mitad, el resto oculto sigue
    /// en su sitio, que es de donde comparte el motor; al repetir se borra y no va a la Papelera.
    #[tokio::test]
    async fn el_resto_de_un_archivo_aguanta_una_papelera_a_medias() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("undaload-resto-pap-{}", std::process::id()));
        let (manager, hash, carpeta) = con_obra(&base).await;
        manager.quitar_archivo(&hash, 1).await.expect("quitar uno");
        let papelera = crate::salud::basura::papelera();
        let archivos = manager.detalle(&hash).await.expect("detalle").archivos;
        let rutas: Vec<PathBuf> = archivos.iter().map(|a| carpeta.join(&a.ruta)).collect();
        let _ = std::fs::remove_file(papelera.join(&archivos[1].ruta));
        let es_resto = || {
            rutas[1]
                .symlink_metadata()
                .is_ok_and(|m| crate::restos::es_resto(&m))
        };
        assert!(es_resto());

        // Nada se puede mover: todo sigue igual y compartiendo.
        std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        let error = manager.quitar_con_archivos(&hash).await.expect_err("nada");
        std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert!(
            error.to_string().starts_with("No se ha movido nada"),
            "{error}"
        );
        assert!(es_resto() && rutas[0].exists() && rutas[2].exists());
        let estado = manager.rqbit().await.expect("motor").listar()[0].estado;
        assert_ne!(estado, EstadoDescarga::Pausada);

        // Uno está bloqueado en el Finder: se mueve el otro y nada más.
        let bloquear = |como: &str| {
            let fin = std::process::Command::new("/usr/bin/chflags")
                .arg(como)
                .arg(&rutas[2])
                .status();
            assert!(fin.expect("chflags").success());
        };
        bloquear("uchg");
        let error = manager.quitar_con_archivos(&hash).await.expect_err("parte");
        bloquear("nouchg");
        let error = error.to_string();
        assert!(
            error.starts_with("Solo 1 de 2"),
            "el resto no cuenta: {error}"
        );
        assert!(es_resto() && !rutas[0].exists() && rutas[2].exists());
        assert!(manager.store().obtener(&hash).expect("leer").is_some());

        let movidas = manager.quitar_con_archivos(&hash).await.expect("repetir");
        assert_eq!(movidas.len(), 1);
        assert!(!carpeta.exists(), "sin resto ni carpeta");
        assert!(!papelera.join(&archivos[1].ruta).exists());
        for a in [&archivos[0], &archivos[2]] {
            std::fs::remove_file(papelera.join(&a.ruta)).expect("estaba en la Papelera");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// El archivo quitado y el nombre de la carpeta dejan en la base también se rescata: con ella y la sesión
    /// rotas a la vez, el archivo quitado sigue quitado.
    #[tokio::test]
    async fn lo_quitado_y_su_nombre_sobreviven_a_una_base_rota() {
        use crate::store::{Apertura, Vista};
        let base = std::env::temp_dir().join(format!("undaload-resto-base-{}", std::process::id()));
        let (manager, hash, carpeta) = con_obra(&base).await;
        manager.quitar_archivo(&hash, 1).await.expect("quitar uno");
        let suyo = &manager.detalle(&hash).await.expect("detalle").archivos[1].ruta;
        let papelera = crate::salud::basura::papelera();
        let _ = std::fs::remove_file(papelera.join(suyo));
        let store = manager.store();
        store.guardar_nombre(&hash, "Mi obra").expect("nombre");
        let en = |segundo| Vista {
            segundo,
            retraso: 0.0,
        };
        for segundo in [10.0, 20.0] {
            store
                .guardar_vista(&hash, 0, en(segundo), store.siguiente_orden())
                .expect("vista");
        }
        let ultimo = store.siguiente_orden();
        manager.cerrar().await;
        drop(manager);
        let db = base.join("undaload.db");
        let mut bytes = std::fs::read(&db).expect("base");
        bytes[..100].fill(0);
        std::fs::write(&db, bytes).expect("dañar");
        std::fs::write(base.join("sesion/session.json"), "{roto").expect("romper");

        let (store, apertura) = Store::abrir_reparando(&db).expect("abrir");
        assert!(matches!(apertura, Apertura::Reparada(r) if r.filas > 3));
        let ajustes = store.ajustes_torrent(&hash).expect("ajustes");
        assert_eq!(ajustes.nombre.as_deref(), Some("Mi obra"));
        assert_eq!(store.seleccion(&hash).expect("leer"), Some(vec![0, 2]));
        assert_eq!(store.vista(&hash, 0).expect("leer"), Some(en(20.0)));
        assert!(store.siguiente_orden() >= ultimo, "lo de ahora va detrás");
        // Y también si se rehace con la app abierta.
        let antes = store.siguiente_orden();
        store.recuperar_base().expect("rehacer");
        assert!(store.siguiente_orden() > antes);

        let manager = EngineManager::nueva(store)
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"));
        assert!(manager.reparar().await.iter().any(|a| a.arreglada));
        entera(&manager, &hash).await;
        let detalle = manager.detalle(&hash).await.expect("detalle");
        assert_eq!(
            quien_queda(&detalle),
            [(true, true), (false, false), (true, true)]
        );
        assert!(carpeta.exists());
        manager.cerrar().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}
