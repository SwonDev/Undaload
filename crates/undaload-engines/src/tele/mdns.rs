//! Lo justo de mDNS para encontrar aparatos: una pregunta y lo que contestan.
//!
//! Se pregunta desde un puerto cualquiera, y entonces contestan solo a quien pregunta (RFC 6762,
//! 6.7): no hace falta ocupar el puerto que usa macOS ni quedarse oyendo la red.

/// Más nombres que saltos caben en uno de verdad: así una respuesta en bucle se acaba.
const MAX_TROZOS: usize = 64;
/// Una respuesta normal trae menos de diez.
const MAX_REGISTROS: usize = 128;

const PTR: u16 = 12;
const TXT: u16 = 16;
const SRV: u16 = 33;
const A: u16 = 1;

/// Un servicio anunciado, tal como lo cuenta quien contesta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Anuncio {
    /// Nombre propio, sin el del servicio.
    pub(super) nombre: String,
    pub(super) puerto: Option<u16>,
    pub(super) direcciones: Vec<std::net::Ipv4Addr>,
    datos: Vec<(String, String)>,
}

impl Anuncio {
    /// Uno de sus datos: `fn=Salón`.
    pub(super) fn dato(&self, clave: &str) -> Option<&str> {
        self.datos
            .iter()
            .find(|(c, _)| c.eq_ignore_ascii_case(clave))
            .map(|(_, v)| v.as_str())
    }
}

/// La pregunta «¿quién ofrece esto?». `servicio` es de la app: «_googlecast._tcp.local».
pub(super) fn pregunta(servicio: &str) -> Vec<u8> {
    let mut p = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for trozo in servicio.split('.') {
        p.push(trozo.len() as u8);
        p.extend_from_slice(trozo.as_bytes());
    }
    p.push(0);
    p.extend_from_slice(&PTR.to_be_bytes());
    p.extend_from_slice(&1_u16.to_be_bytes());
    p
}

fn dos(datos: &[u8], en: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*datos.get(en)?, *datos.get(en + 1)?]))
}

/// El nombre que empieza en `en`, por trozos, y dónde sigue lo que va detrás.
fn nombre(datos: &[u8], mut en: usize) -> Option<(Vec<String>, usize)> {
    let mut trozos = Vec::new();
    let mut sigue = None;
    for _ in 0..MAX_TROZOS {
        let largo = usize::from(*datos.get(en)?);
        match largo & 0xc0 {
            0 if largo == 0 => return Some((trozos, sigue.unwrap_or(en + 1))),
            0 => {
                let trozo = datos.get(en + 1..en + 1 + largo)?;
                trozos.push(String::from_utf8_lossy(trozo).into_owned());
                en += 1 + largo;
            }
            0xc0 => {
                sigue.get_or_insert(en + 2);
                en = usize::from(dos(datos, en)? & 0x3fff);
            }
            _ => return None,
        }
    }
    None
}

fn igual(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// Los de `servicio` que hay en una respuesta. De lo que no se entienda no sale nada.
pub(super) fn leer(datos: &[u8], servicio: &str) -> Vec<Anuncio> {
    leer_todo(datos, servicio).unwrap_or_default()
}

fn leer_todo(datos: &[u8], servicio: &str) -> Option<Vec<Anuncio>> {
    // Solo respuestas: lo que otros preguntan no cuenta.
    if datos.get(2)? & 0x80 == 0 {
        return None;
    }
    let servicio: Vec<String> = servicio.split('.').map(str::to_owned).collect();
    let mut en = 12;
    for _ in 0..dos(datos, 4)? {
        en = nombre(datos, en)?.1 + 4;
    }
    let hay = [6, 8, 10]
        .iter()
        .map(|i| dos(datos, *i).map(usize::from))
        .sum::<Option<usize>>()?;
    let mut anuncios: Vec<(Vec<String>, Option<Vec<String>>, Anuncio)> = Vec::new();
    let mut direcciones = Vec::new();
    for _ in 0..hay.min(MAX_REGISTROS) {
        // Una respuesta cortada vale hasta donde llega.
        let Some((de, sigue)) = nombre(datos, en) else {
            break;
        };
        let (Some(tipo), Some(largo)) = (dos(datos, sigue), dos(datos, sigue + 8)) else {
            break;
        };
        let dentro = sigue + 10;
        en = dentro + usize::from(largo);
        let Some(contenido) = datos.get(dentro..en) else {
            break;
        };
        let quien = match tipo {
            PTR if igual(&de, &servicio) => nombre(datos, dentro).map(|(n, _)| n),
            SRV | TXT => Some(de.clone()),
            A => {
                if let Ok(ip) = <[u8; 4]>::try_from(contenido) {
                    direcciones.push((de, ip.into()));
                }
                None
            }
            _ => None,
        };
        let Some(quien) = quien.filter(|q| {
            q.len() == servicio.len() + 1 && igual(&q[1..], &servicio) && !q[0].is_empty()
        }) else {
            continue;
        };
        let i = anuncios
            .iter()
            .position(|(n, ..)| igual(n, &quien))
            .unwrap_or_else(|| {
                let anuncio = Anuncio {
                    nombre: quien[0].clone(),
                    ..Anuncio::default()
                };
                anuncios.push((quien, None, anuncio));
                anuncios.len() - 1
            });
        let (_, equipo, anuncio) = &mut anuncios[i];
        match tipo {
            SRV => {
                anuncio.puerto = dos(contenido, 4);
                *equipo = nombre(datos, dentro + 6).map(|(n, _)| n);
            }
            TXT => anuncio.datos = pares(contenido),
            _ => {}
        }
    }
    Some(
        anuncios
            .into_iter()
            .map(|(_, equipo, mut a)| {
                a.direcciones = direcciones
                    .iter()
                    .filter(|(de, _)| equipo.as_ref().is_some_and(|e| igual(e, de)))
                    .map(|(_, ip)| *ip)
                    .collect();
                a
            })
            .collect(),
    )
}

fn pares(mut datos: &[u8]) -> Vec<(String, String)> {
    let mut pares = Vec::new();
    while let Some((largo, resto)) = datos.split_first() {
        let Some((este, sigue)) = resto.split_at_checked(usize::from(*largo)) else {
            break;
        };
        datos = sigue;
        if let Some((clave, valor)) = String::from_utf8_lossy(este).split_once('=') {
            pares.push((clave.to_owned(), valor.to_owned()));
        }
    }
    pares
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAST: &str = "_googlecast._tcp.local";

    fn escrito(nombre: &str) -> Vec<u8> {
        let mut p: Vec<u8> = Vec::new();
        for trozo in nombre.split('.') {
            p.push(trozo.len() as u8);
            p.extend_from_slice(trozo.as_bytes());
        }
        p.push(0);
        p
    }

    fn registro(de: &[u8], tipo: u16, contenido: &[u8]) -> Vec<u8> {
        let mut r = de.to_vec();
        r.extend_from_slice(&tipo.to_be_bytes());
        r.extend_from_slice(&[0x80, 1, 0, 0, 0, 120]);
        r.extend_from_slice(&(contenido.len() as u16).to_be_bytes());
        r.extend_from_slice(contenido);
        r
    }

    /// Como la de un Chromecast: el servicio en la respuesta y lo demás, con punteros, detrás.
    fn respuesta() -> Vec<u8> {
        let mut p = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 3];
        let servicio = p.len();
        p.extend(escrito(CAST));
        p.extend_from_slice(&PTR.to_be_bytes());
        p.extend_from_slice(&[0, 1, 0, 0, 0, 120]);
        let mut suyo = vec![5];
        suyo.extend_from_slice(b"cc-01");
        suyo.extend_from_slice(&[0xc0, servicio as u8]);
        p.extend_from_slice(&(suyo.len() as u16).to_be_bytes());
        let el = [0xc0, p.len() as u8];
        p.extend(suyo);
        let mut txt = Vec::new();
        for d in ["id=ab12", "fn=Salón", "md=Chromecast Ultra", "ca=4101"] {
            txt.push(d.len() as u8);
            txt.extend_from_slice(d.as_bytes());
        }
        p.extend(registro(&el, TXT, &txt));
        let mut srv = vec![0, 0, 0, 0, 0x1f, 0x49];
        srv.extend(escrito("equipo.local"));
        p.extend(registro(&el, SRV, &srv));
        p.extend(registro(&escrito("equipo.local"), A, &[192, 168, 1, 7]));
        p
    }

    #[test]
    fn se_entiende_lo_que_contesta_un_chromecast() {
        let leidos = leer(&respuesta(), CAST);
        assert_eq!(leidos.len(), 1);
        let a = &leidos[0];
        assert_eq!((a.nombre.as_str(), a.puerto), ("cc-01", Some(8009)));
        assert_eq!(a.dato("fn"), Some("Salón"));
        assert_eq!(a.dato("MD"), Some("Chromecast Ultra"));
        assert_eq!(a.direcciones, [std::net::Ipv4Addr::new(192, 168, 1, 7)]);
        assert_eq!(leer(&respuesta(), "_airplay._tcp.local"), []);
    }

    #[test]
    fn cortada_en_cualquier_sitio_o_en_bucle_no_rompe_nada() {
        let entera = respuesta();
        for corte in 0..entera.len() {
            let _ = leer(&entera[..corte], CAST);
        }
        for i in 0..entera.len() {
            for con in [0, 0x3f, 0x40, 0xc0, 0xff] {
                let mut rota = entera.clone();
                rota[i] = con;
                let _ = leer(&rota, CAST);
            }
        }
        // Un nombre que apunta a sí mismo.
        let bucle = [0, 0, 0x84, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xc0, 12, 0, 0];
        assert_eq!(leer(&bucle, CAST), []);
    }

    #[test]
    fn la_pregunta_es_la_que_se_espera() {
        let p = pregunta(CAST);
        assert_eq!(&p[..12], [0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&p[12..24], b"\x0b_googlecast");
        assert_eq!(&p[p.len() - 5..], [0, 0, 12, 0, 1]);
        assert_eq!(leer(&p, CAST), [], "una pregunta no es una respuesta");
    }
}
