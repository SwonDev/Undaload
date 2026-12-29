//! Enlaces públicos de MEGA. La clave viene en el fragmento del enlace: no sale nunca del Mac ni entra en la lista de
//! descargas. Vive en memoria y, mientras la descarga siga pendiente, en el almacén secreto que ponga la app.
//!
//! MEGA cifra cada archivo con AES-128 en modo CTR. Su clave son 32 bytes: los 16 primeros, mezclados con los 16
//! últimos, dan la llave; de los últimos, 8 son el principio del contador y 8 la suma con la que se comprueba.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use aes::Aes128;
use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit, KeyIvInit, StreamCipher};
use base64::Engine as _;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use reqwest::Url;
use serde_json::{Value, json};
use zeroize::{Zeroize, Zeroizing};

use super::{Directas, ErrorIntento, MAX_TAMANO_BYTES, bloquear};
use crate::engine::EstadoDescarga;
use crate::enlaces::{Alojamiento, ArchivoCompartido, Resuelto};
use undaload_sources::net::Request;

const API: &str = "https://g.api.mega.co.nz/cs";
const MAX_NODOS: usize = 10_000;
const MAX_ATRIBUTOS: usize = 64 * 1024;
const VIDA_PREVIA: Duration = Duration::from_secs(10 * 60);
const MAX_CLAVES: usize = 10_000;
/// Lo que se espera si MEGA dice que se ha agotado el cupo y no hasta cuándo.
const ESPERA_SIN_PLAZO: Duration = Duration::from_secs(30 * 60);
const ESPERA_MAXIMA: Duration = Duration::from_secs(24 * 60 * 60);

type MegaCtr = ctr::Ctr128BE<Aes128>;

/// Bytes secretos, borrados al destruir su último dueño.
#[derive(Clone, PartialEq, Eq)]
pub struct ClaveMega(Vec<u8>);

impl ClaveMega {
    /// Construye una clave leída del almacén de secretos si su largo es válido.
    #[must_use]
    pub fn desde_bytes(mut bytes: Vec<u8>) -> Option<Self> {
        if matches!(bytes.len(), 16 | 32) {
            Some(Self(bytes))
        } else {
            bytes.zeroize();
            None
        }
    }

    /// Los bytes que se entregan directamente al Llavero; no se deben imprimir ni registrar.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    fn nueva(mut bytes: Vec<u8>, largo: usize) -> Option<Self> {
        if bytes.len() == largo {
            Some(Self(bytes))
        } else {
            bytes.zeroize();
            None
        }
    }

    fn aes(&self) -> Option<Zeroizing<[u8; 16]>> {
        match self.0.len() {
            16 => self.0.as_slice().try_into().ok().map(Zeroizing::new),
            32 => {
                let mut clave = Zeroizing::new([0; 16]);
                for (i, byte) in clave.iter_mut().enumerate() {
                    *byte = self.0[i] ^ self.0[i + 16];
                }
                Some(clave)
            }
            _ => None,
        }
    }
}

impl fmt::Debug for ClaveMega {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClaveMega(<oculta>)")
    }
}

impl Drop for ClaveMega {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

pub(super) struct ClaveMegaGuardada {
    clave: ClaveMega,
    vence: Option<Instant>,
}

pub(super) struct EnlaceMega {
    pub(super) canonica: String,
    manejador: String,
    carpeta: Option<String>,
    es_carpeta: bool,
    clave: Option<ClaveMega>,
    /// Lo que señala dentro de la carpeta compartida: uno de sus archivos o una de sus carpetas.
    dentro: Option<String>,
}

/// Reconoce formatos modernos y antiguos sin dejar la clave en una dirección persistente.
pub(super) fn leer_enlace(texto: &str) -> Option<EnlaceMega> {
    let mut url = Url::parse(texto.trim()).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some_and(|puerto| puerto != 443)
        || !matches!(
            url.host_str()?,
            "mega.nz" | "www.mega.nz" | "mega.co.nz" | "www.mega.co.nz"
        )
    {
        return None;
    }
    let partes: Vec<String> = url
        .path_segments()?
        .filter(|parte| !parte.is_empty())
        .map(str::to_owned)
        .collect();
    let fragmento = url.fragment().map(str::to_owned);
    let (manejador, carpeta, es_carpeta, clave_texto) = match partes.as_slice() {
        [tipo, manejador]
            if matches!(tipo.as_str(), "file" | "embed") && codigo_valido(manejador) =>
        {
            (manejador.clone(), None, false, fragmento)
        }
        [tipo, manejador] if tipo == "folder" && codigo_valido(manejador) => {
            (manejador.clone(), None, true, fragmento)
        }
        [tipo, raiz, archivo, manejador]
            if tipo == "folder"
                && archivo == "file"
                && codigo_valido(raiz)
                && codigo_valido(manejador) =>
        {
            (manejador.clone(), Some(raiz.clone()), false, fragmento)
        }
        [] => {
            let fragmento = fragmento.as_deref()?;
            let (carpeta, resto) = match fragmento.strip_prefix("F!") {
                Some(resto) => (true, resto),
                None => (false, fragmento.strip_prefix('!')?),
            };
            let (manejador, clave) = resto.split_once('!')?;
            if !codigo_valido(manejador) {
                return None;
            }
            if carpeta {
                (manejador.to_owned(), None, true, Some(clave.to_owned()))
            } else {
                (manejador.to_owned(), None, false, Some(clave.to_owned()))
            }
        }
        _ => return None,
    };
    let (clave_texto, dentro) = match clave_texto {
        Some(texto) if es_carpeta => separar_lo_de_dentro(&texto)?,
        otro => (otro, None),
    };
    let clave = match clave_texto.map(Zeroizing::new).filter(|c| !c.is_empty()) {
        Some(texto) => {
            if texto.len() > 128 {
                return None;
            }
            let bytes = URL_SAFE_NO_PAD
                .decode(texto.as_str())
                .or_else(|_| URL_SAFE.decode(texto.as_str()))
                .ok()?;
            let largo = if es_carpeta { 16 } else { 32 };
            Some(ClaveMega::nueva(bytes, largo)?)
        }
        None => None,
    };
    if clave.is_some() && carpeta.is_some() {
        return None;
    }
    url.set_host(Some("mega.nz")).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    let mut segmentos = url.path_segments_mut().ok()?;
    segmentos.clear();
    if let Some(raiz) = &carpeta {
        segmentos
            .push("folder")
            .push(raiz)
            .push("file")
            .push(&manejador);
    } else {
        segmentos
            .push(if es_carpeta { "folder" } else { "file" })
            .push(&manejador);
    }
    drop(segmentos);
    Some(EnlaceMega {
        canonica: url.into(),
        manejador,
        carpeta,
        es_carpeta,
        clave,
        dentro,
    })
}

/// De `clave/file/código`, `clave/folder/código` o `clave!código`, la clave y el código.
fn separar_lo_de_dentro(texto: &str) -> Option<(Option<String>, Option<String>)> {
    let partes: Vec<&str> = texto.split(['/', '!']).collect();
    let dentro = match partes.as_slice() {
        [_] => None,
        [_, codigo] | [_, "file" | "folder", codigo] if codigo_valido(codigo) => {
            Some((*codigo).to_owned())
        }
        _ => return None,
    };
    Some((partes.first().map(|clave| (*clave).to_owned()), dentro))
}

fn codigo_valido(texto: &str) -> bool {
    (6..=64).contains(&texto.len())
        && texto
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub(super) fn direccion_publica(texto: &str) -> Option<String> {
    leer_enlace(texto).map(|enlace| enlace.canonica)
}

fn descifrar_ecb(clave: &[u8; 16], cifrado: &[u8]) -> Option<Vec<u8>> {
    if cifrado.is_empty() || !cifrado.len().is_multiple_of(16) || cifrado.len() > MAX_ATRIBUTOS {
        return None;
    }
    let cifrador = Aes128::new_from_slice(clave).ok()?;
    let mut claro = cifrado.to_vec();
    for trozo in claro.as_chunks_mut::<16>().0 {
        let mut bloque = aes::cipher::Block::<Aes128>::default();
        bloque.copy_from_slice(trozo);
        cifrador.decrypt_block(&mut bloque);
        trozo.copy_from_slice(&bloque);
    }
    Some(claro)
}

fn nombre_de_atributos(clave: &ClaveMega, atributos: &str) -> Option<String> {
    let cifrado = URL_SAFE_NO_PAD
        .decode(atributos)
        .or_else(|_| URL_SAFE.decode(atributos))
        .ok()?;
    let llave = clave.aes()?;
    let cifrado = descifrar_cbc_cero(&llave, &cifrado)?;
    let fin = cifrado
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(cifrado.len());
    let claro = cifrado.get(..fin)?.strip_prefix(b"MEGA")?;
    let datos: Value = serde_json::from_slice(claro).ok()?;
    let nombre = datos.get("n")?.as_str()?;
    let nombre = super::sanear_nombre(nombre);
    (!nombre.is_empty()).then_some(nombre)
}

fn descifrar_cbc_cero(clave: &[u8; 16], cifrado: &[u8]) -> Option<Vec<u8>> {
    if cifrado.is_empty() || !cifrado.len().is_multiple_of(16) || cifrado.len() > MAX_ATRIBUTOS {
        return None;
    }
    let cifrador = Aes128::new_from_slice(clave).ok()?;
    let mut anterior = [0; 16];
    let mut claro = Vec::with_capacity(cifrado.len());
    for trozo in cifrado.as_chunks::<16>().0 {
        let mut bloque = aes::cipher::Block::<Aes128>::default();
        bloque.copy_from_slice(trozo);
        cifrador.decrypt_block(&mut bloque);
        let mut descifrado = [0; 16];
        for i in 0..16 {
            descifrado[i] = bloque[i] ^ anterior[i];
        }
        claro.extend_from_slice(&descifrado);
        anterior.copy_from_slice(trozo);
    }
    Some(claro)
}

#[cfg(test)]
fn cifrar_ecb(clave: &[u8; 16], claro: &[u8]) -> Option<Vec<u8>> {
    if claro.is_empty() || !claro.len().is_multiple_of(16) {
        return None;
    }
    let cifrador = Aes128::new_from_slice(clave).ok()?;
    let mut cifrado = claro.to_vec();
    for trozo in cifrado.as_chunks_mut::<16>().0 {
        let mut bloque = aes::cipher::Block::<Aes128>::default();
        bloque.copy_from_slice(trozo);
        cifrador.encrypt_block(&mut bloque);
        trozo.copy_from_slice(&bloque);
    }
    Some(cifrado)
}

fn api_valor(valor: Value) -> Result<Value, ErrorIntento> {
    let respuesta = valor
        .as_array()
        .and_then(|lista| lista.first())
        .unwrap_or(&valor);
    let codigo = respuesta
        .as_i64()
        .or_else(|| respuesta.get("e").and_then(Value::as_i64))
        .filter(|codigo| *codigo < 0);
    if let Some(codigo) = codigo {
        let espera = respuesta["tl"]
            .as_u64()
            .or_else(|| valor["tl"].as_u64())
            .map(Duration::from_secs);
        return Err(match codigo {
            -8 | -9 | -11 => ErrorIntento::Perdido(
                "MEGA no encuentra ese enlace; puede haber caducado, haberse borrado o pedir permiso".to_owned(),
            ),
            // Internos, demasiado seguido o demasiadas conexiones, o fuera de servicio un rato.
            -1 | -3 | -4 | -18 | -19 => ErrorIntento::Transitorio {
                motivo: "MEGA ha pedido una pausa antes de continuar".to_owned(),
                espera_sugerida: Some(Duration::from_secs(60)),
            },
            // Al bajar, -6 es que incumplía sus condiciones.
            -6 | -16 => ErrorIntento::Perdido("MEGA ha retirado ese enlace".to_owned()),
            -17 | -24 => cupo_agotado("MEGA", espera),
            _ => ErrorIntento::FalloEspejo(format!("MEGA rechazó el enlace (código {codigo})")),
        });
    }
    Ok(respuesta.clone())
}

/// El cupo gratuito se espera; nunca se prueba antes por otro camino.
pub(super) fn cupo_agotado(sitio: &str, indicada: Option<Duration>) -> ErrorIntento {
    let indicada = indicada.filter(|duracion| !duracion.is_zero());
    let espera = indicada.unwrap_or(ESPERA_SIN_PLAZO).min(ESPERA_MAXIMA);
    let motivo = if indicada.is_some() {
        format!(
            "{sitio} ha agotado el cupo gratuito; Undaload volverá a probar en {}",
            tiempo(espera)
        )
    } else {
        format!(
            "{sitio} ha agotado el cupo gratuito y no dice cuándo se renueva; Undaload volverá a probar en {}",
            tiempo(espera)
        )
    };
    ErrorIntento::Cuota { motivo, espera }
}

fn tiempo(duracion: Duration) -> String {
    let segundos = duracion.as_secs();
    let horas = segundos / 3600;
    let minutos = segundos % 3600 / 60;
    match (horas, minutos) {
        (h, _) if h > 0 => format!("{h} h"),
        (_, m) if m > 0 => format!("{m} min"),
        _ => format!("{} s", segundos % 60),
    }
}

fn nombre_de_respuesta(valor: &Value, clave: &ClaveMega) -> Result<String, ErrorIntento> {
    let atributos = valor["at"].as_str().ok_or_else(|| {
        ErrorIntento::FalloEspejo("MEGA no entregó el nombre cifrado del archivo".to_owned())
    })?;
    nombre_de_atributos(clave, atributos).ok_or_else(|| {
        ErrorIntento::FalloEspejo(
            "La clave de MEGA no permite leer el nombre del archivo".to_owned(),
        )
    })
}

fn tamano_de_respuesta(valor: &Value) -> Result<u64, ErrorIntento> {
    let tamano = valor["s"].as_u64().ok_or_else(|| {
        ErrorIntento::FalloEspejo("MEGA no indicó el tamaño del archivo".to_owned())
    })?;
    if tamano > MAX_TAMANO_BYTES {
        return Err(ErrorIntento::NoRecuperable(super::demasiado_grande()));
    }
    Ok(tamano)
}

/// ¿Es de MEGA, o uno de los servidores en los que guarda los archivos?
pub(super) fn es_suyo(host: &str) -> bool {
    ["mega.nz", "mega.co.nz"].iter().any(|suyo| {
        host.strip_suffix(suyo)
            .is_some_and(|antes| antes.is_empty() || antes.ends_with('.') && antes.len() > 1)
    })
}

fn enlace_de_descarga(valor: &Value) -> Result<String, ErrorIntento> {
    let texto = valor["g"].as_str().ok_or_else(|| {
        ErrorIntento::FalloEspejo("MEGA no dio una dirección de descarga".to_owned())
    })?;
    let url = Url::parse(texto).map_err(|_| {
        ErrorIntento::FalloEspejo("MEGA dio una dirección de descarga no válida".to_owned())
    })?;
    let host = url.host_str().unwrap_or_default();
    let local_de_pruebas =
        cfg!(test) && url.scheme() == "http" && host == "127.0.0.1" && url.port().is_some();
    if !(url.scheme() == "https" && es_suyo(host) || local_de_pruebas)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some_and(|puerto| puerto != 443) && !local_de_pruebas
    {
        return Err(ErrorIntento::FalloEspejo(
            "MEGA devolvió una dirección de descarga fuera de sus servidores".to_owned(),
        ));
    }
    Ok(url.into())
}

static SIGUIENTE: AtomicU64 = AtomicU64::new(1);

impl Directas {
    pub(super) async fn resolver_enlace_mega(
        &self,
        texto: &str,
    ) -> Option<Result<Resuelto, ErrorIntento>> {
        let enlace = leer_enlace(texto)?;
        let clave = if let Some(clave) = enlace.clave.clone() {
            self.guardar_clave_mega(&enlace.canonica, clave.clone(), true);
            clave
        } else {
            let Some(clave) = self.recuperar_clave_mega(&enlace.canonica).await else {
                return Some(Err(ErrorIntento::FalloEspejo(
                    super::FALLO_CLAVE_MEGA.to_owned(),
                )));
            };
            clave
        };
        Some(self.resolver_mega(&enlace, &clave).await)
    }

    /// La clave de memoria o, si ahí no está, la del Llavero: al abrir la app pudo estar cerrado.
    async fn recuperar_clave_mega(&self, canonica: &str) -> Option<ClaveMega> {
        if let Some(clave) = self.clave_mega(canonica) {
            return Some(clave);
        }
        let almacen = self.inner.almacen_claves_mega.clone()?;
        let id = bloquear(&self.inner.estado)
            .entradas
            .iter()
            .find(|entrada| entrada.url == canonica)
            .map(|entrada| entrada.id.clone())?;
        let clave = tokio::task::spawn_blocking(move || almacen.leer(&id))
            .await
            .ok()?
            .ok()??;
        self.guardar_clave_mega(canonica, clave.clone(), false);
        Some(clave)
    }

    pub(super) fn preparar_url_mega(&self, texto: &str) -> Option<String> {
        let enlace = leer_enlace(texto)?;
        if let Some(clave) = enlace.clave {
            self.guardar_clave_mega(&enlace.canonica, clave, false);
        } else if let Some(guardada) = bloquear(&self.inner.mega_claves).get_mut(&enlace.canonica) {
            guardada.vence = None;
        }
        Some(enlace.canonica)
    }

    /// La clave con la que se descifra una descarga, o nada si no es de MEGA. Que falte es un fallo: lo bajado está
    /// cifrado y no puede darse por bueno.
    pub(super) fn clave_mega_para_id(&self, id: &str) -> Result<Option<ClaveMega>, ErrorIntento> {
        let enlace = bloquear(&self.inner.estado)
            .entradas
            .iter()
            .find(|entrada| entrada.id == id)
            .and_then(|entrada| leer_enlace(&entrada.url));
        let Some(enlace) = enlace else {
            return Ok(None);
        };
        self.clave_mega(&enlace.canonica)
            .map(Some)
            .ok_or_else(|| ErrorIntento::FalloEspejo(super::FALLO_CLAVE_MEGA.to_owned()))
    }

    /// ¿Se está bajando, o a punto? Entonces su clave ya vale y nada la cambia ni le pone fecha.
    fn mega_en_marcha(&self, canonica: &str) -> bool {
        bloquear(&self.inner.estado).entradas.iter().any(|entrada| {
            entrada.url == canonica
                && matches!(
                    entrada.estado,
                    EstadoDescarga::Descargando | EstadoDescarga::EnCola | EstadoDescarga::Pausada
                )
        })
    }

    pub(super) fn quitar_clave_mega_url(&self, url: &str) {
        if let Some(enlace) = leer_enlace(url) {
            bloquear(&self.inner.mega_claves).remove(&enlace.canonica);
        }
    }

    pub(super) fn guardar_clave_mega(&self, url: &str, clave: ClaveMega, temporal: bool) {
        let en_marcha = self.mega_en_marcha(url);
        let vence = temporal.then(|| Instant::now() + VIDA_PREVIA);
        let mut claves = bloquear(&self.inner.mega_claves);
        // Mirar otra vez el enlace de algo que se está bajando, aunque sea con la clave mal copiada, no lo estropea.
        if en_marcha
            && let Some(suya) = claves.get(url)
            && suya.vence.is_none()
        {
            return;
        }
        claves.retain(|_, guardada| guardada.vence.is_none_or(|fin| fin > Instant::now()));
        if claves.len() >= MAX_CLAVES
            && !claves.contains_key(url)
            && let Some(vieja) = claves
                .iter()
                .filter_map(|(direccion, guardada)| guardada.vence.map(|_| direccion.clone()))
                .next()
        {
            claves.remove(&vieja);
        }
        claves.insert(url.to_owned(), ClaveMegaGuardada { clave, vence });
    }

    fn clave_mega(&self, url: &str) -> Option<ClaveMega> {
        let mut claves = bloquear(&self.inner.mega_claves);
        if claves
            .get(url)
            .is_some_and(|guardada| guardada.vence.is_some_and(|fin| fin <= Instant::now()))
        {
            claves.remove(url);
            return None;
        }
        claves.get(url).map(|guardada| guardada.clave.clone())
    }

    pub(super) fn persistir_clave_mega(
        &self,
        id: &str,
        url: &str,
    ) -> std::result::Result<bool, String> {
        let Some(almacen) = &self.inner.almacen_claves_mega else {
            return Ok(false);
        };
        let Some(enlace) = leer_enlace(url) else {
            return Ok(false);
        };
        let Some(clave) = self.clave_mega(&enlace.canonica) else {
            return Ok(false);
        };
        almacen
            .guardar(id, &clave)
            .map_err(|_| "No se pudo guardar la clave de MEGA en el Llavero".to_owned())?;
        Ok(true)
    }

    pub(super) fn fijar_clave_mega(&self, id: &str) {
        let url = {
            bloquear(&self.inner.estado)
                .entradas
                .iter()
                .find(|entrada| entrada.id == id)
                .map(|entrada| entrada.url.clone())
        };
        if let Some(url) = url
            && let Some(enlace) = leer_enlace(&url)
            && let Some(guardada) = bloquear(&self.inner.mega_claves).get_mut(&enlace.canonica)
        {
            guardada.vence = None;
        }
    }

    pub(super) fn limpiar_clave_mega(&self, id: &str) -> std::result::Result<(), String> {
        let url = {
            bloquear(&self.inner.estado)
                .entradas
                .iter()
                .find(|entrada| entrada.id == id)
                .map(|entrada| entrada.url.clone())
        };
        self.limpiar_clave_mega_con_url(id, url.as_deref())
    }

    pub(super) fn limpiar_clave_mega_con_url(
        &self,
        id: &str,
        url: Option<&str>,
    ) -> std::result::Result<(), String> {
        if let Some(almacen) = &self.inner.almacen_claves_mega {
            almacen
                .borrar(id)
                .map_err(|_| "No se pudo borrar la clave de MEGA del Llavero".to_owned())?;
        }
        if let Some(url) = url {
            self.quitar_clave_mega_url(url);
        }
        Ok(())
    }

    async fn preguntar_mega(&self, url: &str, comando: Value) -> Result<Value, ErrorIntento> {
        #[cfg(test)]
        let api_base = bloquear(&self.inner.api_mega_prueba)
            .clone()
            .unwrap_or_else(|| API.to_owned());
        #[cfg(not(test))]
        let api_base = API.to_owned();
        let mut api = Url::parse(&api_base)
            .map_err(|_| ErrorIntento::NoRecuperable("la dirección de MEGA no vale".to_owned()))?;
        api.query_pairs_mut()
            .append_pair("id", &SIGUIENTE.fetch_add(1, Ordering::Relaxed).to_string());
        if let Some(enlace) = leer_enlace(url)
            && let Some(raiz) = enlace
                .carpeta
                .or_else(|| enlace.es_carpeta.then_some(enlace.manejador))
        {
            api.query_pairs_mut().append_pair("n", &raiz);
        }
        let cuerpo = serde_json::to_string(&vec![comando]).map_err(|_| {
            ErrorIntento::NoRecuperable("no se pudo preparar la pregunta a MEGA".to_owned())
        })?;
        let respuesta = self
            .preguntar_api_pedido(Request::post(
                api.to_string(),
                cuerpo,
                vec![("User-Agent".to_owned(), undaload_sources::agente())],
            ))
            .await
            .map_err(|fallo| match fallo {
                crate::enlaces::FalloEnlace::Definitivo(motivo)
                | crate::enlaces::FalloEnlace::Perdido(motivo) => ErrorIntento::FalloEspejo(motivo),
                crate::enlaces::FalloEnlace::Pasajero(motivo) => ErrorIntento::Transitorio {
                    motivo,
                    espera_sugerida: None,
                },
                crate::enlaces::FalloEnlace::Cuenta(falta) => ErrorIntento::Cuenta(falta),
            })?;
        let datos: Value = serde_json::from_str(&respuesta.1).map_err(|_| {
            ErrorIntento::FalloEspejo("MEGA contestó con datos que no se entienden".to_owned())
        })?;
        api_valor(datos)
    }

    async fn resolver_mega(
        &self,
        enlace: &EnlaceMega,
        clave: &ClaveMega,
    ) -> Result<Resuelto, ErrorIntento> {
        if enlace.es_carpeta {
            return self.resolver_carpeta_mega(enlace, clave).await;
        }
        let comando = if enlace.carpeta.is_some() {
            json!({"a": "g", "g": 1, "n": enlace.manejador, "ssl": 1})
        } else {
            json!({"a": "g", "g": 1, "p": enlace.manejador, "ssl": 1})
        };
        let respuesta = self.preguntar_mega(&enlace.canonica, comando).await?;
        let url = enlace_de_descarga(&respuesta)?;
        let nombre = nombre_de_respuesta(&respuesta, clave)?;
        let tamano = tamano_de_respuesta(&respuesta)?;
        Ok(Resuelto {
            alojamiento: Alojamiento::Mega,
            url,
            espejos: Vec::new(),
            nombre: Some(nombre),
            tamano: Some(tamano),
            sha256: None,
            archivos: Vec::new(),
        })
    }

    async fn resolver_carpeta_mega(
        &self,
        enlace: &EnlaceMega,
        clave_raiz: &ClaveMega,
    ) -> Result<Resuelto, ErrorIntento> {
        if clave_raiz.0.len() != 16 {
            return Err(ErrorIntento::FalloEspejo(
                "la clave de la carpeta de MEGA no es válida".to_owned(),
            ));
        }
        let respuesta = self
            .preguntar_mega(&enlace.canonica, json!({"a": "f", "c": 1, "ca": 1, "r": 1}))
            .await?;
        let nodos = respuesta["f"].as_array().ok_or_else(|| {
            ErrorIntento::FalloEspejo("MEGA no devolvió los archivos de esa carpeta".to_owned())
        })?;
        if nodos.len() > MAX_NODOS {
            return Err(ErrorIntento::NoRecuperable(format!(
                "la carpeta contiene más de {MAX_NODOS} elementos"
            )));
        }
        // La primera es la carpeta compartida. Su código no es el del enlace, y es con el que van cifradas las claves.
        let raiz = nodos
            .iter()
            .find(|nodo| nodo["t"].as_u64() == Some(1))
            .and_then(|nodo| nodo["h"].as_str())
            .unwrap_or_default();
        let descendientes = enlace
            .dentro
            .as_deref()
            .map(|dentro| lo_que_cuelga(nodos, dentro));
        let mut nombre_carpeta = None;
        let mut archivos = Vec::new();
        let mut sin_leer = 0_usize;
        for nodo in nodos {
            let Some(manejador) = nodo["h"].as_str().filter(|id| codigo_valido(id)) else {
                sin_leer += 1;
                continue;
            };
            let tipo = nodo["t"].as_u64();
            let elegida = enlace.dentro.as_deref().unwrap_or(raiz);
            if tipo == Some(1) && manejador == elegida {
                nombre_carpeta = abrir_nodo(nodo, clave_raiz, raiz, 16).map(|(_, nombre)| nombre);
            }
            if tipo != Some(0)
                || descendientes
                    .as_ref()
                    .is_some_and(|suyos| !suyos.contains(manejador))
            {
                continue;
            }
            // Uno que no se entiende no se lleva por delante a los demás.
            let Some((clave_archivo, nombre)) = abrir_nodo(nodo, clave_raiz, raiz, 32) else {
                sin_leer += 1;
                continue;
            };
            let tamano = nodo["s"].as_u64();
            let url = format!(
                "https://mega.nz/folder/{}/file/{manejador}",
                enlace.manejador
            );
            self.guardar_clave_mega(&url, clave_archivo, true);
            archivos.push(ArchivoCompartido {
                url,
                nombre,
                tamano,
                sha256: None,
            });
        }
        if archivos.is_empty() {
            return Err(ErrorIntento::FalloEspejo(
                if sin_leer > 0 {
                    "La clave de ese enlace de MEGA no abre sus archivos: comprueba que esté entero"
                } else {
                    "Esa carpeta de MEGA está vacía"
                }
                .to_owned(),
            ));
        }
        Ok(Resuelto {
            alojamiento: Alojamiento::Mega,
            url: enlace.canonica.clone(),
            espejos: Vec::new(),
            nombre: Some(nombre_carpeta.unwrap_or_else(|| "Carpeta de MEGA".to_owned())),
            tamano: None,
            sha256: None,
            archivos,
        })
    }
}

/// Un archivo o todo lo que hay dentro de una carpeta, a cualquier profundidad.
fn lo_que_cuelga<'a>(nodos: &'a [Value], de: &'a str) -> HashSet<&'a str> {
    let mut hijos: HashMap<&str, Vec<&str>> = HashMap::new();
    for nodo in nodos {
        if let (Some(padre), Some(suyo)) = (nodo["p"].as_str(), nodo["h"].as_str()) {
            hijos.entry(padre).or_default().push(suyo);
        }
    }
    let mut suyos = HashSet::new();
    let mut pendientes = vec![de];
    while let Some(este) = pendientes.pop() {
        if suyos.insert(este) {
            pendientes.extend(hijos.get(este).into_iter().flatten());
        }
    }
    suyos
}

/// Descifra la clave y el nombre de un elemento de una carpeta compartida. Puede traer la clave cifrada para varios
/// (`de:clave/de:clave`): se prueba antes la de esta carpeta, y la buena es la que deja leer el nombre.
fn abrir_nodo(
    nodo: &Value,
    clave_raiz: &ClaveMega,
    raiz: &str,
    largo: usize,
) -> Option<(ClaveMega, String)> {
    let atributos = nodo["at"].as_str().or_else(|| nodo["a"].as_str())?;
    let llave = clave_raiz.aes()?;
    let mut cifradas: Vec<(&str, &str)> = nodo["k"]
        .as_str()?
        .split('/')
        .filter_map(|una| una.split_once(':'))
        .take(16)
        .collect();
    cifradas.sort_by_key(|(de, _)| *de != raiz);
    cifradas.into_iter().find_map(|(_, cifrada)| {
        let bytes = URL_SAFE_NO_PAD
            .decode(cifrada)
            .or_else(|_| URL_SAFE.decode(cifrada))
            .ok()?;
        let clave = ClaveMega::nueva(descifrar_ecb(&llave, &bytes)?, largo)?;
        let nombre = nombre_de_atributos(&clave, atributos)?;
        Some((clave, nombre))
    })
}

/// Lo descifrado, a medias o por colocar: se borra al soltarlo.
pub(super) struct DescifradoTemporal(PathBuf);

impl DescifradoTemporal {
    pub(super) fn ruta(&self) -> &Path {
        &self.0
    }
}

impl Drop for DescifradoTemporal {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Por qué no sale el archivo de lo bajado.
#[derive(Debug)]
pub(super) enum FalloDescifrado {
    /// Lo bajado no es lo que se subió: no se guarda nada.
    NoCuadra,
    /// La descarga se ha parado mientras tanto.
    Parada,
    /// La clave no es de un archivo.
    Clave,
    Disco(std::io::Error),
}

impl From<std::io::Error> for FalloDescifrado {
    fn from(error: std::io::Error) -> Self {
        Self::Disco(error)
    }
}

/// Cuánto miden los trozos que suma MEGA: 128 KiB, 256, 384… y de 1 MiB en adelante, todos iguales.
fn trozo_siguiente(actual: usize) -> usize {
    (actual + TROZO_PRIMERO).min(TROZO_MAYOR)
}

const TROZO_PRIMERO: usize = 128 * 1024;
const TROZO_MAYOR: usize = 1024 * 1024;

/// La suma que MEGA hace de cada archivo: un CBC-MAC por trozo y otro con lo que sale de todos.
struct Suma {
    cifrador: Aes128,
    inicio: [u8; 16],
    total: [u8; 16],
}

impl Suma {
    fn nueva(cifrador: Aes128, nonce: &[u8; 8]) -> Self {
        let mut inicio = [0; 16];
        inicio[..8].copy_from_slice(nonce);
        inicio[8..].copy_from_slice(nonce);
        Self {
            cifrador,
            inicio,
            total: [0; 16],
        }
    }

    fn encadenar(&self, estado: &mut [u8; 16], bloque: &[u8]) {
        let mut cifrado = aes::cipher::Block::<Aes128>::default();
        cifrado.copy_from_slice(estado);
        for (suyo, byte) in cifrado.iter_mut().zip(bloque) {
            *suyo ^= byte;
        }
        self.cifrador.encrypt_block(&mut cifrado);
        estado.copy_from_slice(&cifrado);
    }

    fn trozo(&mut self, claro: &[u8]) {
        let mut suyo = self.inicio;
        for bloque in claro.chunks(16) {
            self.encadenar(&mut suyo, bloque);
        }
        let mut total = self.total;
        self.encadenar(&mut total, &suyo);
        self.total = total;
    }

    fn acabar(&self) -> [u8; 8] {
        let mut suma = [0; 8];
        for i in 0..4 {
            suma[i] = self.total[i] ^ self.total[i + 4];
            suma[i + 4] = self.total[i + 8] ^ self.total[i + 12];
        }
        suma
    }
}

/// Descifra lo bajado en otro archivo, al lado, y comprueba su suma. Solo lo devuelve si cuadra.
pub(super) fn descifrar_temporal(
    cifrado: &Path,
    clave: &ClaveMega,
    tamano: u64,
    sigue: impl Fn() -> bool,
) -> Result<DescifradoTemporal, FalloDescifrado> {
    let (Some(llave), Ok(entera)) = (clave.aes(), <&[u8; 32]>::try_from(clave.0.as_slice())) else {
        return Err(FalloDescifrado::Clave);
    };
    let mut nonce = [0; 8];
    nonce.copy_from_slice(&entera[16..24]);
    let mut contador = [0; 16];
    contador[..8].copy_from_slice(&nonce);
    let (Ok(mut ctr), Ok(cifrador)) = (
        MegaCtr::new_from_slices(&*llave, &contador),
        Aes128::new_from_slice(&*llave),
    ) else {
        return Err(FalloDescifrado::Clave);
    };
    let mut suma = Suma::nueva(cifrador, &nonce);

    let mut entrada = File::open(cifrado)?;
    if entrada.metadata()?.len() != tamano {
        return Err(FalloDescifrado::NoCuadra);
    }
    let ruta = ruta_en_claro(cifrado);
    quitar_lo_descifrado(cifrado)?;
    let mut salida = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&ruta)?;
    let hecho = DescifradoTemporal(ruta);
    let mut bufer = Zeroizing::new(vec![0; TROZO_MAYOR]);
    let mut queda = tamano;
    let mut mide = TROZO_PRIMERO;
    while queda > 0 {
        if !sigue() {
            return Err(FalloDescifrado::Parada);
        }
        let este = usize::try_from(queda).map_or(mide, |queda| queda.min(mide));
        let trozo = &mut bufer[..este];
        entrada.read_exact(trozo)?;
        ctr.apply_keystream(trozo);
        suma.trozo(trozo);
        salida.write_all(trozo)?;
        queda -= este as u64;
        mide = trozo_siguiente(mide);
    }
    if suma.acabar() != entera[24..32] {
        return Err(FalloDescifrado::NoCuadra);
    }
    salida.sync_all()?;
    Ok(hecho)
}

/// Dónde se descifra. Siempre en el mismo sitio: lo que dejara un corte de luz se quita la próxima vez o al quitar la
/// descarga.
fn ruta_en_claro(cifrado: &Path) -> PathBuf {
    let nombre = cifrado.file_name().unwrap_or_default();
    let suyo = crate::hash::sha256_bytes(nombre.as_encoded_bytes());
    cifrado.with_file_name(format!(".mega-{}.parcial", &suyo[..16]))
}

pub(super) fn quitar_lo_descifrado(cifrado: &Path) -> std::io::Result<()> {
    match fs::remove_file(ruta_en_claro(cifrado)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::sync::Arc;

    use crate::directa::AlmacenClavesMega as _;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn atributos_cifrados(clave: &ClaveMega, nombre: &str) -> String {
        let llave = clave.aes().expect("llave AES");
        let aes = Aes128::new_from_slice(&*llave).expect("AES");
        let json = serde_json::to_string(nombre).expect("nombre JSON");
        let mut claro = format!("MEGA{{\"n\":{json}}}").into_bytes();
        claro.resize(claro.len().div_ceil(16) * 16, 0);
        let mut anterior = [0; 16];
        for trozo in claro.as_chunks_mut::<16>().0 {
            let mut bloque = aes::cipher::Block::<Aes128>::default();
            bloque.copy_from_slice(trozo);
            for i in 0..16 {
                bloque[i] ^= anterior[i];
            }
            aes.encrypt_block(&mut bloque);
            trozo.copy_from_slice(&bloque);
            anterior.copy_from_slice(&bloque);
        }
        URL_SAFE_NO_PAD.encode(claro)
    }

    async fn leer_peticion_entera(sock: &mut tokio::net::TcpStream) -> Vec<u8> {
        let mut datos = Vec::new();
        let mut trozo = [0; 2048];
        loop {
            let leidos = sock.read(&mut trozo).await.expect("leer petición");
            if leidos == 0 {
                break;
            }
            datos.extend_from_slice(&trozo[..leidos]);
            let Some(fin_cabeceras) = datos.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let cabeceras = String::from_utf8_lossy(&datos[..fin_cabeceras]);
            let largo = cabeceras
                .lines()
                .find_map(|linea| {
                    let (nombre, valor) = linea.split_once(':')?;
                    nombre
                        .eq_ignore_ascii_case("content-length")
                        .then(|| valor.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            if datos.len() >= fin_cabeceras + 4 + largo {
                break;
            }
        }
        datos
    }

    fn clave_de_prueba(llave: [u8; 16], nonce: [u8; 8], meta: [u8; 8]) -> ClaveMega {
        let mut clave = vec![0; 32];
        clave[16..24].copy_from_slice(&nonce);
        clave[24..32].copy_from_slice(&meta);
        for i in 0..16 {
            clave[i] = llave[i] ^ clave[i + 16];
        }
        ClaveMega(clave)
    }

    #[derive(Default)]
    struct AlmacenMegaPrueba(std::sync::Mutex<HashMap<String, Vec<u8>>>);

    impl super::super::AlmacenClavesMega for AlmacenMegaPrueba {
        fn guardar(&self, id: &str, clave: &ClaveMega) -> std::result::Result<(), String> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(id.to_owned(), clave.bytes().to_vec());
            Ok(())
        }

        fn leer(&self, id: &str) -> std::result::Result<Option<ClaveMega>, String> {
            let bytes = self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(id)
                .cloned();
            Ok(bytes.and_then(ClaveMega::desde_bytes))
        }

        fn borrar(&self, id: &str) -> std::result::Result<(), String> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(id);
            Ok(())
        }
    }

    fn cifrar_prueba(claro: &[u8], llave: &[u8; 16], nonce: &[u8; 8]) -> Vec<u8> {
        let mut iv = [0; 16];
        iv[..8].copy_from_slice(nonce);
        let mut cifrado = claro.to_vec();
        MegaCtr::new_from_slices(llave, &iv)
            .expect("CTR")
            .apply_keystream(&mut cifrado);
        cifrado
    }

    fn meta_prueba(claro: &[u8], llave: &[u8; 16], nonce: &[u8; 8]) -> [u8; 8] {
        let aes = Aes128::new_from_slice(llave).expect("AES");
        let mut final_mac = [0; 16];
        let mut posicion = 0usize;
        let mut tamano_trozo = 128 * 1024;
        while posicion < claro.len() {
            let fin = (posicion + tamano_trozo).min(claro.len());
            let mut mac = [0; 16];
            mac[..8].copy_from_slice(nonce);
            mac[8..].copy_from_slice(nonce);
            for bloque in claro[posicion..fin].chunks(16) {
                let mut estado = aes::cipher::Block::<Aes128>::default();
                estado.copy_from_slice(&mac);
                for (i, byte) in bloque.iter().enumerate() {
                    estado[i] ^= byte;
                }
                aes.encrypt_block(&mut estado);
                mac.copy_from_slice(&estado);
            }
            for i in 0..16 {
                final_mac[i] ^= mac[i];
            }
            let mut estado = aes::cipher::Block::<Aes128>::default();
            estado.copy_from_slice(&final_mac);
            aes.encrypt_block(&mut estado);
            final_mac.copy_from_slice(&estado);
            posicion = fin;
            if tamano_trozo < 1024 * 1024 {
                tamano_trozo = (tamano_trozo + 128 * 1024).min(1024 * 1024);
            }
        }
        let mut meta = [0; 8];
        for i in 0..4 {
            meta[i] = final_mac[i] ^ final_mac[i + 4];
            meta[i + 4] = final_mac[i + 8] ^ final_mac[i + 12];
        }
        meta
    }

    #[test]
    fn reconoce_enlaces_modernos_y_antiguos_sin_guardar_la_clave_en_la_direccion() {
        let llave = URL_SAFE_NO_PAD.encode([7; 32]);
        let moderna = leer_enlace(&format!("https://mega.nz/file/archivo12#{llave}"))
            .expect("enlace moderno");
        assert_eq!(moderna.canonica, "https://mega.nz/file/archivo12");
        assert!(moderna.clave.is_some());

        let legacy =
            leer_enlace(&format!("https://mega.nz/#!archivo12!{llave}")).expect("enlace antiguo");
        assert_eq!(legacy.canonica, "https://mega.nz/file/archivo12");
        assert!(!legacy.canonica.contains(&llave));

        let carpeta = URL_SAFE_NO_PAD.encode([9; 16]);
        let enlace = leer_enlace(&format!("https://mega.nz/folder/carpeta12#{carpeta}"))
            .expect("carpeta pública");
        assert!(enlace.es_carpeta);
        assert_eq!(enlace.canonica, "https://mega.nz/folder/carpeta12");
        assert!(leer_enlace("http://mega.nz/file/archivo12#abc").is_none());

        for (enlace, dentro) in [
            (
                format!("https://mega.nz/folder/carpeta12#{carpeta}/file/dentro01"),
                "dentro01",
            ),
            (
                format!("https://mega.nz/folder/carpeta12#{carpeta}/folder/dentro02"),
                "dentro02",
            ),
            (
                format!("https://mega.nz/#F!carpeta12!{carpeta}!dentro03"),
                "dentro03",
            ),
        ] {
            let leido = leer_enlace(&enlace).expect("algo de una carpeta");
            assert_eq!(leido.canonica, "https://mega.nz/folder/carpeta12");
            assert_eq!(leido.dentro.as_deref(), Some(dentro));
            assert!(leido.clave.is_some());
        }
        let mala = format!("https://mega.nz/folder/carpeta12#{carpeta}/otra/dentro01");
        assert!(leer_enlace(&mala).is_none());
    }

    #[test]
    fn solo_descarga_de_los_servidores_de_mega() {
        for suyo in ["mega.nz", "gfs270n1.userstorage.mega.co.nz"] {
            assert!(es_suyo(suyo), "{suyo}");
        }
        for ajeno in [
            "amega.nz",
            ".mega.nz",
            "mega.nz.example",
            "mega.co.nz.example",
            "",
        ] {
            assert!(!es_suyo(ajeno), "{ajeno}");
        }
    }

    /// La suma, contra una hecha aparte con OpenSSL: más de 1 MiB por trozo y un último bloque incompleto.
    #[test]
    fn la_suma_y_el_cifrado_son_los_de_mega() {
        let llave: [u8; 16] = std::array::from_fn(|i| i as u8);
        let nonce: [u8; 8] = std::array::from_fn(|i| 0xa0 + i as u8);
        let claro: Vec<u8> = (0..5_000_003_usize)
            .map(|i| ((i * 7 + i / 251) % 256) as u8)
            .collect();
        let cifrado = cifrar_prueba(&claro, &llave, &nonce);
        assert_eq!(
            crate::hash::sha256_bytes(&cifrado),
            "fd14e64e919f3b28a3bf89f38db8273b485715879154d17c18d4b37cad87d7b2"
        );
        let meta = [0x88, 0xaf, 0xee, 0x3b, 0x55, 0x3e, 0x87, 0x88];
        let base = crate::directa::pruebas::dir_temporal("mega-vector");
        let ruta = base.join("cifrado");
        fs::write(&ruta, &cifrado).expect("cifrado");
        let clave = clave_de_prueba(llave, nonce, meta);
        let hecho = descifrar_temporal(&ruta, &clave, claro.len() as u64, || true).expect("cuadra");
        assert!(fs::read(hecho.ruta()).expect("en claro") == claro);
        drop(hecho);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn guarda_la_clave_de_mega_solo_en_memoria_y_normaliza_el_id_de_descarga() {
        let clave = URL_SAFE_NO_PAD.encode([0x55; 32]);
        let url = format!("https://mega.nz/file/archivo12#{clave}");
        let canonica = "https://mega.nz/file/archivo12";
        let estado = crate::directa::pruebas::dir_temporal("mega-secreto");
        let destino = crate::directa::pruebas::dir_temporal("mega-secreto-destino");
        let directas =
            Directas::con_politica(&estado, super::super::red::PoliticaRed::PRUEBAS_LOCAL);
        assert_eq!(
            super::super::id_para_url(&url),
            super::super::id_para_url(canonica)
        );
        directas
            .agregar(&url, None, destino.clone())
            .expect("alta de MEGA");
        let guardado = fs::read_to_string(&directas.inner.ruta_estado).expect("estado");
        assert!(!guardado.contains(&clave));
        assert!(guardado.contains(canonica));
        assert!(directas.clave_mega(canonica).is_some());
        assert!(
            directas
                .transferencias()
                .iter()
                .all(|entrada| !entrada.nombre.contains(&clave))
        );
        let _ = fs::remove_dir_all(estado);
        let _ = fs::remove_dir_all(destino);
    }

    #[test]
    fn descifra_ctr_y_rechaza_un_mac_alterado() {
        let base = std::env::temp_dir().join(format!("mega-descifrado-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("carpeta temporal");
        let llave = [0x35; 16];
        let nonce = [0x73; 8];
        let claro: Vec<u8> = (0..220_000).map(|i| (i % 251) as u8).collect();
        let cifrado = cifrar_prueba(&claro, &llave, &nonce);
        let ruta = base.join("archivo.cifrado");
        fs::write(&ruta, &cifrado).expect("cifrado");
        let clave = clave_de_prueba(llave, nonce, meta_prueba(&claro, &llave, &nonce));
        // Lo que dejó un corte de luz no estorba.
        fs::write(ruta_en_claro(&ruta), b"a medias").expect("resto");
        let salida =
            descifrar_temporal(&ruta, &clave, claro.len() as u64, || true).expect("descifrado");
        let ruta_salida = salida.ruta().to_owned();
        assert_eq!(fs::read(&ruta_salida).expect("leer salida"), claro);
        drop(salida);
        assert!(!ruta_salida.exists());

        let mala = clave_de_prueba(llave, nonce, [0; 8]);
        let prueba = |clave: &ClaveMega, tamano: usize, sigue: bool| {
            let fallo = descifrar_temporal(&ruta, clave, tamano as u64, || sigue)
                .err()
                .expect("no sale nada");
            assert!(!ruta_en_claro(&ruta).exists(), "no queda nada descifrado");
            fallo
        };
        let largo = claro.len();
        assert!(matches!(
            prueba(&mala, largo, true),
            FalloDescifrado::NoCuadra
        ));
        assert!(matches!(
            prueba(&clave, largo + 1, true),
            FalloDescifrado::NoCuadra
        ));
        assert!(matches!(
            prueba(&clave, largo, false),
            FalloDescifrado::Parada
        ));
        let de_carpeta = ClaveMega(vec![7; 16]);
        assert!(matches!(
            prueba(&de_carpeta, largo, true),
            FalloDescifrado::Clave
        ));
        drop(clave);
        drop(mala);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn cifra_y_descifra_claves_de_nodos_y_lee_atributos_publicos() {
        let llave = [0x4a; 16];
        let claro = [0x73; 32];
        let cifrado = cifrar_ecb(&llave, &claro).expect("cifrar clave");
        assert_eq!(descifrar_ecb(&llave, &cifrado), Some(claro.to_vec()));

        let clave = ClaveMega([0x19; 32].to_vec());
        let atributos = atributos_cifrados(&clave, "  resumen/../libre.txt  ");
        assert_eq!(
            nombre_de_atributos(&clave, &atributos).as_deref(),
            Some("libre.txt")
        );
    }

    #[test]
    fn informa_del_cupo_de_mega_y_respeta_su_tiempo_de_espera() {
        let ErrorIntento::Cuota { motivo, espera } =
            api_valor(json!([{"e": -17, "tl": 600}])).expect_err("cupo")
        else {
            panic!("el cupo debe esperar");
        };
        assert_eq!(espera, Duration::from_secs(600));
        assert!(motivo.contains("10 min"));

        let ErrorIntento::Cuota { motivo, espera } = api_valor(json!([-17])).expect_err("cupo")
        else {
            panic!("el cupo sin plazo debe esperar");
        };
        assert_eq!(espera, Duration::from_secs(30 * 60));
        assert!(motivo.contains("30 min"));
    }

    #[test]
    fn lo_que_mega_pide_esperar_no_se_da_por_perdido() {
        for codigo in [-1, -3, -4, -18, -19] {
            assert!(matches!(
                api_valor(json!([codigo])),
                Err(ErrorIntento::Transitorio { .. })
            ));
        }
        for codigo in [-6, -8, -9, -11, -16] {
            assert!(matches!(
                api_valor(json!([codigo])),
                Err(ErrorIntento::Perdido(_))
            ));
        }
        assert_eq!(api_valor(json!([{"s": 3}])).ok(), Some(json!({"s": 3})));
    }

    #[test]
    fn volver_a_mirar_un_enlace_que_se_baja_no_le_cambia_la_clave_ni_le_pone_fecha() {
        let estado = crate::directa::pruebas::dir_temporal("mega-otra-mirada");
        let directas =
            Directas::con_politica(&estado, super::super::red::PoliticaRed::PRUEBAS_LOCAL)
                .que_no_empiece(true);
        let canonica = "https://mega.nz/file/archivo12";
        let buena = ClaveMega(vec![0x55; 32]);
        let clave = URL_SAFE_NO_PAD.encode(buena.bytes());
        let id = directas
            .agregar(&format!("{canonica}#{clave}"), None, estado.join("destino"))
            .expect("alta");
        directas.guardar_clave_mega(canonica, ClaveMega(vec![0x11; 32]), true);
        let guardada = bloquear(&directas.inner.mega_claves)
            .get(canonica)
            .map(|una| (una.clave.clone(), una.vence));
        assert_eq!(guardada, Some((buena, None)));

        // Sin ella no hay nada que dar por bueno: lo bajado está cifrado.
        directas.quitar_clave_mega_url(canonica);
        assert!(directas.clave_mega_para_id(&id).is_err());
        let _ = fs::remove_dir_all(estado);
    }

    #[test]
    fn explica_el_tope_de_mega_en_las_unidades_de_la_app() {
        let error = tamano_de_respuesta(&json!({"s": MAX_TAMANO_BYTES + 1}))
            .expect_err("el tamaño supera el tope");
        let ErrorIntento::NoRecuperable(motivo) = error else {
            panic!("el tamaño fuera del tope debe ser definitivo");
        };
        assert!(motivo.contains("214 GB"));
        assert!(!motivo.contains("214748364801"));
    }

    #[tokio::test]
    async fn borra_la_clave_del_almacen_al_quitar_una_descarga_pausada() {
        let estado_path = crate::directa::pruebas::dir_temporal("mega-quitar");
        let destino = crate::directa::pruebas::dir_temporal("mega-quitar-destino");
        let almacen = Arc::new(AlmacenMegaPrueba::default());
        let directas = Directas::con_politica_y_almacen(
            &estado_path,
            super::super::red::PoliticaRed::PRUEBAS_LOCAL,
            Some(almacen.clone()),
        )
        .que_no_empiece(true);
        let clave = URL_SAFE_NO_PAD.encode([0x64; 32]);
        let url = format!("https://mega.nz/file/archivo12#{clave}");
        let id = directas
            .agregar(&url, None, destino.clone())
            .expect("alta pausada");
        assert!(almacen.leer(&id).expect("clave guardada").is_some());

        directas.quitar(&id, false).await.expect("quitar descarga");

        assert!(almacen.leer(&id).expect("clave borrada").is_none());
        let registro = fs::read_to_string(&directas.inner.ruta_estado).expect("estado");
        assert!(!registro.contains(&clave));
        assert!(!registro.contains("archivo12"));
        let _ = fs::remove_dir_all(estado_path);
        let _ = fs::remove_dir_all(destino);
    }

    #[tokio::test]
    async fn api_simulada_de_mega_no_reintenta_sin_esperar_cuando_agota_el_cupo() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("servidor");
        let puerto = listener.local_addr().expect("dirección").port();
        let servidor = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("conexión");
            let peticion = leer_peticion_entera(&mut socket).await;
            let texto = String::from_utf8_lossy(&peticion);
            assert!(texto.starts_with("POST /cs?id="));
            let cuerpo = "[-17]";
            let respuesta = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                cuerpo.len(),
                cuerpo
            );
            socket
                .write_all(respuesta.as_bytes())
                .await
                .expect("respuesta");
        });

        let carpeta = crate::directa::pruebas::dir_temporal("mega-cupo-api");
        let directas =
            Directas::con_politica(&carpeta, super::super::red::PoliticaRed::PRUEBAS_LOCAL);
        *bloquear(&directas.inner.api_mega_prueba) = Some(format!("http://127.0.0.1:{puerto}/cs"));
        let clave = URL_SAFE_NO_PAD.encode([0x28; 32]);
        let url = format!("https://mega.nz/file/archivo12#{clave}");
        let ErrorIntento::Cuota { motivo, espera } = directas
            .resolver_enlace_mega(&url)
            .await
            .expect("enlace MEGA")
            .expect_err("debe respetar el cupo")
        else {
            panic!("el cupo no debe pasar como descarga");
        };
        servidor.await.expect("servidor simulado");
        assert_eq!(espera, Duration::from_secs(30 * 60));
        assert!(motivo.contains("30 min"));
        let _ = fs::remove_dir_all(carpeta);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn conserva_la_clave_al_reabrir_y_reanuda_mega_hasta_la_suma_correcta() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let claro: Vec<u8> = (0..12_000_000_u32)
            .map(|i| (i.wrapping_mul(31) % 251) as u8)
            .collect();
        let llave = [0x42; 16];
        let nonce = [0x19; 8];
        let cifrado = Arc::new(cifrar_prueba(&claro, &llave, &nonce));
        let clave = clave_de_prueba(llave, nonce, meta_prueba(&claro, &llave, &nonce));
        let clave_texto = URL_SAFE_NO_PAD.encode(clave.bytes());
        let atributos = atributos_cifrados(&clave, "muestra libre.bin");

        let descarga_listener = TcpListener::bind("127.0.0.1:0").await.expect("servidor");
        let descarga_addr = descarga_listener.local_addr().expect("dirección");
        let descarga_url = format!("http://{descarga_addr}/archivo");
        let prefijo = Arc::new(AtomicUsize::new(0));
        let prefijo_servidor = prefijo.clone();
        let datos_servidor = cifrado.clone();
        let descarga = tokio::spawn(async move {
            let mut numero = 0;
            while numero < 2 {
                let Ok((mut socket, _)) = descarga_listener.accept().await else {
                    break;
                };
                let peticion = leer_peticion_entera(&mut socket).await;
                let texto = String::from_utf8_lossy(&peticion).to_ascii_lowercase();
                let total = datos_servidor.len();
                let desde = texto
                    .lines()
                    .find_map(|linea| {
                        let rango = linea.strip_prefix("range: bytes=")?;
                        rango.split('-').next()?.parse::<usize>().ok()
                    })
                    .unwrap_or(0);
                if numero == 0 {
                    assert_eq!(desde, 0, "la primera petición empieza desde cero");
                    let hasta = total / 3;
                    let cabeceras = format!(
                        "HTTP/1.1 200 OK\r\nETag: \"mega-v1\"\r\nAccept-Ranges: bytes\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
                    );
                    socket
                        .write_all(cabeceras.as_bytes())
                        .await
                        .expect("cabeceras");
                    socket
                        .write_all(&datos_servidor[..hasta])
                        .await
                        .expect("prefijo cifrado");
                    prefijo_servidor.store(hasta, Ordering::SeqCst);
                    // Sigue a cuentagotas hasta que se cierra: lo bajado solo se cuenta al llegar algo.
                    for trozo in datos_servidor[hasta..total / 2].chunks(4_096) {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        if socket.write_all(trozo).await.is_err() {
                            break;
                        }
                    }
                } else {
                    assert!(desde > 0, "la reapertura debe pedir solo lo que falta");
                    let largo = total - desde;
                    let cabeceras = format!(
                        "HTTP/1.1 206 Partial Content\r\nETag: \"mega-v1\"\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {desde}-{}/{total}\r\nContent-Length: {largo}\r\nConnection: close\r\n\r\n",
                        total - 1
                    );
                    socket
                        .write_all(cabeceras.as_bytes())
                        .await
                        .expect("cabeceras");
                    socket
                        .write_all(&datos_servidor[desde..])
                        .await
                        .expect("resto cifrado");
                }
                numero += 1;
            }
        });

        let api_listener = TcpListener::bind("127.0.0.1:0").await.expect("api");
        let api_port = api_listener.local_addr().expect("dirección de api").port();
        let llamadas_api = Arc::new(AtomicUsize::new(0));
        let llamadas_api_servidor = llamadas_api.clone();
        let clave_en_api = clave_texto.clone();
        let cuerpo_api = json!([{
            "g": descarga_url,
            "s": claro.len(),
            "at": atributos
        }])
        .to_string();
        let api = tokio::spawn(async move {
            while let Ok((mut socket, _)) = api_listener.accept().await {
                let peticion = leer_peticion_entera(&mut socket).await;
                let texto = String::from_utf8_lossy(&peticion);
                assert!(texto.starts_with("POST /cs?id="));
                assert!(!texto.contains(&clave_en_api));
                llamadas_api_servidor.fetch_add(1, Ordering::SeqCst);
                let respuesta = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    cuerpo_api.len(),
                    cuerpo_api
                );
                socket
                    .write_all(respuesta.as_bytes())
                    .await
                    .expect("respuesta API");
            }
        });

        let estado = crate::directa::pruebas::dir_temporal("mega-reabre");
        let destino = crate::directa::pruebas::dir_temporal("mega-reabre-destino");
        let almacen = Arc::new(AlmacenMegaPrueba::default());
        let url = format!("https://mega.nz/file/archivo12#{clave_texto}");
        let primera = Directas::con_politica_y_almacen(
            &estado,
            super::super::red::PoliticaRed::PRUEBAS_LOCAL,
            Some(almacen.clone()),
        );
        *bloquear(&primera.inner.api_mega_prueba) = Some(format!("http://127.0.0.1:{api_port}/cs"));
        let id = primera
            .agregar(&url, None, destino.clone())
            .expect("alta de MEGA");
        // Hasta que no se leen las claves espera la de MEGA, y solo ella.
        let otra = primera
            .agregar("http://127.0.0.1:1/otra.bin", None, destino.clone())
            .expect("otra");
        let estado_de = |cual: &str| {
            let todas = primera.transferencias();
            todas.iter().find(|t| t.infohash == cual).map(|t| t.estado)
        };
        assert_eq!(estado_de(&id), Some(EstadoDescarga::EnCola));
        assert_ne!(estado_de(&otra), Some(EstadoDescarga::EnCola));
        primera.quitar(&otra, false).await.expect("quitar la otra");
        primera.restaurar_claves_mega();
        for _ in 0..500 {
            if prefijo.load(Ordering::SeqCst) > 0
                && primera.transferencias().iter().any(|transferencia| {
                    transferencia.infohash == id && transferencia.progreso > 0.0
                })
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let parcial = primera
            .transferencias()
            .into_iter()
            .find(|transferencia| transferencia.infohash == id)
            .expect("descarga parcial");
        assert!(
            parcial.progreso > 0.0 && parcial.progreso < 100.0,
            "{parcial:?} {}",
            prefijo.load(Ordering::SeqCst)
        );
        assert!(almacen.leer(&id).expect("clave guardada").is_some());
        let estado_parcial = fs::read_to_string(&primera.inner.ruta_estado).expect("estado");
        assert!(!estado_parcial.contains(&clave_texto));
        tokio::time::timeout(Duration::from_secs(8), primera.cerrar())
            .await
            .expect("cierre del motor");
        drop(primera);

        let segunda = Directas::con_politica_y_almacen(
            &estado,
            super::super::red::PoliticaRed::PRUEBAS_LOCAL,
            Some(almacen.clone()),
        );
        *bloquear(&segunda.inner.api_mega_prueba) = Some(format!("http://127.0.0.1:{api_port}/cs"));
        segunda.restaurar_claves_mega();
        let limite = tokio::time::Instant::now() + Duration::from_secs(12);
        let ruta = loop {
            if let Some(transferencia) = segunda
                .transferencias()
                .into_iter()
                .find(|transferencia| transferencia.infohash == id)
                && transferencia.estado == EstadoDescarga::Completada
            {
                break transferencia.ruta.expect("archivo final");
            }
            assert!(tokio::time::Instant::now() < limite, "MEGA no terminó");
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert_eq!(fs::read(&ruta).expect("archivo en claro"), claro);
        // Primero consta que ha terminado y después se borra: si se corta en medio, la quita la siguiente vez.
        while almacen.leer(&id).expect("almacén").is_some() {
            assert!(
                tokio::time::Instant::now() < limite,
                "la clave sigue guardada"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(llamadas_api.load(Ordering::SeqCst) >= 2);
        let estado_final = fs::read_to_string(&segunda.inner.ruta_estado).expect("estado final");
        assert!(!estado_final.contains(&clave_texto));
        assert!(!estado_final.contains("#"));

        segunda.cerrar().await;
        descarga.abort();
        api.abort();
        let _ = fs::remove_dir_all(estado);
        let _ = fs::remove_dir_all(destino);
    }

    /// Que un día no se deje leer el Llavero no cambia lo que ha decidido la persona.
    #[tokio::test]
    async fn una_en_pausa_sigue_en_pausa_aunque_no_se_pueda_leer_su_clave() {
        let estado = crate::directa::pruebas::dir_temporal("mega-pausa");
        let destino = crate::directa::pruebas::dir_temporal("mega-pausa-destino");
        let almacen = Arc::new(AlmacenMegaPrueba::default());
        let abrir = || {
            Directas::con_politica_y_almacen(
                &estado,
                super::super::red::PoliticaRed::PRUEBAS_LOCAL,
                Some(almacen.clone()),
            )
        };
        let clave = URL_SAFE_NO_PAD.encode([0x64; 32]);
        let url = format!("https://mega.nz/file/archivo12#{clave}");
        let primera = abrir().que_no_empiece(true);
        let id = primera
            .agregar(&url, None, destino.clone())
            .expect("alta en pausa");
        primera.cerrar().await;
        drop(primera);
        let como = |d: &Directas| {
            let todas = d.transferencias();
            let suya = todas.iter().find(|t| t.infohash == id).expect("sigue");
            (suya.estado, d.le_falta_la_clave(&id))
        };
        let guardada = almacen.leer(&id).expect("almacén").expect("clave");
        almacen.borrar(&id).expect("como si no se dejara leer");
        let sin_ella = abrir();
        sin_ella.restaurar_claves_mega();
        assert_eq!(como(&sin_ella), (EstadoDescarga::Pausada, true));
        assert!(sin_ella.fallo(&id).is_some_and(|f| f.contains("clave")));
        sin_ella.cerrar().await;
        drop(sin_ella);
        almacen.guardar(&id, &guardada).expect("vuelve");
        let con_ella = abrir();
        con_ella.restaurar_claves_mega();
        assert_eq!(como(&con_ella), (EstadoDescarga::Pausada, false));
        assert_eq!(con_ella.fallo(&id), None);
        con_ella.cerrar().await;
        let _ = fs::remove_dir_all(estado);
        let _ = fs::remove_dir_all(destino);
    }

    #[tokio::test]
    async fn consulta_un_archivo_publico_a_mega_por_api_simulada_sin_mandar_la_clave() {
        let clave = vec![0x17; 32];
        let clave_texto = URL_SAFE_NO_PAD.encode(&clave);
        let clave_archivo = ClaveMega(clave.clone());
        let atributos = atributos_cifrados(&clave_archivo, "muestra libre.txt");
        let cuerpo = json!([{
            "g": "https://g.mega.nz/descarga-temporal",
            "s": 17,
            "at": atributos
        }])
        .to_string();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("servidor");
        let puerto = listener.local_addr().expect("dirección").port();
        let clave_en_peticion = clave_texto.clone();
        let servidor = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("conexión");
            let peticion = leer_peticion_entera(&mut socket).await;
            let texto = String::from_utf8_lossy(&peticion);
            assert!(texto.starts_with("POST /cs?id="));
            assert!(texto.contains("\"p\":\"archivo12\""));
            assert!(!texto.contains(&clave_en_peticion));
            let respuesta = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                cuerpo.len(),
                cuerpo
            );
            socket
                .write_all(respuesta.as_bytes())
                .await
                .expect("respuesta");
        });

        let carpeta = crate::directa::pruebas::dir_temporal("mega-api");
        let directas =
            Directas::con_politica(&carpeta, super::super::red::PoliticaRed::PRUEBAS_LOCAL);
        *bloquear(&directas.inner.api_mega_prueba) = Some(format!("http://127.0.0.1:{puerto}/cs"));
        let url = format!("https://mega.nz/file/archivo12#{clave_texto}");
        let resuelto = directas
            .resolver_enlace_mega(&url)
            .await
            .expect("enlace MEGA")
            .unwrap_or_else(|_| panic!("respuesta API"));
        servidor.await.expect("servidor simulado");
        assert_eq!(resuelto.nombre.as_deref(), Some("muestra libre.txt"));
        assert_eq!(resuelto.tamano, Some(17));
        assert_eq!(resuelto.url, "https://g.mega.nz/descarga-temporal");
        assert_eq!(resuelto.alojamiento, Alojamiento::Mega);
        assert!(!resuelto.url.contains(&clave_texto));
        let _ = fs::remove_dir_all(carpeta);
    }

    #[tokio::test]
    async fn enumera_una_carpeta_publica_y_conserva_las_claves_de_sus_archivos_en_memoria() {
        let clave_raiz = [0x31; 16];
        let clave_raiz_texto = URL_SAFE_NO_PAD.encode(clave_raiz);
        let clave_archivo = vec![0x47; 32];
        let cifrada = cifrar_ecb(&clave_raiz, &clave_archivo).expect("clave de archivo cifrada");
        let atributos = atributos_cifrados(&ClaveMega(clave_archivo.clone()), "carpeta libre.txt");
        let clave_de_carpeta = cifrar_ecb(&clave_raiz, &[0x22; 16]).expect("clave de la carpeta");
        let nombre_de_carpeta = atributos_cifrados(&ClaveMega(vec![0x22; 16]), "Apuntes");
        let cuerpo = json!([{
            "f": [
                {
                    "h": "raiz0001", "p": "fuera001", "t": 1,
                    "k": format!("raiz0001:{}", URL_SAFE_NO_PAD.encode(clave_de_carpeta)),
                    "a": nombre_de_carpeta
                },
                {"h": "dentro01", "p": "raiz0001", "t": 1, "k": "raiz0001:AAAA", "a": "AAAA"},
                {
                    "h": "archivo01", "p": "dentro01", "t": 0,
                    // También va cifrada para otra persona, y esa no se puede leer.
                    "k": format!("otra0001:{}/raiz0001:{}", URL_SAFE_NO_PAD.encode([3; 32]), URL_SAFE_NO_PAD.encode(&cifrada)),
                    "a": atributos,
                    "s": 31
                },
                {
                    "h": "archivo02", "p": "raiz0001", "t": 0,
                    "k": format!("raiz0001:{}", URL_SAFE_NO_PAD.encode(&cifrada)),
                    "a": atributos,
                    "s": 32
                },
                {"h": "archivo03", "p": "raiz0001", "t": 0, "k": "", "a": "", "s": 33}
            ]
        }])
        .to_string();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("servidor");
        let puerto = listener.local_addr().expect("dirección").port();
        let clave_en_peticion = clave_raiz_texto.clone();
        let servidor = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.expect("conexión");
                let peticion = leer_peticion_entera(&mut socket).await;
                let texto = String::from_utf8_lossy(&peticion);
                assert!(texto.starts_with("POST /cs?id="));
                assert!(texto.contains("n=carpeta12"));
                assert!(texto.contains("\"a\":\"f\""));
                assert!(!texto.contains(&clave_en_peticion));
                let respuesta = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    cuerpo.len(),
                    cuerpo
                );
                socket
                    .write_all(respuesta.as_bytes())
                    .await
                    .expect("respuesta");
            }
        });

        let carpeta = crate::directa::pruebas::dir_temporal("mega-carpeta");
        let directas =
            Directas::con_politica(&carpeta, super::super::red::PoliticaRed::PRUEBAS_LOCAL);
        *bloquear(&directas.inner.api_mega_prueba) = Some(format!("http://127.0.0.1:{puerto}/cs"));
        let url = format!("https://mega.nz/folder/carpeta12#{clave_raiz_texto}");
        let resuelto = directas
            .resolver_enlace_mega(&url)
            .await
            .expect("carpeta MEGA")
            .unwrap_or_else(|_| panic!("respuesta API"));
        assert_eq!(resuelto.nombre.as_deref(), Some("Apuntes"));
        assert_eq!(
            resuelto.archivos.len(),
            2,
            "la que no se entiende no estorba"
        );
        let archivo = &resuelto.archivos[0];
        assert_eq!(archivo.nombre, "carpeta libre.txt");
        assert_eq!(archivo.tamano, Some(31));
        assert_eq!(
            archivo.url,
            "https://mega.nz/folder/carpeta12/file/archivo01"
        );
        assert_eq!(
            directas.clave_mega(&archivo.url),
            Some(ClaveMega(clave_archivo))
        );
        // El enlace a una carpeta de dentro solo enseña lo suyo.
        let de_dentro = directas
            .resolver_enlace_mega(&format!("{url}/folder/dentro01"))
            .await
            .expect("carpeta de dentro")
            .unwrap_or_else(|_| panic!("respuesta API"));
        servidor.await.expect("servidor simulado");
        let suyos: Vec<_> = de_dentro.archivos.iter().map(|a| a.tamano).collect();
        assert_eq!(suyos, [Some(31)]);
        let _ = fs::remove_dir_all(carpeta);
    }
}
