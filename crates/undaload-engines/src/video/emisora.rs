//! Oír una emisora y ver una emisión por su dirección. ffmpeg las parte en trozos, como lo que se ve sin descargar, y
//! desde su caja no llega a la red: a una emisora la escucha la app y se la va pasando, y a lo demás se va por el
//! túnel, que comprueba cada conexión.

use tokio::task::JoinHandle;

use super::variables::PorAbrir;
use super::ver::{Borrar, Cuenta, EnLinea, Llega, empieza};
use super::*;
use crate::directa::{Emisora, Suena};

/// Con qué empieza la dirección de una cámara.
const RTSP: &str = "rtsp://";
const NO_SE_VE: &str = "No se puede ver esa emisión";
/// Lo que cifra ffmpeg se comprueba con los certificados de macOS.
const CERTIFICADOS: &str = "/etc/ssl/cert.pem";

/// Una tarea que se deja al soltarla.
pub(super) struct Mientras(JoinHandle<()>);

impl Drop for Mientras {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// ¿Es la dirección de un vídeo suelto, y no la de una página? «File:Barco.webm» es una página de Wikimedia.
#[must_use]
pub fn es_un_archivo(url: &str) -> bool {
    const SUYAS: [&str; 6] = ["mp4", "m4v", "webm", "mov", "ogv", "mkv"];
    let Ok(url) = reqwest::Url::parse(url) else {
        return false;
    };
    let nombre = url.path().rsplit('/').next().unwrap_or_default();
    let acaba = nombre.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    !nombre.contains(':') && acaba.is_some_and(|e| SUYAS.contains(&e.as_str()))
}

/// ¿Es la dirección de una emisión que se ve directamente, sin página de por medio?
#[must_use]
pub fn es_emision_suelta(url: &str) -> bool {
    let empieza_por = url.trim().get(..RTSP.len());
    empieza_por.is_some_and(|e| e.eq_ignore_ascii_case(RTSP))
}

/// Lo que se le pide a ffmpeg para que lo parta en trozos según llega.
fn en_trozos(comando: &mut Command) {
    comando
        .args(["-fs", &TOPE_PUBLICACION.to_string()])
        .args(["-f", "hls", "-hls_time", "2", "-hls_playlist_type", "event"])
        .args(["-hls_segment_type", "mpegts"])
        .args(["-hls_segment_filename", "trozo_%05d.ts", super::ver::LISTA]);
}

impl Videos {
    /// Se pone a oír una emisora o un episodio ya abiertos y vuelve cuando hay algo que oír.
    ///
    /// # Errors
    /// Con un texto para la persona.
    pub async fn oir(&self, emisora: Emisora) -> Result<EnLinea> {
        let herramientas = self.preparar().await.map_err(|f| f.texto)?;
        let carpeta = Borrar::nueva(&self.interior.datos)?;
        let mut trocear = self.ffmpeg_en(&herramientas, &carpeta, None)?;
        trocear.args(["-protocol_whitelist", "pipe"]);
        // Con un segundo y poco basta para saber qué es: si no, tardaría en arrancar.
        trocear.args(["-probesize", "65536", "-analyzeduration", "1500000"]);
        if let Some(formato) = emisora.de.formato {
            trocear.args(["-f", formato]);
        }
        trocear.args(["-i", "pipe:0", "-map", "0:a:0", "-vn"]);
        match emisora.de.formato {
            Some("mp3" | "aac") => trocear.args(["-c:a", "copy"]),
            _ => trocear.args(["-c:a", "aac", "-b:a", "192k"]),
        };
        en_trozos(&mut trocear);
        let mut ffmpeg = Proceso::lanzar_con(&mut trocear, Stdio::piped())?;
        let entrada = ffmpeg
            .hijo
            .stdin
            .take()
            .ok_or("ffmpeg no deja escribirle")?;
        let suena = Suena::default();
        let vuelca = tokio::spawn(emisora.volcar(entrada, suena.clone()));
        let llega = Llega::Emisora(Mientras(vuelca), suena);
        esperar(ffmpeg, llega, carpeta, "No ha empezado a sonar").await
    }

    /// Ve una emisión: la lista `.m3u8` que carga el reproductor de una web, o una cámara `rtsp`.
    ///
    /// # Errors
    /// Con un texto para la persona: la dirección no se admite, hay una VPN elegida o no contesta.
    pub(super) async fn ver_suelta(&self, url: &str) -> Result<EnLinea> {
        let herramientas = self.preparar().await.map_err(|f| f.texto)?;
        let carpeta = Borrar::nueva(&self.interior.datos)?;
        // De qué entrada sale el sonido.
        let mut suena = "0:a:0?";
        let (mut trocear, paso) = if es_emision_suelta(url) {
            let (direccion, paso) = self.hasta_la_camara(url).await?;
            let mut t = self.ffmpeg_en(&herramientas, &carpeta, Some(paso.0))?;
            t.args(["-protocol_whitelist", "rtsp,rtp,tcp"])
                .args(["-rtsp_transport", "tcp", "-timeout", "20000000"])
                .args(["-i", &direccion]);
            (t, Some(paso.1))
        } else {
            self.interior.sitios.calma(url).await?;
            let tunel = self.tunel().await?;
            let mut t = self.ffmpeg_en(&herramientas, &carpeta, Some(tunel.puerto()))?;
            // En su entorno y no en sus argumentos: lleva la clave del túnel.
            t.env("http_proxy", tunel.direccion());
            // `-ca_file` solo vale para la lista: los trozos los pide aparte, y sin esto no se fiaba de ningún servidor.
            t.env("SSL_CERT_FILE", CERTIFICADOS);
            let suelto = Manifiesto::leer(url).ok_or(NO_SE_VE)?;
            let resuelta = self.por_abrir(&suelto).await.map_err(|f| f.texto)?;
            let (imagen, sonido) = match resuelta {
                Some(r) => (r.imagen, r.sonido),
                None => (suelto.url, None),
            };
            if sonido.is_some() {
                suena = "1:a:0?";
            }
            for entrada in std::iter::once(imagen).chain(sonido) {
                let (entrada, cifrada) = para_ffmpeg(entrada);
                t.args([
                    "-protocol_whitelist",
                    "http,https,tls,tcp,httpproxy,crypto,data",
                ])
                .args(["-user_agent", &undaload_sources::agente()])
                .args(["-rw_timeout", "20000000"])
                // No todas llaman a sus trozos como espera, y desde la caja no hay otra cosa que abrir.
                .args(["-allowed_extensions", "ALL", "-extension_picky", "0"]);
                // Sin cifrar, ffmpeg da por malo lo que no usa y no abre nada.
                if cifrada {
                    t.args(["-tls_verify", "1", "-ca_file", CERTIFICADOS]);
                }
                if let Some(pagina) = &suelto.pagina {
                    t.args(["-referer", pagina]);
                }
                if PorAbrir::hay_que_decirlo(&entrada) {
                    t.args(["-f", "hls"]);
                }
                t.args(["-i", &entrada]);
            }
            (t, None)
        };
        trocear.args(["-map", "0:v:0?", "-map", suena, "-c", "copy"]);
        en_trozos(&mut trocear);
        let ffmpeg = Proceso::lanzar(&mut trocear)?;
        esperar(ffmpeg, Llega::Suelta(paso), carpeta, NO_SE_VE).await
    }

    /// Un paso hasta la cámara, ya comprobada, y la dirección con la que ffmpeg la ve en este Mac.
    async fn hasta_la_camara(&self, url: &str) -> Result<(String, (u16, Mientras))> {
        self.comprobar_vpn().map_err(|f| f.texto)?;
        // Una cámara no cifra lo que manda.
        if self.por_tor {
            return Err(crate::por_tor::NO_CIFRA.into());
        }
        if crate::credenciales::lleva(url) {
            return Err("Esa dirección lleva una contraseña, y aquí se vería al pedirla".into());
        }
        let mut suya =
            reqwest::Url::parse(url.trim()).map_err(|_| "Esa dirección está mal escrita")?;
        let servidor = suya
            .host_str()
            .ok_or("Esa dirección está mal escrita")?
            .to_owned();
        let puerto = suya.port().unwrap_or(554);
        let (local, tarea) = crate::tunel::hasta(
            &servidor,
            puerto,
            self.interior.resolutor.clone(),
            self.interior.politica,
            self.interior.paso.clone(),
        )
        .await?;
        let puesta = suya.set_host(Some("127.0.0.1")).is_ok() && suya.set_port(Some(local)).is_ok();
        if !puesta {
            return Err("Esa dirección está mal escrita".into());
        }
        Ok((suya.into(), (local, Mientras(tarea))))
    }

    /// ffmpeg encerrado en `carpeta`, sin más red que ese puerto de este Mac.
    fn ffmpeg_en(
        &self,
        herramientas: &HerramientasVideo,
        carpeta: &Borrar,
        puerto: Option<u16>,
    ) -> Result<Command> {
        let mut comando = Command::from(
            Caja {
                programa: &herramientas.ffmpeg,
                lee: None,
                escribe: Some(&carpeta.0),
                puerto,
            }
            .orden_con(&Permisos::default())?,
        );
        comando
            .current_dir(&carpeta.0)
            .args(["-hide_banner", "-loglevel", "error"]);
        Ok(comando)
    }
}

/// La dirección como la quiere ffmpeg, y si va cifrada. Él solo conoce los nombres en minúsculas: con «HTTPS://» no abre.
/// La lista que ya va escrita entera se le da tal cual.
fn para_ffmpeg(entrada: String) -> (String, bool) {
    match reqwest::Url::parse(&entrada) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => {
            let cifrada = url.scheme() == "https";
            (url.into(), cifrada)
        }
        _ => (entrada, false),
    }
}

/// Espera a que haya con qué empezar. Si no llega, dice por qué.
async fn esperar(
    mut ffmpeg: Proceso,
    llega: Llega,
    carpeta: Borrar,
    no: &'static str,
) -> Result<EnLinea> {
    let quejas = ffmpeg.hijo.stderr.take();
    let quejas = quejas.map(|q| tokio::spawn(ultimas_lineas(q)));
    let lista = carpeta.0.join(super::ver::LISTA);
    match empieza(&mut ffmpeg, &lista).await {
        Ok(true) => Ok(EnLinea::nueva(Cuenta::de(lista), llega, ffmpeg, carpeta)),
        Ok(false) => {
            let queja = match quejas {
                Some(q) => q.await.unwrap_or_default(),
                None => String::new(),
            };
            Err(crate::fallos::ajeno(no, &queja))
        }
        Err(e) => {
            undaload_sistema::diario::anotar("emisión", e);
            Err("Tarda demasiado en contestar; prueba más tarde".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_video_suelto_no_es_una_pagina() {
        for si in [
            "https://archive.org/download/a/B%20c.mp4",
            "https://v.example/a.WebM?x=1",
        ] {
            assert!(es_un_archivo(si), "{si}");
        }
        for no in [
            "https://commons.wikimedia.org/wiki/File:Barco.webm",
            "https://www.youtube.com/watch?v=a.mp4",
            "https://v.example/a.m3u8",
            "https://v.example/mp4",
            "no es nada.mp4",
        ] {
            assert!(!es_un_archivo(no), "{no}");
        }
    }

    /// Se decidía por el texto: con «HTTPS://» no se le decía con qué certificados comprobar.
    #[test]
    fn lo_cifrado_se_sabe_por_su_esquema() {
        for (escrita, dada, cifrada) in [
            (
                "HTTPS://V.Example/A.m3u8?t=%2Fb%3D",
                "https://v.example/A.m3u8?t=%2Fb%3D",
                true,
            ),
            ("https://v.example/a.m3u8", "https://v.example/a.m3u8", true),
            ("Http://v.example/a.m3u8", "http://v.example/a.m3u8", false),
            (
                "data:application/vnd.apple.mpegurl;base64,I0VY",
                "data:application/vnd.apple.mpegurl;base64,I0VY",
                false,
            ),
        ] {
            let dicho = para_ffmpeg(escrita.to_owned());
            assert_eq!(dicho, (dada.to_owned(), cifrada));
        }
    }

    #[test]
    fn una_camara_se_conoce_por_como_empieza() {
        assert!(es_emision_suelta(" RTSP://camara.example/directo "));
        assert!(!es_emision_suelta("https://a.example/?u=rtsp://b"));
        assert!(!es_emision_suelta("rtsp"));
    }
}
