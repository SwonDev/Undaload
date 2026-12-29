//! La conversación con un Jellyfin o un Emby.
//!
//! Va a la red de casa y a ningún otro sitio: el nombre se resuelve una vez, tiene que dar una dirección de casa, y
//! se queda fijada. Con una VPN o un proxy elegidos no se pregunta por fuera de ellos ([`preguntar`]). No sigue saltos, que llevarían el testigo a otro servidor, ni pasa por ningún intermediario.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use reqwest::header::{ACCEPT_ENCODING, AUTHORIZATION, CONTENT_RANGE, HeaderValue, RANGE};
use reqwest::{Method, RequestBuilder, Response, StatusCode, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use undaload_sources::net::ip_es_local;

use super::certificado::{NoVale, Visto, cifrado};
use super::rutas::{self, Senas};
use super::{
    Aviso, Fallo, Hallado, Marca, Pendiente, Pieza, Servidor, Subtitulo, Tipo, vale_de_id,
};
use crate::biblioteca::nfo::{De, Nfo};
use crate::claves::Clave;
use crate::compartir::codificar_url;

const CONECTAR: Duration = Duration::from_secs(5);
const PLAZO: Duration = Duration::from_secs(20);
/// Un servidor pequeño tarda en juntar quinientas fichas con todo lo suyo.
const PLAZO_LISTA: Duration = Duration::from_secs(90);
/// El que ponen los dos si no se cambia.
const PUERTO: u16 = 8096;
const DE_UNA_VEZ: usize = 500;
/// Más de lo que hay en ninguna casa.
const MAX_PIEZAS: usize = 200_000;
const MAX_RESPUESTA: usize = 64 * 1024 * 1024;
const MAX_CORTA: usize = 1024 * 1024;
const MAX_IMAGEN: usize = 8 * 1024 * 1024;
/// Partes de un segundo en las que cuentan los dos: cien nanosegundos.
const POR_SEGUNDO: f64 = 10_000_000.0;

const POR_SU_NUMERO: &str = "Con una VPN o un proxy elegidos no se pregunta en tu casa por ese nombre. Escribe su \
     dirección en números, como 192.168.1.20, o la que acaba en «.local»";

/// Lee lo que ha escrito la persona: «192.168.1.20», «nas.local:8096», «https://nas/jellyfin».
///
/// # Errors
/// Si no es una dirección.
pub(super) fn direccion(escrita: &str) -> Result<Url, Fallo> {
    let mala = || Fallo::Otro("Eso no es la dirección de un servidor".to_owned());
    let escrita = escrita.trim();
    let sin_esquema = !escrita.contains("://");
    let entera = if sin_esquema {
        format!("http://{escrita}")
    } else {
        escrita.to_owned()
    };
    let mut url = Url::parse(&entera).map_err(|_| mala())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
        return Err(mala());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Fallo::Otro(
            "Escribe la dirección sin el usuario ni la contraseña: van en su sitio".to_owned(),
        ));
    }
    if sin_esquema && url.port().is_none() {
        url.set_port(Some(PUERTO)).map_err(|()| mala())?;
    }
    url.set_query(None);
    url.set_fragment(None);
    // La que se copia del navegador lleva detrás la página.
    let camino = url.path().split("/web").next().unwrap_or_default();
    let camino = format!("{}/", camino.trim_end_matches('/'));
    url.set_path(&camino);
    Ok(url)
}

/// Las direcciones de un nombre. Con una VPN o un proxy al sistema solo se le pregunta lo que acaba en `.local`, que
/// contestan los aparatos de casa: lo demás se lo diría a alguien de fuera, y va por donde salga la app.
async fn preguntar(nombre: &str, por: Option<&str>) -> Result<Vec<IpAddr>, Fallo> {
    let suyo = nombre.trim_end_matches('.').to_ascii_lowercase();
    let en_casa = suyo == "localhost" || suyo.ends_with(".local");
    if let Some(por) = por.filter(|_| !en_casa) {
        let ips = undaload_sources::net::resolver_ips_por_doh_en_interfaz(nombre, por, CONECTAR)
            .await
            .map_err(|_| Fallo::NoContesta)?;
        return if ips.iter().any(|ip| es_de_casa(*ip)) {
            Ok(ips)
        } else {
            Err(Fallo::Otro(POR_SU_NUMERO.to_owned()))
        };
    }
    let ips = tokio::time::timeout(CONECTAR, tokio::net::lookup_host((nombre, 0)))
        .await
        .ok()
        .and_then(std::io::Result::ok)
        .ok_or(Fallo::NoContesta)?;
    Ok(ips.map(|a| a.ip()).collect())
}

/// ¿Es de un aparato de casa? Una dirección de grupo es local, pero no es de nadie.
fn es_de_casa(ip: IpAddr) -> bool {
    let de_nadie = match ip {
        IpAddr::V4(v4) => v4.is_multicast() || v4.is_unspecified() || v4.is_broadcast(),
        IpAddr::V6(v6) => v6.is_multicast() || v6.is_unspecified(),
    };
    ip_es_local(ip) && !de_nadie
}

/// Con quién se habla.
#[derive(Clone)]
pub(crate) struct Cliente {
    http: reqwest::Client,
    base: Url,
    tipo: Tipo,
    usuario: String,
    dispositivo: String,
    testigo: Option<Clave>,
    visto: Visto,
}

impl std::fmt::Debug for Cliente {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cliente").finish_non_exhaustive()
    }
}

/// Lo que dice de sí mismo a cualquiera.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", default)]
#[derive(Default)]
struct Publica {
    server_name: Option<String>,
    product_name: Option<String>,
    id: Option<String>,
    startup_wizard_completed: Option<bool>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Entrada {
    access_token: Option<String>,
    server_id: Option<String>,
    user: Quien,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Quien {
    id: Option<String>,
    name: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Pagina {
    items: Vec<Value>,
    total_record_count: usize,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Item {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "Type")]
    clase: Option<String>,
    production_year: Option<i64>,
    index_number: Option<i64>,
    index_number_end: Option<i64>,
    parent_index_number: Option<i64>,
    series_name: Option<String>,
    series_id: Option<String>,
    date_created: Option<String>,
    overview: Option<String>,
    original_title: Option<String>,
    genres: Option<Vec<String>>,
    official_rating: Option<String>,
    community_rating: Option<f32>,
    run_time_ticks: Option<f64>,
    location_type: Option<String>,
    media_sources: Option<Vec<Fuente>>,
    user_data: Option<Usuario>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Fuente {
    id: Option<String>,
    name: Option<String>,
    path: Option<String>,
    protocol: Option<String>,
    container: Option<String>,
    size: Option<i64>,
    is_remote: Option<bool>,
    video_type: Option<String>,
    media_streams: Option<Vec<Pista>>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Pista {
    #[serde(rename = "Type")]
    clase: Option<String>,
    codec: Option<String>,
    language: Option<String>,
    title: Option<String>,
    index: Option<i64>,
    is_external: Option<bool>,
    is_forced: Option<bool>,
    is_text_subtitle_stream: Option<bool>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Usuario {
    played: Option<bool>,
    playback_position_ticks: Option<f64>,
    last_played_date: Option<String>,
}

/// Todo lo que tiene el servidor.
#[derive(Debug, Default)]
pub(crate) struct Catalogo {
    pub piezas: Vec<Pieza>,
    /// Se ha leído todo: lo que falte es que ya no está.
    pub entero: bool,
}

impl Cliente {
    /// Se prepara para hablar con el de esa dirección. Aún no le pregunta nada. `por` es por donde sale la app, si se
    /// ha elegido; `fiado`, la huella del certificado que la persona ha dicho que es el suyo.
    async fn abrir(base: Url, por: Option<&str>, fiado: Option<&str>) -> Result<Self, Fallo> {
        let nombre = base.host_str().unwrap_or_default().to_owned();
        let suelto = nombre.trim_matches(['[', ']']).parse::<IpAddr>();
        let ips: Vec<IpAddr> = match suelto {
            Ok(ip) => vec![ip],
            Err(_) => preguntar(&nombre, por).await?,
        };
        let casa: Vec<SocketAddr> = ips
            .iter()
            .filter(|ip| es_de_casa(**ip))
            .map(|ip| SocketAddr::new(*ip, 0))
            .collect();
        if casa.is_empty() {
            return Err(Fallo::Otro(
                "Esa dirección lleva fuera de tu casa. Aquí solo entran los servidores de tu red"
                    .to_owned(),
            ));
        }
        let mut http = reqwest::Client::builder()
            .connect_timeout(CONECTAR)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(&nombre, &casa);
        // Una VPN que se queda con todo dejaría fuera a los de casa: se sale por la red en la que está.
        let de_red = |red: &crate::tele::Red| {
            casa.iter().any(|a| match a.ip() {
                IpAddr::V4(ip) => !ip.is_loopback() && red.contiene(ip),
                IpAddr::V6(_) => false,
            })
        };
        if let Some(red) = crate::tele::redes().await.iter().find(|r| de_red(r)) {
            http = http.interface(&red.interfaz);
        }
        let mut visto = Visto::default();
        if base.scheme() == "https" {
            let puerto = base.port_or_known_default().unwrap_or_default();
            let (cifrado, suyo) = cifrado(format!("{nombre}:{puerto}"), fiado).map_err(|e| {
                undaload_sistema::diario::anotar("servidores", e);
                Fallo::Otro("No se ha podido preparar el cifrado".to_owned())
            })?;
            http = http.tls_backend_preconfigured(cifrado);
            visto = suyo;
        }
        Ok(Self {
            http: http.build().map_err(|e| dicho(&e))?,
            visto,
            base,
            tipo: Tipo::default(),
            usuario: String::new(),
            dispositivo: String::new(),
            testigo: None,
        })
    }

    /// Mira quién hay en esa dirección.
    ///
    /// # Errors
    /// Si no contesta, no es de casa o no es de los que se entienden.
    pub(crate) async fn mirar(escrita: &str, por: Option<&str>) -> Result<Hallado, Fallo> {
        let base = direccion(escrita)?;
        let cliente = Self::abrir(base, por, None).await?;
        cliente.quien_es().await
    }

    async fn quien_es(&self) -> Result<Hallado, Fallo> {
        let no_es = || Fallo::Otro("Ahí no hay ningún Jellyfin ni ningún Emby".to_owned());
        let pide = self.pide(Method::GET, "System/Info/Public")?.timeout(PLAZO);
        let suya: Publica = match self.leer(pide, MAX_CORTA).await {
            Err(Fallo::Otro(_) | Fallo::SinPermiso) => return Err(no_es()),
            otra => otra?,
        };
        let id = suya.id.filter(|id| vale_de_id(id)).ok_or_else(no_es)?;
        if suya.startup_wizard_completed == Some(false) {
            return Err(Fallo::Otro(
                "Ese servidor está sin configurar. Acaba de prepararlo en su página".to_owned(),
            ));
        }
        // Solo Jellyfin dice qué es.
        let tipo = match suya.product_name {
            Some(p) if p.starts_with("Jellyfin") => Tipo::Jellyfin,
            _ => Tipo::Emby,
        };
        let nombre = crate::tele::limpio(&suya.server_name.unwrap_or_default());
        Ok(Hallado {
            nombre: if nombre.is_empty() {
                tipo.nombre().to_owned()
            } else {
                nombre
            },
            id,
            direccion: self.base.as_str().trim_end_matches('/').to_owned(),
            tipo,
        })
    }

    /// Entra con su usuario y su contraseña. Lo que devuelve es lo único que hay que guardar.
    ///
    /// # Errors
    /// Si no son los suyos o no contesta.
    pub(crate) async fn entrar(
        escrita: &str,
        usuario: &str,
        contrasena: &str,
        fiado: Option<&str>,
        por: Option<&str>,
    ) -> Result<(Servidor, Clave), Fallo> {
        let base = direccion(escrita)?;
        // Sin cifrar no hay certificado que recordar.
        let fiado = fiado.filter(|_| base.scheme() == "https");
        let mut cliente = Self::abrir(base, por, fiado).await?;
        let es = cliente.quien_es().await?;
        cliente.tipo = es.tipo;
        cliente.dispositivo = crate::emision::token_aleatorio()
            .map_err(|e| Fallo::Otro(crate::fallos::frase(e.as_ref())))?;
        let pide = cliente
            .pide(Method::POST, "Users/AuthenticateByName")?
            .timeout(PLAZO)
            .json(&json!({ "Username": usuario.trim(), "Pw": contrasena }));
        let dentro: Entrada = match cliente.leer(pide, MAX_CORTA).await {
            Err(Fallo::SinPermiso) => {
                return Err(Fallo::Otro(
                    "El usuario o la contraseña no son esos".to_owned(),
                ));
            }
            otra => otra?,
        };
        let raro =
            || Fallo::Otro("El servidor ha dejado entrar, pero no se le entiende".to_owned());
        let testigo = dentro
            .access_token
            .and_then(|t| Clave::nueva(&t).ok())
            .ok_or_else(raro)?;
        // El que contesta tiene que ser el mismo que se ha presentado.
        if dentro.server_id.is_some_and(|id| id != es.id) {
            return Err(raro());
        }
        let quien = dentro
            .user
            .id
            .filter(|id| vale_de_id(id))
            .ok_or_else(raro)?;
        Ok((
            Servidor {
                id: es.id,
                nombre: es.nombre,
                direccion: es.direccion,
                tipo: es.tipo,
                usuario: quien,
                usuario_nombre: crate::tele::limpio(&dentro.user.name.unwrap_or_default()),
                dispositivo: cliente.dispositivo,
                huella: fiado.map(str::to_owned),
            },
            testigo,
        ))
    }

    /// Habla con uno en el que ya se ha entrado. Antes de darle el testigo comprueba que es él: esa dirección puede
    /// ser ahora de otro aparato.
    ///
    /// # Errors
    /// Si no contesta o es otro.
    pub(crate) async fn conectar(
        de: &Servidor,
        testigo: Clave,
        por: Option<&str>,
    ) -> Result<Self, Fallo> {
        let mut cliente = Self::abrir(direccion(&de.direccion)?, por, de.huella.as_deref()).await?;
        match cliente.quien_es().await {
            Ok(es) if es.id == de.id => {}
            // Para la persona es lo mismo: el suyo no está.
            Ok(_) | Err(Fallo::Otro(_)) => return Err(Fallo::NoContesta),
            Err(e) => return Err(e),
        }
        cliente.tipo = de.tipo;
        cliente.usuario.clone_from(&de.usuario);
        cliente.dispositivo.clone_from(&de.dispositivo);
        cliente.testigo = Some(testigo);
        Ok(cliente)
    }

    fn url(&self, camino: &str) -> Result<Url, Fallo> {
        self.base
            .join(camino)
            .map_err(|_| Fallo::Otro("Eso no es la dirección de un servidor".to_owned()))
    }

    /// Una petición con las señas de este Mac. Los dos leen la misma cabecera, pero cada uno le da otro nombre, y
    /// Jellyfin ya no mira ninguna otra.
    fn pide(&self, metodo: Method, camino: &str) -> Result<RequestBuilder, Fallo> {
        let testigo = self.testigo.as_ref().map(Clave::en_claro);
        let mut senas = format!(
            "Client=\"Undaload\", Device=\"Mac\", DeviceId=\"{}\", Version=\"{}\"",
            self.dispositivo,
            env!("CARGO_PKG_VERSION")
        );
        let esquema = match self.tipo {
            Tipo::Jellyfin => {
                if let Some(t) = testigo {
                    senas.push_str(&format!(", Token=\"{}\"", codificar_url(t)));
                }
                "MediaBrowser"
            }
            Tipo::Emby => {
                if !self.usuario.is_empty() {
                    senas.insert_str(0, &format!("UserId=\"{}\", ", self.usuario));
                }
                "Emby"
            }
        };
        let secreta = |texto: &str| {
            let mut valor = HeaderValue::from_str(texto)
                .map_err(|_| Fallo::Otro("Hay que volver a entrar en ese servidor".to_owned()))?;
            valor.set_sensitive(true);
            Ok::<_, Fallo>(valor)
        };
        let mut pide = self
            .http
            .request(metodo, self.url(camino)?)
            .header(AUTHORIZATION, secreta(&format!("{esquema} {senas}"))?);
        if self.tipo == Tipo::Emby
            && let Some(t) = testigo
        {
            pide = pide.header("X-Emby-Token", secreta(t)?);
        }
        Ok(pide)
    }

    async fn enviar(&self, pide: RequestBuilder) -> Result<Response, Fallo> {
        let sale = pide.send().await.map_err(|e| {
            match self.visto.el_que_no_vale().filter(|_| e.is_connect()) {
                Some(NoVale::Preguntar(c)) => Fallo::Certificado(Box::new(c)),
                Some(NoVale::Anulado) => Fallo::Anulado,
                None => dicho(&e),
            }
        })?;
        match sale.status() {
            s if s.is_success() => Ok(sale),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Fallo::SinPermiso),
            StatusCode::BAD_GATEWAY
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::GATEWAY_TIMEOUT => Err(Fallo::NoContesta),
            s if s.is_redirection() => Err(Fallo::Otro(
                "El servidor manda a otra dirección. Escribe esa, con su «https://» si lo lleva"
                    .to_owned(),
            )),
            s => Err(Fallo::Otro(format!(
                "El servidor ha contestado con el error {}",
                s.as_u16()
            ))),
        }
    }

    async fn leer<T: DeserializeOwned>(
        &self,
        pide: RequestBuilder,
        tope: usize,
    ) -> Result<T, Fallo> {
        let datos = con_tope(self.enviar(pide).await?, tope).await?;
        serde_json::from_slice(&datos).map_err(|e| {
            undaload_sistema::diario::anotar("servidores", e);
            Fallo::Otro("No se entiende lo que contesta el servidor".to_owned())
        })
    }

    /// Todas sus películas, episodios y vídeos.
    ///
    /// # Errors
    /// Si no contesta o el testigo ya no vale.
    pub(crate) async fn catalogo(&self, servidor: &str) -> Result<Catalogo, Fallo> {
        let base = match self.tipo {
            Tipo::Jellyfin => format!("Items?UserId={}&", self.usuario),
            Tipo::Emby => format!("Users/{}/Items?", self.usuario),
        };
        let mut todo = Catalogo::default();
        let mut vistos = std::collections::HashSet::new();
        let (mut desde, mut sin_nombre) = (0, 0);
        loop {
            let camino = format!(
                "{base}Recursive=true&IncludeItemTypes=Movie,Episode,Video,MusicVideo&ExcludeLocationTypes=Virtual\
                 &Fields=MediaSources,DateCreated&EnableUserData=true&EnableImages=false\
                 &SortBy=DateCreated&SortOrder=Ascending&CollapseBoxSetItems=false\
                 &StartIndex={desde}&Limit={DE_UNA_VEZ}"
            );
            let pide = self.pide(Method::GET, &camino)?.timeout(PLAZO_LISTA);
            let pagina: Pagina = self.leer(pide, MAX_RESPUESTA).await?;
            let llegan = pagina.items.len();
            let nuevos = pagina.items.into_iter().filter(|i| match i["Id"].as_str() {
                Some(id) => vistos.insert(id.to_owned()),
                None => {
                    sin_nombre += 1;
                    false
                }
            });
            for i in leidos(nuevos) {
                piezas_de(servidor, &i, &mut todo.piezas);
            }
            desde += llegan;
            let acaba = llegan == 0 || desde >= pagina.total_record_count;
            if acaba || desde >= MAX_PIEZAS {
                // Si algo ha cambiado de sitio entre dos páginas, alguna cosa ha podido no salir.
                todo.entero = acaba && vistos.len() + sin_nombre >= pagina.total_record_count;
                break;
            }
        }
        sin_repetir(&mut todo.piezas);
        Ok(todo)
    }

    /// Le cuenta algo de lo que se ve.
    ///
    /// # Errors
    /// Si no contesta o el testigo ya no vale.
    pub(crate) async fn contar(&self, p: &Pendiente) -> Result<(), Fallo> {
        if !vale_de_id(&p.item) || !vale_de_id(&p.fuente) {
            return Err(Fallo::Otro("Eso no es del servidor".to_owned()));
        }
        let va = |segundo: f64, pausa: bool| {
            json!({
                "ItemId": p.item,
                "MediaSourceId": p.fuente,
                "PositionTicks": ticks(segundo),
                "IsPaused": pausa,
                "CanSeek": true,
                "PlayMethod": "DirectPlay",
            })
        };
        let pide = match p.aviso {
            Aviso::Empieza(s) => self
                .pide(Method::POST, "Sessions/Playing")?
                .json(&va(s, false)),
            Aviso::Va(s, pausa) => self
                .pide(Method::POST, "Sessions/Playing/Progress")?
                .json(&va(s, pausa)),
            Aviso::Acaba(s) => self
                .pide(Method::POST, "Sessions/Playing/Stopped")?
                .json(&va(s, false)),
            Aviso::Visto(visto) => {
                let metodo = if visto { Method::POST } else { Method::DELETE };
                let camino = match self.tipo {
                    Tipo::Jellyfin => {
                        let cuando = if visto {
                            format!("&datePlayed={}", codificar_url(&iso(p.cuando)))
                        } else {
                            String::new()
                        };
                        format!("UserPlayedItems/{}?userId={}{cuando}", p.item, self.usuario)
                    }
                    Tipo::Emby => {
                        let cuando = if visto {
                            let seguida: String =
                                iso(p.cuando).chars().filter(char::is_ascii_digit).collect();
                            format!("?DatePlayed={seguida}")
                        } else {
                            String::new()
                        };
                        format!("Users/{}/PlayedItems/{}{cuando}", self.usuario, p.item)
                    }
                };
                self.pide(metodo, &camino)?
            }
        };
        self.enviar(pide.timeout(PLAZO)).await.map(drop)
    }

    /// Lo que el servidor sabe de una obra.
    ///
    /// # Errors
    /// Si no la tiene o no contesta.
    pub(crate) async fn ficha(&self, obra: &str) -> Result<Nfo, Fallo> {
        if !vale_de_id(obra) {
            return Err(Fallo::Otro("Eso no es del servidor".to_owned()));
        }
        let camino = match self.tipo {
            Tipo::Jellyfin => format!("Items?UserId={}&", self.usuario),
            Tipo::Emby => format!("Users/{}/Items?", self.usuario),
        };
        let camino =
            format!("{camino}Ids={obra}&Fields=Overview,Genres,OriginalTitle&EnableImages=false");
        let pide = self.pide(Method::GET, &camino)?.timeout(PLAZO);
        let pagina: Pagina = self.leer(pide, MAX_CORTA).await?;
        let suya = leidos(pagina.items).find(|i| i.id.as_deref() == Some(obra));
        let i = suya.ok_or_else(|| Fallo::Otro("Eso ya no está en el servidor".to_owned()))?;
        let texto = |t: Option<String>, tope: usize| -> String {
            t.unwrap_or_default().chars().take(tope).collect()
        };
        let titulo = texto(i.name, 300);
        Ok(Nfo {
            de: if i.clase.as_deref() == Some("Series") {
                De::Serie
            } else {
                De::Pelicula
            },
            original: Some(texto(i.original_title, 300)).filter(|o| !o.is_empty() && *o != titulo),
            titulo,
            año: año(i.production_year),
            sinopsis: texto(i.overview, 4_000),
            generos: i
                .genres
                .into_iter()
                .flatten()
                .take(12)
                .map(|g| texto(Some(g), 60))
                .collect(),
            nota: i.community_rating.filter(|n| (0.0..=10.0).contains(n)),
            minutos: Some(segundos(i.run_time_ticks) as u32 / 60).filter(|m| *m > 0),
            ..Nfo::default()
        })
    }

    /// La carátula de algo.
    ///
    /// # Errors
    /// Si no la tiene o no contesta.
    pub(crate) async fn imagen(&self, item: &str) -> Result<Vec<u8>, Fallo> {
        if !vale_de_id(item) {
            return Err(Fallo::Otro("Eso no es del servidor".to_owned()));
        }
        let camino = format!("Items/{item}/Images/Primary?maxWidth=600&quality=90");
        let pide = self.pide(Method::GET, &camino)?.timeout(PLAZO);
        con_tope(self.enviar(pide).await?, MAX_IMAGEN).await
    }

    /// El vídeo tal como lo tiene, desde un byte. Dice también cuánto mide entero.
    pub(crate) async fn abrir_desde(
        &self,
        camino: &str,
        desde: u64,
    ) -> Result<(Response, u64), Fallo> {
        let pide = self
            .pide(Method::GET, camino)?
            // Lo que se pide son bytes del archivo: comprimidos serían otros.
            .header(ACCEPT_ENCODING, "identity")
            .header(RANGE, format!("bytes={desde}-"));
        let sale = tokio::time::timeout(PLAZO, self.enviar(pide))
            .await
            .map_err(|_| Fallo::NoContesta)??;
        let raro = || Fallo::Otro("El servidor no deja saltar dentro de este vídeo".to_owned());
        if sale.status() == StatusCode::PARTIAL_CONTENT {
            let rango = sale.headers().get(CONTENT_RANGE);
            let rango = rango.and_then(|r| r.to_str().ok()).ok_or_else(raro)?;
            let (trozo, total) = rango
                .trim_start_matches("bytes ")
                .split_once('/')
                .ok_or_else(raro)?;
            let empieza = trozo.split('-').next().and_then(|n| n.parse::<u64>().ok());
            let total = total.parse::<u64>().map_err(|_| raro())?;
            return match empieza {
                Some(e) if e == desde => Ok((sale, total)),
                _ => Err(raro()),
            };
        }
        let total = sale.content_length().filter(|_| desde == 0);
        Ok((sale, total.ok_or_else(raro)?))
    }

    /// Unos subtítulos enteros.
    pub(crate) async fn subtitulos(&self, camino: &str) -> Result<Vec<u8>, Fallo> {
        let pide = self.pide(Method::GET, camino)?.timeout(PLAZO);
        con_tope(self.enviar(pide).await?, crate::sueltos::MAX_BYTES as usize).await
    }

    /// Le devuelve el testigo: deja de valer.
    pub(crate) async fn salir(&self) -> Result<(), Fallo> {
        let pide = self.pide(Method::POST, "Sessions/Logout")?.timeout(PLAZO);
        self.enviar(pide).await.map(drop)
    }
}

/// Dónde está el vídeo de una pieza: el original, sin convertir.
pub(crate) fn camino_del_video(p: &Pieza) -> Option<String> {
    (vale_de_id(&p.item) && vale_de_id(&p.fuente)).then(|| {
        format!(
            "Videos/{}/stream?static=true&mediaSourceId={}",
            p.item, p.fuente
        )
    })
}

/// Dónde están unos subtítulos suyos.
pub(crate) fn camino_de_subtitulos(p: &Pieza, s: &Subtitulo) -> Option<String> {
    let formato = s.ruta.extension()?.to_str()?;
    (vale_de_id(&p.item) && vale_de_id(&p.fuente)).then(|| {
        format!(
            "Videos/{}/{}/Subtitles/{}/Stream.{formato}",
            p.item, p.fuente, s.indice
        )
    })
}

fn dicho(e: &reqwest::Error) -> Fallo {
    if e.is_connect() || e.is_timeout() || e.is_request() || e.is_body() || e.is_decode() {
        return Fallo::NoContesta;
    }
    undaload_sistema::diario::anotar("servidores", e.to_string());
    Fallo::Otro("La conexión con el servidor ha fallado".to_owned())
}

async fn con_tope(mut sale: Response, tope: usize) -> Result<Vec<u8>, Fallo> {
    let mut datos = Vec::new();
    while let Some(trozo) = sale.chunk().await.map_err(|e| dicho(&e))? {
        if datos.len() + trozo.len() > tope {
            return Err(Fallo::Otro(
                "El servidor manda más de lo que debería".to_owned(),
            ));
        }
        datos.extend_from_slice(&trozo);
    }
    Ok(datos)
}

fn ticks(segundo: f64) -> i64 {
    (segundo.max(0.0) * POR_SEGUNDO) as i64
}

fn segundos(ticks: Option<f64>) -> f64 {
    ticks.filter(|t| t.is_finite()).unwrap_or_default().max(0.0) / POR_SEGUNDO
}

/// «2026-12-25T10:03:00Z».
fn iso(unix: i64) -> String {
    let (dia, hora) = (unix.div_euclid(86_400), unix.rem_euclid(86_400));
    let (año, mes, d) = undaload_sistema::calendario::fecha(dia);
    format!(
        "{año:04}-{mes:02}-{d:02}T{:02}:{:02}:{:02}Z",
        hora / 3_600,
        hora / 60 % 60,
        hora % 60
    )
}

/// Una fecha del servidor, en segundos Unix. La que no se sabe la dan como el año uno.
fn cuando(fecha: &str) -> Option<i64> {
    let en = |i: usize, b: u8| fecha.as_bytes().get(i) == Some(&b);
    let suya = en(4, b'-') && en(7, b'-') && en(10, b'T') && en(13, b':') && en(16, b':');
    let unix = undaload_sources::fecha(fecha).filter(|_| suya && fecha.len() < 40)?;
    (unix > 0).then_some(unix)
}

/// Los que se entienden. Uno raro no deja sin los demás.
fn leidos(items: impl IntoIterator<Item = Value>) -> impl Iterator<Item = Item> {
    items.into_iter().filter_map(|i| {
        serde_json::from_value(i)
            .inspect_err(|e| undaload_sistema::diario::anotar("servidores", e))
            .ok()
    })
}

fn año(dicho: Option<i64>) -> Option<u16> {
    let dicho = dicho.filter(|a| (1880..=2200).contains(a))?;
    u16::try_from(dicho).ok()
}

/// El número de una temporada o de un episodio.
fn numero(dicho: Option<i64>) -> Option<u32> {
    dicho
        .filter(|n| (0..100_000).contains(n))
        .and_then(|n| u32::try_from(n).ok())
}

fn piezas_de(servidor: &str, i: &Item, salen: &mut Vec<Pieza>) {
    let clase = i.clase.as_deref().unwrap_or_default();
    // Lo que el servidor sabe que existe, y no tiene.
    let Some(id) = i.id.as_deref().filter(|id| vale_de_id(id)) else {
        return;
    };
    if i.location_type.as_deref() == Some("Virtual") {
        return;
    }
    let titulo = i.name.as_deref().unwrap_or_default();
    let fecha = |f: &Option<String>| f.as_deref().and_then(cuando).unwrap_or(0);
    let serie = (clase == "Episode").then(|| {
        (
            i.series_name.as_deref().unwrap_or(titulo),
            numero(i.parent_index_number).unwrap_or(1),
            numero(i.index_number).unwrap_or(0),
            numero(i.index_number_end),
        )
    });
    let obra = match clase {
        "Episode" => i.series_id.as_deref(),
        _ => Some(id),
    };
    // Un disco entero no es un archivo que se pueda leer, y una retransmisión no está en el servidor.
    let sirven: Vec<&Fuente> = i
        .media_sources
        .iter()
        .flatten()
        .filter(|f| f.is_remote != Some(true))
        .filter(|f| f.protocol.as_deref().is_none_or(|p| p == "File"))
        .filter(|f| f.video_type.as_deref().is_none_or(|v| v == "VideoFile"))
        .filter(|f| f.id.as_deref().is_some_and(vale_de_id))
        .collect();
    let varias = sirven.len() > 1;
    let nada = Usuario::default();
    let consta = i.user_data.as_ref().unwrap_or(&nada);
    for f in sirven {
        let extension = rutas::extension(f.container.as_deref(), f.path.as_deref());
        let ruta = rutas::ruta_de(
            servidor,
            Senas {
                titulo,
                año: año(i.production_year),
                serie,
                suelto: clase == "Video",
                copia: f.name.as_deref().filter(|_| varias),
                extension: &extension,
            },
        );
        salen.push(Pieza {
            subtitulos: subtitulos_de(f, &ruta),
            ruta,
            item: id.to_owned(),
            fuente: f.id.clone().unwrap_or_default(),
            tamano: f.size.and_then(|t| u64::try_from(t).ok()).unwrap_or(0),
            anadido: fecha(&i.date_created),
            duracion: Some(segundos(i.run_time_ticks)).filter(|d| *d > 0.0),
            obra: obra.filter(|i| vale_de_id(i)).map(str::to_owned),
            adulta: matches!(
                i.official_rating.as_deref(),
                Some("XXX" | "X" | "X18+" | "R18" | "AO")
            ),
            marca: Marca {
                visto: consta.played == Some(true),
                segundo: segundos(consta.playback_position_ticks),
                cuando: fecha(&consta.last_played_date),
            },
        });
    }
}

fn subtitulos_de(f: &Fuente, video: &std::path::Path) -> Vec<Subtitulo> {
    let mut suyos: Vec<Subtitulo> = Vec::new();
    for p in f.media_streams.iter().flatten() {
        let sirve = p.clase.as_deref() == Some("Subtitle")
            && p.is_external == Some(true)
            && p.is_text_subtitle_stream != Some(false);
        let Some(indice) = p
            .index
            .and_then(|i| u32::try_from(i).ok())
            .filter(|_| sirve)
        else {
            continue;
        };
        let extension = match p.codec.as_deref().map(str::to_ascii_lowercase).as_deref() {
            Some("ass" | "ssa") => "ass",
            Some("vtt" | "webvtt") => "vtt",
            _ => "srt",
        };
        let titulo = p.title.as_deref().unwrap_or_default();
        let forzado = if p.is_forced == Some(true) {
            "forced"
        } else {
            ""
        };
        let idioma = p.language.as_deref().unwrap_or_default();
        let mut ruta = rutas::de_subtitulos(video, &[titulo, forzado, idioma], extension);
        if suyos.iter().any(|s| s.ruta == ruta) {
            let numero = indice.to_string();
            ruta = rutas::de_subtitulos(video, &[&numero, titulo, forzado, idioma], extension);
        }
        suyos.push(Subtitulo { indice, ruta });
    }
    suyos
}

/// Dos cosas con el mismo nombre no pueden tener la misma ruta: a la segunda se le añade lo que la distingue. Es
/// siempre la misma, aunque el servidor las diga en otro orden.
fn sin_repetir(piezas: &mut Vec<Pieza>) {
    let mut cuantas = std::collections::HashMap::new();
    for p in piezas.iter() {
        *cuantas.entry(p.ruta.clone()).or_insert(0_usize) += 1;
    }
    for p in piezas.iter_mut().filter(|p| cuantas[&p.ruta] > 1) {
        let extension = p
            .ruta
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let tallo = p
            .ruta
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let huella = crate::hash::sha256_bytes(format!("{}\0{}", p.item, p.fuente).as_bytes());
        let nuevo = format!("{tallo} [{}]", &huella[..6]);
        for s in &mut p.subtitulos {
            let suyo = s.ruta.file_name().unwrap_or_default().to_string_lossy();
            let resto = suyo
                .strip_prefix(tallo.as_str())
                .unwrap_or(&suyo)
                .to_owned();
            s.ruta.set_file_name(format!("{nuevo}{resto}"));
        }
        p.ruta.set_file_name(format!("{nuevo}.{extension}"));
    }
    let mut ya = std::collections::HashSet::new();
    piezas.retain(|p| ya.insert(p.ruta.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_entiende_lo_que_se_escribe_o_se_copia_del_navegador() {
        for (escrita, sale) in [
            ("192.168.1.20", "http://192.168.1.20:8096/"),
            (" nas.local:8920 ", "http://nas.local:8920/"),
            ("https://nas.casa", "https://nas.casa/"),
            (
                "http://192.168.1.20:8096/web/index.html#!/home?a=1",
                "http://192.168.1.20:8096/",
            ),
            ("http://nas/jellyfin/web/#/home", "http://nas/jellyfin/"),
        ] {
            assert_eq!(direccion(escrita).expect(escrita).as_str(), sale);
        }
        for mala in ["", "ftp://nas", "http://ana:secreto@nas", "file:///etc"] {
            assert!(direccion(mala).is_err(), "{mala}");
        }
    }

    #[test]
    fn una_fecha_se_escribe_como_la_leen() {
        assert_eq!(iso(1_766_656_980), "2025-12-25T10:03:00Z");
        assert_eq!(cuando("2025-12-25T10:03:00.1234567Z"), Some(1_766_656_980));
        assert_eq!(cuando("2025-12-25T11:03:00+01:00"), Some(1_766_656_980));
        for mala in [
            "0001-01-01T00:00:00Z",
            "",
            "ñ",
            "2025-12-25",
            "2025-12-25T9999999999999:1",
        ] {
            assert_eq!(cuando(mala), None, "{mala}");
        }
    }

    #[test]
    fn solo_vale_una_direccion_de_casa() {
        for (ip, vale) in [
            ("192.168.1.2", true),
            ("127.0.0.1", true),
            ("100.101.1.2", true),
            ("fe80::1", true),
            ("224.0.0.1", false),
            ("0.0.0.0", false),
            ("255.255.255.255", false),
            ("8.8.8.8", false),
        ] {
            assert_eq!(es_de_casa(ip.parse().expect(ip)), vale, "{ip}");
        }
    }
}
