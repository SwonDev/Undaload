//! Las teles que siguen el estándar de los fabricantes (UPnP AV): LG, Samsung, Sony, Panasonic…
//!
//! Todo es HTTP y XML contra la dirección que contestó al buscar, y contra ninguna otra: ni lo que
//! diga su descripción ni una redirección llevan a otro sitio.

use std::net::Ipv4Addr;
use std::time::Duration;

use reqwest::Url;
use roxmltree::{Document, Node, ParsingOptions};
use tokio::sync::watch;
use tokio::time::Instant;

use super::casa::Red;
use super::{Clase, Cuenta, Estado, Fase, Medio, Pedido, Pedidos, Puesta, Tele, limpio};
use crate::Result;

/// La descripción de una tele ocupa unos pocos KB.
const MAX_XML: usize = 256 * 1024;
const MAX_NODOS: u32 = 5_000;
const PLAZO: Duration = Duration::from_secs(5);
/// Alguna no contesta hasta que ha abierto lo que se le pone.
const PLAZO_PONER: Duration = Duration::from_secs(20);
/// Cada cuánto se le pregunta cómo va.
const RONDA: Duration = Duration::from_secs(1);
/// Lo que se le deja para contar cómo va: lo sabe sin mirar nada.
const PLAZO_RONDA: Duration = Duration::from_secs(3);
/// Las veces seguidas que puede no contestar.
const SIN_CONTESTAR: u32 = 4;
/// Lo que se le deja para empezar. Una que estaba en reposo tarda.
const PARA_EMPEZAR: Duration = Duration::from_secs(45);
/// Parada tanto tiempo después de decirle que siga, es que no puede.
const PARADA_AL_EMPEZAR: Duration = Duration::from_secs(8);

/// Un servicio de la tele: adónde se le pide y cómo se llama.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Servicio {
    url: Url,
    tipo: String,
}

/// Lo que se le puede pedir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Servicios {
    transporte: Servicio,
    volumen: Option<Servicio>,
    conexion: Option<Servicio>,
}

fn cliente(red: &Red) -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(PLAZO)
        .interface(&red.interfaz)
        .local_address(std::net::IpAddr::from(red.ip))
        // Muchas cierran la conexión sin avisar: cada vez, una nueva.
        .pool_max_idle_per_host(0)
        .build()
}

/// La dirección vale si es la de quien contestó.
fn suya(url: &Url, ip: Ipv4Addr) -> bool {
    url.scheme() == "http"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str() == Some(ip.to_string().as_str())
}

/// El cuerpo de una respuesta, si no pasa de lo que ocupa uno de verdad.
async fn cuerpo(mut r: reqwest::Response) -> Result<String> {
    let mut datos = Vec::new();
    while let Some(trozo) = r.chunk().await? {
        if datos.len() + trozo.len() > MAX_XML {
            return Err("la tele contesta con demasiados datos".into());
        }
        datos.extend_from_slice(&trozo);
    }
    Ok(String::from_utf8_lossy(&datos).into_owned())
}

/// Sin DTD, que es por donde un XML pide otros archivos o crece sin fin.
fn leer_xml(texto: &str) -> Result<Document<'_>> {
    let como = ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_NODOS,
        ..ParsingOptions::default()
    };
    let texto = texto.trim_start_matches('\u{feff}').trim();
    Document::parse_with_options(texto, como)
        .map_err(|e| crate::fallos::ajeno("la tele contesta algo que no se entiende", e))
}

fn dentro<'a>(de: Node<'a, 'a>, nombre: &str) -> Option<&'a str> {
    de.children()
        .find(|n| n.tag_name().name() == nombre)?
        .text()
        .map(str::trim)
}

/// Lee la descripción que hay en `donde`, si es de `ip` y de algo que sepa reproducir.
pub(super) async fn describir(red: &Red, donde: &str, ip: Ipv4Addr) -> Option<Tele> {
    let url = Url::parse(donde).ok().filter(|u| suya(u, ip))?;
    let pedido = async {
        let r = cliente(red)?.get(url.clone()).send().await?;
        cuerpo(r.error_for_status()?).await
    };
    let texto = pedido.await.ok()?;
    entender(&texto, &url, ip, red)
}

fn entender(texto: &str, url: &Url, ip: Ipv4Addr, red: &Red) -> Option<Tele> {
    let doc = leer_xml(texto).ok()?;
    let base = dentro(doc.root_element(), "URLBase")
        .and_then(|b| Url::parse(b).ok())
        .filter(|b| suya(b, ip))
        .unwrap_or_else(|| url.clone());
    let aparato = doc.descendants().find(|n| {
        n.tag_name().name() == "device"
            && dentro(*n, "deviceType").is_some_and(|t| t.contains(":device:MediaRenderer:"))
    })?;
    let servicio = |cual: &str| {
        let lista = aparato
            .children()
            .find(|n| n.tag_name().name() == "serviceList")?;
        lista.children().find_map(|s| {
            let tipo = dentro(s, "serviceType").filter(|t| t.contains(cual))?;
            // Va en una cabecera y en un XML: solo lo que lleva uno de verdad.
            let sano = |c: char| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '.' | '_');
            let url = base.join(dentro(s, "controlURL")?).ok()?;
            (tipo.len() < 200 && tipo.chars().all(sano) && suya(&url, ip)).then(|| Servicio {
                url,
                tipo: tipo.to_owned(),
            })
        })
    };
    let transporte = servicio(":service:AVTransport:")?;
    let dato = |que: &str| limpio(dentro(aparato, que).unwrap_or_default());
    let (marca, modelo) = (dato("manufacturer"), dato("modelName"));
    let modelo = if modelo.to_lowercase().starts_with(&marca.to_lowercase()) {
        modelo
    } else {
        limpio(&format!("{marca} {modelo}"))
    };
    let nombre = dato("friendlyName");
    let nombre = if nombre.is_empty() {
        modelo.clone()
    } else {
        nombre
    };
    let id = dato("UDN");
    if nombre.is_empty() || id.is_empty() {
        return None;
    }
    let parece = format!("{nombre} {modelo}").to_lowercase();
    let suena = [
        "speaker", "altavoz", "soundbar", "sonos", "receiver", "hifi", "audio",
    ];
    let se_ve = ["tv", "bravia", "viera", "webos", "oled", "qled"];
    let clase =
        if suena.iter().any(|p| parece.contains(p)) && !se_ve.iter().any(|p| parece.contains(p)) {
            Clase::Altavoz
        } else {
            Clase::Tele
        };
    Some(Tele {
        id: format!("u:{id}"),
        nombre,
        modelo,
        clase,
        ip,
        red: red.clone(),
        medio: Medio::Dlna(Box::new(Servicios {
            transporte,
            volumen: servicio(":service:RenderingControl:"),
            conexion: servicio(":service:ConnectionManager:"),
        })),
    })
}

/// Escribe un texto dentro de un XML.
fn escapar(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            // Un XML no los admite de ninguna forma.
            c if c.is_control() => s.push(' '),
            c => s.push(c),
        }
    }
    s
}

/// Por qué no ha hecho lo que se le pide.
#[derive(Debug)]
enum Negativa {
    /// No contesta.
    Muda,
    /// Dice que no, con su número.
    No(u32),
}

/// `Transition not available`: aún está con lo anterior.
const AUN_NO: u32 = 701;

struct Voz<'a> {
    cliente: reqwest::Client,
    servicios: &'a Servicios,
}

impl Voz<'_> {
    async fn pedir(
        &self,
        a: &Servicio,
        accion: &str,
        datos: &[(&str, &str)],
    ) -> std::result::Result<String, Negativa> {
        let datos: String = datos
            .iter()
            .map(|(c, v)| format!("<{c}>{}</{c}>", escapar(v)))
            .collect();
        let tipo = &a.tipo;
        let sobre = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
             s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
             <u:{accion} xmlns:u=\"{tipo}\">{datos}</u:{accion}></s:Body></s:Envelope>"
        );
        let plazo = match accion {
            "SetAVTransportURI" | "Play" | "Seek" => PLAZO_PONER,
            _ => PLAZO,
        };
        let r = self
            .cliente
            .post(a.url.clone())
            .timeout(plazo)
            .header("Content-Type", "text/xml; charset=\"utf-8\"")
            .header("SOAPACTION", format!("\"{tipo}#{accion}\""))
            .body(sobre)
            .send()
            .await
            .map_err(|_| Negativa::Muda)?;
        let bien = r.status().is_success();
        let texto = cuerpo(r).await;
        if bien {
            // Lo ha hecho: que además lo cuente mal no lo deshace.
            return Ok(texto.unwrap_or_default());
        }
        let numero = texto
            .ok()
            .and_then(|t| campo(&t, "errorCode")?.parse().ok());
        Err(Negativa::No(numero.unwrap_or_default()))
    }

    async fn transporte(
        &self,
        accion: &str,
        datos: &[(&str, &str)],
    ) -> std::result::Result<String, Negativa> {
        let todos: Vec<_> = [("InstanceID", "0")].iter().chain(datos).copied().collect();
        self.pedir(&self.servicios.transporte, accion, &todos).await
    }

    async fn sonido(&self, accion: &str, datos: &[(&str, &str)]) -> Option<String> {
        let a = self.servicios.volumen.as_ref()?;
        let todos: Vec<_> = [("InstanceID", "0"), ("Channel", "Master")]
            .iter()
            .chain(datos)
            .copied()
            .collect();
        self.pedir(a, accion, &todos).await.ok()
    }

    /// Le dice que siga, insistiendo mientras aún esté con lo anterior.
    async fn seguir(&self) -> std::result::Result<String, Negativa> {
        let mut intento = 0;
        loop {
            match self.transporte("Play", &[("Speed", "1")]).await {
                Err(Negativa::No(AUN_NO)) if intento < 8 => {
                    intento += 1;
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
                otra => return otra,
            }
        }
    }
}

/// Un campo de la respuesta, esté a la profundidad que esté.
fn campo(texto: &str, nombre: &str) -> Option<String> {
    let doc = leer_xml(texto).ok()?;
    let nodo = doc.descendants().find(|n| n.tag_name().name() == nombre)?;
    Some(nodo.text().unwrap_or_default().trim().to_owned())
}

/// Los formatos que dice admitir, tal como los escribe.
pub(super) async fn formatos(red: &Red, servicios: &Servicios) -> Option<String> {
    let voz = Voz {
        cliente: cliente(red).ok()?,
        servicios,
    };
    let a = servicios.conexion.as_ref()?;
    campo(&voz.pedir(a, "GetProtocolInfo", &[]).await.ok()?, "Sink")
}

/// «1:02:03»: como se escriben aquí las horas.
fn reloj(segundos: f64) -> String {
    let s = segundos.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn segundos(reloj: &str) -> Option<f64> {
    let mut suma = 0.0;
    let mut partes = 0;
    for parte in reloj.trim().split(':') {
        suma = suma * 60.0 + parte.parse::<f64>().ok().filter(|p| *p >= 0.0)?;
        partes += 1;
    }
    (partes == 3).then_some(suma)
}

/// La ficha de lo que se pone, en el XML que esperan.
fn ficha(p: &Puesta) -> String {
    let clase = if p.de_audio {
        "object.item.audioItem.musicTrack"
    } else {
        "object.item.videoItem.movie"
    };
    let dura = p
        .duracion
        .map(|d| format!(" duration=\"{}.000\"", reloj(d)))
        .unwrap_or_default();
    // No se han puesto de acuerdo en cómo decir dónde están los subtítulos: van de las tres formas.
    let (atributos, aparte) = p.textos.as_ref().map_or_else(Default::default, |t| {
        let url = escapar(&t.url);
        (
            format!(" pv:subtitleFileType=\"SRT\" pv:subtitleFileUri=\"{url}\""),
            format!(
                "<res protocolInfo=\"http-get:*:text/srt:*\">{url}</res>\
                 <sec:CaptionInfo sec:type=\"srt\">{url}</sec:CaptionInfo>\
                 <sec:CaptionInfoEx sec:type=\"srt\">{url}</sec:CaptionInfoEx>"
            ),
        )
    });
    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
         xmlns:sec=\"http://www.sec.co.kr/\" xmlns:pv=\"http://www.pv.com/pvns/\">\
         <item id=\"1\" parentID=\"0\" restricted=\"1\"><dc:title>{}</dc:title>\
         <upnp:class>{clase}</upnp:class>\
         <res protocolInfo=\"http-get:*:{}:{}\"{dura}{atributos}>{}</res>{aparte}</item></DIDL-Lite>",
        escapar(&p.titulo),
        escapar(&p.mime),
        crate::emision::rasgos(p.entero),
        escapar(&p.url),
    )
}

/// Lo que se le ha puesto y en qué punto está.
struct Puesto {
    cual: Puesta,
    cuando: Instant,
    parada_desde: Option<Instant>,
    /// Queda por ir al segundo en que se quería empezar, y las veces que ha dicho que no.
    por_ir: Option<f64>,
    negadas: u32,
    /// Ya lo ha abierto.
    abierto: bool,
}

/// Lleva la tele hasta que se suelta el mando.
pub(super) async fn manejar(
    tele: &Tele,
    servicios: &Servicios,
    mut pedidos: Pedidos,
    a: &watch::Sender<Estado>,
) {
    let mut cuenta = Cuenta::nueva(a);
    let Ok(cliente) = cliente(&tele.red) else {
        cuenta.fase(Fase::Perdida);
        return;
    };
    let voz = Voz { cliente, servicios };
    if let Err(Negativa::Muda) = voz.transporte("GetTransportInfo", &[]).await {
        cuenta.fase(Fase::Perdida);
        return;
    }
    let volumen = voz.sonido("GetVolume", &[]).await;
    cuenta.ahora.volumen = volumen.and_then(|r| campo(&r, "CurrentVolume")?.parse().ok());
    let callada = voz.sonido("GetMute", &[]).await;
    cuenta.ahora.silencio = callada
        .and_then(|r| campo(&r, "CurrentMute"))
        .is_some_and(|m| m == "1" || m == "true");
    cuenta.fase(Fase::Conectada);
    let mut puesto: Option<Puesto> = None;
    let mut mudas = 0;
    let mut ronda = tokio::time::interval(RONDA);
    ronda.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            pedido = pedidos.siguiente() => {
                let Some(pedido) = pedido else { break };
                match atender(&voz, pedido, &mut cuenta, &mut puesto).await {
                    Ok(true) | Err(Negativa::No(_)) => mudas = 0,
                    Ok(false) => {}
                    Err(Negativa::Muda) => mudas += 1,
                }
            }
            _ = ronda.tick() => {
                let Some(p) = &mut puesto else { continue };
                let mirada = tokio::time::timeout(PLAZO_RONDA, mirar(&voz, p, &mut cuenta)).await;
                match mirada.unwrap_or(Err(Negativa::Muda)) {
                    Ok(()) => mudas = 0,
                    Err(Negativa::Muda) => mudas += 1,
                    Err(Negativa::No(_)) => {}
                }
                // Fuera del plazo: alguna no contesta hasta que ha llegado.
                if let Some(a) = p.por_ir.filter(|_| p.abierto) {
                    llevar(&voz, p, a, &mut cuenta).await;
                }
                if mudas >= SIN_CONTESTAR {
                    cuenta.fase(Fase::Perdida);
                }
            }
        }
        if cuenta.ahora.fase.terminal() {
            // Lo que haya ahora en la tele ya no es de la app: no se le toca.
            return;
        }
        if cuenta.ahora.fase == Fase::NoAdmite {
            puesto = None;
        }
    }
    if puesto.is_some() {
        let _ = voz.transporte("Stop", &[]).await;
    }
}

/// La lleva a donde se quería empezar. Recién abierto, alguna aún no deja: se insiste en la ronda siguiente.
async fn llevar(voz: &Voz<'_>, p: &mut Puesto, a: f64, cuenta: &mut Cuenta<'_>) {
    const MAX_NEGADAS: u32 = 6;
    if ir(voz, a).await.is_err() {
        p.negadas += 1;
        if p.negadas < MAX_NEGADAS {
            return;
        }
        undaload_sistema::diario::anotar("tele", "no deja saltar");
    } else {
        cuenta.salta(a);
    }
    p.por_ir = None;
    if !p.cual.sonar {
        let _ = voz.transporte("Pause", &[]).await;
    }
    cuenta.ahora.pausa = !p.cual.sonar;
    cuenta.ahora.esperando = false;
    cuenta.fase(Fase::Viendose);
}

/// Hace lo que se pide. Dice si había algo que decirle a la tele.
async fn atender(
    voz: &Voz<'_>,
    pedido: Pedido,
    cuenta: &mut Cuenta<'_>,
    puesto: &mut Option<Puesto>,
) -> std::result::Result<bool, Negativa> {
    match pedido {
        Pedido::Poner(p) => {
            cuenta.empieza(&p);
            *puesto = None;
            // Sin nada puesto dicen que no, y da igual.
            let _ = voz.transporte("Stop", &[]).await;
            let ficha = ficha(&p);
            let datos = [
                ("CurrentURI", p.url.as_str()),
                ("CurrentURIMetaData", &ficha),
            ];
            let hecho = match voz.transporte("SetAVTransportURI", &datos).await {
                // Alguna no entiende la ficha y sí la dirección sola.
                Err(Negativa::No(_)) => {
                    voz.transporte("SetAVTransportURI", &[datos[0], ("CurrentURIMetaData", "")])
                        .await
                }
                otro => otro,
            };
            let hecho = match hecho {
                Ok(_) => voz.seguir().await,
                no => no,
            };
            match hecho {
                Ok(_) => {
                    *puesto = Some(Puesto {
                        por_ir: (p.desde > 0.0).then_some(p.desde),
                        cual: *p,
                        cuando: Instant::now(),
                        parada_desde: None,
                        negadas: 0,
                        abierto: false,
                    });
                }
                Err(Negativa::No(n)) => {
                    undaload_sistema::diario::anotar("tele", format!("no lo admite: {n}"));
                    cuenta.fase(Fase::NoAdmite);
                }
                Err(Negativa::Muda) => cuenta.fase(Fase::Perdida),
            }
        }
        Pedido::Sonar(si) => {
            let Some(p) = puesto else { return Ok(false) };
            p.cual.sonar = si;
            cuenta.ahora.pausa = !si;
            cuenta.contar();
            // Mientras carga se apunta: decírselo ahora la dejaría a medias.
            if cuenta.ahora.fase == Fase::Cargando {
                return Ok(false);
            }
            if si {
                voz.seguir().await?;
            } else {
                voz.transporte("Pause", &[]).await?;
            }
        }
        Pedido::Ir(a) => {
            let Some(p) = puesto else { return Ok(false) };
            cuenta.salta(a);
            if cuenta.ahora.fase == Fase::Cargando {
                p.por_ir = Some(a);
                return Ok(false);
            }
            if cuenta.ahora.fase == Fase::Acabada {
                p.cuando = Instant::now();
                p.parada_desde = None;
                p.por_ir = Some(a);
                p.abierto = false;
                p.negadas = 0;
                p.cual.sonar = true;
                cuenta.fase(Fase::Cargando);
                voz.seguir().await?;
                return Ok(true);
            }
            ir(voz, a).await?;
        }
        Pedido::Volumen(v) => {
            if cuenta.ahora.volumen.is_some() {
                cuenta.ahora.volumen = Some(v);
                cuenta.contar();
                let v = format!("{v:.0}");
                let _ = voz.sonido("SetVolume", &[("DesiredVolume", &v)]).await;
            }
        }
        Pedido::Silencio(si) => {
            cuenta.ahora.silencio = si;
            cuenta.contar();
            let si = if si { "1" } else { "0" };
            let _ = voz.sonido("SetMute", &[("DesiredMute", si)]).await;
        }
    }
    Ok(true)
}

async fn ir(voz: &Voz<'_>, a: f64) -> std::result::Result<String, Negativa> {
    let destino = reloj(a);
    voz.transporte("Seek", &[("Unit", "REL_TIME"), ("Target", &destino)])
        .await
}

/// Lo que se está reproduciendo, ¿es lo que se puso? Unas lo escriben de otra forma y otras no lo dicen.
fn es_lo_nuestro(dice: &str, nuestra: &str) -> bool {
    match (Url::parse(dice), Url::parse(nuestra)) {
        (Ok(d), Ok(n)) if d.has_host() => (d.host_str(), d.port()) == (n.host_str(), n.port()),
        _ => true,
    }
}

async fn mirar(
    voz: &Voz<'_>,
    p: &mut Puesto,
    cuenta: &mut Cuenta<'_>,
) -> std::result::Result<(), Negativa> {
    let anda = voz.transporte("GetTransportInfo", &[]).await?;
    let como = campo(&anda, "CurrentTransportState").unwrap_or_default();
    let mal = campo(&anda, "CurrentTransportStatus").is_some_and(|s| s == "ERROR_OCCURRED");
    let donde = voz.transporte("GetPositionInfo", &[]).await.ok();
    let de = |que| donde.as_deref().and_then(|d| campo(d, que));
    let cargando = cuenta.ahora.fase == Fase::Cargando;
    if !cargando && de("TrackURI").is_some_and(|u| !es_lo_nuestro(&u, &p.cual.url)) {
        cuenta.fase(Fase::Ocupada);
        return Ok(());
    }
    match como.as_str() {
        "PLAYING" | "PAUSED_PLAYBACK" => {
            p.parada_desde = None;
            let tiempo = de("RelTime").and_then(|t| segundos(&t));
            if cargando {
                p.abierto = true;
                if p.por_ir.is_some() {
                    return Ok(());
                }
                if !p.cual.sonar && como == "PLAYING" {
                    let _ = voz.transporte("Pause", &[]).await;
                }
                cuenta.ahora.pausa = !p.cual.sonar;
            } else {
                if let Some(t) = tiempo {
                    cuenta.va_por(t);
                }
                // También se puede pausar con el mando de la tele.
                cuenta.ahora.pausa = como == "PAUSED_PLAYBACK";
            }
            cuenta.ahora.esperando = false;
            cuenta.fase(Fase::Viendose);
        }
        "TRANSITIONING" => {
            p.parada_desde = None;
            cuenta.ahora.esperando = true;
            cuenta.contar();
        }
        _ if cargando => {
            let parada = *p.parada_desde.get_or_insert_with(Instant::now);
            if mal || parada.elapsed() > PARADA_AL_EMPEZAR {
                cuenta.fase(Fase::NoAdmite);
            }
        }
        _ if cuenta.ahora.fase == Fase::Viendose => {
            if mal {
                cuenta.fase(Fase::NoAdmite);
            } else {
                cuenta.se_para(p.cual.duracion);
            }
        }
        _ => {}
    }
    if cuenta.ahora.fase == Fase::Cargando && p.cuando.elapsed() > PARA_EMPEZAR {
        cuenta.fase(Fase::NoAdmite);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESCRIPCION: &str = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0"><device>
<deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
<friendlyName>[LG] webOS TV OLED65B9</friendlyName>
<manufacturer>LG Electronics</manufacturer><modelName>LG TV</modelName>
<UDN>uuid:1234</UDN><serviceList>
<service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
<controlURL>/AVTransport/control.xml</controlURL></service>
<service><serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType>
<controlURL>http://8.8.8.8/rc</controlURL></service>
</serviceList></device></root>"#;

    const IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 7);

    fn url() -> Url {
        Url::parse("http://192.168.1.7:1234/d.xml").expect("url")
    }

    #[test]
    fn solo_se_habla_con_quien_ha_contestado() {
        let tele = entender(DESCRIPCION, &url(), IP, &Red::propia()).expect("tele");
        assert_eq!(tele.nombre, "LG webOS TV OLED65B9");
        assert_eq!(tele.clase, Clase::Tele);
        let Medio::Dlna(s) = &tele.medio else {
            panic!("no es de estas")
        };
        assert_eq!(
            s.transporte.url.as_str(),
            "http://192.168.1.7:1234/AVTransport/control.xml"
        );
        assert_eq!(s.volumen, None, "el volumen lo mandaba a Internet");
        let fuera = DESCRIPCION.replace("/AVTransport/control.xml", "http://127.0.0.1:22/");
        assert!(entender(&fuera, &url(), IP, &Red::propia()).is_none());
        let base = DESCRIPCION.replace("<device>", "<URLBase>http://10.0.0.1/</URLBase><device>");
        assert!(
            entender(&base, &url(), IP, &Red::propia()).is_some(),
            "la base ajena no cuenta"
        );
        for mala in [
            "https://192.168.1.7/",
            "http://192.168.1.8/",
            "http://a@192.168.1.7/",
            "http://tele.local/",
            "file:///etc/hosts",
        ] {
            assert!(!suya(&Url::parse(mala).expect("url"), IP), "{mala}");
        }
    }

    #[test]
    fn un_xml_preparado_para_hacer_dano_se_descarta() {
        let entidades = "<!DOCTYPE a [<!ENTITY b \"bbbb\"><!ENTITY c \"&b;&b;&b;\">]><a>&c;</a>";
        assert!(leer_xml(entidades).is_err());
        let hondo = "<a>".repeat(60_000);
        assert!(leer_xml(&hondo).is_err());
        let hondo = format!("{}{}", "<a>".repeat(30_000), "</a>".repeat(30_000));
        assert!(leer_xml(&hondo).is_err());
        let muchos = format!("<a>{}</a>", "<b/>".repeat(6_000));
        assert!(leer_xml(&muchos).is_err());
        assert!(leer_xml("\u{feff}<a/>").is_ok());
    }

    #[test]
    fn la_ficha_se_puede_leer_se_llame_como_se_llame() {
        let p = Puesta {
            numero: 1,
            url: "http://192.168.1.4:5/x/v.mp4".into(),
            mime: "video/mp4".into(),
            titulo: "Tú & yo <\"1\">\u{1}".into(),
            de_audio: false,
            desde: 0.0,
            duracion: Some(3_725.0),
            textos: Some(super::super::Textos {
                url: "http://192.168.1.4:5/y/s.srt".into(),
                idioma: None,
            }),
            textos_dentro: false,
            entero: true,
            sonar: true,
        };
        let ficha = ficha(&p);
        let doc = Document::parse(&ficha).expect("xml");
        let titulo = doc
            .descendants()
            .find(|n| n.has_tag_name(("http://purl.org/dc/elements/1.1/", "title")));
        assert_eq!(titulo.and_then(|t| t.text()), Some("Tú & yo <\"1\"> "));
        assert!(ficha.contains("duration=\"1:02:05.000\""));
        assert_eq!(ficha.matches("/y/s.srt").count(), 4);
    }

    #[test]
    fn las_horas_van_y_vuelven() {
        assert_eq!(reloj(3_725.9), "1:02:05");
        assert_eq!(segundos("1:02:05"), Some(3_725.0));
        assert_eq!(segundos("0:00:05.500"), Some(5.5));
        assert_eq!(segundos("NOT_IMPLEMENTED"), None);
        assert_eq!(segundos("0:-1:05"), None);
    }

    #[test]
    fn lo_que_pone_otro_no_es_lo_nuestro() {
        let nuestra = "http://192.168.1.4:5000/abc/v.mp4";
        assert!(es_lo_nuestro("http://192.168.1.4:5000/abc/v.mp4", nuestra));
        assert!(es_lo_nuestro("", nuestra) && es_lo_nuestro("NOT_IMPLEMENTED", nuestra));
        assert!(!es_lo_nuestro("http://192.168.1.9:80/otra.mp4", nuestra));
    }
}
