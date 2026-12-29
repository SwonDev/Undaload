//! Pausar, retomar y quitar una descarga de cualquier motor.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use super::EngineManager;
use super::tanda::Tanda;
use crate::Result;
use crate::control::TipoContenido;
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::salud;
use crate::store::Descarga;
use crate::store::carpetas::es_recibida;

impl EngineManager {
    pub(super) async fn pausar_en_motor(&self, infohash: &str) -> Result<()> {
        let motor = self.motor_de(infohash).await?;
        match motor {
            EngineKind::Rqbit => {
                let motor = self.rqbit().await?;
                self.apuntar_la_gente(&motor, Some(infohash));
                motor.pausar(infohash).await
            }
            EngineKind::Amule => self.amule_cliente().await?.pausar(infohash).await,
            EngineKind::Directa => {
                let dir = self
                    .directas_instancia()
                    .ok_or("descargas directas no configuradas")?;
                dir.pausar(infohash)
            }
            EngineKind::Video => self.videos_configurados()?.pausar(infohash),
        }
    }

    pub(super) async fn retomar_en_motor(&self, infohash: &str) -> Result<()> {
        // Sin lo que se apartó no está entera: volvería a bajarlo y a compartirlo.
        if self.tiene_malware(infohash)? {
            return Err("el análisis encontró malware en esta descarga: no se continúa".into());
        }
        let motor = self.motor_de(infohash).await?;
        match motor {
            EngineKind::Rqbit => self.rqbit().await?.retomar(infohash).await,
            EngineKind::Amule => {
                let cliente = self.amule_cliente().await?;
                let suya = |t: &Transferencia| t.infohash == infohash;
                if cliente.listar().await?.iter().any(suya) {
                    return cliente.retomar(infohash).await;
                }
                self.pedir_otra_vez_a_ed2k(infohash).await
            }
            EngineKind::Directa => {
                let dir = self
                    .directas_instancia()
                    .ok_or("descargas directas no configuradas")?;
                dir.con_interfaz(self.salida_de_la_app());
                dir.retomar(infohash)
            }
            EngineKind::Video => self.videos_configurados()?.retomar(infohash),
        }
    }

    /// aMule ya no la tiene: se le vuelve a dar, para la misma carpeta.
    pub(super) async fn pedir_otra_vez_a_ed2k(&self, infohash: &str) -> Result<()> {
        let d = self.inner.store.obtener(infohash)?;
        let d = d.ok_or("eD2k ya no la tiene. Búscala y vuelve a pedirla")?;
        let enlace = self
            .enlace_de(&d)?
            .ok_or("eD2k ya no la tiene. Búscala y vuelve a pedirla")?;
        // La suya puede no existir: se crea cuando le llega algo.
        let vale = |r: &&Path| {
            r.is_dir()
                || r.ends_with(super::CARPETA_ED2K) && crate::salud::volumen_ausente(r).is_none()
        };
        let guardada = d.ruta.as_deref().map(Path::new).filter(vale);
        let (_, categoria) = self.donde_acaba_en_ed2k(guardada).await?;
        self.amule_cliente()
            .await?
            .agregar(&enlace, categoria)
            .await?;
        self.la_tiene_amule(infohash);
        Ok(())
    }

    /// Con qué pedirle a aMule una suya: el enlace con el que se pidió o, de las de antes de guardarlo, uno
    /// hecho con lo que se sabe. Nada si no se sabe ni cuánto ocupa.
    pub(super) fn enlace_de(&self, d: &Descarga) -> Result<Option<String>> {
        if let Some(enlace) = self.inner.store.enlace_de_ed2k(&d.infohash)? {
            return Ok(Some(enlace));
        }
        if let Some(tamano) = d.tamano.filter(|t| *t > 0) {
            let enlace = crate::amule::construir_enlace_ed2k(&d.nombre, tamano, &d.infohash);
            return Ok(Some(enlace));
        }
        let del_recibo = self
            .inner
            .store
            .recibo(&d.infohash)?
            .and_then(|r| r.archivo);
        Ok(del_recibo.filter(|e| {
            crate::amule::Ed2kLink::parse(e).is_ok_and(|l| l.hash == d.infohash && l.tamano > 0)
        }))
    }

    /// Olvida lo que aMule lleva de una que no puede leer y se la vuelve a pedir desde cero.
    ///
    /// # Errors
    /// Si aMule no la suelta, sigue como estaba; si la suelta y no la vuelve a coger, continuarla se la da otra
    /// vez.
    pub async fn pedir_de_nuevo(&self, infohash: &str) -> Result<()> {
        // Sin saber cuánto ocupa no hay enlace que darle: se mira antes de quitar nada.
        let suya = self.inner.store.obtener(infohash)?;
        if suya
            .map(|d| self.enlace_de(&d))
            .transpose()?
            .flatten()
            .is_none()
        {
            return Err("no se sabe cuánto ocupa. Búscala y vuelve a pedirla".into());
        }
        // Mientras la tenga en su lista, volver a dársela no hace nada.
        self.amule_cliente().await?.quitar(infohash).await?;
        self.pedir_otra_vez_a_ed2k(infohash).await?;
        self.inner
            .store
            .actualizar(infohash, EstadoDescarga::Descargando, 0.0)?;
        Ok(())
    }

    /// Saca una descarga de la cola y dice qué turno tenía.
    pub(super) fn sacar_de_la_cola(&self, infohash: &str) -> Option<usize> {
        let mut cola = self
            .inner
            .cola
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        cola.sin_pares_desde.remove(infohash);
        let turno = cola.orden.iter().position(|h| h == infohash)?;
        cola.orden.remove(turno);
        Some(turno)
    }

    fn devolver_a_la_cola(&self, infohash: &str, turno: Option<usize>) {
        let Some(turno) = turno else {
            return;
        };
        let mut cola = self
            .inner
            .cola
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let turno = turno.min(cola.orden.len());
        cola.orden.insert(turno, infohash.to_owned());
    }

    pub(super) fn anotar_estado(&self, infohash: &str, estado: EstadoDescarga) -> Result<()> {
        let progreso = self
            .inner
            .store
            .obtener(infohash)?
            .map_or(0.0, |d| d.progreso);
        self.inner.store.actualizar(infohash, estado, progreso)
    }

    /// Pausa la descarga registrada (despacho por el motor del store).
    ///
    /// # Errors
    /// Si el motor no la pausa o no se puede guardar. Sin pausa, conserva su turno.
    pub async fn pausar(&self, infohash: &str) -> Result<()> {
        let turno = self.sacar_de_la_cola(infohash);
        if let Err(e) = self.pausar_en_motor(infohash).await {
            if self.en_marcha(infohash).await != Some(false) {
                self.devolver_a_la_cola(infohash, turno);
            }
            return Err(e);
        }
        self.ya_no_espera_sitio(infohash);
        self.ya_no_espera_turno(infohash);
        let anotada = self.anotar_estado(infohash, EstadoDescarga::Pausada);
        self.promover_cola().await;
        anotada
    }

    /// Retoma la descarga registrada.
    ///
    /// # Errors
    /// Si el motor no la retoma o no se puede guardar. Sin retomarla, conserva su turno.
    pub async fn retomar(&self, infohash: &str) -> Result<()> {
        if self.parada_por_tocarla(infohash) {
            // Se paró para preguntar, y esta es la respuesta.
            self.pedir_el_original(infohash).await?;
            return self.anotar_estado(infohash, EstadoDescarga::Descargando);
        }
        // Si es fuera de hora, quien la pone en marcha a mano quiere que baje ya.
        self.cola().fuera_de_hora.insert(infohash.to_owned());
        let turno = self.sacar_de_la_cola(infohash);
        if let Err(e) = self.retomar_en_motor(infohash).await {
            if self.en_marcha(infohash).await != Some(true) {
                self.devolver_a_la_cola(infohash, turno);
            }
            return Err(e);
        }
        self.ya_no_espera_sitio(infohash);
        self.ya_no_espera_turno(infohash);
        // Una terminada solo vuelve a compartirse.
        let terminada = self
            .inner
            .store
            .obtener(infohash)?
            .is_some_and(|d| d.terminada());
        self.anotar_estado(
            infohash,
            if terminada {
                EstadoDescarga::Completada
            } else {
                EstadoDescarga::Descargando
            },
        )
    }

    /// Quita la descarga del engine y la del store (conserva los archivos en disco).
    pub async fn quitar(&self, infohash: &str) -> Result<()> {
        self.quitar_en(infohash, &Tanda::default()).await
    }

    pub(super) async fn quitar_en(&self, infohash: &str, tanda: &Tanda) -> Result<()> {
        let motor = self.motor_de(infohash).await?;
        match motor {
            // De una versión anterior puede quedar uno que ya no esté en la sesión.
            EngineKind::Rqbit => 'torrent: {
                let motor = match self.rqbit().await {
                    Ok(motor) => motor,
                    // Con la VPN caída no hay motor, pero una terminada ya no lo necesita: sale de la lista
                    // ahora, y de su sesión en cuanto se abra.
                    Err(e) => {
                        if !self.consta_terminada(infohash)? {
                            return Err(e);
                        }
                        self.inner.store.quitar_al_abrir(infohash)?;
                        break 'torrent;
                    }
                };
                if motor.progreso_bytes(infohash).is_some() {
                    let archivos = motor.rutas_archivos(infohash).map(|(_, r)| r);
                    motor.quitar(infohash).await?;
                    // Lo oculto de los que se quitaron de uno en uno solo servía para compartir.
                    for ruta in archivos.unwrap_or_default() {
                        if es_resto(&ruta) {
                            let _ = std::fs::remove_file(ruta);
                        }
                    }
                }
            }
            // Con eD2k apagado, una terminada ya no está en aMule: al cerrarse vacía su lista.
            EngineKind::Amule if self.ed2k_apagado_y_terminada(infohash).await? => {}
            EngineKind::Amule => {
                let cliente = self.amule_cliente().await.map_err(
                    |_| "eD2k está apagado y guarda lo que lleva descargado. Enciéndelo para quitarla",
                )?;
                // Quizá se quitó ya y falló lo que venía después.
                let esta = |filas: Vec<Transferencia>| filas.iter().any(|t| t.infohash == infohash);
                let consta = match tanda.sabida(motor, infohash) {
                    Some(suya) => suya.is_some(),
                    None => esta(cliente.listar().await?),
                };
                if consta && let Err(e) = cliente.quitar(infohash).await {
                    // Pudo irse sola desde que se preguntó por todas.
                    if tanda.sabida(motor, infohash).is_none() || esta(cliente.listar().await?) {
                        return Err(e);
                    }
                }
            }
            EngineKind::Directa => {
                let dir = self
                    .directas_instancia()
                    .ok_or("descargas directas no configuradas")?;
                dir.quitar(infohash, false).await?;
            }
            EngineKind::Video => {
                self.videos_configurados()?.quitar(infohash, false).await?;
            }
        }
        {
            let mut cola = self
                .inner
                .cola
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            cola.orden.retain(|h| h != infohash);
            cola.sin_pares_desde.remove(infohash);
        }
        self.limpiar_compartido_ed2k(infohash).await;
        self.inner.cuarentenados.lock().await.remove(infohash);
        self.inner.store.quitar(infohash)?;
        self.olvidar_la_gente(infohash);
        self.ya_no_espera_sitio(infohash);
        self.ya_no_espera_turno(infohash);
        if !tanda.va_con_otras() {
            self.promover_cola().await;
        }
        Ok(())
    }

    /// Envía lo descargado a la **Papelera de macOS** (nunca borra permanentemente) y después quita la
    /// descarga del motor y del registro. Solo toca rutas comprobadas dentro de la carpeta de
    /// descargas. Devuelve las rutas movidas a la Papelera.
    ///
    /// # Errors
    /// Si es algo que la persona comparte suyo o no se puede mover. La descarga conserva su ficha, en pausa si se movió una parte, y la
    /// orden se puede repetir.
    pub async fn quitar_con_archivos(&self, infohash: &str) -> Result<Vec<PathBuf>> {
        self.quitar_con_archivos_en(infohash, &Tanda::default())
            .await
    }

    pub(super) async fn quitar_con_archivos_en(
        &self,
        infohash: &str,
        tanda: &Tanda,
    ) -> Result<Vec<PathBuf>> {
        // El recibo se va con lo que acompaña: se mira antes, porque quitar lo olvida.
        let recibo = self.inner.store.recibo(infohash)?.and_then(|r| r.escrito);
        let mut movidas = self.quitar_y_tirar(infohash, tanda).await?;
        if let Some(texto) = recibo.filter(|r| r.is_file())
            && let Some(carpeta) = texto.parent()
        {
            movidas.extend(salud::mover_a_papelera(
                std::slice::from_ref(&texto),
                carpeta,
            )?);
        }
        Ok(movidas)
    }

    async fn quitar_y_tirar(&self, infohash: &str, tanda: &Tanda) -> Result<Vec<PathBuf>> {
        if self.inner.store.es_compartido_propio(infohash)? {
            return Err(
                "es algo tuyo que compartes: puedes dejar de compartirlo, y se queda donde está"
                    .into(),
            );
        }
        let motor = self.motor_de(infohash).await?;
        let registro = self.inner.store.obtener(infohash)?;
        if motor == EngineKind::Rqbit
            && let Err(e) = self.rqbit().await
        {
            return match registro.filter(Descarga::terminada) {
                Some(d) => self.tirar_sin_motor(&d, tanda).await,
                None => Err(e),
            };
        }
        if matches!(motor, EngineKind::Directa | EngineKind::Video) {
            let mut movidas = if motor == EngineKind::Directa {
                self.directas_instancia()
                    .ok_or("descargas directas no configuradas")?
                    .quitar(infohash, true)
                    .await?
            } else {
                self.videos_configurados()?.quitar(infohash, true).await?
            };
            // Una de una versión anterior puede no estar ya en su motor: queda su archivo. Lo que ha dado otra
            // persona nunca lo estuvo, y tiene una carpeta para ello solo.
            let suelta = registro
                .and_then(|d| d.ruta)
                .map(PathBuf::from)
                .filter(|r| r.is_file() || es_recibida(infohash) && r.is_dir());
            if let Some(ruta) = suelta
                && let Some(carpeta) = ruta.parent()
            {
                movidas.extend(salud::mover_a_papelera(
                    std::slice::from_ref(&ruta),
                    carpeta,
                )?);
            }
            // Ya no está en el motor: esto retira la cola, el registro y los avisos.
            self.quitar_tras_mover(infohash, &movidas, tanda).await?;
            self.retirar_categorias_tras(&movidas, tanda);
            return Ok(movidas);
        }
        let base_permitida = self
            .inner
            .rqbit_carpeta
            .clone()
            .ok_or("no hay carpeta de descargas configurada para comprobar las rutas")?;

        // Se mira antes de quitarlo del motor, que es quien lo sabe.
        let suya = if motor == EngineKind::Rqbit {
            self.rqbit().await?.carpeta_exclusiva(infohash).filter(|c| {
                *c != base_permitida
                    && !TipoContenido::TODOS
                        .iter()
                        .any(|t| *c == base_permitida.join(t.nombre_carpeta()))
            })
        } else {
            None
        };

        // Que conteste también dice que después se podrá quitar de él.
        let fila = if motor == EngineKind::Amule && self.ed2k_apagado_y_terminada(infohash).await? {
            None
        } else {
            tanda.fila(self, motor, infohash).await?
        };
        // Lo guardado en el registro puede ser la carpeta que se eligió, con lo de otras descargas.
        let registrada = || {
            let registro = registro.as_ref()?;
            let ruta = PathBuf::from(registro.ruta.as_deref()?);
            let suya = ruta.file_name().is_some_and(|n| *n == *registro.nombre);
            (suya || !ruta.is_dir()).then_some(ruta)
        };
        let (carpeta_descarga, rutas_objetivo) = match motor {
            EngineKind::Rqbit => {
                let rq = self.rqbit().await?;
                match rq.rutas_archivos(infohash) {
                    Ok((salida, archivos)) => {
                        let base = if salida.starts_with(&base_permitida) {
                            base_permitida.clone()
                        } else {
                            salida
                        };
                        (base, archivos)
                    }
                    Err(_) => {
                        // Si su carpeta se llama como la obra podría ser de la persona: solo lo que consta suyo.
                        let suyos = || {
                            let hay = self.archivos_en_el_disco(infohash).unwrap_or_default();
                            let rutas = hay.into_iter().map(|a| a.ruta);
                            rutas.filter(|r| r.starts_with(&base_permitida)).collect()
                        };
                        let rutas = registrada().map_or_else(suyos, |r| vec![r]);
                        (base_permitida.clone(), rutas)
                    }
                }
            }
            _ => {
                let terminado = fila
                    .as_ref()
                    .map(|f| f.estado == EstadoDescarga::Completada)
                    .or(registro
                        .as_ref()
                        .map(|d| d.estado == EstadoDescarga::Completada))
                    == Some(true);
                let nombre = fila
                    .as_ref()
                    .map(|f| &f.nombre)
                    .or(registro.as_ref().map(|d| &d.nombre));
                let tamano = fila
                    .as_ref()
                    .and_then(|f| f.tamano)
                    .or(registro.as_ref().and_then(|d| d.tamano));
                let esperados = nombre
                    .filter(|_| terminado)
                    .map(|n| self.archivos_de_ed2k(registro.as_ref(), n))
                    .transpose()?
                    .unwrap_or_default();
                let huella = infohash.to_owned();
                // La app ya comprobó cuál era cuando terminó: si no ha cambiado, no se vuelve a leer entero.
                let sabido = esperados
                    .iter()
                    .find(|r| self.es_el_comprobado(infohash, r).unwrap_or(false))
                    .cloned();
                let archivo = tokio::task::spawn_blocking(move || {
                    if sabido.is_some() {
                        return Ok(sabido);
                    }
                    let mut fallo = Ok(None);
                    for esperado in &esperados {
                        match el_de_la_huella(esperado, tamano, &huella) {
                            Ok(Some(ruta)) => return Ok(Some(ruta)),
                            Ok(None) => {}
                            Err(e) => fallo = Err(e),
                        }
                    }
                    fallo
                })
                .await??;
                let carpeta = archivo
                    .as_deref()
                    .filter(|a| !a.starts_with(&base_permitida))
                    .and_then(Path::parent)
                    .map_or_else(|| base_permitida.clone(), Path::to_path_buf);
                (carpeta, archivo.into_iter().collect())
            }
        };

        // Validamos antes de quitar del motor para no perder la referencia ante una ruta insegura.
        let mut seguras = Vec::new();
        for ruta in &rutas_objetivo {
            if salud::sigue_en_disco(ruta)? {
                seguras.push(salud::ruta_segura_dentro_de(ruta, &carpeta_descarga)?);
            }
        }

        // Esos los borra `quitar`: en la Papelera no le servirían a nadie.
        seguras.retain(|r| !es_resto(r));

        // Lo que usa otro torrent de la lista no se toca: se quedaría sin su archivo.
        if motor == EngineKind::Rqbit {
            let rq = self.rqbit().await?;
            let de_otro = rq.tambien_de_otro(infohash, &rutas_objetivo, &tanda.se_tiran);
            if !de_otro.is_empty() {
                let mut dejados = Vec::new();
                for ruta in &de_otro {
                    if let Ok(segura) = salud::ruta_segura_dentro_de(ruta, &carpeta_descarga) {
                        seguras.retain(|r| *r != segura);
                    }
                    dejados.push(ruta.clone());
                }
                tanda.dejar(infohash, dejados);
            }
        }

        // Mientras se mueven, el motor no puede tenerlos en uso.
        // Los motores rechazan pausar uno en error, y aMule, uno terminado: esos ya no escriben.
        let activa = fila.as_ref().is_some_and(|t| match t.estado {
            EstadoDescarga::Descargando | EstadoDescarga::EnCola => true,
            EstadoDescarga::Completada => motor == EngineKind::Rqbit,
            EstadoDescarga::Pausada | EstadoDescarga::Error => false,
        });
        if activa && !seguras.is_empty() {
            self.pausar_en_motor(infohash).await?;
        }
        let movidas = match salud::mover_a_papelera(&seguras, &carpeta_descarga) {
            Ok(movidas) => movidas,
            Err(e) => {
                // Si se retomara, volvería a bajar lo que ya está en la Papelera.
                let (orden, debe_quedar_en_marcha, si_no) = if salud::se_movio_algo(e.as_ref()) {
                    (
                        self.pausar(infohash).await,
                        false,
                        "Tampoco se ha podido pausar: páusala tú",
                    )
                } else if activa {
                    (
                        self.retomar_en_motor(infohash).await,
                        true,
                        "Se ha quedado en pausa",
                    )
                } else {
                    (Ok(()), false, "")
                };
                // Hay motores que rechazan la orden aunque ya estén como se pedía.
                let no_ha_quedado =
                    orden.is_err() && self.en_marcha(infohash).await != Some(debe_quedar_en_marcha);
                return Err(if no_ha_quedado {
                    format!("{}. {si_no}", crate::fallos::frase(e.as_ref())).into()
                } else {
                    e
                });
            }
        };
        // Quita del motor SIN pedir delete_files: solo la Papelera de macOS toca los archivos.
        self.quitar_tras_mover(infohash, &movidas, tanda).await?;
        if let Some(suya) = suya {
            retirar_carpetas_vacias(&suya);
        }
        if motor == EngineKind::Amule {
            // La de eD2k de un apartado se va con lo último que hubiera en ella.
            let suyas = movidas.iter().filter_map(|m| m.parent());
            let suyas = suyas.map(Path::to_path_buf).collect();
            drop(self.sin_carpetas_vacias(suyas));
        }
        self.retirar_categorias_tras(&movidas, tanda);
        Ok(movidas)
    }

    fn consta_terminada(&self, infohash: &str) -> Result<bool> {
        let d = self.inner.store.obtener(infohash)?;
        Ok(d.is_some_and(|d| d.terminada()))
    }

    /// Los archivos de un torrent terminado, a la Papelera, aunque su motor no arranque: están en el disco.
    async fn tirar_sin_motor(&self, d: &Descarga, tanda: &Tanda) -> Result<Vec<PathBuf>> {
        let rutas: Vec<PathBuf> = match self.archivos_en_el_disco(&d.infohash) {
            Ok(archivos) => archivos.into_iter().map(|a| a.ruta).collect(),
            Err(e) if d.ruta.as_deref().is_some_and(|r| Path::new(r).exists()) => return Err(e),
            Err(_) => Vec::new(),
        };
        let ruta = d.ruta.as_deref().map(Path::new);
        let suya = ruta.filter(|r| r.is_dir() && crate::rqbit::es_su_carpeta(r, &d.nombre));
        let carpeta = ruta
            .and_then(|r| if r.is_dir() { Some(r) } else { r.parent() })
            .unwrap_or(Path::new("/"));
        let movidas = salud::mover_a_papelera(&rutas, carpeta)?;
        self.quitar_tras_mover(&d.infohash, &movidas, tanda).await?;
        if let Some(suya) = suya {
            retirar_carpetas_vacias(suya);
        }
        Ok(movidas)
    }

    /// Lo que se quitó de la lista mientras su motor no arrancaba.
    pub(super) async fn acabar_de_quitar(&self, motor: &crate::rqbit::RqbitEngine) {
        for infohash in self.inner.store.por_quitar().unwrap_or_default() {
            if motor.progreso_bytes(&infohash).is_none() || motor.quitar(&infohash).await.is_ok() {
                // Si no se borra, la próxima vez ya no estará en la sesión.
                let _ = self.inner.store.ya_quitada(&infohash);
            }
        }
    }

    async fn ed2k_apagado_y_terminada(&self, infohash: &str) -> Result<bool> {
        if self.inner.amule_cliente.lock().await.is_some() {
            return Ok(false);
        }
        let d = self.inner.store.obtener(infohash)?;
        Ok(d.is_some_and(|d| d.estado == EstadoDescarga::Completada))
    }

    async fn quitar_tras_mover(
        &self,
        infohash: &str,
        movidas: &[PathBuf],
        tanda: &Tanda,
    ) -> Result<()> {
        self.quitar_en(infohash, tanda).await.map_err(|e| {
            if movidas.is_empty() {
                return e;
            }
            format!(
                "Los archivos ya están en la Papelera, pero la descarga no se ha podido quitar de la \
                 lista: {}. Vuelve a quitarla",
                crate::fallos::causa(&e)
            )
            .into()
        })
    }

    /// Motor de una descarga: el registrado o, si se añadió desde el propio programa, el que la
    /// tenga en su lista.
    pub(super) async fn motor_de(&self, infohash: &str) -> Result<EngineKind> {
        if let Some(descarga) = self.inner.store.obtener(infohash)? {
            return Ok(descarga.motor);
        }
        for motor in self.disponibles().await {
            let Ok(filas) = self.listar_de(motor).await else {
                continue;
            };
            if filas.iter().any(|fila| fila.infohash == infohash) {
                return Ok(motor);
            }
        }
        Err("esa descarga ya no está en la lista".into())
    }
}

fn es_resto(ruta: &Path) -> bool {
    ruta.symlink_metadata()
        .is_ok_and(|m| crate::restos::es_resto(&m))
}

/// `esperado`, si está, y los de su carpeta que miden lo mismo: aMule cambia el nombre si está cogido.
pub(super) fn parecidos(esperado: &Path, tamano: Option<u64>) -> Result<Vec<PathBuf>> {
    let mut candidatos = Vec::new();
    if salud::sigue_en_disco(esperado)? {
        candidatos.push(esperado.to_path_buf());
    }
    if let (Some(tamano), Some(carpeta)) = (tamano, esperado.parent()) {
        let entradas = match std::fs::read_dir(carpeta) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(candidatos),
            Err(e) => {
                let causa = crate::fallos::causa(&e);
                return Err(format!("No se puede leer {}: {causa}", carpeta.display()).into());
            }
        };
        for entrada in entradas {
            let entrada = entrada?;
            let ruta = entrada.path();
            // `metadata` de la entrada no sigue enlaces.
            let cuadra = entrada
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() == tamano);
            if cuadra && ruta != esperado {
                candidatos.push(ruta);
            }
        }
    }
    Ok(candidatos)
}

/// El archivo que dejó aMule: `esperado` o, si ese nombre ya estaba cogido, otro de su carpeta. Lo dice
/// la huella eD2k; el nombre solo podría ser el de un archivo de la persona. Nada si ya no está.
///
/// # Errors
/// Si hay alguno que podría ser y no lo es: no se toca ninguno.
pub(super) fn el_de_la_huella(
    esperado: &Path,
    tamano: Option<u64>,
    huella: &str,
) -> Result<Option<PathBuf>> {
    let candidatos = parecidos(esperado, tamano)?;
    for ruta in &candidatos {
        let puede = ruta
            .metadata()
            .is_ok_and(|m| m.is_file() && tamano.is_none_or(|t| m.len() == t));
        if puede && crate::compartir::hash_ed2k(ruta)?.eq_ignore_ascii_case(huella) {
            return Ok(Some(ruta.clone()));
        }
    }
    if candidatos.is_empty() {
        return Ok(None);
    }
    Err(format!(
        "En la carpeta no hay ningún archivo que sea el de esta descarga: «{}» es otro, y no lo he \
         tocado. Puedes quitarla de la lista sin sus archivos",
        candidatos[0]
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
    )
    .into())
}

/// Quita `carpeta` y las que lleve dentro si no queda ningún archivo en ellas.
fn retirar_carpetas_vacias(carpeta: &Path) {
    for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        // `file_type` no sigue enlaces: nunca se entra fuera de la carpeta.
        if entrada.file_type().is_ok_and(|t| t.is_dir()) {
            retirar_carpetas_vacias(&entrada.path());
        }
    }
    // `remove_dir` se niega si queda algo dentro.
    let _ = std::fs::remove_dir(carpeta);
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::compartir::OpcionesCompartir;
    use crate::manager::pruebas::{gestor, quien_comparte};
    use crate::salud::basura::Basura;
    use crate::store::Store;

    #[tokio::test]
    async fn agregar_pausar_retomar_y_quitar_en_rqbit() {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-engines-manager-ciclo-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let manager = gestor(&carpeta);
        let (_otro, suyo, magnet) = quien_comparte(&carpeta).await;
        let hash = manager.agregar(&magnet, None).await.expect("agregar");
        assert_eq!(hash, suyo);
        let registrada = manager
            .store()
            .obtener(&hash)
            .expect("obtener")
            .expect("fila");
        assert_eq!(registrada.motor, EngineKind::Rqbit);
        assert_eq!(registrada.nombre, "Obra");
        assert_eq!(registrada.estado, EstadoDescarga::Descargando);

        manager.pausar(&hash).await.expect("pausar");
        let id = crate::rqbit::hash_o_id(&hash).expect("id");
        let handle = manager
            .rqbit()
            .await
            .expect("rqbit")
            .session()
            .get(id)
            .expect("handle");
        assert!(handle.is_paused());

        manager.retomar(&hash).await.expect("retomar");
        let id = crate::rqbit::hash_o_id(&hash).expect("id");
        let handle = manager
            .rqbit()
            .await
            .expect("rqbit")
            .session()
            .get(id)
            .expect("handle");
        assert!(!handle.is_paused());

        manager.quitar(&hash).await.expect("quitar");
        assert!(manager.store().obtener(&hash).expect("obtener").is_none());

        std::fs::remove_dir_all(&carpeta).expect("teardown");
    }

    #[tokio::test]
    async fn pausar_sin_registro_error() {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-engines-manager-sin-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let manager = gestor(&carpeta);
        let err = manager
            .pausar("no-registrada")
            .await
            .expect_err("sin registro");
        // Sin el número con el que la conoce el motor: a quien lo lee no le dice nada.
        assert_eq!(err.to_string(), "esa descarga ya no está en la lista");
        let err = manager.detalle("no-registrada").await.expect_err("tampoco");
        assert_eq!(err.to_string(), "esa descarga ya no está en la lista");
        std::fs::remove_dir_all(&carpeta).expect("teardown");
    }

    /// Lo que se comparte para la prueba hace de algo bajado: lo de la persona no se tira.
    fn como_bajada(manager: &EngineManager, id: &str) {
        let store = manager.store();
        store.quitar_compartido_propio(id).expect("como bajada");
    }

    #[tokio::test]
    async fn lo_propio_no_se_tira_ni_se_continua_lo_que_tiene_malware() {
        use crate::store::{Veredicto, VeredictoMalware};
        let base = banco("propia");
        let obra = base.join("Mía");
        std::fs::create_dir_all(&obra).expect("obra");
        std::fs::write(obra.join("foto.jpg"), "foto").expect("foto");
        let manager = gestor(&base.join("descargas"));
        let id = manager
            .compartir(&obra, OpcionesCompartir::default())
            .await
            .expect("compartir")
            .infohash;
        let error = manager.quitar_con_archivos(&id).await.expect_err("es suya");
        assert!(error.to_string().contains("tuyo"), "{error}");
        assert!(obra.join("foto.jpg").is_file());
        assert!(manager.store().obtener(&id).expect("ficha").is_some());

        como_bajada(&manager, &id);
        manager.pausar(&id).await.expect("pausar");
        manager
            .store()
            .alta_veredicto(&Veredicto {
                infohash: id.clone(),
                archivo: "foto.jpg".into(),
                resultado: VeredictoMalware::Malware,
                escaner: "prueba".into(),
            })
            .expect("veredicto");
        let error = manager.retomar(&id).await.expect_err("con malware");
        assert!(error.to_string().contains("malware"), "{error}");
        assert_eq!(manager.en_marcha(&id).await, Some(false));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn quitar_con_archivos_manda_solo_la_descarga_a_papelera() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");

        let archivo = base.join("borrable-undaload.bin");
        let otro = base.join("no-tocar-undaload.bin");
        std::fs::write(&archivo, vec![3u8; 32_768]).expect("archivo");
        std::fs::write(&otro, b"intacto").expect("otro");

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
        como_bajada(&manager, &comp.infohash);
        let _basura = Basura::de(&base);
        let movidas = manager
            .quitar_con_archivos(&comp.infohash)
            .await
            .expect("quitar_con_archivos");
        assert_eq!(movidas.len(), 1);
        assert!(!archivo.exists(), "el archivo debió irse a la Papelera");
        assert!(otro.exists(), "el archivo ajeno debe seguir intacto");
        assert!(
            manager
                .store()
                .obtener(&comp.infohash)
                .expect("o")
                .is_none()
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn al_tirar_un_torrent_de_varios_archivos_no_queda_su_carpeta_vacia() {
        let base =
            std::env::temp_dir().join(format!("undaload-mgr-carpeta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let origen = base.join("origen/Disco suelto");
        let descargas = base.join("descargas");
        std::fs::create_dir_all(origen.join("Extras")).expect("origen");
        std::fs::create_dir_all(&descargas).expect("descargas");
        std::fs::write(origen.join("uno.bin"), vec![1u8; 32_768]).expect("uno");
        std::fs::write(origen.join("Extras/dos.bin"), vec![2u8; 32_768]).expect("dos");
        let torrent = base.join("disco.torrent");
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
        std::fs::write(&torrent, &generado.bytes).expect("torrent");

        let manager = gestor(&descargas);
        let hash = manager.agregar_archivo(&torrent).await.expect("alta");
        let suya = descargas.join("Disco suelto");
        // Lo que ya estaba bajado, donde el motor lo espera.
        std::fs::create_dir_all(suya.join("Extras")).expect("suya");
        std::fs::write(suya.join("uno.bin"), vec![1u8; 32_768]).expect("uno");
        std::fs::write(suya.join("Extras/dos.bin"), vec![2u8; 32_768]).expect("dos");

        let _basura = Basura::de(&base);
        let movidas = manager.quitar_con_archivos(&hash).await.expect("quitar");

        assert!(!movidas.is_empty(), "los archivos van a la Papelera");
        assert!(!suya.exists(), "su carpeta, ya vacía, sobra");
        assert!(descargas.exists(), "la carpeta general se queda");
        let _ = std::fs::remove_dir_all(&base);
    }

    fn permiso(carpeta: &Path, modo: u32) {
        std::fs::set_permissions(carpeta, std::fs::Permissions::from_mode(modo)).expect("chmod");
    }

    fn banco(nombre: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "undaload-mgr-tirar-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("descargas")).expect("base");
        base.canonicalize().expect("sin enlaces")
    }

    /// Con `cerrada` sin permiso no se puede tirar todo: la ficha y el motor conservan la descarga,
    /// se dice cuántos se han movido y, al arreglarlo, la misma orden acaba bien.
    async fn falla_y_se_repite(
        manager: &EngineManager,
        id: &str,
        cerrada: &Path,
        archivos: &[PathBuf],
        se_mueven: usize,
    ) {
        let _basura: Vec<_> = archivos.iter().map(|a| Basura::de(a)).collect();
        permiso(cerrada, 0o555);
        let error = manager
            .quitar_con_archivos(id)
            .await
            .expect_err("no se puede mover");
        permiso(cerrada, 0o755);
        let fallo = error
            .downcast_ref::<salud::TrasladoFallido>()
            .unwrap_or_else(|| panic!("{error}"));
        assert_eq!(fallo.movidas.len(), se_mueven, "{error}");
        assert!(error.to_string().contains("sigue en la lista"), "{error}");
        let quedan = archivos.iter().filter(|a| a.exists()).count();
        assert_eq!(quedan, archivos.len() - se_mueven);
        assert!(manager.store().obtener(id).expect("leer").is_some());
        let motor = manager.motor_de(id).await.expect("motor");
        let fila =
            |filas: Vec<crate::engine::Transferencia>| filas.into_iter().find(|t| t.infohash == id);
        let en_motor = fila(manager.listar_de(motor).await.expect("listar")).expect("sigue");
        if se_mueven > 0 {
            assert_eq!(en_motor.estado, EstadoDescarga::Pausada);
        }

        let movidas = manager.quitar_con_archivos(id).await.expect("repetir");
        assert_eq!(movidas.len(), quedan);
        assert!(archivos.iter().all(|a| !a.exists()));
        assert!(manager.store().obtener(id).expect("leer").is_none());
        assert!(fila(manager.listar_de(motor).await.expect("listar")).is_none());
    }

    fn ficha(manager: &EngineManager, id: &str, motor: EngineKind, nombre: &str, ruta: &Path) {
        manager
            .store()
            .alta(&crate::store::Descarga {
                infohash: id.into(),
                nombre: nombre.into(),
                motor,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: None,
                ruta: Some(ruta.to_string_lossy().into_owned()),
            })
            .expect("alta");
    }

    #[tokio::test]
    async fn un_torrent_que_no_cabe_entero_en_la_papelera_conserva_su_ficha() {
        for (nombre, se_mueven) in [("nada", 0), ("parte", 2)] {
            let base = banco(nombre);
            let descargas = base.join("descargas");
            let obra = descargas.join("Obra");
            let archivos = ["a/uno.bin", "a/dos.bin", "b/tres.bin"].map(|a| obra.join(a));
            for (n, a) in archivos.iter().enumerate() {
                std::fs::create_dir_all(a.parent().expect("padre")).expect("carpeta");
                std::fs::write(a, vec![n as u8; 32_768]).expect("archivo");
            }
            let manager = gestor(&descargas);
            let id = manager
                .compartir(&obra, OpcionesCompartir::default())
                .await
                .expect("compartir")
                .infohash;
            como_bajada(&manager, &id);
            let _basura = Basura::de(&obra);
            if se_mueven == 0 {
                for sub in ["a", "b"] {
                    permiso(&obra.join(sub), 0o555);
                }
                let error = manager
                    .quitar_con_archivos(&id)
                    .await
                    .expect_err("ninguno")
                    .to_string();
                assert!(error.starts_with("No se ha movido nada"), "{error}");
                for sub in ["a", "b"] {
                    permiso(&obra.join(sub), 0o755);
                }
                let fila = manager.listar_de(EngineKind::Rqbit).await.expect("listar");
                assert_ne!(fila[0].estado, EstadoDescarga::Pausada, "sigue como estaba");
                manager.quitar_con_archivos(&id).await.expect("repetir");
                assert!(archivos.iter().all(|a| !a.exists()));
            } else {
                falla_y_se_repite(&manager, &id, &obra.join("b"), &archivos, se_mueven).await;
            }
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[tokio::test]
    async fn si_quedo_parada_no_se_pide_que_la_pares_a_mano() {
        let base = banco("parada");
        let descargas = base.join("descargas");
        let obra = descargas.join("Obra");
        let archivos = ["a/uno.bin", "b/tres.bin"].map(|a| obra.join(a));
        for (n, a) in archivos.iter().enumerate() {
            std::fs::create_dir_all(a.parent().expect("padre")).expect("carpeta");
            std::fs::write(a, vec![n as u8; 32_768]).expect("archivo");
        }
        let manager = gestor(&descargas);
        let id = manager
            .compartir(&obra, OpcionesCompartir::default())
            .await
            .expect("compartir")
            .infohash;
        como_bajada(&manager, &id);
        let _basura: Vec<_> = archivos.iter().map(|a| Basura::de(a)).collect();
        // La pausa llega al motor y lo que falla es apuntarla.
        manager.store().sin_dejar("UPDATE ON downloads");
        permiso(&obra.join("b"), 0o555);
        let error = manager
            .quitar_con_archivos(&id)
            .await
            .expect_err("no se puede mover")
            .to_string();
        permiso(&obra.join("b"), 0o755);
        assert!(!error.contains("Tampoco"), "{error}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn una_directa_que_no_se_puede_tirar_conserva_su_ficha() {
        let base = banco("directa");
        let descargas = base.join("descargas");
        let archivo = descargas.join("libro.epub");
        std::fs::write(&archivo, b"libro").expect("archivo");
        std::fs::create_dir_all(base.join("directas")).expect("estado");
        std::fs::write(
            base.join("directas/directas.json"),
            serde_json::json!({ "version": 1, "descargas": [{
                "id": "directa:1", "url": "https://ejemplo.org/libro.epub", "nombre": "libro.epub",
                "carpeta": descargas, "ruta_final": archivo, "estado": "completada",
            }]})
            .to_string(),
        )
        .expect("estado");
        let manager = gestor(&descargas).con_directas(&base.join("directas"));
        ficha(
            &manager,
            "directa:1",
            EngineKind::Directa,
            "libro.epub",
            &descargas,
        );
        falla_y_se_repite(&manager, "directa:1", &descargas, &[archivo], 0).await;
        assert!(descargas.exists(), "la carpeta no es suya");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn un_video_que_no_se_puede_tirar_conserva_su_ficha() {
        let base = banco("video");
        let descargas = base.join("descargas");
        let archivo = descargas.join("clase.mp4");
        std::fs::write(&archivo, b"clase").expect("archivo");
        std::fs::create_dir_all(base.join("video")).expect("estado");
        std::fs::write(
            base.join("video/videos.json"),
            serde_json::json!({ "version": 1, "descargas": [{
                "id": "video:1", "url": "https://ejemplo.org/v", "nombre": "clase",
                "calidad": "mejor", "carpeta": descargas,
                "ruta_final": archivo, "estado": "completada",
            }]})
            .to_string(),
        )
        .expect("estado");
        let componentes = crate::componentes::GestorComponentes::nuevo(base.join("piezas"));
        let manager = gestor(&descargas).con_videos(&base.join("video"), componentes);
        ficha(&manager, "video:1", EngineKind::Video, "clase", &descargas);
        falla_y_se_repite(&manager, "video:1", &descargas, &[archivo], 0).await;
        assert!(descargas.exists(), "la carpeta no es suya");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Un aMule con `Película é.avi` terminada; como el de verdad, no deja pausar lo terminado.
    async fn amule_de_mentira(manager: EngineManager, id: String, bytes: u64) -> EngineManager {
        let escucha = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("bind");
        let puerto = escucha.local_addr().expect("puerto").port();
        std::thread::spawn(move || {
            let mut quitada = false;
            for mut flujo in escucha.incoming().flatten() {
                let Some(pedido) = crate::manager::pruebas::leer_peticion(&mut flujo) else {
                    continue;
                };
                quitada |= pedido.contains("downloads_clear_completed");
                let (estado, cuerpo) = if pedido.contains("GET /api/v1/downloads") {
                    let suya = serde_json::json!({
                        "hash": id, "name": "Película é.avi", "status": "completed",
                        "size_bytes": bytes,
                    });
                    let filas: Vec<_> = (!quitada).then_some(suya).into_iter().collect();
                    (
                        "200 OK",
                        serde_json::json!({ "downloads": filas }).to_string(),
                    )
                } else if pedido.starts_with("PATCH") || pedido.starts_with("DELETE") {
                    ("409 Conflict", r#"{"code":"completed"}"#.to_owned())
                } else {
                    ("200 OK", r#"{"ok":true}"#.to_owned())
                };
                let _ = std::io::Write::write_all(
                    &mut flujo,
                    format!(
                        "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    )
                    .as_bytes(),
                );
            }
        });
        crate::manager::pruebas::con_ed2k_en(manager, puerto).await
    }

    /// La que aMule no puede leer se le quita antes de volver a dársela: si aún la tiene, no la empieza.
    #[tokio::test]
    async fn la_averiada_de_ed2k_se_pide_de_nuevo_desde_cero() {
        let base = banco("ed2k-de-nuevo");
        let descargas = base.join("descargas");
        let id = "a".repeat(32);
        let escucha = std::net::TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("bind");
        let puerto = escucha.local_addr().expect("puerto").port();
        let pedidos = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let vistos = pedidos.clone();
        std::thread::spawn(move || {
            for mut flujo in escucha.incoming().flatten() {
                let Some(pedido) = crate::manager::pruebas::leer_peticion(&mut flujo) else {
                    continue;
                };
                vistos.lock().expect("pedidos").push(pedido);
                let cuerpo = r#"{"ok":true,"results":[{"ok":true}],"categories":[]}"#;
                let _ = std::io::Write::write_all(
                    &mut flujo,
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                        cuerpo.len()
                    )
                    .as_bytes(),
                );
            }
        });
        let manager = crate::manager::pruebas::con_ed2k_en(gestor(&descargas), puerto).await;
        ficha(&manager, &id, EngineKind::Amule, "Mia.avi", &descargas);
        // Sin saber lo que ocupa no se le puede volver a dar: no se le quita.
        assert!(manager.pedir_de_nuevo(&id).await.is_err());
        assert!(pedidos.lock().expect("pedidos").is_empty());
        let store = manager.store();
        let entera = crate::store::Descarga {
            tamano: Some(700_000_000),
            ..store.obtener(&id).expect("leer").expect("está")
        };
        store.alta(&entera).expect("tamaño");
        store
            .actualizar(&id, EstadoDescarga::Error, 40.0)
            .expect("estado");
        manager.pedir_de_nuevo(&id).await.expect("de nuevo");
        let pedidos = pedidos.lock().expect("pedidos").clone();
        let donde = |que: &str| pedidos.iter().position(|p| p.contains(que));
        let quita = donde(&format!("DELETE /api/v1/downloads/{id}")).expect("se quita");
        let pide = donde("ed2k://").expect("se pide");
        assert!(quita < pide, "{pedidos:?}");
        let suya = store.obtener(&id).expect("leer").expect("sigue");
        assert_eq!(suya.estado, EstadoDescarga::Descargando);
        assert!(suya.progreso < 1.0, "empieza de cero");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Dos torrents con el mismo archivo, como los que se traen de qBittorrent cuando lo mismo se comparte en dos sitios:
    /// tirar uno dejaba al otro sin nada. Solo si se tiran los dos va a la Papelera.
    #[tokio::test]
    async fn lo_que_usa_otro_torrent_no_se_tira() {
        let base = banco("compartido-por-dos");
        let sitio = base.join("bajadas");
        let archivo = sitio.join("Obra.mkv");
        let manager = gestor(&sitio);
        let _basura = Basura::de(&base);
        std::fs::create_dir_all(&sitio).expect("carpeta");
        std::fs::write(&archivo, vec![7; 60_000]).expect("archivo");
        let motor = manager.rqbit().await.expect("motor");
        let mut ids = Vec::new();
        for privado in [false, true] {
            let origen = archivo.clone();
            let generado = tokio::task::spawn_blocking(move || {
                let opciones = OpcionesCompartir {
                    privado,
                    ..OpcionesCompartir::default()
                };
                crate::compartir::construir_torrent(&origen, &opciones)
            })
            .await
            .expect("join")
            .expect("construir");
            // Lo que se baja va siempre a una carpeta suya: aquí ya está en el disco y se usa donde está.
            let alta = motor.agregar_sobre_datos(generado.bytes, &sitio, None);
            let id = alta.await.expect("alta");
            assert!(motor.esperar_comprobacion(&id).await.expect("comprobar"));
            ficha(&manager, &id, EngineKind::Rqbit, "Obra.mkv", &archivo);
            ids.push(id);
        }
        assert_ne!(ids[0], ids[1]);
        for id in &ids {
            let rutas = motor.rutas_archivos(id).expect("rutas").1;
            assert_eq!(rutas, std::slice::from_ref(&archivo), "el mismo");
        }

        let hecho = manager
            .tirar_descarga("Tirar", &ids[0])
            .await
            .expect("fuera");
        assert!(
            hecho.quedan.is_empty() && archivo.exists(),
            "lo usa el otro"
        );
        assert_eq!(hecho.no.len(), 1);
        assert!(manager.store().obtener(&ids[0]).expect("leer").is_none());

        // Ya solo es suyo.
        let hecho = manager
            .tirar_descarga("Tirar", &ids[1])
            .await
            .expect("fuera");
        assert!(hecho.quedan.len() == 1 && hecho.no.is_empty() && !archivo.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// aMule no dice dónde deja lo que termina. Antes se quitaba de la lista y el archivo se quedaba.
    #[tokio::test]
    async fn lo_de_ed2k_va_de_verdad_a_la_papelera() {
        let base = banco("ed2k");
        let descargas = base.join("descargas");
        let archivo = descargas.join("Película é.avi");
        let vecino = descargas.join("vecino.avi");
        std::fs::write(&archivo, b"cine").expect("archivo");
        std::fs::write(&vecino, b"otro").expect("vecino");
        let id = crate::compartir::hash_ed2k(&archivo).expect("huella");
        let manager = amule_de_mentira(gestor(&descargas), id.clone(), 4).await;
        // La ficha guarda la carpeta que se eligió, no el archivo.
        ficha(
            &manager,
            &id,
            EngineKind::Amule,
            "Película é.avi",
            &descargas,
        );
        falla_y_se_repite(&manager, &id, &descargas, &[archivo], 0).await;
        assert!(vecino.exists(), "lo de al lado no se toca");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Si el nombre ya estaba cogido, aMule le pone otro: el que se llama como la descarga es ajeno.
    #[tokio::test]
    async fn de_ed2k_no_se_tira_el_de_otro_con_el_mismo_nombre() {
        let base = banco("ed2k-otro");
        let descargas = base.join("descargas");
        let ajeno = descargas.join("Película é.avi");
        let suyo = descargas.join("Película é(1).avi");
        std::fs::write(&suyo, b"cine").expect("suyo");
        let id = crate::compartir::hash_ed2k(&suyo).expect("huella");
        for (contenido, esta) in [
            (&b"mia!"[..], true),
            (b"otra mas larga", true),
            (b"mia!", false),
        ] {
            std::fs::write(&ajeno, contenido).expect("ajeno");
            if esta {
                std::fs::write(&suyo, b"cine").expect("suyo");
            }
            let manager = amule_de_mentira(gestor(&descargas), id.clone(), 4).await;
            ficha(
                &manager,
                &id,
                EngineKind::Amule,
                "Película é.avi",
                &descargas,
            );
            let _basura = Basura::de(&suyo);
            let fin = manager.quitar_con_archivos(&id).await;
            if esta {
                assert_eq!(fin.expect("quitar").len(), 1);
                assert!(!suyo.exists());
            } else {
                let error = fin.expect_err("no se sabe cuál es").to_string();
                assert!(error.contains("no lo he tocado"), "{error}");
                assert!(manager.store().obtener(&id).expect("leer").is_some());
                manager.quitar(&id).await.expect("sin sus archivos sí");
            }
            assert_eq!(std::fs::read(&ajeno).expect("ajeno"), contenido);
        }
        // Si ya no está ni él ni nada que se le parezca, no hay nada que mover.
        std::fs::remove_file(&ajeno).expect("ajeno");
        let manager = amule_de_mentira(gestor(&descargas), id.clone(), 4).await;
        ficha(
            &manager,
            &id,
            EngineKind::Amule,
            "Película é.avi",
            &descargas,
        );
        assert!(
            manager
                .quitar_con_archivos(&id)
                .await
                .expect("quitar")
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Sin eD2k en marcha no hay a quién quitárselas, y lo terminado es solo un archivo.
    #[tokio::test]
    async fn con_ed2k_apagado_se_quita_lo_terminado() {
        let base = banco("ed2k-apagado");
        let descargas = base.join("descargas");
        let suya = descargas.join(crate::manager::CARPETA_ED2K);
        std::fs::create_dir_all(&suya).expect("carpeta");
        let archivo = suya.join("cine.avi");
        std::fs::write(&archivo, b"cine").expect("archivo");
        let id = crate::compartir::hash_ed2k(&archivo).expect("huella");
        let m = gestor(&descargas);
        for (id, estado) in [
            (id.as_str(), EstadoDescarga::Completada),
            ("bb", EstadoDescarga::Completada),
            ("cc", EstadoDescarga::Descargando),
        ] {
            ficha(&m, id, EngineKind::Amule, "cine.avi", &archivo);
            m.store().actualizar(id, estado, 50.0).expect("estado");
        }
        let _basura = Basura::de(&archivo);
        assert_eq!(m.quitar_con_archivos(&id).await.expect("papelera").len(), 1);
        assert!(!archivo.exists());
        // Ya no está su archivo: se dice con la lista vacía.
        assert!(
            m.quitar_con_archivos("bb")
                .await
                .expect("quitar")
                .is_empty()
        );
        let error = m.quitar("cc").await.expect_err("a medias").to_string();
        assert!(error.contains("Enciéndelo"), "{error}");
        let quedan = m.store().listar().expect("leer");
        assert_eq!(quedan.len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// En la carpeta que se eligió, también fuera de la de descargas, y con el nombre cogido.
    #[tokio::test]
    async fn de_ed2k_se_tira_el_de_la_carpeta_elegida() {
        let base = banco("ed2k-elegida");
        let descargas = base.join("descargas");
        for elegida in [descargas.join("Otros/eD2k"), base.join("disco/eD2k")] {
            std::fs::create_dir_all(&elegida).expect("carpeta");
            let ajenos = [
                descargas.join("Película é.avi"),
                elegida.join("Película é.avi"),
            ];
            for ajeno in &ajenos {
                std::fs::write(ajeno, b"mia!").expect("ajeno");
            }
            let suyo = elegida.join("Película é(0).avi");
            std::fs::write(&suyo, b"cine").expect("suyo");
            let id = crate::compartir::hash_ed2k(&suyo).expect("huella");
            let manager = amule_de_mentira(gestor(&descargas), id.clone(), 4).await;
            ficha(&manager, &id, EngineKind::Amule, "Película é.avi", &elegida);
            let _basura = Basura::de(&suyo);
            let movidas = manager.quitar_con_archivos(&id).await.expect("quitar");
            assert_eq!(movidas.len(), 1);
            assert!(!suyo.exists() && ajenos.iter().all(|a| a.exists()));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Uno que la sesión no ha podido abrir solo está en el registro, y es de los que más se tiran.
    #[tokio::test]
    async fn un_torrent_que_no_se_pudo_abrir_tambien_se_tira() {
        let base = banco("error");
        let descargas = base.join("descargas");
        let sesion = base.join("sesion");
        let obra = descargas.join("Obra");
        let [queda, falta] = ["a/uno.bin", "b/dos.bin"].map(|a| obra.join(a));
        for a in [&queda, &falta] {
            std::fs::create_dir_all(a.parent().expect("padre")).expect("carpeta");
            std::fs::write(a, vec![7; 32_768]).expect("archivo");
        }
        let abrir = |store| EngineManager::nueva(store).con_rqbit_persistente(&descargas, &sesion);
        let manager = abrir(Store::en_memoria().expect("store"));
        let motor = manager.rqbit().await.expect("motor");
        let torrent =
            crate::importar::ejemplo::torrent_de(&obra, librqbit::TorrentFormat::V1).await;
        let id = motor
            .agregar_sobre_datos(torrent, &obra, None)
            .await
            .expect("alta");
        ficha(&manager, &id, EngineKind::Rqbit, "Obra", &obra);
        motor.session().stop().await;
        // Al volver a abrirlo le falta una carpeta y no puede crearla.
        std::fs::remove_dir_all(obra.join("b")).expect("quitar");
        permiso(&obra, 0o555);
        let manager = abrir(manager.store().clone());
        let filas = manager.listar_de(EngineKind::Rqbit).await.expect("listar");
        assert!(filas.is_empty());
        permiso(&obra, 0o755);
        let _basura = Basura::de(&obra);
        let movidas = manager.quitar_con_archivos(&id).await.expect("tirar");
        assert_eq!(movidas, [obra]);
        assert!(!queda.exists() && descargas.exists());
        assert!(manager.store().obtener(&id).expect("leer").is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Sin saber si hay que ir por una VPN no se abre ninguna conexión; al elegir, todo sigue.
    #[tokio::test]
    async fn con_la_red_por_elegir_no_sale_nada() {
        use crate::rqbit::{OpcionesRed, RED_POR_ELEGIR};
        let base = banco("red");
        let descargas = base.join("descargas");
        std::fs::create_dir_all(base.join("directas")).expect("estado");
        std::fs::write(
            base.join("directas/directas.json"),
            serde_json::json!({ "version": 1, "descargas": [{
                "id": "directa:3", "url": "https://127.0.0.1:9/x", "nombre": "x",
                "carpeta": descargas, "estado": "en_cola",
            }]})
            .to_string(),
        )
        .expect("estado");
        let manager = gestor(&descargas)
            .con_opciones_red(OpcionesRed {
                interfaz: Some(RED_POR_ELEGIR.into()),
                ..OpcionesRed::default()
            })
            .con_directas(&base.join("directas"));
        let error = manager.rqbit().await.map(drop).expect_err("en pausa");
        assert!(error.to_string().contains("VPN"), "{error}");
        assert!(manager.puerto_escucha().is_none());
        manager.reparar().await;
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let estado = |m: &EngineManager| {
            let directas = m.directas_instancia().expect("directas");
            directas.transferencias()[0].estado
        };
        assert_eq!(
            estado(&manager),
            EstadoDescarga::EnCola,
            "ni se ha intentado"
        );

        // Despertar, cambiar de wifi y la revisión de cada minuto tampoco la abren.
        for _ in 0..3 {
            manager.red_nueva().await;
            assert!(manager.reiniciar_rqbit().await.is_err());
            assert!(manager.puerto_escucha().is_none());
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert_eq!(estado(&manager), EstadoDescarga::EnCola, "ni entonces");

        manager.elegir_red(None).await.expect("sin VPN");
        assert!(manager.rqbit().await.is_ok());
        let intentada = async {
            while estado(&manager) == EstadoDescarga::EnCola {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), intentada)
            .await
            .expect("sigue al elegir");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn con_su_disco_sin_conectar_no_se_da_por_tirada() {
        let base = banco("disco");
        let manager = gestor(&base.join("descargas")).con_directas(&base.join("directas"));
        let lejos = Path::new("/Volumes/UndaloadNoConectado77/libro.epub");
        std::fs::create_dir_all(base.join("directas")).expect("estado");
        std::fs::write(
            base.join("directas/directas.json"),
            serde_json::json!({ "version": 1, "descargas": [{
                "id": "directa:2", "url": "https://ejemplo.org/l", "nombre": "libro.epub",
                "carpeta": lejos.parent(), "ruta_final": lejos, "estado": "completada",
            }]})
            .to_string(),
        )
        .expect("estado");
        let manager = manager.con_directas(&base.join("directas"));
        ficha(
            &manager,
            "directa:2",
            EngineKind::Directa,
            "libro.epub",
            lejos,
        );
        let error = manager
            .quitar_con_archivos("directa:2")
            .await
            .expect_err("no está conectado")
            .to_string();
        assert!(error.contains("UndaloadNoConectado77"), "{error}");
        assert!(
            manager
                .store()
                .obtener("directa:2")
                .expect("leer")
                .is_some()
        );
        // Sin los archivos sí se puede quitar.
        manager.quitar("directa:2").await.expect("quitar");
        assert!(
            manager
                .store()
                .obtener("directa:2")
                .expect("leer")
                .is_none()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn solo_se_retiran_las_carpetas_sin_nada_dentro() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-vacias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("t/vacia/honda")).expect("vacias");
        std::fs::create_dir_all(base.join("t/con")).expect("con");
        std::fs::write(base.join("t/con/mio.txt"), b"de la persona").expect("mio");

        retirar_carpetas_vacias(&base.join("t"));

        assert!(!base.join("t/vacia").exists());
        assert!(
            base.join("t/con/mio.txt").exists(),
            "lo que no es suyo se queda"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn si_la_pausa_a_mano_falla_conserva_su_turno() {
        let (manager, _amule) = crate::manager::pruebas::una_y_otra_esperando().await;
        assert!(manager.pausar(crate::manager::pruebas::OTRA).await.is_err());
        assert_eq!(manager.turnos(), [crate::manager::pruebas::OTRA]);
    }

    #[tokio::test]
    async fn una_pausa_que_no_se_puede_apuntar_no_dice_que_si() {
        let (manager, amule) = crate::manager::pruebas::una_y_otra_esperando().await;
        amule
            .no_pausa
            .store(false, std::sync::atomic::Ordering::SeqCst);
        manager.store().sin_dejar("UPDATE ON downloads");
        assert!(manager.pausar(crate::manager::pruebas::UNA).await.is_err());
    }
}
