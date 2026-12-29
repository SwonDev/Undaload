//! Galerías de imágenes, con gallery-dl. Él solo lee la página y dice qué imágenes hay y dónde; bajarlas es cosa
//! de [`crate::directa`], con las mismas comprobaciones que cualquier otro archivo.
//!
//! Solo las webs de esta tabla: las que dejan ver sus imágenes a cualquiera y contestan a los programas. No están
//! las que piden cuenta, las que bloquean, las de adultos ni las que reparten obras de otros.

use super::*;
use crate::componentes::HerramientasGalerias;

/// Una web de imágenes: sus dominios y qué parte de gallery-dl la lee.
const WEBS: [(&[&str], &str); 8] = [
    (&["commons.wikimedia.org", "wikipedia.org"], "wikimedia"),
    (&["flickr.com", "flic.kr"], "flickr"),
    (&["artstation.com"], "artstation"),
    (&["imgur.com"], "imgur"),
    (&["pinterest.com", "pinterest.es", "pin.it"], "pinterest"),
    (&["bsky.app"], "bluesky"),
    (&["mastodon.social"], "mastodon"),
    (&["wikiart.org"], "wikiart"),
];

/// Lo que puede tardar en decir algo: entre petición y petición se respeta el ritmo que pide cada web.
const ESPERA_IMAGEN: Duration = Duration::from_secs(90);
/// Una línea lleva todo lo que la web cuenta de una imagen.
const MAX_LINEA: u64 = 4 * 1024 * 1024;

/// Qué parte de gallery-dl lee esa dirección, si alguna.
fn modulo(url: &str) -> Option<&'static str> {
    let direccion = reqwest::Url::parse(url.trim()).ok()?;
    let ruta = direccion.path().to_ascii_lowercase();
    // Una imagen suelta se baja tal cual. En una wiki, lo que acaba así es la página que habla de ella.
    let suelta = [".jpg", ".jpeg", ".png", ".gif", ".webp", ".mp4"]
        .iter()
        .any(|e| ruta.ends_with(e));
    if suelta && !ruta.starts_with("/wiki/") {
        return None;
    }
    let servidor = direccion.host_str()?.trim_end_matches('.');
    WEBS.iter()
        .find(|(dominios, _)| {
            dominios.iter().any(|d| {
                servidor
                    .strip_suffix(d)
                    .is_some_and(|antes| antes.is_empty() || antes.ends_with('.'))
            })
        })
        .map(|(_, modulo)| *modulo)
}

/// ¿Puede haber ahí una galería de imágenes?
#[must_use]
pub fn es_galeria(url: &str) -> bool {
    modulo(url).is_some()
}

/// Cómo se llama la galería, con lo que cada web dice de ella.
fn titulo_de(datos: &Value, url: &str) -> String {
    let suyo = [
        "/album/title",
        "/album/name",
        "/board/name",
        "/artist/artistName",
        "/page",
        "/author/displayName",
        "/author/handle",
        "/account/display_name",
        "/account/acct",
        "/user/full_name",
        "/user/realname",
        "/user/username",
        "/title",
    ]
    .iter()
    .find_map(|camino| texto(datos.pointer(camino)?));
    let suyo = suyo.or_else(|| {
        let final_de_la_ruta = url.split(['?', '#']).next()?.trim_end_matches('/');
        texto(&json!(final_de_la_ruta.rsplit('/').next()?))
    });
    let suyo = suyo.unwrap_or_else(|| "Galería".to_owned());
    sin_apartado(&suyo).replace('_', " ")
}

/// «Category:Lighthouses» se llama «Lighthouses».
fn sin_apartado(titulo: &str) -> &str {
    ["Category:", "File:", "Categoría:", "Archivo:"]
        .iter()
        .find_map(|p| titulo.strip_prefix(p))
        .unwrap_or(titulo)
}

/// La versión pequeña de una imagen, para elegirla sin traerla entera: cada web tiene la suya, y muchas veces el
/// nombre es un código que no dice nada.
fn miniatura_de(modulo: &str, url: &str, datos: &Value) -> Option<String> {
    let limpia = url.split(['?', '#']).next()?;
    let (carpeta, archivo) = limpia.rsplit_once('/')?;
    let (nombre, extension) = archivo.rsplit_once('.').unwrap_or((archivo, ""));
    match modulo {
        "wikimedia" => {
            let (proyecto, ruta) = carpeta
                .strip_prefix("https://upload.wikimedia.org/wikipedia/")?
                .split_once('/')?;
            ["jpg", "jpeg", "png", "gif", "webp"]
                .contains(&extension.to_ascii_lowercase().as_str())
                .then(|| {
                    format!(
                        "https://upload.wikimedia.org/wikipedia/{proyecto}/thumb/{ruta}/{archivo}/250px-{archivo}"
                    )
                })
        }
        "flickr" => {
            // Las muy grandes llevan otra contraseña en el nombre.
            let base = ["_b", "_c", "_z"]
                .iter()
                .find_map(|t| nombre.strip_suffix(t))?;
            Some(format!("{carpeta}/{base}_m.{extension}"))
        }
        "artstation" => {
            let (antes, _tamano) = carpeta.rsplit_once('/')?;
            Some(format!("{antes}/smaller_square/{archivo}"))
        }
        "imgur" => Some(format!("{carpeta}/{nombre}m.jpg")),
        "pinterest" => direccion_web(datos.pointer("/images/236x/url")?),
        "bluesky" => {
            let consulta = url.split_once('?')?.1;
            let valor = |clave: &str| {
                consulta.split('&').find_map(|par| {
                    par.strip_prefix(clave)?.strip_prefix('=').filter(|v| {
                        v.chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == ':' || c == '.')
                    })
                })
            };
            Some(format!(
                "https://cdn.bsky.app/img/feed_thumbnail/plain/{}/{}",
                valor("did")?,
                valor("cid")?
            ))
        }
        "mastodon" => direccion_web(datos.pointer("/media/preview_url")?),
        "wikiart" => Some(format!("{limpia}!PinterestSmall.jpg")),
        _ => None,
    }
}

/// Lo que cabe en el nombre de un archivo sin partir una palabra.
fn en_corto(nombre: &str) -> String {
    let Some((corte, _)) = nombre.char_indices().nth(100) else {
        return nombre.trim().to_owned();
    };
    let cabe = &nombre[..corte];
    cabe.rfind(' ')
        .map_or(cabe, |i| &cabe[..i])
        .trim()
        .to_owned()
}

fn leer_imagen(modulo: &str, url: &str, datos: &Value) -> Option<ElementoLista> {
    // Lo que no es una dirección de verdad («ytdl:…») es un vídeo de otra web.
    let url = direccion_web(&json!(url))?;
    let archivo = texto(&datos["filename"]);
    let nombre = texto(&datos["title"])
        .map(|t| sin_apartado(&t).to_owned())
        // Lo que su autor ha escrito para quien no la ve.
        .or_else(|| texto(datos.pointer("/media/description")?))
        .or(archivo)
        .unwrap_or_else(|| "Imagen".to_owned());
    let extension = texto(&datos["extension"])
        .filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .filter(|e| !hace_otra_cosa(e))
        .unwrap_or_else(|| "jpg".to_owned())
        .to_ascii_lowercase();
    let corto = nombre
        .to_ascii_lowercase()
        .strip_suffix(&format!(".{extension}"))
        .map(str::len);
    Some(ElementoLista {
        titulo: en_corto(&nombre[..corto.unwrap_or(nombre.len())]),
        miniatura: miniatura_de(modulo, &url, datos),
        extension: Some(extension),
        url,
        ..ElementoLista::default()
    })
}

/// Traduce lo que dice gallery-dl cuando no puede.
fn explicar_galeria(que: &str, dicho: &str) -> Fallo {
    let minusculas = format!("{que} {dicho}").to_lowercase();
    let dice = |frases: &[&str]| frases.iter().any(|f| minusculas.contains(f));
    Fallo::definitivo(
        if dice(&["authentication", "authorization", "login", "401"]) {
            "Esa galería pide entrar con una cuenta, y con las de imágenes no se puede"
        } else if dice(&["notfound", "not found", "404", "410"]) {
            "Esa galería ya no existe, o es privada"
        } else if dice(&["429", "rate limit", "too many"]) {
            "La página ha puesto un límite por ahora; prueba más tarde"
        } else if dice(&["403", "challenge", "captcha", "cloudflare"]) {
            "La página no deja que la lean los programas"
        } else if dice(&["connection", "timed out", "resolve"]) {
            "No se pudo conectar con esa página"
        } else {
            "No se pudo leer la galería: puede que la página haya cambiado"
        },
    )
}

impl Videos {
    /// ¿Está instalado lo que lee galerías?
    #[must_use]
    pub fn lee_galerias(&self) -> bool {
        self.interior
            .componentes
            .detectar(Componente::Galerias)
            .is_some()
    }

    /// Con una VPN elegida no: gallery-dl sale por el mismo sitio que yt-dlp, que entonces se cierra.
    ///
    /// # Errors
    /// Con lo que hay que decirle a la persona.
    pub fn puede_leer_galerias(&self) -> std::result::Result<(), &'static str> {
        self.comprobar_vpn().map_err(|_| AVISO_VPN_GALERIAS)
    }

    /// Lee las imágenes de una galería, entregándolas según se saben, como [`Self::mirar_seguido`]. Instala lo que
    /// falte. Nada si en esa página no hay imágenes: puede ser un vídeo.
    ///
    /// # Errors
    /// Con un texto para la persona si no se puede leer.
    pub async fn mirar_galeria(
        &self,
        url: &str,
        mut llega: impl FnMut(Contenido) -> bool + Send,
    ) -> Result<Option<Lista>> {
        let url = url.trim();
        let hecho = async {
            let modulo = modulo(url).ok_or_else(|| Fallo::definitivo("No es una galería"))?;
            self.comprobar_direccion(url).await?;
            let componentes = self.interior.componentes.clone();
            let avisar = bloquear(&self.interior.avisar).clone();
            // Sigue aunque se deje de esperar.
            let con = tokio::spawn(async move { componentes.asegurar_galerias(&*avisar).await })
                .await
                .map_err(|e| Fallo::definitivo(crate::fallos::frase(&e)))?
                .map_err(|e| Fallo::definitivo(crate::fallos::frase(e.as_ref())))?;
            self.leer_galeria(&con, url, modulo, &mut llega).await
        };
        hecho.await.map_err(|f: Fallo| {
            // También si se ha elegido a medias: el fallo no es de la página.
            match self.puede_leer_galerias() {
                Err(no) => no.into(),
                Ok(()) => f.texto.into(),
            }
        })
    }

    pub(super) async fn leer_galeria(
        &self,
        con: &HerramientasGalerias,
        url: &str,
        modulo: &str,
        llega: &mut (impl FnMut(Contenido) -> bool + Send),
    ) -> std::result::Result<Option<Lista>, Fallo> {
        let _turno = self
            .interior
            .analisis
            .acquire()
            .await
            .map_err(|_| Fallo::definitivo("La tarea se ha interrumpido"))?;
        let interno = |e: std::io::Error| {
            Fallo::definitivo(format!(
                "No se pudo usar gallery-dl: {}",
                crate::fallos::causa(&e)
            ))
        };
        let mut comando = self
            .comando_de_galerias(con, url, modulo)
            .await
            .map_err(|e| Fallo::definitivo(crate::fallos::frase(e.as_ref())))?;
        let mut proceso = Proceso::lanzar(&mut comando).map_err(interno)?;
        let (Some(salida), Some(errores)) =
            (proceso.hijo.stdout.take(), proceso.hijo.stderr.take())
        else {
            return Err(Fallo::definitivo("gallery-dl no deja leer su salida"));
        };
        let errores = tokio::spawn(ultimas_lineas(errores));
        let mut salida = BufReader::new(salida);
        let mut recogida = Recogida::nueva(url, llega);
        let mut problema = None;
        let mut entera = true;
        let mut linea = Vec::new();
        loop {
            linea.clear();
            let mut tramo = (&mut salida).take(MAX_LINEA);
            let leido =
                tokio::time::timeout(ESPERA_IMAGEN, tramo.read_until(b'\n', &mut linea)).await;
            let Ok(leido) = leido else {
                proceso.parar().await;
                entera = false;
                break;
            };
            if leido.map_err(interno)? == 0 {
                break;
            }
            let Ok(dicho) = serde_json::from_slice::<Value>(&linea) else {
                continue;
            };
            match dicho[0].as_i64() {
                Some(2) => {
                    recogida.empezar(|| Lista {
                        url: url.to_owned(),
                        titulo: titulo_de(&dicho[1], url),
                        imagenes: true,
                        ..Lista::default()
                    });
                }
                Some(3) => {
                    let imagen =
                        leer_imagen(modulo, dicho[1].as_str().unwrap_or_default(), &dicho[2]);
                    if let Some(imagen) = imagen
                        && !recogida.sumar(imagen)
                    {
                        proceso.parar().await;
                        return Err(Fallo::definitivo("Se ha dejado de mirar"));
                    }
                }
                Some(-1) => {
                    problema = Some(format!("{} {}", dicho[1]["error"], dicho[1]["message"]));
                }
                _ => {}
            }
        }
        recogida.entregar();
        if entera {
            entera = proceso.esperar().await.map_err(interno)?.success();
        }
        let errores = errores.await.unwrap_or_default();
        match recogida.lista.filter(|l| !l.elementos.is_empty()) {
            Some(mut lista) => {
                lista.completa = entera && problema.is_none();
                Ok(Some(lista))
            }
            None if entera && problema.is_none() => Ok(None),
            None => Err(explicar_galeria(&problema.unwrap_or_default(), &errores)),
        }
    }

    /// gallery-dl encerrado como `yt-dlp`: solo ve lo suyo, no lanza nada y sale por el túnel.
    async fn comando_de_galerias(
        &self,
        con: &HerramientasGalerias,
        url: &str,
        modulo: &str,
    ) -> Result<Command> {
        let tunel = self.tunel().await?;
        // Aparte de lo de vídeo: ahí no tiene nada que hacer.
        let suya = self.interior.datos.join("galerias");
        std::fs::create_dir_all(&suya)?;
        // En un archivo y no en sus argumentos: lleva la clave del túnel.
        let paso = suya.join(if self.por_tor {
            "paso-de-tor.json"
        } else {
            "paso.json"
        });
        tunel.apuntar(&paso, |por| {
            serde_json::json!({"extractor": {"proxy": por}}).to_string()
        })?;
        let lanza: Vec<&Path> = Vec::new();
        #[cfg(test)]
        let lanza = super::pruebas::con_interpretes(&lanza, self.interior.politica);
        let mut comando = Command::from(
            Caja {
                programa: &con.python,
                lee: Some(&con.carpeta),
                escribe: Some(&suya),
                puerto: Some(tunel.puerto()),
            }
            .orden_con(&Permisos {
                lanza: &lanza,
                ..Permisos::default()
            })?,
        );
        comando
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &suya)
            .env("TMPDIR", &suya)
            .current_dir(&suya)
            .args(con.arranque())
            .args(["--config-ignore", "--no-input", "--no-postprocessors"])
            .args(["-o", "output.jsonl=true"])
            .args(["-o", &format!("extractor.modules=[\"{modulo}\"]")])
            .arg("--config")
            .arg(&paso)
            .args([
                "--retries",
                "2",
                "--http-timeout",
                "20",
                "--sleep-429",
                "10",
            ])
            .args(["--range", &format!("1-{MAX_LISTA}")])
            .args(["-J", "--", url]);
        Ok(comando)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_las_webs_de_la_tabla() {
        for (url, si) in [
            ("https://commons.wikimedia.org/wiki/Category:Faros", true),
            ("https://es.wikipedia.org/wiki/Faro", true),
            ("https://www.flickr.com/photos/nasa/", true),
            ("https://notflickr.com/photos/nasa/", false),
            ("https://i.imgur.com/693j2Kr.jpg", false),
            ("https://commons.wikimedia.org/wiki/File:Faro.jpg", true),
            ("https://flickr.com.example/", false),
            ("https://www.instagram.com/nasa/", false),
            ("no es una dirección", false),
        ] {
            assert_eq!(es_galeria(url), si, "{url}");
        }
    }

    #[test]
    fn cada_imagen_queda_con_su_nombre_y_la_galeria_con_el_suyo() {
        let imagen = leer_imagen(
            "wikimedia",
            "https://upload.wikimedia.org/a/Faro_1.JPG",
            &json!({"title": "File:Faro 1.JPG", "filename": "Faro 1", "extension": "JPG"}),
        )
        .expect("imagen");
        assert_eq!(imagen.titulo, "Faro 1");
        assert_eq!(imagen.extension.as_deref(), Some("jpg"));
        assert!(leer_imagen("imgur", "ytdl:https://player.vimeo.com/1", &json!({})).is_none());
        let rara = json!({"title": "", "filename": "a", "extension": "../x"});
        let imagen = leer_imagen("otra", "https://i.example/a", &rara).expect("imagen");
        assert_eq!(
            (imagen.titulo.as_str(), imagen.extension.as_deref()),
            ("a", Some("jpg"))
        );
        for (dice, queda) in [("url", "jpg"), ("pkg", "jpg"), ("svg", "svg")] {
            let suya = json!({"title": "a", "extension": dice});
            let imagen = leer_imagen("otra", "https://i.example/a", &suya).expect("imagen");
            assert_eq!(imagen.extension.as_deref(), Some(queda), "{dice}");
        }

        assert_eq!(en_corto(&"gato ".repeat(30)).len(), 99);
        assert_eq!(en_corto(&"ñ".repeat(120)), "ñ".repeat(100));

        for (datos, titulo) in [
            (
                json!({"page": "Category:Featured_pictures"}),
                "Featured pictures",
            ),
            (
                json!({"album": {"title": "Vacaciones"}, "title": "Foto"}),
                "Vacaciones",
            ),
            (json!({"user": {"username": "nasa"}}), "nasa"),
            (json!({}), "claude-monet"),
        ] {
            let url = "https://www.wikiart.org/en/claude-monet/";
            assert_eq!(titulo_de(&datos, url), titulo);
        }
    }

    #[test]
    fn de_cada_web_se_sabe_la_version_pequena() {
        let nada = json!({});
        for (modulo, url, datos, pequena) in [
            (
                "wikimedia",
                "https://upload.wikimedia.org/wikipedia/commons/9/92/Faro%2C_1.jpg?utm=1",
                &nada,
                Some(
                    "https://upload.wikimedia.org/wikipedia/commons/thumb/9/92/Faro%2C_1.jpg/250px-Faro%2C_1.jpg",
                ),
            ),
            (
                "flickr",
                "https://live.staticflickr.com/65/557_d98_b.jpg",
                &nada,
                Some("https://live.staticflickr.com/65/557_d98_m.jpg"),
            ),
            (
                "flickr",
                "https://live.staticflickr.com/65/557_d98_o.jpg",
                &nada,
                None,
            ),
            (
                "artstation",
                "https://cdnb.artstation.com/p/471/8k/a.jpg?1",
                &nada,
                Some("https://cdnb.artstation.com/p/471/smaller_square/a.jpg"),
            ),
            (
                "imgur",
                "https://i.imgur.com/693j2Kr.png",
                &nada,
                Some("https://i.imgur.com/693j2Krm.jpg"),
            ),
            (
                "bluesky",
                "https://a.host.bsky.network/xrpc/com.atproto.sync.getBlob?did=did:plc:z7&cid=bafk",
                &nada,
                Some("https://cdn.bsky.app/img/feed_thumbnail/plain/did:plc:z7/bafk"),
            ),
            (
                "bluesky",
                "https://a.host.bsky.network/x?did=../../otra&cid=bafk",
                &nada,
                None,
            ),
            (
                "mastodon",
                "https://files.mastodon.social/original/4b.jpeg",
                &json!({"media": {"preview_url": "https://files.mastodon.social/small/4b.jpeg"}}),
                Some("https://files.mastodon.social/small/4b.jpeg"),
            ),
        ] {
            assert_eq!(
                miniatura_de(modulo, url, datos).as_deref(),
                pequena,
                "{url}"
            );
        }
    }

    #[test]
    fn se_dice_por_que_no_se_puede() {
        for (que, dicho) in [
            (
                "\"NotFoundError\" \"Requested user could not be found\"",
                "ya no existe",
            ),
            (
                "\"HttpError\" \"'403 Forbidden' for 'https://x'\"",
                "no deja que la lean",
            ),
            (
                "\"AbortExtraction\" \"Rate limit will reset\"",
                "límite por ahora",
            ),
            ("\"TypeError\" \"'NoneType'\"", "haya cambiado"),
        ] {
            let fallo = explicar_galeria(que, "");
            assert!(fallo.texto.contains(dicho), "{que}: {}", fallo.texto);
        }
    }
}
