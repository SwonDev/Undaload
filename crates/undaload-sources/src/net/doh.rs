//! Fallback de resolución DNS vía DoH (capa 1 de anti-bloqueo): cuando `getaddrinfo` falla
//! (ENOTFOUND local — medido con webs bloqueadas por el
//! proveedor), se consulta `dns.google/resolve` y se fija host→IP en el transporte.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use reqwest::ClientBuilder;

use super::transport::{HttpTransport, Request};

/// Resolvers DoH accesibles por dirección IP fija (sin consultar nunca el DNS del sistema).
///
/// Ambos exponen RFC 8484 (`application/dns-message`) por HTTPS en el puerto 443 con
/// certificado TLS válido para la propia dirección IP.
pub const DOH_IPS_FIJAS: &[&str] = &["https://1.1.1.1/dns-query", "https://9.9.9.9/dns-query"];

/// Límite máximo de una respuesta DNS wire-format (64 KiB).
const MAX_RESPUESTA_DOH: usize = 64 * 1024;
/// Tipo de registro DNS `A` (IPv4).
const TIPO_DNS_A: u16 = 1;
/// Tipo de registro DNS `AAAA` (IPv6).
const TIPO_DNS_AAAA: u16 = 28;
/// Clase DNS `IN`.
const CLASE_DNS_IN: u16 = 1;

/// Codifica una consulta DNS RFC 1035 / RFC 8484 para `host` y `qtype` (`1` = A, `28` = AAAA).
pub fn codificar_consulta_dns(host: &str, qtype: u16) -> Result<Vec<u8>, String> {
    let limpio = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    if limpio.is_empty() {
        return Err("nombre de host vacío para consulta DoH".to_owned());
    }
    if limpio.len() > 253 {
        return Err("nombre de host demasiado largo para consulta DoH".to_owned());
    }
    let mut pkt = Vec::with_capacity(18 + limpio.len());
    // Cabecera DNS: ID 0 (recomendado por RFC 8484), RD=1, QDCOUNT=1.
    pkt.extend_from_slice(&[
        0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ]);
    for etiqueta in limpio.split('.') {
        if etiqueta.is_empty() || etiqueta.len() > 63 || !etiqueta.is_ascii() {
            return Err(format!("etiqueta DNS no válida para DoH: «{etiqueta}»"));
        }
        pkt.push(etiqueta.len() as u8);
        pkt.extend_from_slice(etiqueta.as_bytes());
    }
    pkt.push(0x00);
    pkt.extend_from_slice(&qtype.to_be_bytes());
    pkt.extend_from_slice(&CLASE_DNS_IN.to_be_bytes());
    Ok(pkt)
}

/// Avanza más allá de un nombre de dominio en formato wire DNS (soporta punteros de compresión
/// `0xC0` sin riesgo de bucles ni desbordamientos).
fn saltar_nombre_dns(resp: &[u8], mut off: usize) -> Option<usize> {
    let mut saltos = 0usize;
    loop {
        if off >= resp.len() || saltos > 255 {
            return None;
        }
        let b = resp[off];
        if b == 0 {
            return Some(off + 1);
        }
        if b & 0xC0 == 0xC0 {
            return (off + 2 <= resp.len()).then_some(off + 2);
        }
        if b & 0xC0 != 0 {
            return None;
        }
        off = off.checked_add(1 + b as usize)?;
        if off > resp.len() {
            return None;
        }
        saltos += 1;
    }
}

/// Extrae todas las direcciones IPv4 (`A`) e IPv6 (`AAAA`) de una respuesta DNS RFC 8484.
#[must_use]
pub fn parsear_respuesta_dns(resp: &[u8]) -> Vec<IpAddr> {
    let mut ips = Vec::new();
    if resp.len() < 12 {
        return ips;
    }
    // RCODE != 0 indica error DNS (NXDOMAIN, SERVFAIL, etc.).
    if resp[3] & 0x0F != 0 {
        return ips;
    }
    let qdcount = u16::from_be_bytes([resp[4], resp[5]]) as usize;
    let ancount = u16::from_be_bytes([resp[6], resp[7]]) as usize;
    let mut off = 12usize;
    for _ in 0..qdcount {
        let Some(sig) = saltar_nombre_dns(resp, off) else {
            return ips;
        };
        off = match sig.checked_add(4) {
            Some(v) if v <= resp.len() => v,
            _ => return ips,
        };
    }
    for _ in 0..ancount {
        let Some(sig) = saltar_nombre_dns(resp, off) else {
            break;
        };
        let Some(fin_meta) = sig.checked_add(10) else {
            break;
        };
        if fin_meta > resp.len() {
            break;
        }
        let rtype = u16::from_be_bytes([resp[sig], resp[sig + 1]]);
        let rclass = u16::from_be_bytes([resp[sig + 2], resp[sig + 3]]);
        let rdlength = u16::from_be_bytes([resp[sig + 8], resp[sig + 9]]) as usize;
        let Some(fin_rdata) = fin_meta.checked_add(rdlength) else {
            break;
        };
        if fin_rdata > resp.len() {
            break;
        }
        let rdata = &resp[fin_meta..fin_rdata];
        if rclass == CLASE_DNS_IN {
            match (rtype, rdata.len()) {
                (TIPO_DNS_A, 4) => {
                    ips.push(IpAddr::V4(Ipv4Addr::new(
                        rdata[0], rdata[1], rdata[2], rdata[3],
                    )));
                }
                (TIPO_DNS_AAAA, 16) => {
                    let mut octetos = [0u8; 16];
                    octetos.copy_from_slice(rdata);
                    ips.push(IpAddr::V6(Ipv6Addr::from(octetos)));
                }
                _ => {}
            }
        }
        off = fin_rdata;
    }
    ips
}

async fn consultar_doh_ip_fija(
    cliente: &reqwest::Client,
    endpoint: &str,
    host: &str,
    qtype: u16,
) -> Result<Vec<IpAddr>, String> {
    let consulta = codificar_consulta_dns(host, qtype)?;
    let mut resp = cliente
        .post(endpoint)
        .header("Content-Type", "application/dns-message")
        .header("Accept", "application/dns-message")
        .body(consulta)
        .send()
        .await
        .map_err(|e| format!("fallo al conectar con {endpoint}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("respuesta HTTP {} de {endpoint}", resp.status()));
    }
    if resp
        .content_length()
        .is_some_and(|n| n > MAX_RESPUESTA_DOH as u64)
    {
        return Err(format!("respuesta DoH demasiado grande de {endpoint}"));
    }
    let mut cuerpo = Vec::new();
    while let Some(trozo) = resp
        .chunk()
        .await
        .map_err(|e| format!("error al leer respuesta DoH de {endpoint}: {e}"))?
    {
        if cuerpo.len().saturating_add(trozo.len()) > MAX_RESPUESTA_DOH {
            return Err(format!("respuesta DoH demasiado grande de {endpoint}"));
        }
        cuerpo.extend_from_slice(&trozo);
    }
    Ok(parsear_respuesta_dns(&cuerpo))
}

/// Resuelve `host` exclusivamente mediante DoH contra direcciones IP fijas (`1.1.1.1` y
/// `9.9.9.9`) usando un cliente HTTP atado a `interfaz`, que puede ser un proxy ([`super::proxy`]). Nunca llama al
/// DNS del sistema.
pub async fn resolver_ips_por_doh_en_interfaz(
    host: &str,
    interfaz: &str,
    timeout: Duration,
) -> Result<Vec<IpAddr>, String> {
    let iface = interfaz.trim();
    if iface.is_empty() {
        return Err("interfaz de red vacía para resolución DoH".to_owned());
    }
    let limpio = host.trim().trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = limpio.parse::<IpAddr>() {
        return Ok(vec![ip]);
    }
    let por_proxy = super::proxy::lo_es(iface);
    if por_proxy && let Some(ips) = super::proxy::sabidas(iface, limpio) {
        return Ok(ips);
    }
    let endpoints = super::proxy::doh_de(iface);
    let cliente = super::proxy::atar(ClientBuilder::new(), iface)
        .https_only(endpoints.iter().all(|e| e.starts_with("https://")))
        .connect_timeout(timeout)
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| {
            format!("no se pudo crear el cliente DoH atado a la interfaz «{iface}»: {e}")
        })?;

    let mut ultimo_error = String::new();
    let recordar = |ips: Vec<IpAddr>| {
        if por_proxy {
            super::proxy::recordar(iface, limpio, &ips);
        }
        Ok(ips)
    };
    for endpoint in &endpoints {
        match consultar_doh_ip_fija(&cliente, endpoint, limpio, TIPO_DNS_A).await {
            Ok(ips) if !ips.is_empty() => return recordar(ips),
            Ok(_) => match consultar_doh_ip_fija(&cliente, endpoint, limpio, TIPO_DNS_AAAA).await {
                Ok(ips) if !ips.is_empty() => return recordar(ips),
                Ok(_) => {
                    ultimo_error = format!("sin registros A ni AAAA en {endpoint}");
                }
                Err(e) => ultimo_error = e,
            },
            Err(e) => ultimo_error = e,
        }
    }
    Err(format!(
        "no se pudo resolver «{limpio}» por DoH en la interfaz «{iface}» ({ultimo_error}); se bloquea para no usar el DNS del sistema"
    ))
}

/// Igual que [`resolver_ips_por_doh_en_interfaz`], devolviendo la primera dirección con `port`.
pub async fn resolver_por_doh_en_interfaz(
    host: &str,
    port: u16,
    interfaz: &str,
    timeout: Duration,
) -> Result<SocketAddr, String> {
    let ips = resolver_ips_por_doh_en_interfaz(host, interfaz, timeout).await?;
    ips.into_iter()
        .next()
        .map(|ip| SocketAddr::new(ip, port))
        .ok_or_else(|| format!("resolución DoH vacía para «{host}» en la interfaz «{interfaz}»"))
}

/// Config del resolver DoH.
#[derive(Clone, Debug, PartialEq)]
pub struct DohConfig {
    /// Habilita el fallback DoH.
    pub enabled: bool,
    /// Endpoint DoH (por defecto `https://dns.google/resolve`).
    pub url: String,
    /// Timeout de la consulta DoH.
    pub timeout: Duration,
}

impl Default for DohConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            url: "https://dns.google/resolve".to_owned(),
            timeout: Duration::from_secs(5),
        }
    }
}

/// Resolver DoH.
#[derive(Clone, Debug)]
pub struct DohResolver {
    config: DohConfig,
}

impl DohResolver {
    /// Resolver con config por defecto.
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolver con config explícita.
    pub fn with_config(config: DohConfig) -> Self {
        Self { config }
    }

    /// Resuelve `host` a su primera direccion A vía DoH (None si deshabilitado o sin respuesta).
    pub async fn lookup(&self, transport: &dyn HttpTransport, host: &str) -> Option<String> {
        if !self.config.enabled {
            return None;
        }
        let url = format!("{}?name={}&type=A", self.config.url, host);
        let request = Request::get(url, vec![("Accept".to_owned(), "dns-json".to_owned())]);
        let response = transport.get(request).await.ok()?;
        if !response.ok() {
            return None;
        }
        Self::parse_answer(&response.body)
    }

    /// Primera direccion A de la respuesta DoH (`Answer[Type=1].Data`).
    pub fn parse_answer(body: &[u8]) -> Option<String> {
        let parsed: serde_json::Value = serde_json::from_slice(body).ok()?;
        for answer in parsed.get("Answer")?.as_array()? {
            if answer.get("type")?.as_u64()? == 1 {
                return answer.get("data")?.as_str().map(str::to_owned);
            }
        }
        None
    }
}

impl Default for DohResolver {
    fn default() -> Self {
        Self::with_config(DohConfig::default())
    }
}

// El timeout se aplica en el transporte (ReqwestTransport), no en la consulta DoH.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_answer_sin_a() {
        let body = br#"{"Status":3,"Answer":[]}"#;
        assert_eq!(DohResolver::parse_answer(body), None);
        let body = br#"{"Status":0,"Answer":[{"name":"x","type":28,"data":"::1"}]}"#;
        assert_eq!(DohResolver::parse_answer(body), None);
    }

    #[test]
    fn codificar_consulta_dns_a_y_aaaa() {
        let pkt_a = codificar_consulta_dns("example.com.", TIPO_DNS_A).expect("A");
        assert_eq!(&pkt_a[..12], &[0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            &pkt_a[12..],
            &[
                7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0, 0, 1, 0, 1
            ]
        );
        let pkt_aaaa = codificar_consulta_dns("example.com", TIPO_DNS_AAAA).expect("AAAA");
        assert_eq!(&pkt_aaaa[pkt_aaaa.len() - 4..], &[0, 28, 0, 1]);
    }

    #[test]
    fn codificar_consulta_dns_rechaza_invalidos() {
        assert!(codificar_consulta_dns("", TIPO_DNS_A).is_err());
        assert!(codificar_consulta_dns("a..b", TIPO_DNS_A).is_err());
        assert!(codificar_consulta_dns(&"a".repeat(64), TIPO_DNS_A).is_err());
        assert!(codificar_consulta_dns("ñ.es", TIPO_DNS_A).is_err());
    }

    #[test]
    fn parsear_respuesta_dns_a_aaaa_y_puntero_compresion() {
        let mut resp = vec![
            0x00, 0x00, 0x81, 0x80, // flags: respuesta, sin error
            0x00, 0x01, // QDCOUNT=1
            0x00, 0x02, // ANCOUNT=2
            0x00, 0x00, 0x00, 0x00, // Question: example.com IN A
            7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0, 0, 1, 0, 1,
        ];
        // Answer 1: puntero a offset 12, A, IN, TTL=60, len=4, 93.184.216.34
        resp.extend_from_slice(&[
            0xC0, 0x0C, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3C, 0x00, 0x04, 93, 184, 216,
            34,
        ]);
        // Answer 2: puntero a offset 12, AAAA, IN, TTL=60, len=16, 2001:db8::1
        resp.extend_from_slice(&[
            0xC0, 0x0C, 0x00, 0x1C, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3C, 0x00, 0x10, 0x20, 0x01,
            0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
        ]);
        let ips = parsear_respuesta_dns(&resp);
        assert_eq!(
            ips,
            vec![
                IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
                IpAddr::V6("2001:db8::1".parse().expect("ipv6")),
            ]
        );
    }

    #[test]
    fn parsear_respuesta_dns_trunca_y_rcode_error_sin_panico() {
        assert!(parsear_respuesta_dns(&[]).is_empty());
        assert!(parsear_respuesta_dns(&[0u8; 11]).is_empty());
        // RCODE=3 (NXDOMAIN)
        let mut nx = vec![0u8; 12];
        nx[3] = 0x83;
        assert!(parsear_respuesta_dns(&nx).is_empty());
        // Puntero truncado en question
        let trunc = [0, 0, 0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0, 0xC0];
        assert!(parsear_respuesta_dns(&trunc).is_empty());
    }

    #[tokio::test]
    async fn resolver_por_doh_en_interfaz_inexistente_falla_sin_dns_sistema() {
        let err = resolver_por_doh_en_interfaz(
            "example.com",
            443,
            "undaload_noexiste_99",
            Duration::from_secs(2),
        )
        .await
        .expect_err("no debe caer al DNS del sistema");
        assert!(
            err.contains("undaload_noexiste_99"),
            "el error debe nombrar la interfaz: {err}"
        );
    }

    /// Con la VPN caída o sin elegir se dice que no: preguntar al DNS del sistema contaría fuera de ella qué se busca.
    #[tokio::test]
    async fn sin_su_interfaz_no_se_resuelve_por_otro_lado() {
        let espera = Duration::from_millis(300);
        for interfaz in ["", "  ", "utun-que-no-hay"] {
            // `localhost` lo sabría el sistema sin salir de este Mac.
            let fin = resolver_ips_por_doh_en_interfaz("localhost", interfaz, espera).await;
            assert!(fin.is_err(), "«{interfaz}»: {fin:?}");
            assert!(
                resolver_por_doh_en_interfaz("localhost", 80, interfaz, espera)
                    .await
                    .is_err()
            );
        }
        // Una dirección ya resuelta no hay que preguntarla.
        let ip = resolver_ips_por_doh_en_interfaz("[2001:db8::1]", "utun-que-no-hay", espera).await;
        assert_eq!(ip, Ok(vec!["2001:db8::1".parse().expect("ip")]));
    }
}
