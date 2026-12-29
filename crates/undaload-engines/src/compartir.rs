//! Creación de archivos `.torrent` (BEP 3 y 52) para compartir archivos o carpetas en el sitio.
//!
//! Usa `librqbit::create_torrent` y ajusta los casos que requieren protección adicional:
//! - soporte real de `info.private = 1` (BEP 27) con recálculo exacto del infohash,
//! - exclusión de `.DS_Store`,
//! - rechazo de rutas inexistentes, vacías y enlaces simbólicos que salgan de la carpeta,
//! - hash correcto de la última pieza incluso si el último archivo de la carpeta pesa 0 bytes.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Component, Path, PathBuf};
pub use undaload_sources::magnet::encode_component as codificar_url;

use sha1::{Digest, Sha1};

use crate::Result;

/// Trackers públicos incluidos por defecto al compartir contenido público.
pub const TRACKERS_PUBLICOS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://explodie.org:6969/announce",
];

/// Con qué reglas se hace un `.torrent`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Formato {
    /// Lo abre cualquier programa.
    #[default]
    V1,
    /// Lo abre cualquiera, y los que saben de v2 lo aprovechan.
    Ambos,
    /// Solo los programas que saben de v2 (BEP 52).
    V2,
}

impl Formato {
    fn del_motor(self) -> librqbit::TorrentFormat {
        match self {
            Self::V1 => librqbit::TorrentFormat::V1,
            Self::Ambos => librqbit::TorrentFormat::Hybrid,
            Self::V2 => librqbit::TorrentFormat::V2,
        }
    }
}

/// Con más piezas, el `.torrent` pesa tanto que muchos programas no lo abren.
const MAX_PIEZAS: u64 = 200_000;
/// Webs de las que se puede bajar un mismo torrent.
const MAX_WEBS: usize = 16;

/// Opciones para crear un `.torrent` y empezar a compartirlo.
#[derive(Clone, Debug)]
pub struct OpcionesCompartir {
    /// Nombre del torrent (opcional; si falta, usa el nombre del archivo o carpeta).
    pub nombre: Option<String>,
    /// Lista de trackers (`announce` y `announce-list`).
    pub trackers: Vec<String>,
    /// Si es `true`, añade `info.private = 1` y evita publicar trackers públicos por defecto.
    pub privado: bool,
    /// Publicarlo también en eD2k y Kad, donde cualquiera puede buscarlo por su nombre.
    pub en_ed2k: bool,
    /// Con qué reglas se hace.
    pub formato: Formato,
    /// Lo que mide cada pieza, en bytes; nada para que lo diga su tamaño. Potencia de dos desde 16 KiB.
    pub pieza: Option<u32>,
    /// Webs donde también está, de [`leer_webs`]: se baja de ahí aunque este Mac esté apagado (BEP 19).
    pub webs: Vec<String>,
}

/// Las direcciones que hay escritas, separadas por espacios, comas o renglones. Nada si alguna no vale: sin cifrar no
/// las pide casi nadie, y van en el `.torrent`, que lo lee cualquiera, así que no pueden llevar un usuario y una clave.
#[must_use]
pub fn leer_webs(escrito: &str) -> Option<Vec<String>> {
    let mut webs: Vec<String> = Vec::new();
    for una in escrito
        .split([' ', ',', '\n', '\t'])
        .filter(|x| !x.is_empty())
    {
        let url = reqwest::Url::parse(una).ok()?;
        let vale = url.scheme() == "https"
            && url.host_str().is_some_and(|h| !h.is_empty())
            && url.username().is_empty()
            && url.password().is_none();
        if !vale {
            return None;
        }
        let suya = url.to_string();
        if !webs.contains(&suya) {
            webs.push(suya);
        }
    }
    (webs.len() <= MAX_WEBS).then_some(webs)
}

impl Default for OpcionesCompartir {
    fn default() -> Self {
        Self {
            nombre: None,
            trackers: TRACKERS_PUBLICOS
                .iter()
                .map(|url| (*url).to_string())
                .collect(),
            privado: false,
            en_ed2k: true,
            formato: Formato::V1,
            pieza: None,
            webs: Vec::new(),
        }
    }
}

/// Resultado de empezar a compartir un archivo o carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compartido {
    /// Infohash BTv1 en 40 hexadecimales minúsculas.
    pub infohash: String,
    /// Nombre visible del torrent.
    pub nombre: String,
    /// Enlace magnet listo para copiar y pasar a otra persona. Vacío si es privado.
    pub magnet: String,
    /// Ruta del archivo `.torrent` guardado en la carpeta de sesión.
    pub torrent: PathBuf,
    /// Tamaño total en bytes.
    pub tamano: u64,
    /// Está también en eD2k y Kad. Una carpeta no tiene un enlace, pero sus archivos sí se publican.
    pub en_ed2k: bool,
    /// Enlace `ed2k://|file|…` si también se publicó por eD2k/Kad.
    pub ed2k: Option<String>,
    /// Aviso cuando eD2k estaba activo pero falló la publicación en esa red.
    pub aviso_ed2k: Option<String>,
}

/// Tamaño de bloque estándar del protocolo eD2k/eMule (9 500 KiB).
pub const ED2K_TAMANO_BLOQUE: usize = 9_728_000;

/// Calcula el hash eD2k (MD4 por bloques de 9 728 000 bytes, regla moderna de eMule/aMule) de un
/// archivo y lo devuelve en 32 caracteres hexadecimales minúsculas.
pub fn hash_ed2k(ruta: &Path) -> Result<String> {
    hash_ed2k_contando(ruta, &|| {})
}

/// Como [`hash_ed2k`], llamando a `leido` con cada trozo: si deja de llamarla, el disco no contesta.
pub(crate) fn hash_ed2k_contando(ruta: &Path, leido: &dyn Fn()) -> Result<String> {
    let archivo = File::open(ruta).map_err(|e| {
        format!(
            "no se pudo leer {} para compartirlo en eD2k: {}",
            ruta.display(),
            crate::fallos::causa(&e)
        )
    })?;
    let tamano = archivo
        .metadata()
        .map_err(|e| {
            format!(
                "no se pudo consultar el tamaño de {}: {}",
                ruta.display(),
                crate::fallos::causa(&e)
            )
        })?
        .len();
    let mut lector = BufReader::new(archivo);

    if tamano < ED2K_TAMANO_BLOQUE as u64 {
        let mut md4 = Md4::nuevo();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let leidos = lector.read(&mut buf).map_err(|e| {
                format!(
                    "error leyendo {}: {}",
                    ruta.display(),
                    crate::fallos::causa(&e)
                )
            })?;
            if leidos == 0 {
                break;
            }
            leido();
            md4.actualizar(&buf[..leidos]);
        }
        return Ok(hex_minusculas(&md4.finalizar()));
    }

    let mut hashes_bloque = Vec::new();
    let mut md4_bloque = Md4::nuevo();
    let mut en_bloque = 0usize;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let max_leer = (ED2K_TAMANO_BLOQUE - en_bloque).min(buf.len());
        let leidos = lector.read(&mut buf[..max_leer]).map_err(|e| {
            format!(
                "error leyendo {}: {}",
                ruta.display(),
                crate::fallos::causa(&e)
            )
        })?;
        if leidos == 0 {
            break;
        }
        leido();
        md4_bloque.actualizar(&buf[..leidos]);
        en_bloque += leidos;
        if en_bloque == ED2K_TAMANO_BLOQUE {
            hashes_bloque.extend_from_slice(&md4_bloque.finalizar());
            md4_bloque = Md4::nuevo();
            en_bloque = 0;
        }
    }
    if en_bloque > 0 {
        hashes_bloque.extend_from_slice(&md4_bloque.finalizar());
    } else if tamano > 0 {
        // Regla moderna de eMule/aMule: si el tamaño es múltiplo exacto de 9 728 000 bytes, se
        // añade el hash MD4 de un bloque vacío al final de la lista de hashes.
        hashes_bloque.extend_from_slice(&Md4::nuevo().finalizar());
    }
    let mut md4_final = Md4::nuevo();
    md4_final.actualizar(&hashes_bloque);
    Ok(hex_minusculas(&md4_final.finalizar()))
}

pub(crate) fn hex_minusculas(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(nibble_hex_min(b >> 4));
        out.push(nibble_hex_min(b & 0x0f));
    }
    out
}

fn nibble_hex_min(valor: u8) -> char {
    match valor {
        0..=9 => (b'0' + valor) as char,
        _ => (b'a' + (valor - 10)) as char,
    }
}

/// La huella de una parte suelta, como va en el `p=` de los enlaces.
#[cfg(test)]
pub(crate) fn huella_de_parte(datos: &[u8]) -> String {
    let mut md4 = Md4::nuevo();
    md4.actualizar(datos);
    hex_minusculas(&md4.finalizar())
}

/// Implementación compacta de MD4 (RFC 1320) sin dependencias adicionales.
pub(crate) struct Md4 {
    estado: [u32; 4],
    longitud_bits: u64,
    buffer: [u8; 64],
    usado: usize,
}

impl Md4 {
    pub(crate) fn nuevo() -> Self {
        Self {
            estado: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            longitud_bits: 0,
            buffer: [0u8; 64],
            usado: 0,
        }
    }

    pub(crate) fn actualizar(&mut self, mut datos: &[u8]) {
        self.longitud_bits = self.longitud_bits.wrapping_add((datos.len() as u64) * 8);
        if self.usado > 0 {
            let copiar = (64 - self.usado).min(datos.len());
            self.buffer[self.usado..self.usado + copiar].copy_from_slice(&datos[..copiar]);
            self.usado += copiar;
            datos = &datos[copiar..];
            if self.usado == 64 {
                let bloque = self.buffer;
                self.procesar_bloque(&bloque);
                self.usado = 0;
            }
        }
        while datos.len() >= 64 {
            let mut bloque = [0u8; 64];
            bloque.copy_from_slice(&datos[..64]);
            self.procesar_bloque(&bloque);
            datos = &datos[64..];
        }
        if !datos.is_empty() {
            self.buffer[..datos.len()].copy_from_slice(datos);
            self.usado = datos.len();
        }
    }

    pub(crate) fn finalizar(mut self) -> [u8; 16] {
        let longitud = self.longitud_bits;
        self.buffer[self.usado] = 0x80;
        self.usado += 1;
        if self.usado > 56 {
            self.buffer[self.usado..64].fill(0);
            let bloque = self.buffer;
            self.procesar_bloque(&bloque);
            self.usado = 0;
        }
        self.buffer[self.usado..56].fill(0);
        self.buffer[56..64].copy_from_slice(&longitud.to_le_bytes());
        let bloque = self.buffer;
        self.procesar_bloque(&bloque);

        let mut salida = [0u8; 16];
        for (i, palabra) in self.estado.iter().enumerate() {
            salida[i * 4..i * 4 + 4].copy_from_slice(&palabra.to_le_bytes());
        }
        salida
    }

    fn procesar_bloque(&mut self, bloque: &[u8; 64]) {
        let mut x = [0u32; 16];
        for (i, slot) in x.iter_mut().enumerate() {
            *slot = u32::from_le_bytes([
                bloque[i * 4],
                bloque[i * 4 + 1],
                bloque[i * 4 + 2],
                bloque[i * 4 + 3],
            ]);
        }

        let [mut a, mut b, mut c, mut d] = self.estado;
        let f = |x: u32, y: u32, z: u32| (x & y) | (!x & z);
        let g = |x: u32, y: u32, z: u32| (x & y) | (x & z) | (y & z);
        let h = |x: u32, y: u32, z: u32| x ^ y ^ z;

        // Ronda 1
        let r1 = [
            (0usize, 3u32),
            (1, 7),
            (2, 11),
            (3, 19),
            (4, 3),
            (5, 7),
            (6, 11),
            (7, 19),
            (8, 3),
            (9, 7),
            (10, 11),
            (11, 19),
            (12, 3),
            (13, 7),
            (14, 11),
            (15, 19),
        ];
        for (idx, (k, s)) in r1.iter().enumerate() {
            match idx % 4 {
                0 => {
                    a = a
                        .wrapping_add(f(b, c, d))
                        .wrapping_add(x[*k])
                        .rotate_left(*s)
                }
                1 => {
                    d = d
                        .wrapping_add(f(a, b, c))
                        .wrapping_add(x[*k])
                        .rotate_left(*s)
                }
                2 => {
                    c = c
                        .wrapping_add(f(d, a, b))
                        .wrapping_add(x[*k])
                        .rotate_left(*s)
                }
                _ => {
                    b = b
                        .wrapping_add(f(c, d, a))
                        .wrapping_add(x[*k])
                        .rotate_left(*s)
                }
            }
        }

        // Ronda 2
        const K2: u32 = 0x5a82_7999;
        let r2 = [
            (0usize, 3u32),
            (4, 5),
            (8, 9),
            (12, 13),
            (1, 3),
            (5, 5),
            (9, 9),
            (13, 13),
            (2, 3),
            (6, 5),
            (10, 9),
            (14, 13),
            (3, 3),
            (7, 5),
            (11, 9),
            (15, 13),
        ];
        for (idx, (k, s)) in r2.iter().enumerate() {
            match idx % 4 {
                0 => {
                    a = a
                        .wrapping_add(g(b, c, d))
                        .wrapping_add(x[*k])
                        .wrapping_add(K2)
                        .rotate_left(*s);
                }
                1 => {
                    d = d
                        .wrapping_add(g(a, b, c))
                        .wrapping_add(x[*k])
                        .wrapping_add(K2)
                        .rotate_left(*s);
                }
                2 => {
                    c = c
                        .wrapping_add(g(d, a, b))
                        .wrapping_add(x[*k])
                        .wrapping_add(K2)
                        .rotate_left(*s);
                }
                _ => {
                    b = b
                        .wrapping_add(g(c, d, a))
                        .wrapping_add(x[*k])
                        .wrapping_add(K2)
                        .rotate_left(*s);
                }
            }
        }

        // Ronda 3
        const K3: u32 = 0x6ed9_eba1;
        let r3 = [
            (0usize, 3u32),
            (8, 9),
            (4, 11),
            (12, 15),
            (2, 3),
            (10, 9),
            (6, 11),
            (14, 15),
            (1, 3),
            (9, 9),
            (5, 11),
            (13, 15),
            (3, 3),
            (11, 9),
            (7, 11),
            (15, 15),
        ];
        for (idx, (k, s)) in r3.iter().enumerate() {
            match idx % 4 {
                0 => {
                    a = a
                        .wrapping_add(h(b, c, d))
                        .wrapping_add(x[*k])
                        .wrapping_add(K3)
                        .rotate_left(*s);
                }
                1 => {
                    d = d
                        .wrapping_add(h(a, b, c))
                        .wrapping_add(x[*k])
                        .wrapping_add(K3)
                        .rotate_left(*s);
                }
                2 => {
                    c = c
                        .wrapping_add(h(d, a, b))
                        .wrapping_add(x[*k])
                        .wrapping_add(K3)
                        .rotate_left(*s);
                }
                _ => {
                    b = b
                        .wrapping_add(h(c, d, a))
                        .wrapping_add(x[*k])
                        .wrapping_add(K3)
                        .rotate_left(*s);
                }
            }
        }

        self.estado[0] = self.estado[0].wrapping_add(a);
        self.estado[1] = self.estado[1].wrapping_add(b);
        self.estado[2] = self.estado[2].wrapping_add(c);
        self.estado[3] = self.estado[3].wrapping_add(d);
    }
}

/// Enlaza un archivo o carpeta en `destino` usando clon APFS (`clonefile`) en macOS o enlace
/// duro (`hard_link`) como respaldo, sin duplicar espacio ni exponer archivos vecinos.
///
/// Devuelve `Some(ruta_archivo)` si lo compartido contiene un único archivo (para calcular o
/// buscar su enlace `ed2k://|file|…`), o `None` si son varios.
pub(crate) fn preparar_carpeta_ed2k(origen: &Path, destino: &Path) -> Result<Option<PathBuf>> {
    let meta = std::fs::symlink_metadata(origen).map_err(|e| {
        format!(
            "no se puede leer lo que compartes: {}",
            crate::fallos::causa(&e)
        )
    })?;
    if meta.file_type().is_symlink() {
        return Err("no se puede compartir un enlace simbólico por eD2k".into());
    }
    let origen_canon = std::fs::canonicalize(origen)?;
    let meta_canon = std::fs::metadata(&origen_canon)?;
    if destino.exists() {
        std::fs::remove_dir_all(destino)?;
    }
    std::fs::create_dir_all(destino)?;

    let resultado = (|| -> Result<Option<PathBuf>> {
        if meta_canon.is_file() {
            let nombre = origen_canon
                .file_name()
                .ok_or("el archivo a compartir no tiene nombre")?;
            if nombre == ".DS_Store" {
                return Err("no se puede compartir un archivo .DS_Store".into());
            }
            let enlace = destino.join(nombre);
            clonar_o_enlazar_duro(&origen_canon, &origen_canon, &enlace)?;
            return Ok(Some(enlace));
        }
        if meta_canon.is_dir() {
            let mut archivos = Vec::new();
            recorrer_carpeta(&origen_canon, &origen_canon, &mut archivos)?;
            if archivos.is_empty() {
                return Err("la carpeta está vacía o no tiene nada que se pueda compartir".into());
            }
            let mut primero = None;
            for entrada in &archivos {
                let enlace = destino.join(&entrada.relativo);
                if let Some(padre) = enlace.parent() {
                    std::fs::create_dir_all(padre)?;
                }
                clonar_o_enlazar_duro(&origen_canon, &entrada.absoluto, &enlace)?;
                if primero.is_none() {
                    primero = Some(enlace);
                }
            }
            return Ok((archivos.len() == 1).then_some(primero).flatten());
        }
        Err("solo se puede compartir un archivo o una carpeta por eD2k".into())
    })();

    if resultado.is_err() {
        let _ = std::fs::remove_dir_all(destino);
    }
    resultado
}

/// Crea un clon APFS o, si el disco no sabe, un enlace duro; nunca copia los datos. `origen` está en
/// `raiz`, y no por un enlace que hayan puesto después de mirarla.
fn clonar_o_enlazar_duro(raiz: &Path, origen: &Path, destino: &Path) -> Result<()> {
    let abierto = crate::dentro::abrir(raiz, origen)?;
    if crate::dentro::clonar(&abierto, destino).is_ok() {
        return Ok(());
    }
    std::fs::hard_link(origen, destino).map_err(|e| {
        format!(
            "no se pudo compartir {} sin que ocupara el doble: {}",
            origen.display(),
            crate::fallos::causa(&e)
        )
    })?;
    let cual = |m: std::fs::Metadata| (m.dev(), m.ino());
    if cual(destino.symlink_metadata()?) != cual(abierto.metadata()?) {
        std::fs::remove_file(destino)?;
        return Err(format!("{} ha cambiado mientras se compartía", origen.display()).into());
    }
    Ok(())
}

/// Datos del `.torrent` recién generado antes de guardarlo y sembrarlo.
pub(crate) struct TorrentGenerado {
    pub bytes: Vec<u8>,
    pub infohash: String,
    pub nombre: String,
    pub magnet: String,
    pub tamano: u64,
    /// Carpeta base que debe pasarse como `output_folder` a librqbit para sembrar en el sitio.
    pub output_folder: PathBuf,
}

/// Construye el `.torrent` completo de un archivo o carpeta (síncrono; llamar con `spawn_blocking`).
pub(crate) fn construir_torrent(
    ruta: &Path,
    opciones: &OpcionesCompartir,
) -> Result<TorrentGenerado> {
    let meta = std::fs::symlink_metadata(ruta).map_err(|e| {
        format!(
            "no se puede leer lo que compartes: {}",
            crate::fallos::causa(&e)
        )
    })?;
    if meta.file_type().is_symlink() {
        return Err("no se puede compartir una ruta que sea un enlace simbólico".into());
    }
    let ruta_canon = std::fs::canonicalize(ruta)
        .map_err(|_| format!("no se pudo acceder a la ruta: {}", ruta.display()))?;
    let meta_canon = std::fs::metadata(&ruta_canon).map_err(|e| {
        format!(
            "no se pudieron leer los datos de {}: {}",
            ruta.display(),
            crate::fallos::causa(&e)
        )
    })?;
    let es_carpeta = meta_canon.is_dir();
    if !es_carpeta && !meta_canon.is_file() {
        return Err("solo se puede compartir un archivo o una carpeta".into());
    }

    let nombre_base = ruta_canon
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("su nombre lleva letras que no se pueden leer")?
        .to_string();
    if !es_carpeta && nombre_base == ".DS_Store" {
        return Err("no se puede compartir un archivo .DS_Store".into());
    }

    let nombre = match opciones.nombre.as_deref() {
        Some(solicitado) => {
            validar_nombre_torrent(solicitado)?;
            if !es_carpeta && solicitado != nombre_base {
                return Err(
                    "no se puede cambiar el nombre de un archivo suelto al compartirlo en el sitio"
                        .into(),
                );
            }
            solicitado.to_string()
        }
        None => nombre_base,
    };

    let (archivos, tamano, output_folder) = if es_carpeta {
        let mut encontrados = Vec::new();
        recorrer_carpeta(&ruta_canon, &ruta_canon, &mut encontrados)?;
        if encontrados.is_empty() {
            return Err("la carpeta está vacía o no tiene nada que se pueda compartir".into());
        }
        let total: u64 = encontrados.iter().map(|archivo| archivo.tamano).sum();
        if total == 0 {
            return Err("la carpeta no tiene contenido para compartir".into());
        }
        (encontrados, total, ruta_canon.clone())
    } else {
        let tamano = meta_canon.len();
        if tamano == 0 {
            return Err("el archivo está vacío".into());
        }
        let padre = ruta_canon
            .parent()
            .ok_or("el archivo no tiene carpeta padre")?
            .to_path_buf();
        let unico = EntradaArchivo {
            absoluto: ruta_canon.clone(),
            relativo: PathBuf::from(&nombre),
            tamano,
        };
        (vec![unico], tamano, padre)
    };

    let tamano_pieza = match opciones.pieza {
        Some(pieza) if !pieza.is_power_of_two() || pieza < 16 * 1024 => {
            return Err("ese tamaño de pieza no vale".into());
        }
        Some(pieza) if tamano.div_ceil(u64::from(pieza)) > MAX_PIEZAS => {
            return Err("saldrían demasiadas piezas: elige unas más grandes".into());
        }
        Some(pieza) => pieza,
        None => elegir_tamano_pieza(tamano),
    };
    let de_v1 = opciones.formato == Formato::V1;
    let trackers = resolver_trackers(opciones);
    let opciones_torrent = librqbit::CreateTorrentOptions {
        name: Some(&nombre),
        trackers: trackers.clone(),
        piece_length: Some(tamano_pieza),
        format: opciones.formato.del_motor(),
        web_seeds: webs_de(&opciones.webs, es_carpeta),
        private: opciones.privado,
        // En uno v1 se quita después, como siempre: así sale el mismo de siempre.
        ignore_names: if de_v1 {
            Vec::new()
        } else {
            vec![".DS_Store".to_owned()]
        },
        ..librqbit::CreateTorrentOptions::default()
    };
    let generar = async {
        let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
        librqbit::create_torrent(&ruta_canon, opciones_torrent, &spawner).await
    };
    // `spawn_blocking` ya dispone del runtime de Tokio: se usa su handle para evitar anidar otro.
    let mut generado = match tokio::runtime::Handle::try_current() {
        Ok(handle) => handle.block_on(generar),
        Err(_) => {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| {
                    format!(
                        "no se pudo preparar la creación del .torrent: {}",
                        crate::fallos::causa(&e)
                    )
                })?;
            runtime.block_on(generar)
        }
    }
    .map_err(|e| {
        format!(
            "no se pudo generar el .torrent: {}",
            crate::fallos::causa(&e)
        )
    })?;

    let mut hay_ds_store = false;
    let referencias: Vec<&EntradaArchivo> = if es_carpeta && de_v1 {
        let archivos_meta = generado
            .meta
            .info
            .data
            .files
            .as_ref()
            .ok_or("librqbit no generó la lista de archivos de la carpeta")?;
        let por_ruta: HashMap<PathBuf, &EntradaArchivo> = archivos
            .iter()
            .map(|archivo| (archivo.relativo.clone(), archivo))
            .collect();
        let mut referencias = Vec::with_capacity(archivos.len());
        for archivo_meta in archivos_meta {
            let mut relativa = PathBuf::new();
            let mut es_ds_store = false;
            for componente in &archivo_meta.path {
                let texto = std::str::from_utf8(componente.as_ref())
                    .map_err(|_| "librqbit generó una ruta de archivo que no es UTF-8 válida")?;
                es_ds_store |= texto == ".DS_Store";
                relativa.push(texto);
            }
            if es_ds_store {
                hay_ds_store = true;
                continue;
            }
            let archivo = por_ruta.get(&relativa).copied().ok_or_else(|| {
                format!(
                    "librqbit generó una ruta inesperada dentro de {}",
                    ruta_canon.display()
                )
            })?;
            referencias.push(archivo);
        }
        if referencias.len() != archivos.len() {
            return Err("librqbit no incluyó todos los archivos de la carpeta".into());
        }
        referencias
    } else {
        archivos.iter().collect()
    };

    let ultimo_vacio = referencias
        .last()
        .is_some_and(|archivo| archivo.tamano == 0);
    if de_v1 && (hay_ds_store || ultimo_vacio) {
        generado.meta.info.data.pieces =
            calcular_piezas(&ruta_canon, referencias.iter().copied(), tamano_pieza)?.into();
    }
    if es_carpeta && hay_ds_store {
        generado
            .meta
            .info
            .data
            .files
            .as_mut()
            .ok_or("librqbit no generó la lista de archivos de la carpeta")?
            .retain(|archivo| {
                !archivo
                    .path
                    .iter()
                    .any(|componente| componente.as_ref() == b".DS_Store")
            });
    }
    generado.meta.info.data.private = opciones.privado;

    let bytes = generado
        .as_bytes()
        .map_err(|e| {
            format!(
                "no se pudo escribir el .torrent: {}",
                crate::fallos::causa(&e)
            )
        })?
        .to_vec();
    let meta = librqbit::torrent_from_bytes(&bytes).map_err(|e| {
        format!(
            "el .torrent generado no es válido: {}",
            crate::fallos::causa(&e)
        )
    })?;
    let infohash = meta.info_hash.as_string();
    // Sin su rastreador, el de uno privado no sirve: se da su `.torrent`.
    let magnet = if opciones.privado {
        String::new()
    } else {
        let v2 = meta.info_hash_v2.map(|h| h.as_string());
        let v1 = (opciones.formato != Formato::V2).then_some(infohash.as_str());
        construir_magnet(v1, v2.as_deref(), Some(&nombre), &trackers)
    };

    Ok(TorrentGenerado {
        bytes,
        infohash,
        nombre,
        magnet,
        tamano,
        output_folder,
    })
}

/// Construye un enlace magnet con nombre y trackers codificados según RFC 3986. Uno híbrido lleva los
/// dos infohashes, el v1 delante para los programas que solo leen el primero.
pub(crate) fn construir_magnet(
    infohash_v1: Option<&str>,
    infohash_v2: Option<&str>,
    nombre: Option<&str>,
    trackers: &[String],
) -> String {
    let v1 = infohash_v1.map(|h| format!("xt=urn:btih:{h}"));
    let v2 = infohash_v2.map(|h| format!("xt=urn:btmh:1220{h}"));
    let temas: Vec<String> = v1.into_iter().chain(v2).collect();
    let mut enlace = format!("magnet:?{}", temas.join("&"));
    if let Some(nombre) = nombre.filter(|n| !n.is_empty()) {
        enlace.push_str("&dn=");
        enlace.push_str(&codificar_url(nombre));
    }
    for tracker in trackers {
        // El enlace se da a otra persona: el rastreador que lleva la clave de esta no va.
        if !tracker.is_empty() && !undaload_sources::secreto::en_un_rastreador(tracker) {
            enlace.push_str("&tr=");
            enlace.push_str(&codificar_url(tracker));
        }
    }
    enlace
}

/// De una carpeta se da dónde está ella: los programas añaden detrás su nombre y el de cada archivo.
fn webs_de(webs: &[String], es_carpeta: bool) -> Vec<String> {
    let completa = |w: &String| {
        if es_carpeta && !w.ends_with('/') {
            format!("{w}/")
        } else {
            w.clone()
        }
    };
    webs.iter().map(completa).collect()
}

fn resolver_trackers(opciones: &OpcionesCompartir) -> Vec<String> {
    let limpios: Vec<String> = opciones
        .trackers
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    // Si la persona marcó privado usando las opciones por defecto, no filtramos trackers públicos.
    if opciones.privado
        && limpios.len() == TRACKERS_PUBLICOS.len()
        && limpios
            .iter()
            .zip(TRACKERS_PUBLICOS.iter())
            .all(|(a, b)| a == b)
    {
        return Vec::new();
    }
    limpios
}

fn validar_nombre_torrent(nombre: &str) -> Result<()> {
    if nombre.is_empty()
        || nombre == "."
        || nombre == ".."
        || nombre.contains('/')
        || nombre.contains('\\')
        || nombre.contains('\0')
    {
        return Err(format!("nombre de torrent inválido: {nombre:?}").into());
    }
    Ok(())
}

struct EntradaArchivo {
    absoluto: PathBuf,
    relativo: PathBuf,
    tamano: u64,
}

fn recorrer_carpeta(raiz: &Path, actual: &Path, salida: &mut Vec<EntradaArchivo>) -> Result<()> {
    for entrada in std::fs::read_dir(actual).map_err(|e| {
        format!(
            "no se pudo leer la carpeta {}: {}",
            actual.display(),
            crate::fallos::causa(&e)
        )
    })? {
        let entrada = entrada.map_err(|e| {
            format!(
                "error al leer una entrada de carpeta: {}",
                crate::fallos::causa(&e)
            )
        })?;
        let nombre_os = entrada.file_name();
        if nombre_os == ".DS_Store" {
            continue;
        }
        let ruta = entrada.path();
        let tipo = entrada.file_type().map_err(|e| {
            format!(
                "no se pudo consultar {}: {}",
                ruta.display(),
                crate::fallos::causa(&e)
            )
        })?;

        if tipo.is_symlink() {
            let destino = std::fs::canonicalize(&ruta).map_err(|_| {
                format!(
                    "enlace simbólico roto o inaccesible dentro de la carpeta: {}",
                    ruta.display()
                )
            })?;
            if !destino.starts_with(raiz) {
                return Err(format!(
                    "enlace simbólico fuera de la carpeta compartida: {}",
                    ruta.display()
                )
                .into());
            }
            // Un enlace interno no se incluye para evitar duplicados o bucles.
            continue;
        }

        if tipo.is_dir() {
            recorrer_carpeta(raiz, &ruta, salida)?;
            continue;
        }

        if !tipo.is_file() {
            continue;
        }

        let tamano = entrada
            .metadata()
            .map_err(|e| {
                format!(
                    "no se pudo consultar el tamaño de {}: {}",
                    ruta.display(),
                    crate::fallos::causa(&e)
                )
            })?
            .len();
        let relativo = ruta
            .strip_prefix(raiz)
            .map_err(|_| "ruta interna inesperada fuera de la raíz")?
            .to_path_buf();
        for componente in relativo.components() {
            match componente {
                Component::Normal(seg) => {
                    seg.to_str()
                        .ok_or_else(|| format!("ruta no UTF-8 en {}", ruta.display()))?;
                }
                _ => {
                    return Err(format!("ruta no válida en la carpeta: {}", ruta.display()).into());
                }
            }
        }
        salida.push(EntradaArchivo {
            absoluto: ruta,
            relativo,
            tamano,
        });
    }
    Ok(())
}

fn elegir_tamano_pieza(total: u64) -> u32 {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    if total <= MIB {
        16 * KIB as u32
    } else if total <= 8 * MIB {
        32 * KIB as u32
    } else if total <= 32 * MIB {
        64 * KIB as u32
    } else if total <= 128 * MIB {
        256 * KIB as u32
    } else if total <= 512 * MIB {
        512 * KIB as u32
    } else if total <= 2 * 1024 * MIB {
        MIB as u32
    } else {
        2 * MIB as u32
    }
}

fn calcular_piezas<'a>(
    raiz: &Path,
    archivos: impl IntoIterator<Item = &'a EntradaArchivo>,
    tamano_pieza: u32,
) -> Result<Vec<u8>> {
    let mut hasher = Sha1::new();
    let mut piezas = Vec::new();
    let mut restantes = tamano_pieza as usize;
    let mut en_pieza = 0usize;
    let mut buf = vec![0u8; 64 * 1024];

    for entrada in archivos {
        let mut lector = BufReader::new(crate::dentro::abrir(raiz, &entrada.absoluto)?);
        loop {
            let max_leer = restantes.min(buf.len());
            let leidos = lector.read(&mut buf[..max_leer]).map_err(|e| {
                format!(
                    "no se pudo leer {}: {}",
                    entrada.absoluto.display(),
                    crate::fallos::causa(&e)
                )
            })?;
            if leidos == 0 {
                break;
            }
            hasher.update(&buf[..leidos]);
            en_pieza += leidos;
            restantes -= leidos;
            if restantes == 0 {
                piezas.extend_from_slice(&hasher.finalize_reset());
                restantes = tamano_pieza as usize;
                en_pieza = 0;
            }
        }
    }

    if en_pieza > 0 {
        piezas.extend_from_slice(&hasher.finalize());
    }

    Ok(piezas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static CONTADOR: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(nombre: &str) -> PathBuf {
        let id = CONTADOR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "undaload-compartir-{nombre}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("crear carpeta");
        dir
    }

    #[test]
    fn torrent_privado_incluye_flag_y_cambia_infohash() {
        let dir = temp_dir("privado");
        let archivo = dir.join("muestra.bin");
        std::fs::write(&archivo, vec![42u8; 4096]).expect("escribir");

        let publico = construir_torrent(
            &archivo,
            &OpcionesCompartir {
                trackers: vec!["udp://tracker.ejemplo:1337/announce".to_string()],
                privado: false,
                nombre: None,
                ..OpcionesCompartir::default()
            },
        )
        .expect("publico");
        let privado = construir_torrent(
            &archivo,
            &OpcionesCompartir {
                trackers: vec!["udp://tracker.ejemplo:1337/announce".to_string()],
                privado: true,
                nombre: None,
                ..OpcionesCompartir::default()
            },
        )
        .expect("privado");

        assert_ne!(publico.infohash, privado.infohash);
        let meta_pub = librqbit::torrent_from_bytes(&publico.bytes).expect("parse pub");
        let meta_priv = librqbit::torrent_from_bytes(&privado.bytes).expect("parse priv");
        assert!(!meta_pub.info.data.private);
        assert!(meta_priv.info.data.private);
        assert_eq!(meta_pub.info_hash.as_string(), publico.infohash);
        assert_eq!(meta_priv.info_hash.as_string(), privado.infohash);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uno_v2_o_de_los_dos_lleva_lo_mismo_que_uno_de_siempre() {
        let dir = temp_dir("v2");
        let carpeta = dir.join("fotos");
        std::fs::create_dir_all(carpeta.join("dentro")).expect("carpeta");
        std::fs::write(carpeta.join("a.bin"), vec![1u8; 70_000]).expect("a");
        std::fs::write(carpeta.join("dentro/b.bin"), vec![2u8; 40_000]).expect("b");
        std::fs::write(carpeta.join("dentro/.DS_Store"), b"del Finder").expect("ds");
        std::fs::write(carpeta.join("z.vacio"), b"").expect("vacío");
        let con = |formato, privado| {
            let opciones = OpcionesCompartir {
                formato,
                privado,
                pieza: Some(32 * 1024),
                webs: vec!["https://ejemplo.org/cosas".to_owned()],
                ..OpcionesCompartir::default()
            };
            let hecho = construir_torrent(&carpeta, &opciones).expect("hecho");
            let meta = librqbit::torrent_from_bytes(&hecho.bytes).expect("se lee");
            assert_eq!(meta.info_hash.as_string(), hecho.infohash);
            assert_eq!(meta.info.data.private, privado);
            assert_eq!(meta.info.data.piece_length, 32 * 1024);
            let webs: Vec<&[u8]> = meta.url_list.iter().map(AsRef::as_ref).collect();
            assert_eq!(webs, [b"https://ejemplo.org/cosas/".as_slice()]);
            let dicho = String::from_utf8_lossy(&hecho.bytes).into_owned();
            assert!(!dicho.contains(".DS_Store") && dicho.contains("b.bin"));
            let con_v2 = meta.info_hash_v2.is_some();
            (hecho, con_v2)
        };
        let (siempre, con_v2) = con(Formato::V1, false);
        assert!(!con_v2 && !siempre.magnet.contains("btmh"));
        let (ambos, con_v2) = con(Formato::Ambos, false);
        assert!(con_v2 && ambos.magnet.contains("btih") && ambos.magnet.contains("btmh"));
        let (nuevo, con_v2) = con(Formato::V2, false);
        assert!(con_v2 && !nuevo.magnet.contains("btih") && nuevo.magnet.contains("btmh"));
        let (privado, _) = con(Formato::V2, true);
        assert_ne!(privado.infohash, nuevo.infohash);
        assert!([&ambos, &nuevo].iter().all(|t| t.tamano == siempre.tamano));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn las_piezas_que_no_valen_se_dicen() {
        let dir = temp_dir("piezas");
        let archivo = dir.join("uno.bin");
        std::fs::write(&archivo, vec![7u8; 90_000]).expect("escribir");
        for pieza in [0, 1024, 16 * 1024 + 1] {
            let opciones = OpcionesCompartir {
                pieza: Some(pieza),
                ..OpcionesCompartir::default()
            };
            assert!(construir_torrent(&archivo, &opciones).is_err(), "{pieza}");
        }
        // Tanto como para que saliera enorme, sin escribirlo de verdad.
        let grande = File::create(dir.join("grande.bin")).expect("crear");
        grande
            .set_len(16 * 1024 * (MAX_PIEZAS + 1))
            .expect("medida");
        let opciones = OpcionesCompartir {
            pieza: Some(16 * 1024),
            ..OpcionesCompartir::default()
        };
        assert!(construir_torrent(&dir.join("grande.bin"), &opciones).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn una_web_con_clave_no_va_en_el_torrent() {
        assert_eq!(leer_webs("  "), Some(vec![]));
        let dos = leer_webs("https://a.org/x.iso, https://b.org/x.iso\nhttps://a.org/x.iso");
        assert_eq!(dos.expect("valen").len(), 2);
        for no in [
            "a.org/x.iso",
            "http://a.org/x.iso",
            "ftp://a.org/x.iso",
            "https://yo:clave@a.org/x.iso",
            "https://a.org/x.iso que no",
        ] {
            assert_eq!(leer_webs(no), None, "{no}");
        }
    }

    #[test]
    fn privado_con_default_no_filtra_trackers_publicos() {
        let dir = temp_dir("privado-default");
        let archivo = dir.join("datos.bin");
        std::fs::write(&archivo, b"hola mundo").expect("escribir");

        let generado = construir_torrent(
            &archivo,
            &OpcionesCompartir {
                privado: true,
                ..OpcionesCompartir::default()
            },
        )
        .expect("generar");
        let meta = librqbit::torrent_from_bytes(&generado.bytes).expect("parse");
        assert!(meta.info.data.private);
        assert!(meta.iter_announce().next().is_none());
        assert!(generado.magnet.is_empty(), "sin su rastreador no sirve");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rechaza_rutas_hostiles_y_vacias() {
        let dir = temp_dir("hostiles");

        // Inexistente
        let err = construir_torrent(&dir.join("no-existe"), &OpcionesCompartir::default())
            .err()
            .expect("inexistente");
        assert!(err.to_string().contains("no se encuentra"), "{err}");

        // Archivo vacío
        let vacio = dir.join("vacio.bin");
        std::fs::write(&vacio, b"").expect("escribir");
        let err = construir_torrent(&vacio, &OpcionesCompartir::default())
            .err()
            .expect("vacio");
        assert!(err.to_string().contains("vacío"));

        // Carpeta vacía
        let carpeta_vacia = dir.join("carpeta-vacia");
        std::fs::create_dir_all(&carpeta_vacia).expect("crear");
        let err = construir_torrent(&carpeta_vacia, &OpcionesCompartir::default())
            .err()
            .expect("carpeta vacia");
        assert!(err.to_string().contains("vacía"));

        // Carpeta solo con .DS_Store
        let solo_ds = dir.join("solo-ds");
        std::fs::create_dir_all(&solo_ds).expect("crear");
        std::fs::write(solo_ds.join(".DS_Store"), b"basura").expect("ds");
        let err = construir_torrent(&solo_ds, &OpcionesCompartir::default())
            .err()
            .expect("solo ds");
        assert!(err.to_string().contains("vacía"));

        // Enlace simbólico fuera de la carpeta
        #[cfg(unix)]
        {
            let fuera = dir.join("secreto.txt");
            std::fs::write(&fuera, b"no compartir").expect("fuera");
            let carpeta = dir.join("con-symlink");
            std::fs::create_dir_all(&carpeta).expect("crear");
            std::fs::write(carpeta.join("ok.txt"), b"bien").expect("ok");
            std::os::unix::fs::symlink(&fuera, carpeta.join("escape.txt")).expect("symlink");
            let err = construir_torrent(&carpeta, &OpcionesCompartir::default())
                .err()
                .expect("symlink escape");
            assert!(err.to_string().contains("fuera de la carpeta"));

            let enlace_raiz = dir.join("enlace-raiz");
            std::os::unix::fs::symlink(&fuera, &enlace_raiz).expect("symlink raíz");
            let err = construir_torrent(&enlace_raiz, &OpcionesCompartir::default())
                .err()
                .expect("symlink raíz");
            assert!(err.to_string().contains("enlace simbólico"));
        }

        // Nombre hostil con path traversal
        let bueno = dir.join("bueno.bin");
        std::fs::write(&bueno, b"contenido").expect("bueno");
        let err = construir_torrent(
            &bueno,
            &OpcionesCompartir {
                nombre: Some("../malo".to_string()),
                ..OpcionesCompartir::default()
            },
        )
        .err()
        .expect("nombre hostil");
        assert!(err.to_string().contains("inválido"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignora_ds_store_y_hashea_si_ultimo_archivo_esta_vacio() {
        let dir = temp_dir("ds-y-vacio");
        let carpeta = dir.join("álbum");
        std::fs::create_dir_all(carpeta.join("sub")).expect("crear");
        std::fs::write(carpeta.join(".DS_Store"), b"ignorar").expect("ds");
        std::fs::write(carpeta.join("a.txt"), b"datos reales").expect("a");
        std::fs::write(carpeta.join("sub/.DS_Store"), b"ignorar2").expect("ds2");
        std::fs::write(carpeta.join("zzz_vacio.txt"), b"").expect("vacio");

        let generado = construir_torrent(
            &carpeta,
            &OpcionesCompartir {
                trackers: vec![],
                ..OpcionesCompartir::default()
            },
        )
        .expect("generar");
        let meta = librqbit::torrent_from_bytes(&generado.bytes).expect("parse");
        let nombres: Vec<String> = meta
            .info
            .data
            .files
            .as_ref()
            .expect("files")
            .iter()
            .map(|f| {
                f.path
                    .iter()
                    .map(|p| String::from_utf8_lossy(p.as_ref()).into_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect();
        assert_eq!(nombres, vec!["a.txt", "zzz_vacio.txt"]);
        assert_eq!(meta.info.data.pieces.as_ref().len(), 20);
        assert_eq!(generado.tamano, 12);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn md4_coincide_con_vectores_rfc1320() {
        let casos = [
            ("", "31d6cfe0d16ae931b73c59d7e0c089c0"),
            ("a", "bde52cb31de33e46245e05fbdbd6fb24"),
            ("abc", "a448017aaf21d8525fc10ae87aa6729d"),
            ("message digest", "d9130a8164549fe818874806e1c7014b"),
            (
                "abcdefghijklmnopqrstuvwxyz",
                "d79e1c308aa5bbcdeea8ed63df412da9",
            ),
        ];
        for (entrada, esperado) in casos {
            let mut md4 = Md4::nuevo();
            md4.actualizar(entrada.as_bytes());
            assert_eq!(hex_minusculas(&md4.finalizar()), esperado, "{entrada:?}");
        }
    }

    #[test]
    fn hash_ed2k_calcula_archivo_pequeno_y_multiplo_exacto() {
        let dir = temp_dir("ed2k-hash");
        let vacio = dir.join("vacio.bin");
        std::fs::write(&vacio, b"").expect("vacio");
        assert_eq!(
            hash_ed2k(&vacio).expect("hash vacio"),
            "31d6cfe0d16ae931b73c59d7e0c089c0"
        );

        let abc = dir.join("abc.txt");
        std::fs::write(&abc, b"abc").expect("abc");
        assert_eq!(
            hash_ed2k(&abc).expect("hash abc"),
            "a448017aaf21d8525fc10ae87aa6729d"
        );

        // Archivo de exactamente 9 728 000 bytes (regla moderna eMule: concatena MD4("")).
        let exacto = dir.join("exacto.bin");
        let ceros = vec![0u8; ED2K_TAMANO_BLOQUE];
        std::fs::write(&exacto, &ceros).expect("exacto");
        let mut h_bloque = Md4::nuevo();
        h_bloque.actualizar(&ceros);
        let d_bloque = h_bloque.finalizar();
        let d_vacio = Md4::nuevo().finalizar();
        let mut h_esperado = Md4::nuevo();
        h_esperado.actualizar(&d_bloque);
        h_esperado.actualizar(&d_vacio);
        assert_eq!(
            hash_ed2k(&exacto).expect("hash exacto"),
            hex_minusculas(&h_esperado.finalizar())
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preparar_carpeta_ed2k_aisla_archivo_sin_exponer_vecinos() {
        let dir = temp_dir("ed2k-aislado");
        let origen = dir.join("usuario");
        std::fs::create_dir_all(&origen).expect("origen");
        let elegido = origen.join("pelicula.bin");
        let vecino = origen.join("privado.txt");
        std::fs::write(&elegido, b"contenido publico").expect("elegido");
        std::fs::write(&vecino, b"no exponer").expect("vecino");

        let staging = dir.join("staging").join("hash1");
        let unico = preparar_carpeta_ed2k(&elegido, &staging)
            .expect("preparar")
            .expect("unico");
        assert_eq!(unico, staging.join("pelicula.bin"));
        assert!(unico.exists());
        assert!(!staging.join("privado.txt").exists());
        assert_eq!(std::fs::read(&unico).expect("leer"), b"contenido publico");

        // Borrar la carpeta de staging no borra ni altera el original.
        std::fs::remove_dir_all(&staging).expect("quitar staging");
        assert!(elegido.exists());
        assert!(vecino.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
