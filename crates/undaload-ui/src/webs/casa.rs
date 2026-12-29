//! Las fuentes que no son una web cifrada de Internet: las de la red de la persona, las de su Mac y los servidores FTP, SFTP y
//! WebDAV.
//!
//! El permiso es la dirección que ha escrito ella, con su puerto, y se guarda aparte ([`Buscador::servidor`]). Lo demás se
//! guarda y se lee como si estuviera en [`EN_CASA`], que no existe: ni una definición de otro Mac ni una página pueden decir
//! que algo está en otro sitio de la casa.

use std::path::{Path, PathBuf};

use undaload_sources::hit::SearchHit;
use undaload_sources::propio::carpetas::sube_de_carpeta;
use undaload_sources::propio::{Buscador, EN_CASA};

use crate::consultor::en_casa;

/// Un servidor y cómo se le pregunta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Casa {
    /// «http://192.168.1.5:8080», «ftp://ejemplo.org», «davs://ejemplo.org».
    servidor: String,
}

/// De qué manera se habla con él.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Habla {
    Web,
    Dav,
    /// FTP, SFTP o una carpeta de este Mac.
    Archivos,
}

impl Casa {
    /// Si `donde` es de los de aquí, su servidor y la dirección con la que se guarda. `donde` lo ha escrito la persona.
    ///
    /// # Errors
    /// Si es de un tipo que no se sabe leer.
    pub(crate) fn de(donde: &str) -> Result<Option<(Self, String)>, String> {
        let donde = donde.trim();
        if let Some(ruta) = de_este_mac(donde) {
            return Self::de_una_carpeta(&ruta).map(Some);
        }
        let entera = if donde.contains("://") {
            donde.to_owned()
        } else if en_casa(donde) {
            // En casa casi nadie cifra.
            format!("http://{donde}")
        } else {
            return Ok(None);
        };
        let Ok(u) = reqwest::Url::parse(&entera) else {
            return Ok(None);
        };
        let servidor = u.host_str().unwrap_or_default();
        let esquema = u.scheme();
        let puerto = u.port().map(|p| format!(":{p}")).unwrap_or_default();
        let servidor = &servidor.to_ascii_lowercase();
        let suyo = match esquema {
            "ftp" | "ftps" | "sftp" | "davs" => true,
            // Sin cifrar, solo en casa: fuera se vería lo que se busca y con qué se entra.
            "dav" if !en_casa(&format!("http://{servidor}")) => {
                return Err(t!("Fuera de tu red, WebDAV tiene que ir cifrado: davs://").to_owned());
            }
            "dav" => true,
            "http" | "https" => en_casa(&entera),
            "smb" | "nfs" | "afp" => {
                return Err(t!("Conéctate antes a ese servidor en el Finder, con «Ir» y «Conectarse al servidor», y añade su carpeta: /Volumes/…").to_owned());
            }
            _ => false,
        };
        if !suyo || servidor.is_empty() {
            return Ok(None);
        }
        let casa = Self {
            servidor: format!("{esquema}://{servidor}{puerto}"),
        };
        let mut ruta = u.path().to_owned();
        if casa.habla() != Habla::Web && !ruta.ends_with('/') {
            ruta.push('/');
        }
        if !ruta.starts_with('/') {
            ruta.insert(0, '/');
        }
        if sube_de_carpeta(&ruta) {
            return Err(t!("Esa dirección no vale").to_owned());
        }
        let consulta = u.query().map(|q| format!("?{q}")).unwrap_or_default();
        Ok(Some((casa, format!("{EN_CASA}{ruta}{consulta}"))))
    }

    /// Una carpeta de este Mac, o de un disco o un servidor que tenga puesto en él.
    fn de_una_carpeta(ruta: &Path) -> Result<(Self, String), String> {
        let suya = ruta.canonicalize().ok().filter(|r| r.is_dir());
        let suya = suya.ok_or_else(|| t!("Esa carpeta no está en este Mac").to_owned())?;
        if es_demasiado(&suya) {
            return Err(
                t!("Ahí dentro hay cosas del sistema: di una carpeta más concreta").to_owned(),
            );
        }
        let url = reqwest::Url::from_file_path(&suya)
            .map_err(|()| t!("Esa dirección no vale").to_owned())?;
        let servidor = url.as_str().trim_end_matches('/').to_owned();
        Ok((Self { servidor }, format!("{EN_CASA}/")))
    }

    /// Cómo se llama, para la persona.
    pub(crate) fn nombre(&self) -> String {
        let donde = self.servidor.split_once("://").map_or("", |(_, s)| s);
        if self.servidor.starts_with("file:") {
            let ultima = donde.rsplit('/').next().unwrap_or_default();
            return undaload_sources::magnet::decodificar(ultima);
        }
        donde.to_owned()
    }

    /// La de una ya guardada.
    pub(crate) fn de_guardada(web: &Buscador) -> Option<Self> {
        web.servidor.clone().map(|servidor| Self { servidor })
    }

    /// El mismo servidor, por WebDAV.
    pub(crate) fn por_dav(donde: &str) -> Option<(Self, String)> {
        let otra = donde
            .trim()
            .strip_prefix("https://")
            .map(|r| format!("davs://{r}"))
            .or_else(|| Some(format!("dav://{}", donde.trim().strip_prefix("http://")?)))?;
        Self::de(&otra).ok().flatten()
    }

    pub(crate) fn servidor(&self) -> &str {
        &self.servidor
    }

    pub(crate) fn habla(&self) -> Habla {
        match self.servidor.split("://").next() {
            Some("ftp" | "ftps" | "sftp" | "file") => Habla::Archivos,
            Some("dav" | "davs") => Habla::Dav,
            _ => Habla::Web,
        }
    }

    /// Su origen de verdad, con el esquema con el que se conecta.
    pub(crate) fn origen(&self) -> String {
        match self.servidor.split_once("://") {
            Some(("dav", r)) => format!("http://{r}"),
            Some(("davs", r)) => format!("https://{r}"),
            _ => self.servidor.clone(),
        }
    }

    /// ¿Está en la red de la persona, o en su Mac?
    pub(crate) fn es_local(&self) -> bool {
        self.servidor
            .split_once("://")
            .is_some_and(|(como, s)| como == "file" || en_casa(&format!("http://{s}")))
    }

    /// La dirección a la que se va, de una de las que se guardan.
    pub(crate) fn de_verdad(&self, guardada: &str) -> Option<String> {
        let ruta = guardada.strip_prefix(EN_CASA)?;
        ((ruta.is_empty() || ruta.starts_with(['/', '?'])) && !sube_de_carpeta(ruta))
            .then(|| format!("{}{ruta}", self.origen()))
    }

    /// Al revés: la que se guarda, si es de este servidor.
    pub(crate) fn guardada(&self, de_verdad: &str) -> Option<String> {
        let ruta = de_verdad.strip_prefix(&self.origen())?;
        (ruta.is_empty() || ruta.starts_with(['/', '?'])).then(|| format!("{EN_CASA}{ruta}"))
    }

    /// Lo que ha contestado, con sus propias direcciones enteras cambiadas por las que se guardan.
    pub(crate) fn leido(&self, cuerpo: Vec<u8>) -> Vec<u8> {
        let origen = self.origen();
        match String::from_utf8(cuerpo) {
            Ok(t) if t.contains(&origen) => t.replace(&origen, EN_CASA).into_bytes(),
            Ok(t) => t.into_bytes(),
            Err(e) => e.into_bytes(),
        }
    }

    /// Pone en un resultado las direcciones de verdad. Lo que no sea de este servidor se queda como venga.
    pub(crate) fn poner(&self, h: &mut SearchHit) {
        for u in [
            &mut h.source_url,
            &mut h.torrent_url,
            &mut h.descarga_directa,
        ]
        .into_iter()
        .flatten()
        {
            if let Some(suya) = self.de_verdad(u) {
                *u = suya;
            }
        }
    }
}

/// La ruta, si lo escrito es una de este Mac: «/Volumes/NAS/Libros», «~/Libros», «file:///…».
pub(crate) fn de_este_mac(donde: &str) -> Option<PathBuf> {
    if let Some(resto) = donde.strip_prefix("~/") {
        return Some(PathBuf::from(std::env::var_os("HOME")?).join(resto));
    }
    if donde.starts_with("file:///") {
        return reqwest::Url::parse(donde).ok()?.to_file_path().ok();
    }
    (donde.starts_with('/') && !donde.starts_with("//")).then(|| PathBuf::from(donde))
}

/// Una carpeta que no es para buscar en ella: el disco entero, la de la persona entera o las del sistema.
fn es_demasiado(ruta: &Path) -> bool {
    let casa = std::env::var_os("HOME")
        .map(PathBuf::from)
        .and_then(|c| c.canonicalize().ok());
    let escondida = ruta
        .components()
        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'));
    ruta.components().count() < 3
        || escondida
        || [
            "/System",
            "/Library",
            "/private/etc",
            "/private/var/db",
            "/usr",
            "/bin",
            "/sbin",
        ]
        .iter()
        .any(|s| ruta.starts_with(s))
        || casa.is_some_and(|c| ruta == c || ruta.starts_with(c.join("Library")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_guarda_sin_decir_donde_esta_y_se_vuelve_a_su_sitio() {
        for (escrita, servidor, guardada, de_verdad) in [
            (
                "http://192.168.1.5:8080/b?q=1",
                "http://192.168.1.5:8080",
                "/b?q=1",
                "http://192.168.1.5:8080/b?q=1",
            ),
            (
                "192.168.1.5:8080",
                "http://192.168.1.5:8080",
                "/",
                "http://192.168.1.5:8080/",
            ),
            (
                "http://nas.local/",
                "http://nas.local",
                "/",
                "http://nas.local/",
            ),
            (
                "ftp://ftp.ejemplo.org/pub",
                "ftp://ftp.ejemplo.org",
                "/pub/",
                "ftp://ftp.ejemplo.org/pub/",
            ),
            (
                "sftp://NAS.local:2222/volume1/cine",
                "sftp://nas.local:2222",
                "/volume1/cine/",
                "sftp://nas.local:2222/volume1/cine/",
            ),
            (
                "ftps://ejemplo.org",
                "ftps://ejemplo.org",
                "/",
                "ftps://ejemplo.org/",
            ),
            (
                "davs://ejemplo.org/dav/",
                "davs://ejemplo.org",
                "/dav/",
                "https://ejemplo.org/dav/",
            ),
            (
                "dav://10.0.0.2:81/x",
                "dav://10.0.0.2:81",
                "/x/",
                "http://10.0.0.2:81/x/",
            ),
        ] {
            let (casa, suya) = Casa::de(escrita).expect(escrita).expect(escrita);
            assert_eq!(casa.servidor(), servidor);
            assert_eq!(suya, format!("{EN_CASA}{guardada}"));
            assert_eq!(casa.de_verdad(&suya).as_deref(), Some(de_verdad));
            assert_eq!(casa.guardada(de_verdad), Some(suya));
        }
        // La que ya estuviera guardada, tampoco.
        let (casa, _) = Casa::de("ftp://10.0.0.2/pub/")
            .expect("vale")
            .expect("de casa");
        assert_eq!(
            casa.de_verdad(&format!("{EN_CASA}/pub/%2e%2e%2fprivado/")),
            None
        );
        for no in [
            "ejemplo.org",
            "https://ejemplo.org/",
            "http://ejemplo.org/",
            "mapas antiguos",
        ] {
            assert_eq!(Casa::de(no), Ok(None), "{no}");
        }
        for no in [
            "smb://a.org/",
            "ftp://10.0.0.2/pub/%2e%2e%2fprivado/",
            "http://10.0.0.2/pub/%2E%2E%5cprivado/",
            "file:///etc/",
            "/",
            "~/",
            "~/Library/Mail",
            "/no/esta/aqui",
            "dav://ejemplo.org/",
        ] {
            assert!(Casa::de(no).is_err(), "{no}");
        }
    }

    #[test]
    fn una_carpeta_de_este_mac_se_guarda_como_un_servidor_mas() {
        let suya = std::env::temp_dir().join(format!("undaload mapas-{}", std::process::id()));
        std::fs::create_dir_all(&suya).expect("se crea");
        let (casa, guardada) = Casa::de(&suya.to_string_lossy())
            .expect("vale")
            .expect("es de aquí");
        assert_eq!(guardada, format!("{EN_CASA}/"));
        assert!(casa.es_local() && casa.habla() == Habla::Archivos);
        assert!(
            casa.nombre().starts_with("undaload mapas-"),
            "{}",
            casa.nombre()
        );
        let archivo = casa
            .de_verdad(&format!("{EN_CASA}/a%20b.pdf"))
            .expect("dentro");
        assert!(
            archivo.starts_with("file:///") && archivo.ends_with("/a%20b.pdf"),
            "{archivo}"
        );
        let _ = std::fs::remove_dir_all(suya);
    }

    #[test]
    fn lo_de_otro_servidor_no_se_toma_por_suyo() {
        let (casa, _) = Casa::de("http://192.168.1.5:80/")
            .expect("vale")
            .expect("de casa");
        for otra in [
            "http://192.168.1.50/x",
            "http://192.168.1.5:8080/x",
            "https://192.168.1.5/x",
        ] {
            assert_eq!(casa.guardada(otra), None, "{otra}");
        }
        assert_eq!(
            casa.de_verdad("https://en-casa.invalid.malo.example/x"),
            None
        );
        let cuerpo =
            b"<a href=http://192.168.1.5/f.epub>x</a><a href=http://192.168.1.1/>y</a>".to_vec();
        let leido = String::from_utf8(casa.leido(cuerpo)).expect("texto");
        assert!(
            leido.contains("https://en-casa.invalid/f.epub")
                && leido.contains("http://192.168.1.1/")
        );
    }
}
