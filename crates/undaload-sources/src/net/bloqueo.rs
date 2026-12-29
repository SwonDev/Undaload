//! Si el DNS de la conexión lleva una web a una página de bloqueo. Solo sirve para decir por qué no se llega a ella:
//! aquí no se busca ningún otro camino.

use std::ffi::{CStr, CString};
use std::io;
use std::net::IpAddr;
use std::time::Duration;

/// Lo que se espera al DNS: la búsqueda ya ha fallado, y esto es solo para contarlo.
const PLAZO: Duration = Duration::from_secs(3);

/// Lo que contesta el DNS de la conexión sobre un nombre.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Nombre {
    /// Adónde lo manda, si es un alias de otro.
    pub alias: Option<String>,
    /// Sus direcciones.
    pub ips: Vec<IpAddr>,
}

/// Lo que se sabe de un nombre al preguntárselo a la conexión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Nombrada {
    /// Contesta que no existe.
    NoExiste,
    /// No contesta, o lo que falla es la conexión.
    NoSeSabe,
    /// Lo manda a la página de quien la bloquea, o a ningún sitio.
    AUnAviso,
    /// Está ahí.
    En(Vec<IpAddr>),
}

/// Pregunta al DNS de la conexión por `host`. Bloquea: tarda lo que tarde él.
#[must_use]
pub fn preguntar_nombre(host: &str) -> Nombrada {
    match del_sistema(host) {
        Ok(nombre) if es_de_bloqueo(host, &nombre) => Nombrada::AUnAviso,
        Ok(nombre) if nombre.ips.is_empty() => Nombrada::NoSeSabe,
        Ok(nombre) => Nombrada::En(nombre.ips),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Nombrada::NoExiste,
        Err(_) => Nombrada::NoSeSabe,
    }
}

/// A quién se le pregunta: al sistema, o a uno de mentira en las pruebas.
pub(crate) type Dns = fn(&str) -> io::Result<Nombre>;

/// ¿Lleva el DNS a `host` a una página de bloqueo? Si no contesta, no se sabe y se dice que no.
pub(crate) async fn lleva_a_un_bloqueo(host: &str, dns: Dns) -> bool {
    let suyo = host.to_owned();
    let mirar = tokio::task::spawn_blocking(move || dns(&suyo));
    match tokio::time::timeout(PLAZO, mirar).await {
        Ok(Ok(Ok(nombre))) => es_de_bloqueo(host, &nombre),
        _ => false,
    }
}

/// Es de bloqueo si el nombre se ha cambiado por el de un organismo público o por uno que lo dice, o si sus
/// direcciones no son de ningún servidor de Internet.
fn es_de_bloqueo(host: &str, nombre: &Nombre) -> bool {
    let sumidero = !nombre.ips.is_empty()
        && nombre
            .ips
            .iter()
            .all(|ip| ip.is_loopback() || ip.is_unspecified());
    sumidero
        || nombre.alias.as_deref().is_some_and(|alias| {
            let alias = alias.trim_end_matches('.').to_ascii_lowercase();
            !de_un_organismo(&host.to_ascii_lowercase())
                && (de_un_organismo(&alias) || lo_dice(&alias))
        })
}

/// El Ministerio de Cultura, por ejemplo, usa `bloqueadaseccionsegunda.cultura.gob.es`.
fn de_un_organismo(nombre: &str) -> bool {
    let mut partes = nombre.rsplit('.');
    let (ultima, penultima) = (partes.next(), partes.next());
    ultima == Some("gov") || matches!(penultima, Some("gob" | "gov" | "gouv" | "gub"))
}

fn lo_dice(nombre: &str) -> bool {
    nombre
        .split('.')
        .any(|parte| ["bloquead", "blocked"].iter().any(|b| parte.starts_with(b)))
}

/// Pregunta al DNS del sistema, con el alias, que `lookup_host` no da.
pub(crate) fn del_sistema(host: &str) -> io::Result<Nombre> {
    let nombre = CString::new(host)?;
    // SAFETY: `addrinfo` es una estructura de C para la que todo a cero es un valor válido.
    let mut pide: libc::addrinfo = unsafe { std::mem::zeroed() };
    pide.ai_flags = libc::AI_CANONNAME;
    pide.ai_socktype = libc::SOCK_STREAM;
    let mut primera: *mut libc::addrinfo = std::ptr::null_mut();
    // SAFETY: las cadenas y `pide` viven durante la llamada, y `primera` es donde se escribe la lista.
    let fallo = unsafe {
        libc::getaddrinfo(
            nombre.as_ptr(),
            std::ptr::null(),
            &raw const pide,
            &raw mut primera,
        )
    };
    if fallo == libc::EAI_NONAME {
        return Err(io::ErrorKind::NotFound.into());
    }
    if fallo != 0 || primera.is_null() {
        return Err(io::Error::other("el DNS no contesta"));
    }
    let mut hallado = Nombre::default();
    let mut esta = primera;
    // SAFETY: es la lista que acaba de dar `getaddrinfo`, con el siguiente a nulo en la última; cada `ai_addr` es de la
    // familia que dice `ai_family`, y todo se copia antes de soltarla, una sola vez, al final.
    unsafe {
        while let Some(a) = esta.as_ref() {
            if hallado.alias.is_none() && !a.ai_canonname.is_null() {
                hallado.alias = CStr::from_ptr(a.ai_canonname)
                    .to_str()
                    .ok()
                    .filter(|alias| !alias.eq_ignore_ascii_case(host))
                    .map(str::to_owned);
            }
            if !a.ai_addr.is_null() {
                match a.ai_family {
                    libc::AF_INET => {
                        let v4 = a.ai_addr.cast::<libc::sockaddr_in>().read_unaligned();
                        let ip = u32::from_be(v4.sin_addr.s_addr);
                        hallado.ips.push(IpAddr::V4(ip.into()));
                    }
                    libc::AF_INET6 => {
                        let v6 = a.ai_addr.cast::<libc::sockaddr_in6>().read_unaligned();
                        hallado.ips.push(IpAddr::V6(v6.sin6_addr.s6_addr.into()));
                    }
                    _ => {}
                }
            }
            esta = a.ai_next;
        }
        libc::freeaddrinfo(primera);
    }
    Ok(hallado)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(alias: Option<&str>, ip: &str) -> Nombre {
        Nombre {
            alias: alias.map(str::to_owned),
            ips: vec![ip.parse().expect("dirección")],
        }
    }

    #[test]
    fn el_alias_de_un_organismo_o_una_direccion_de_ningun_sitio_son_un_bloqueo() {
        let cultura = Some("bloqueadaseccionsegunda.cultura.gob.es.");
        for nombre in [
            con(cultura, "203.0.113.7"),
            con(Some("blocked.operador.example"), "203.0.113.7"),
            con(None, "0.0.0.0"),
            con(None, "127.0.0.1"),
        ] {
            assert!(es_de_bloqueo("fuente.example", &nombre), "{nombre:?}");
        }
    }

    #[test]
    fn un_alias_corriente_o_la_web_de_un_organismo_no_lo_son() {
        for (host, nombre) in [
            ("fuente.example", con(None, "203.0.113.7")),
            (
                "fuente.example",
                con(Some("fuente.cdn.example"), "203.0.113.7"),
            ),
            ("datos.gob.es", con(Some("web.red.gob.es"), "203.0.113.7")),
            (
                "images-api.nasa.gov",
                con(Some("api.nasa.gov"), "203.0.113.7"),
            ),
            ("fuente.example", Nombre::default()),
        ] {
            assert!(!es_de_bloqueo(host, &nombre), "{host}: {nombre:?}");
        }
    }

    #[tokio::test]
    async fn si_el_dns_no_contesta_no_se_dice_que_este_bloqueada() {
        assert!(
            !lleva_a_un_bloqueo("fuente.example", |_| Err(io::ErrorKind::TimedOut.into())).await
        );
    }

    #[test]
    fn el_del_sistema_da_las_direcciones_de_este_mac() {
        let aqui = del_sistema("localhost").expect("está en /etc/hosts");
        assert!(!aqui.ips.is_empty() && aqui.ips.iter().all(IpAddr::is_loopback));
    }
}
