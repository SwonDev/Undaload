//! Lista de bloqueo: direcciones con las que no se habla, ni en los torrents ni en eD2k.
//!
//! La elige la persona, de una dirección o de un archivo; la app no trae ninguna. Se guarda ya leída,
//! así que lo que se usa es siempre lo último que se entendió: una renovación que falla no la quita.
//! Se cambia en marcha: librqbit y aMule cortan a quien entra en ella.

use std::io::Read;
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use librqbit::IpRanges;
use tokio::io::AsyncReadExt;

use super::EngineManager;
use crate::Result;
use crate::fallos::OFalla as _;
use crate::webseeds::SemillasWeb;
use undaload_sistema::caja::{Caja, Permisos};

/// Cada cuánto se renueva.
const RENOVAR: Duration = Duration::from_secs(24 * 60 * 60);
/// Lo que se espera tras un intento fallido.
const REINTENTAR: Duration = Duration::from_secs(60 * 60);
const ESPERA_LISTA: Duration = Duration::from_secs(120);
/// Tamaño máximo tal como llega, comprimida o no.
const MAXIMO_RECIBIDO: usize = 16 * 1024 * 1024;
/// Tamaño máximo ya descomprimida.
const MAXIMO_TEXTO: usize = 64 * 1024 * 1024;

/// De dónde sale la lista.
#[derive(Clone, PartialEq, Eq)]
pub enum OrigenBloqueo {
    /// Una dirección `https`. Puede llevar una clave personal: no se enseña ni sale en los errores.
    Direccion(String),
    /// Un archivo de este Mac.
    Archivo(PathBuf),
}

impl std::fmt::Debug for OrigenBloqueo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Direccion(_) => "Direccion",
            Self::Archivo(_) => "Archivo",
        })
    }
}

/// Cómo está la lista, para enseñarlo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EstadoBloqueo {
    /// Direcciones sueltas y rangos.
    pub entradas: usize,
    /// De cuándo es la que se usa. Sin fecha, aún no hay ninguna.
    pub fecha: Option<SystemTime>,
    /// Por qué no se pudo renovar la última vez.
    pub fallo: Option<String>,
}

/// La lista, mientras está encendida.
#[derive(Default)]
pub(super) struct Bloqueo {
    encendida: bool,
    origen: Option<OrigenBloqueo>,
    lista: Option<Arc<IpRanges>>,
    fecha: Option<SystemTime>,
    fallo: Option<String>,
    intento: Option<Instant>,
}

impl EngineManager {
    /// Enciende la lista guardada desde el arranque, antes de que la sesión hable con nadie. De dónde
    /// se renueva se dice después, con [`Self::renovar_bloqueo_desde`]: puede estar en el Llavero.
    #[must_use]
    pub fn con_lista_bloqueo(self) -> Self {
        self.bloqueo().encendida = true;
        self
    }

    /// De dónde se renueva la lista que ya está encendida.
    pub fn renovar_bloqueo_desde(&self, origen: OrigenBloqueo) {
        self.bloqueo().origen = Some(origen);
        self.renovar_bloqueo_si_toca();
    }

    /// Lee la lista de `origen` y, si vale, la pone en lugar de la que hubiera. Si no, todo sigue como
    /// estaba.
    ///
    /// # Errors
    /// Si no se puede leer o no es una lista de direcciones.
    pub async fn poner_lista_bloqueo(&self, origen: OrigenBloqueo) -> Result<EstadoBloqueo> {
        let _turno = self.inner.bloqueo_turno.lock().await;
        let lista = Arc::new(leer(&origen, self.salida_de_la_app()).await?);
        self.guardar_bloqueo(&lista).await?;
        {
            let mut b = self.bloqueo();
            *b = Bloqueo {
                encendida: true,
                origen: Some(origen),
                lista: Some(lista),
                fecha: Some(SystemTime::now()),
                fallo: None,
                intento: Some(Instant::now()),
            };
        }
        self.aplicar_bloqueo().await;
        Ok(self.estado_bloqueo().unwrap_or_default())
    }

    /// Apaga la lista y la olvida.
    pub async fn quitar_lista_bloqueo(&self) {
        let _turno = self.inner.bloqueo_turno.lock().await;
        *self.bloqueo() = Bloqueo::default();
        if let Some(ruta) = self.ruta_bloqueo() {
            let _ = tokio::fs::remove_file(ruta).await;
        }
        self.aplicar_bloqueo().await;
    }

    /// Cómo está la lista, si está encendida.
    #[must_use]
    pub fn estado_bloqueo(&self) -> Option<EstadoBloqueo> {
        let b = self.bloqueo();
        b.encendida.then(|| EstadoBloqueo {
            entradas: b.lista.as_ref().map_or(0, |l| l.len()),
            fecha: b.fecha,
            fallo: b.fallo.clone(),
        })
    }

    /// ¿La aparta la lista de la persona?
    pub(super) fn ip_bloqueada(&self, ip: std::net::IpAddr) -> bool {
        self.bloqueo().lista.as_ref().is_some_and(|l| l.has(ip))
    }

    fn bloqueo(&self) -> std::sync::MutexGuard<'_, Bloqueo> {
        self.inner
            .bloqueo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn ruta_bloqueo(&self) -> Option<PathBuf> {
        Some(self.inner.rqbit_sesion.as_ref()?.join("bloqueo.txt"))
    }

    async fn guardar_bloqueo(&self, lista: &Arc<IpRanges>) -> Result<()> {
        let ruta = self
            .ruta_bloqueo()
            .ok_or("no hay dónde guardar la lista de bloqueo")?;
        if let Some(padre) = ruta.parent() {
            tokio::fs::create_dir_all(padre).await?;
        }
        let nueva = lista.clone();
        let texto = tokio::task::spawn_blocking(move || nueva.to_text()).await?;
        let temporal = ruta.with_extension("tmp");
        tokio::fs::write(&temporal, texto).await?;
        tokio::fs::rename(&temporal, &ruta).await?;
        Ok(())
    }

    /// La lista guardada, para abrir la sesión con ella puesta. Si está encendida y no se puede leer,
    /// la sesión se abre igual y se dice.
    pub(super) async fn bloqueo_para_la_sesion(&self) -> Option<String> {
        if !self.bloqueo().encendida {
            return None;
        }
        let ruta = self.ruta_bloqueo()?;
        if self.bloqueo().lista.is_none() {
            let leida = match IpRanges::load_from_file(&ruta).await {
                Ok(lista) if !lista.is_empty() => lista,
                _ => {
                    self.bloqueo().fallo = Some("Aún no se ha podido leer".to_owned());
                    return None;
                }
            };
            let fecha = tokio::fs::metadata(&ruta)
                .await
                .and_then(|m| m.modified())
                .ok();
            let mut b = self.bloqueo();
            b.lista = Some(Arc::new(leida));
            b.fecha = fecha;
        }
        reqwest::Url::from_file_path(&ruta).ok().map(String::from)
    }

    /// Pone la lista de ahora en los motores que estén en marcha.
    async fn aplicar_bloqueo(&self) {
        let lista = self.bloqueo().lista.clone();
        if let Some(motor) = self.inner.rqbit_cache.read().await.clone() {
            motor.bloquear(lista.clone().unwrap_or_default());
        }
        if self.preparar_filtro_amule().await.is_ok() {
            let cliente = self.inner.amule_cliente.lock().await.clone();
            if let Some(cliente) = cliente {
                // Si no contesta, la lee al arrancar.
                let _ = cliente.recargar_filtro().await;
            }
        }
    }

    /// Deja la lista donde la lee aMule al arrancar o al recargarla.
    pub(super) async fn preparar_filtro_amule(&self) -> Result<()> {
        let Some(carpeta) = &self.inner.amule_propio_carpeta else {
            return Ok(());
        };
        let config = carpeta.join("config");
        let ruta = config.join("ipfilter.dat");
        if self.bloqueo().encendida {
            // eD2k puede arrancar antes que los torrents.
            self.bloqueo_para_la_sesion().await;
        }
        let lista = self.bloqueo().lista.clone();
        if lista.is_none() && !ruta.exists() {
            return Ok(());
        }
        tokio::fs::create_dir_all(&config).await?;
        let texto = tokio::task::spawn_blocking(move || {
            lista.map_or_else(String::new, |l| para_amule(&l.to_text()))
        })
        .await?;
        let temporal = ruta.with_extension("tmp");
        tokio::fs::write(&temporal, texto).await?;
        tokio::fs::rename(&temporal, &ruta).await?;
        Ok(())
    }

    /// Renueva la lista si es de ayer o antes. Lo llama la revisión de cada minuto.
    pub(super) fn renovar_bloqueo_si_toca(&self) {
        let origen = {
            let mut b = self.bloqueo();
            let vieja = b
                .fecha
                .and_then(|f| f.elapsed().ok())
                .is_none_or(|edad| edad >= RENOVAR);
            let reciente = b.intento.is_some_and(|i| i.elapsed() < REINTENTAR);
            if !b.encendida || !vieja || reciente {
                return;
            }
            let Some(origen) = b.origen.clone() else {
                return;
            };
            b.intento = Some(Instant::now());
            origen
        };
        let Some(ejecutor) = self.ejecutor() else {
            return;
        };
        let gestor = self.clone();
        ejecutor.spawn(async move { gestor.renovar_bloqueo(origen).await });
    }

    async fn renovar_bloqueo(&self, origen: OrigenBloqueo) {
        let _turno = self.inner.bloqueo_turno.lock().await;
        let leida = leer(&origen, self.salida_de_la_app()).await.map(Arc::new);
        // Mientras se leía, la persona puede haberla quitado o cambiado.
        if self.bloqueo().origen.as_ref() != Some(&origen) {
            return;
        }
        let guardada = match leida {
            Ok(lista) => self.guardar_bloqueo(&lista).await.map(|()| lista),
            Err(e) => Err(e),
        };
        match guardada {
            Ok(lista) => {
                {
                    let mut b = self.bloqueo();
                    b.lista = Some(lista);
                    b.fecha = Some(SystemTime::now());
                    b.fallo = None;
                }
                self.aplicar_bloqueo().await;
            }
            Err(e) => self.bloqueo().fallo = Some(crate::fallos::frase(e.as_ref())),
        }
    }
}

async fn leer(origen: &OrigenBloqueo, interfaz: Option<String>) -> Result<IpRanges> {
    let bytes = match origen {
        OrigenBloqueo::Direccion(url) => bajar(&SemillasWeb::nuevas(interfaz), url.trim()).await?,
        OrigenBloqueo::Archivo(ruta) => {
            let datos = tokio::fs::metadata(ruta).await.map_err(|e| {
                format!(
                    "No se puede leer el archivo de la lista: {}",
                    crate::fallos::causa(&e)
                )
            })?;
            if !datos.is_file() {
                return Err("Eso no es un archivo".into());
            }
            if datos.len() > MAXIMO_RECIBIDO as u64 {
                return Err(demasiado_grande());
            }
            tokio::fs::read(ruta).await?
        }
    };
    entender(bytes).await
}

fn demasiado_grande() -> Box<dyn std::error::Error + Send + Sync> {
    "La lista es demasiado grande".into()
}

/// Por donde van las semillas web: solo HTTPS, a direcciones públicas y por la VPN si la hay.
async fn bajar(red: &SemillasWeb, url: &str) -> Result<Vec<u8>> {
    let url = reqwest::Url::parse(url).map_err(|_| "La dirección no está completa")?;
    tokio::time::timeout(ESPERA_LISTA, async {
        let mut respuesta = red
            .pedir(url, None)
            .await
            .o_falla("No se pudo llegar a la dirección; tiene que ser pública y https://")?;
        if !respuesta.status().is_success() {
            return Err(format!(
                "El servidor de la lista respondió con un error {}",
                respuesta.status().as_u16()
            )
            .into());
        }
        let mut bytes = Vec::new();
        while let Some(trozo) = respuesta
            .chunk()
            .await
            .map_err(|_| "La descarga de la lista se cortó")?
        {
            if bytes.len() + trozo.len() > MAXIMO_RECIBIDO {
                return Err(demasiado_grande());
            }
            bytes.extend_from_slice(&trozo);
        }
        Ok(bytes)
    })
    .await
    .map_err(|_| "Su servidor tarda demasiado")?
}

/// Descomprime lo recibido y lee sus direcciones.
async fn entender(bytes: Vec<u8>) -> Result<IpRanges> {
    let texto = if bytes.starts_with(b"PK\x03\x04") {
        de_zip(&bytes).await?
    } else if bytes.starts_with(&[0x1f, 0x8b]) {
        tokio::task::spawn_blocking(move || {
            acotado(flate2::read::MultiGzDecoder::new(bytes.as_slice()))
        })
        .await??
    } else {
        bytes
    };
    match IpRanges::load_from_bytes(&texto).await {
        Ok(lista) if !lista.is_empty() => Ok(lista),
        _ => Err("Ahí no hay una lista de direcciones IP".into()),
    }
}

fn acotado(lector: impl Read) -> Result<Vec<u8>> {
    let mut texto = Vec::new();
    lector
        .take(MAXIMO_TEXTO as u64 + 1)
        .read_to_end(&mut texto)
        .map_err(|_| "La lista está dañada")?;
    if texto.len() > MAXIMO_TEXTO {
        return Err(demasiado_grande());
    }
    Ok(texto)
}

/// Las de eMule se publican en ZIP. Se lee por la salida de `tar`: no se escribe nada en el disco.
async fn de_zip(bytes: &[u8]) -> Result<Vec<u8>> {
    let tar = Caja {
        programa: Path::new("/usr/bin/tar"),
        lee: None,
        escribe: None,
        puerto: None,
    };
    let mut proceso = tokio::process::Command::from(tar.orden_con(&Permisos::default())?)
        .args(["-xOf", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let (Some(mut entrada), Some(salida)) = (proceso.stdin.take(), proceso.stdout.take()) else {
        return Err("no se pudo abrir la lista".into());
    };
    let mut texto = Vec::new();
    let mut salida = salida.take(MAXIMO_TEXTO as u64 + 1);
    let escribir = async {
        // Si `tar` ya tiene bastante cierra la entrada, y no es un fallo.
        let _ = tokio::io::AsyncWriteExt::write_all(&mut entrada, bytes).await;
        drop(entrada);
    };
    tokio::time::timeout(ESPERA_LISTA, async {
        tokio::join!(escribir, salida.read_to_end(&mut texto)).1
    })
    .await
    .map_err(|_| "La lista está dañada")??;
    if texto.len() > MAXIMO_TEXTO {
        return Err(demasiado_grande());
    }
    Ok(texto)
}

/// La lista ya leída (`a-b` por línea) en el formato de aMule, que en IPv6 solo entiende bloques.
fn para_amule(texto: &str) -> String {
    use std::fmt::Write as _;
    let mut salida = String::with_capacity(texto.len() * 2);
    for linea in texto.lines() {
        let Some((desde, hasta)) = linea.split_once('-') else {
            continue;
        };
        match (desde.parse(), hasta.parse()) {
            (Ok(IpAddr::V4(a)), Ok(IpAddr::V4(b))) => {
                let _ = writeln!(salida, "{a} - {b} , 000 , lista");
            }
            (Ok(IpAddr::V6(a)), Ok(IpAddr::V6(b))) => {
                for (red, largo) in bloques(a.to_bits(), b.to_bits()) {
                    let _ = writeln!(salida, "{red}/{largo},0,lista");
                }
            }
            _ => {}
        }
    }
    salida
}

/// Los bloques que cubren exactamente de `desde` a `hasta`, los dos incluidos.
fn bloques(mut desde: u128, hasta: u128) -> Vec<(Ipv6Addr, u32)> {
    let mut lista = Vec::new();
    while desde <= hasta {
        // El mayor que empieza aquí y no se pasa del final.
        let mut libres = desde.trailing_zeros().min(127);
        while desde
            .checked_add((1 << libres) - 1)
            .is_none_or(|fin| fin > hasta)
        {
            libres -= 1;
        }
        lista.push((Ipv6Addr::from_bits(desde), 128 - libres));
        let Some(siguiente) = desde.checked_add(1 << libres) else {
            break;
        };
        desde = siguiente;
    }
    lista
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::store::Store;
    use tokio::io::AsyncWriteExt;

    fn carpeta(nombre: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("undaload-bl-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        base
    }

    fn gestor(base: &Path) -> EngineManager {
        EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesión 1#2"))
            .con_amule_propio(&base.join("amule"))
    }

    fn gz(texto: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(texto).expect("write");
        enc.finish().expect("finish")
    }

    const LISTA: &str = "# de prueba\nAlguien:1.2.3.0-1.2.3.255\n001.002.004.000 - 001.002.004.255 , 000 , Otro\n\
        9.9.9.9\n2001:db8::/32\n5.5.5.5 - 5.5.5.5 , 200 , permitida\n";

    #[tokio::test]
    async fn la_lista_corta_en_marcha_y_vuelve_al_reabrir() {
        let base = carpeta("marcha");
        let archivo = base.join("lista.p2p");
        std::fs::write(&archivo, LISTA).expect("lista");
        let bloqueada = "1.2.3.4".parse().expect("ip");

        let manager = gestor(&base);
        assert_eq!(manager.estado_bloqueo(), None, "apagada de fábrica");
        let motor = manager.rqbit().await.expect("arranca");
        assert!(!motor.session().is_blocked(bloqueada));

        let origen = OrigenBloqueo::Archivo(archivo.clone());
        let estado = manager
            .poner_lista_bloqueo(origen.clone())
            .await
            .expect("poner");
        assert_eq!((estado.entradas, estado.fallo), (4, None));
        assert!(estado.fecha.is_some());
        assert!(motor.session().is_blocked(bloqueada), "sin reiniciar");
        assert!(!motor.session().is_blocked("5.5.5.5".parse().expect("ip")));
        let amule = base.join("amule/config/ipfilter.dat");
        assert_eq!(
            std::fs::read_to_string(&amule).expect("de aMule"),
            "1.2.3.0 - 1.2.3.255 , 000 , lista\n1.2.4.0 - 1.2.4.255 , 000 , lista\n\
             9.9.9.9 - 9.9.9.9 , 000 , lista\n2001:db8::/32,0,lista\n"
        );

        // Una que no vale no quita la que hay.
        std::fs::write(&archivo, "esto no es una lista\n").expect("mala");
        assert!(manager.poner_lista_bloqueo(origen.clone()).await.is_err());
        manager.renovar_bloqueo(origen.clone()).await;
        let estado = manager.estado_bloqueo().expect("sigue");
        assert_eq!(estado.entradas, 4);
        assert!(estado.fallo.is_some_and(|f| f.contains("no hay una lista")));
        assert!(motor.session().is_blocked(bloqueada));
        motor.session().stop().await;
        drop((motor, manager));

        let otra = gestor(&base).con_lista_bloqueo();
        let motor = otra.rqbit().await.expect("reabre");
        assert!(motor.session().is_blocked(bloqueada), "desde el principio");
        assert_eq!(otra.estado_bloqueo().expect("puesta").entradas, 4);

        otra.quitar_lista_bloqueo().await;
        assert!(!motor.session().is_blocked(bloqueada));
        assert_eq!(otra.estado_bloqueo(), None);
        assert_eq!(std::fs::read_to_string(&amule).expect("vacía"), "");
        motor.session().stop().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn sin_la_lista_guardada_los_torrents_arrancan_y_se_dice() {
        let base = carpeta("falta");
        let manager = gestor(&base).con_lista_bloqueo();
        let motor = manager.rqbit().await.expect("arranca");
        assert!(motor.puerto_escucha().is_some());
        let estado = manager.estado_bloqueo().expect("encendida");
        assert_eq!((estado.entradas, estado.fecha), (0, None));
        assert!(estado.fallo.is_some());

        // En cuanto se sabe de dónde sale, se pone sola.
        let archivo = base.join("ipfilter.dat");
        std::fs::write(&archivo, LISTA).expect("lista");
        manager.renovar_bloqueo_desde(OrigenBloqueo::Archivo(archivo));
        for _ in 0..200 {
            if manager.estado_bloqueo().is_some_and(|e| e.entradas == 4) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(manager.estado_bloqueo().expect("puesta").fallo, None);
        assert!(motor.session().is_blocked("9.9.9.9".parse().expect("ip")));
        motor.session().stop().await;
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn se_entiende_comprimida_y_se_acota_lo_que_ocupa() {
        assert_eq!(
            entender(LISTA.into()).await.expect("texto").len(),
            4,
            "de cuatro formatos"
        );
        assert_eq!(entender(gz(LISTA.as_bytes())).await.expect("gz").len(), 4);

        let base = carpeta("zip");
        std::fs::write(base.join("ipfilter.dat"), LISTA).expect("dat");
        let hecho = std::process::Command::new("/usr/bin/zip")
            .args(["-q", "lista.zip", "ipfilter.dat"])
            .current_dir(&base)
            .status()
            .expect("zip");
        assert!(hecho.success());
        let zip = std::fs::read(base.join("lista.zip")).expect("leer");
        assert_eq!(entender(zip).await.expect("zip").len(), 4);

        // Pocos KB comprimidos que ocupan más de lo que se admite.
        let bomba = gz(&vec![b'\n'; MAXIMO_TEXTO + 1]);
        assert!(bomba.len() < MAXIMO_RECIBIDO);
        let error = entender(bomba).await.err().expect("bomba");
        assert!(error.to_string().contains("demasiado grande"), "{error}");
        assert!(entender(b"<html>no</html>".to_vec()).await.is_err());
        assert!(entender(Vec::new()).await.is_err());
        let grande = base.join("grande");
        std::fs::File::create(&grande)
            .and_then(|f| f.set_len(MAXIMO_RECIBIDO as u64 + 1))
            .expect("grande");
        assert!(leer(&OrigenBloqueo::Archivo(grande), None).await.is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn se_baja_acotada_y_nunca_de_la_red_de_casa() {
        let servidor = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("servidor");
        let puerto = servidor.local_addr().expect("puerto").port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = servidor.accept().await {
                tokio::spawn(async move {
                    let mut leido = vec![0; 4096];
                    let n = s.read(&mut leido).await.unwrap_or(0);
                    let pedido = String::from_utf8_lossy(&leido[..n]).into_owned();
                    if pedido.starts_with("GET /buena") {
                        let _ = s
                            .write_all(
                                format!(
                                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{LISTA}",
                                    LISTA.len()
                                )
                                .as_bytes(),
                            )
                            .await;
                    } else if pedido.starts_with("GET /sin-fin") {
                        let _ = s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await;
                        while s.write_all(&[b'1'; 65536]).await.is_ok() {}
                    } else {
                        let _ = s
                            .write_all(b"HTTP/1.1 404 No\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
                            .await;
                    }
                });
            }
        });
        let red = SemillasWeb::para_pruebas();
        let en = |camino: &str| format!("http://127.0.0.1:{puerto}/{camino}?clave=secreta");
        assert_eq!(
            bajar(&red, &en("buena")).await.expect("buena"),
            LISTA.as_bytes()
        );
        let error = bajar(&red, &en("sin-fin")).await.expect_err("sin fin");
        assert!(error.to_string().contains("demasiado grande"), "{error}");
        let error = bajar(&red, &en("nada")).await.expect_err("404");
        assert!(error.to_string().contains("404"));

        let de_verdad = SemillasWeb::nuevas(None);
        for url in [en("buena"), "https://192.168.1.1/lista".to_owned()] {
            let error = bajar(&de_verdad, &url).await.expect_err("de casa");
            assert!(!error.to_string().contains("secreta"));
        }
    }

    #[test]
    fn un_rango_ipv6_se_reparte_en_bloques_exactos() {
        let ip = |t: &str| t.parse::<Ipv6Addr>().expect("ip").to_bits();
        let texto = |a: &str, b: &str| {
            bloques(ip(a), ip(b))
                .into_iter()
                .map(|(red, largo)| format!("{red}/{largo}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            texto("2001:db8::", "2001:db8:ffff:ffff:ffff:ffff:ffff:ffff"),
            ["2001:db8::/32"]
        );
        assert_eq!(texto("::1", "::1"), ["::1/128"]);
        assert_eq!(
            texto("::1", "::6"),
            ["::1/128", "::2/127", "::4/127", "::6/128"]
        );
        assert_eq!(
            texto("::", "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ["::/1", "8000::/1"]
        );
    }

    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_dos_listas_publicas() {
        let red = SemillasWeb::nuevas(None);
        for url in [
            "https://upd.emule-security.org/ipfilter.zip",
            "https://raw.githubusercontent.com/Naunter/BT_BlockLists/master/bt_blocklists.gz",
        ] {
            let lista = entender(bajar(&red, url).await.expect("bajar"))
                .await
                .expect("leer");
            println!("{} entradas", lista.len());
            assert!(lista.len() > 1_000);
        }
    }

    #[tokio::test]
    #[ignore = "usa la red y arranca aMule"]
    async fn en_vivo_amule_lee_la_lista_y_la_suelta_en_marcha() {
        let base = carpeta("amule");
        let archivo = base.join("lista.txt");
        std::fs::write(&archivo, LISTA).expect("lista");
        crate::manager::ed2k::amule_ya_instalado(&base.join("amule"));
        let manager = gestor(&base);
        manager
            .poner_lista_bloqueo(OrigenBloqueo::Archivo(archivo))
            .await
            .expect("poner");
        manager.activar_amule(|_| {}).await.expect("aMule");
        let registro = base.join("amule/config/logfile");
        // Lo que dice de cada carga, en el idioma del Mac: que empieza, y cuántas saca de cada archivo.
        let cargas = async |cuantas: usize| {
            for _ in 0..60 {
                let texto = std::fs::read(&registro).unwrap_or_default();
                let texto = String::from_utf8_lossy(&texto).into_owned();
                let lineas: Vec<String> = texto
                    .lines()
                    .filter(|l| l.contains("/ipfilter.dat'") || l.contains("'ipfilter.dat'"))
                    .map(str::to_owned)
                    .collect();
                if lineas.len() >= cuantas {
                    return lineas;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            panic!("aMule no dice que haya cargado la lista");
        };
        let antes = cargas(2).await;
        println!("{antes:#?}");
        assert!(antes.iter().any(|l| l.contains(" 4 ")), "{antes:?}");
        manager.quitar_lista_bloqueo().await;
        // Vacía no dice cuántas: basta con que haya vuelto a leerla.
        let despues = cargas(3).await;
        println!("{despues:#?}");
        manager.detener_amule().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}
