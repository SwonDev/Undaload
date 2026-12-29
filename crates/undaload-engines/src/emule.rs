//! Trae lo de un aMule o un eMule: sus descargas a medias, lo que comparte, su identidad y lo que debe y le
//! deben.
//!
//! De lo suyo solo se lee, y solo con el otro programa cerrado: abierto, cambia los archivos mientras se
//! copian, y dos programas con la misma identidad se estorban en la red. Aquí se mira y se copia; quien lo
//! mete en el `amuled` de la app es `manager/de_emule.rs`.

mod copiar;
mod met;
#[cfg(test)]
pub(crate) mod pruebas;

use std::collections::BTreeSet;
use std::os::fd::AsRawFd as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;

use crate::Result;
use crate::importar::Descartado;
pub(crate) use copiar::{Copiada, copiar};
use met::{Clientes, Conocidos, DePartes, Mal};

/// Descargas a medias que se miran.
const MAX_DESCARGAS: usize = 5_000;
/// Carpetas compartidas: cada una es un permiso que se le da a `amuled`.
const MAX_CARPETAS: usize = 500;
const MAX_PARTES: u64 = 8 << 20;
const MAX_LISTA: u64 = 256 << 20;
const MAX_AJUSTES: u64 = 4 << 20;
const MAX_CLAVE: u64 = 16 << 10;
/// Lo que ocupa en `preferences.dat` la versión y la identidad. En eMule detrás va dónde estaba su ventana.
const IDENTIDAD: usize = 17;
const VERSION_IDENTIDAD: u8 = 0x14;

pub(crate) const PREFERENCIAS: &str = "preferences.dat";
pub(crate) const CLAVE: &str = "cryptkey.dat";
pub(crate) const CLIENTES: &str = "clients.met";
pub(crate) const CONOCIDOS: &str = "known.met";

/// De cuál de los dos es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cual {
    Amule,
    Emule,
}

impl Cual {
    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Amule => "aMule",
            Self::Emule => "eMule",
        }
    }
}

/// Una descarga a medias.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AMedias {
    /// Su huella eD2k, en hexadecimal.
    pub huella: String,
    pub nombre: String,
    pub tamano: u64,
    /// Lo que ya tiene.
    pub en_disco: u64,
    pub parada: bool,
    /// Su `.part.met`.
    pub(crate) ficha: PathBuf,
}

impl AMedias {
    /// Una sin archivo detrás, para enseñarla.
    #[must_use]
    pub fn nueva(nombre: &str, tamano: u64, en_disco: u64) -> Self {
        Self {
            huella: nombre.to_owned(),
            nombre: nombre.to_owned(),
            tamano,
            en_disco,
            parada: false,
            ficha: PathBuf::new(),
        }
    }
}

/// Lo que hay en la carpeta de datos de uno.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Perfil {
    pub cual: Cual,
    /// Donde guarda su configuración.
    pub carpeta: PathBuf,
    pub descargas: Vec<AMedias>,
    pub descartadas: Vec<Descartado>,
    /// Archivos que recuerda haber tenido.
    pub conocidos: usize,
    /// Personas con las que tiene créditos.
    pub personas: usize,
    /// Trae la suya entera: su número y la clave que lo demuestra. Una sin la otra no vale.
    pub identidad: bool,
    /// Lo que comparte, que está en este Mac.
    pub carpetas: Vec<PathBuf>,
    /// Las que dice compartir y aquí no están.
    pub carpetas_que_faltan: usize,
    /// Está abierto ahora: hasta que se cierre no se puede traer.
    pub abierto: bool,
}

impl Perfil {
    /// ¿Hay algo que traer?
    #[must_use]
    pub fn trae_algo(&self) -> bool {
        !self.descargas.is_empty()
            || !self.carpetas.is_empty()
            || self.conocidos > 0
            || self.personas > 0
    }

    /// ¿Está abierto ahora?
    #[must_use]
    pub fn sigue_abierto(&self) -> bool {
        esta_abierto(self.cual, &self.carpeta)
    }

    /// Lo que ocupan las descargas.
    #[must_use]
    pub fn en_disco(&self) -> u64 {
        self.descargas.iter().map(|d| d.en_disco).sum()
    }
}

/// El aMule de esta persona, si lo tiene. `soporte` es `~/Library/Application Support`.
#[must_use]
pub fn detectar(soporte: &Path) -> Option<Perfil> {
    let en_casa = std::env::var_os("HOME").map(|c| PathBuf::from(c).join(".aMule"));
    [Some(soporte.join("aMule")), en_casa]
        .into_iter()
        .flatten()
        .filter_map(|c| examinar(&c).ok())
        .find(Perfil::trae_algo)
}

/// Lo que hay en una carpeta que ha elegido la persona: la de aMule, la de eMule o la `config` de cualquiera.
///
/// # Errors
/// Si no es la de ninguno de los dos.
pub fn examinar(elegida: &Path) -> Result<Perfil> {
    let suya = |c: &PathBuf| {
        [PREFERENCIAS, CONOCIDOS, CLIENTES]
            .iter()
            .any(|n| c.join(n).is_file())
    };
    let carpeta = [elegida.to_owned(), elegida.join("config")]
        .into_iter()
        .find(suya)
        .ok_or(
            "ahí no hay nada de aMule ni de eMule: elige la carpeta donde está preferences.dat",
        )?;
    let de_amule = carpeta.join("amule.conf");
    let cual = if de_amule.is_file() {
        Cual::Amule
    } else {
        Cual::Emule
    };
    let ajustes = match cual {
        Cual::Amule => de_amule,
        Cual::Emule => carpeta.join("preferences.ini"),
    };
    let ajustes = leer(&ajustes, MAX_AJUSTES).map_or_else(String::new, |b| en_texto(&b));
    let mut perfil = Perfil {
        cual,
        descargas: Vec::new(),
        descartadas: Vec::new(),
        conocidos: leer(&carpeta.join(CONOCIDOS), MAX_LISTA)
            .and_then(|b| Conocidos::leer(&b).ok().map(|c| c.cuantos()))
            .unwrap_or(0),
        personas: leer(&carpeta.join(CLIENTES), MAX_LISTA)
            .and_then(|b| Clientes::leer(&b).ok())
            .map_or(0, |c| c.cuantos()),
        identidad: identidad(&carpeta).is_some(),
        carpetas: Vec::new(),
        carpetas_que_faltan: 0,
        abierto: esta_abierto(cual, &carpeta),
        carpeta,
    };
    perfil.mirar_descargas(&ajustes);
    let vale = |nombre: &str| !crate::veto::alguno([nombre]);
    perfil.descargas.retain(|d| vale(&d.nombre));
    perfil.descartadas.retain(|d| vale(&d.nombre));
    perfil.mirar_carpetas(&ajustes);
    Ok(perfil)
}

impl Perfil {
    fn mirar_descargas(&mut self, ajustes: &str) {
        let dicha = valor(ajustes, "eMule", "TempDir").map(PathBuf::from);
        // eMule la deja al lado de `config`. La que diga un Windows aquí no está.
        let al_lado = self.carpeta.parent().map(|p| p.join("Temp"));
        let Some(temporal) = [dicha, Some(self.carpeta.join("Temp")), al_lado]
            .into_iter()
            .flatten()
            .find(|c| c.is_absolute() && c.is_dir())
        else {
            return;
        };
        let mut fichas: Vec<PathBuf> = std::fs::read_dir(&temporal)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().ends_with(".part.met"))
            .take(MAX_DESCARGAS)
            .collect();
        fichas.sort();
        let mut vistas = BTreeSet::new();
        for ficha in fichas {
            match leer_ficha(&ficha) {
                Ok(d) => {
                    let huella = crate::compartir::hex_minusculas(&d.huella);
                    if vistas.insert(huella.clone()) {
                        self.descargas.push(AMedias {
                            huella,
                            en_disco: d.en_disco(),
                            nombre: d.nombre,
                            tamano: d.tamano,
                            parada: d.parada,
                            ficha,
                        });
                    }
                }
                Err((nombre, motivo)) => self.descartadas.push(Descartado {
                    nombre: nombre
                        .or_else(|| Some(ficha.file_name()?.to_string_lossy().into_owned()))
                        .unwrap_or_default(),
                    motivo: motivo.to_owned(),
                }),
            }
        }
    }

    fn mirar_carpetas(&mut self, ajustes: &str) {
        let lista = leer(&self.carpeta.join("shareddir.dat"), MAX_AJUSTES);
        let lista = lista.map_or_else(String::new, |b| en_texto(&b));
        let de_terminadas = valor(ajustes, "eMule", "IncomingDir")
            .map_or_else(|| self.carpeta.join("Incoming"), PathBuf::from);
        let de_categorias = (1..100)
            .map_while(|n| valor(ajustes, &format!("Cat#{n}"), "Incoming"))
            .map(PathBuf::from);
        let dichas = lista.lines().map(str::trim).filter(|l| !l.is_empty());
        let mut faltan = BTreeSet::new();
        let mut hay = BTreeSet::new();
        for c in dichas.map(PathBuf::from).chain(de_categorias) {
            match c.canonicalize() {
                Ok(c) if c.is_dir() => _ = hay.insert(c),
                _ => _ = faltan.insert(c),
            }
        }
        // La de terminadas es la de fábrica aunque nunca se haya usado: si no está, no falta.
        if let Ok(c) = de_terminadas.canonicalize()
            && c.is_dir()
        {
            hay.insert(c);
        }
        self.carpetas_que_faltan = faltan.len() + hay.len().saturating_sub(MAX_CARPETAS);
        self.carpetas = hay.into_iter().take(MAX_CARPETAS).collect();
    }
}

/// Lo que dice una ficha, o su copia si está dañada.
fn leer_ficha(ficha: &Path) -> std::result::Result<DePartes, (Option<String>, &'static str)> {
    let una = |ruta: &Path| {
        leer(ruta, MAX_PARTES)
            .ok_or(Mal::Danado)
            .and_then(|b| DePartes::leer(&b))
    };
    let copia = PathBuf::from(format!("{}.bak", ficha.display()));
    let d = una(ficha).or_else(|e| una(&copia).map_err(|_| e));
    let d = d.map_err(|e| match e {
        Mal::Danado => (None, "su ficha está dañada, y su copia también"),
        Mal::Antiguo => (None, "es de un formato anterior a eMule"),
    })?;
    if d.nombre.is_empty() {
        return Err((None, "su ficha no dice cómo se llama"));
    }
    match datos_de(ficha).symlink_metadata() {
        Ok(m) if m.is_file() => Ok(d),
        // Un enlace llevaría a leer otra cosa.
        Ok(_) => Err((Some(d.nombre), "lo descargado no es un archivo normal")),
        Err(_) => Err((Some(d.nombre), "falta lo que llevaba descargado")),
    }
}

/// El `.part` de un `.part.met`.
fn datos_de(ficha: &Path) -> PathBuf {
    ficha.with_extension("")
}

/// Su número y su clave, si están los dos y se entienden. La clave, tal como estaba: es un secreto, y no sale de
/// aquí más que a su sitio.
pub(crate) fn identidad(carpeta: &Path) -> Option<([u8; IDENTIDAD], Vec<u8>)> {
    let b = leer(&carpeta.join(PREFERENCIAS), MAX_AJUSTES)?;
    let suya: [u8; IDENTIDAD] = b.get(..IDENTIDAD)?.try_into().ok()?;
    if suya[0] != VERSION_IDENTIDAD || suya[1..].iter().all(|b| *b == 0) {
        return None;
    }
    let clave = leer(&carpeta.join(CLAVE), MAX_CLAVE)?;
    let sin_saltos: Vec<u8> = clave
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(sin_saltos)
        .ok()?;
    // Una clave RSA de 384 bits en su envoltorio: una secuencia que dice medir lo que mide.
    let entera = match der.as_slice() {
        [0x30, 0x82, a, b, resto @ ..] => usize::from(u16::from_be_bytes([*a, *b])) == resto.len(),
        _ => false,
    };
    (entera && der.len() < 1024).then_some((suya, clave))
}

/// Lo que se apunta junto al perfil de la app cuando su identidad es la de otro programa.
pub(crate) const MARCA: &str = "el-mismo.json";

/// Apunta de quién es la identidad que se ha traído.
///
/// # Errors
/// Si no se puede guardar.
pub(crate) fn apuntar_el_mismo(perfil: &Perfil, config: &Path) -> Result<()> {
    let dicho = serde_json::json!({
        "amule": perfil.cual == Cual::Amule,
        "carpeta": perfil.carpeta,
    });
    crate::amuled::escribir_privado(&config.join(MARCA), dicho.to_string().as_bytes())
}

/// El programa del que se trajo la identidad, si está abierto ahora.
pub(crate) fn el_mismo_abierto(config: &Path) -> Option<Cual> {
    let dicho = leer(&config.join(MARCA), MAX_CLAVE)?;
    let dicho: serde_json::Value = serde_json::from_slice(&dicho).ok()?;
    let cual = if dicho.get("amule")?.as_bool()? {
        Cual::Amule
    } else {
        Cual::Emule
    };
    let carpeta: PathBuf = serde_json::from_value(dicho.get("carpeta")?.clone()).ok()?;
    esta_abierto(cual, &carpeta).then_some(cual)
}

/// Los conocidos de `propio` con los de `otro`. Nada si no hay que cambiarlos.
pub(crate) fn juntar_conocidos(propio: Option<&[u8]>, otro: &[u8]) -> Option<Vec<u8>> {
    let suyos = Conocidos::leer(otro).ok()?;
    let mios = propio.and_then(|b| Conocidos::leer(b).ok());
    Some(mios.unwrap_or_default().con(&suyos))
}

/// Lo mismo con las personas y sus créditos.
pub(crate) fn juntar_clientes(propio: Option<&[u8]>, otro: &[u8]) -> Option<Vec<u8>> {
    let suyos = Clientes::leer(otro).ok()?;
    let mios = propio.and_then(|b| Clientes::leer(b).ok());
    Some(mios.unwrap_or_default().con(&suyos))
}

/// Un archivo normal, y no más de `tope`.
pub(crate) fn leer_lista(ruta: &Path) -> Option<Vec<u8>> {
    leer(ruta, MAX_LISTA)
}

fn leer(ruta: &Path, tope: u64) -> Option<Vec<u8>> {
    let m = ruta.symlink_metadata().ok()?;
    if !m.is_file() || m.len() > tope {
        return None;
    }
    std::fs::read(ruta).ok()
}

/// eMule guarda sus ajustes en UTF-16 o en lo que use ese Windows; aMule, en UTF-8.
fn en_texto(b: &[u8]) -> String {
    if let Some(resto) = b.strip_prefix(b"\xFF\xFE") {
        let letras = resto
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_le_bytes(*p));
        return char::decode_utf16(letras)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
    }
    String::from_utf8_lossy(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)).into_owned()
}

/// Un ajuste. Solo se busca el que se pide: el archivo lleva también contraseñas.
fn valor(ajustes: &str, seccion: &str, clave: &str) -> Option<String> {
    let mut dentro = false;
    for linea in ajustes.lines().map(str::trim) {
        if let Some(nombre) = linea.strip_prefix('[') {
            dentro = nombre
                .strip_suffix(']')
                .is_some_and(|n| n.eq_ignore_ascii_case(seccion));
        } else if dentro
            && let Some((c, v)) = linea.split_once('=')
            && c.trim().eq_ignore_ascii_case(clave)
        {
            return Some(v.trim().to_owned()).filter(|v| !v.is_empty());
        }
    }
    None
}

fn esta_abierto(cual: Cual, carpeta: &Path) -> bool {
    match cual {
        Cual::Amule => crate::amuled::otro_amule_abierto() || cogida(&carpeta.join("muleLock")),
        // En un Mac, dentro de Wine o CrossOver.
        Cual::Emule => ["emule.exe", "emule"].iter().any(|n| {
            std::process::Command::new("/usr/bin/pgrep")
                .args(["-ix", n])
                .output()
                .is_ok_and(|s| s.status.success())
        }),
    }
}

/// ¿Tiene alguien cogido ese candado? aMule y `amuled` cogen el suyo mientras están abiertos. Se pregunta sin
/// cogerlo.
fn cogida(candado: &Path) -> bool {
    let Ok(archivo) = std::fs::File::open(candado) else {
        return false;
    };
    let mut quien = libc::flock {
        l_start: 0,
        l_len: 0,
        l_pid: 0,
        l_type: libc::F_WRLCK as libc::c_short,
        l_whence: libc::SEEK_SET as libc::c_short,
    };
    // SAFETY: el descriptor es de un archivo abierto que vive durante la llamada, y `quien` es suyo entero.
    let fin = unsafe { libc::fcntl(archivo.as_raw_fd(), libc::F_GETLK, &raw mut quien) };
    fin == 0 && quien.l_type != libc::F_UNLCK as libc::c_short
}
