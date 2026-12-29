//! Las casillas de una copia rellenada. PDFKit, al marcar una, le quita el dibujo que tenía sin marcar y la guarda como si no
//! lo estuviera, así que no se le pide: se deja una señal en cada una y aquí se cambia donde está, al final del archivo, que
//! es como el formato manda corregir algo sin rehacerlo.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::ops::Range;

/// La clave con la que se señala una casilla. No sale en la copia.
pub(super) const SENAL: &str = "/UndaloadCasilla";
const MAX_HONDO: u8 = 32;

/// Lo que cambia de cada objeto, por su número: una clave y su valor nuevo o, sin él, que se quita.
type Cambios<'a> = BTreeMap<usize, Vec<(&'a [u8], Option<Vec<u8>>)>>;

/// Pone cada casilla señalada como `estados` dice: marcada, o no. La señal es `/x` y su número en la lista. Nada, si el archivo
/// no está escrito como los de PDFKit.
pub(super) fn poner(mut pdf: Vec<u8>, estados: &[bool]) -> Option<Vec<u8>> {
    let tabla = Tabla::de(&pdf)?;
    let mut cambios: Cambios<'_> = BTreeMap::new();
    let mut puestas = 0;
    let senal = SENAL.as_bytes();
    let mut desde = 0;
    while let Some(i) = halla(&pdf[desde..], senal).map(|i| desde + i) {
        desde = i + senal.len();
        let cual = tabla.objeto_en(i)?;
        let d = tabla.objeto(&pdf, cual)?;
        let claves = claves(d)?;
        let de = |clave: &[u8]| valor(d, &claves, clave);
        let numero = std::str::from_utf8(de(senal)?).ok()?.strip_prefix("/x")?;
        let marcada = *estados.get(numero.parse::<usize>().ok()?)?;
        puestas += 1;
        let suyo = if marcada {
            como_se_llama(de(b"/AP")?)?
        } else {
            b"/Off".to_vec()
        };
        let mios = cambios.entry(cual).or_default();
        mios.push((senal, None));
        mios.push((b"/AS", Some(suyo.clone())));
        // Lo que vale va en el campo, que es ella misma o, si es una de varias, quien las reúne.
        let padre = de(b"/Parent").and_then(referencia);
        let campo = match padre.filter(|_| de(b"/T").is_none()) {
            Some(padre) => {
                mios.push((b"/V", None));
                cambios.entry(padre).or_default()
            }
            None => mios,
        };
        // De las que van juntas, manda la marcada.
        if marcada
            || !campo
                .iter()
                .any(|(clave, v)| *clave == b"/V" && v.is_some())
        {
            campo.retain(|(clave, _)| *clave != b"/V");
            campo.push((b"/V", Some(suyo)));
        }
    }
    if puestas != estados.len() {
        return None;
    }
    let mut detras = Vec::new();
    let mut sitios = Vec::new();
    for (cual, cambios) in &cambios {
        sitios.push((*cual, pdf.len() + detras.len() + 1));
        let nuevo = cambiado(tabla.objeto(&pdf, *cual)?, cambios)?;
        write!(detras, "\n{cual} 0 obj\n").ok()?;
        detras.extend(nuevo);
        detras.extend(b"\nendobj\n");
    }
    let aqui = pdf.len() + detras.len();
    detras.extend(b"xref\n");
    for (cual, sitio) in sitios {
        write!(detras, "{cual} 1\n{sitio:010} 00000 n \n").ok()?;
    }
    let antes = tabla.donde.to_string().into_bytes();
    detras.extend(b"trailer\n");
    detras.extend(cambiado(
        &pdf[tabla.cola.clone()],
        &[(b"/Prev", Some(antes))],
    )?);
    write!(detras, "\nstartxref\n{aqui}\n%%EOF\n").ok()?;
    pdf.extend(detras);
    Some(pdf)
}

/// Dónde está cada objeto, según la tabla del final.
struct Tabla {
    donde: usize,
    /// Por número.
    sitios: Vec<usize>,
    /// Por sitio, con su número.
    en_orden: Vec<(usize, usize)>,
    /// El diccionario del final.
    cola: Range<usize>,
}

impl Tabla {
    fn de(pdf: &[u8]) -> Option<Self> {
        const FIN: &[u8] = b"startxref";
        let fin = pdf.windows(FIN.len()).rposition(|v| v == FIN)?;
        let mut palabras = pdf[fin + FIN.len()..].split(u8::is_ascii_whitespace);
        let donde: usize = numero(palabras.find(|p| !p.is_empty())?)?;
        let tabla = pdf.get(donde..fin)?;
        let corta = halla(tabla, b"trailer")?;
        let mut suyas = tabla[..corta]
            .split(u8::is_ascii_whitespace)
            .filter(|p| !p.is_empty());
        // Una sola tanda desde el cero: así la escribe.
        if suyas.next()? != b"xref" || suyas.next()? != b"0" {
            return None;
        }
        let cuantos: usize = numero(suyas.next()?)?;
        let mut sitios = Vec::new();
        for _ in 0..cuantos {
            let sitio = numero(suyas.next()?)?;
            let (_, vale) = (suyas.next()?, suyas.next()?);
            sitios.push(if vale == b"n" { sitio } else { usize::MAX });
        }
        let mut en_orden: Vec<_> = sitios.iter().copied().zip(0..).collect();
        en_orden.retain(|(sitio, _)| *sitio < donde);
        en_orden.sort_unstable();
        let desde = donde + corta + b"trailer".len();
        let desde = desde + halla(&pdf[desde..fin], b"<<")?;
        Some(Self {
            donde,
            sitios,
            en_orden,
            cola: desde..acaba(pdf, desde, 0)?,
        })
    }

    /// Qué objeto hay en esa posición del archivo.
    fn objeto_en(&self, i: usize) -> Option<usize> {
        let antes = self.en_orden.partition_point(|(sitio, _)| *sitio <= i);
        Some(self.en_orden.get(antes.checked_sub(1)?)?.1)
    }

    /// El diccionario de un objeto, sin lo que lo rodea.
    fn objeto<'a>(&self, pdf: &'a [u8], cual: usize) -> Option<&'a [u8]> {
        let suyo = *self.sitios.get(cual)?;
        let cabeza = pdf.get(suyo..self.donde)?;
        let abre = halla(cabeza.get(..40).unwrap_or(cabeza), b"obj")? + 3;
        let desde = suyo
            + abre
            + cabeza[abre..]
                .iter()
                .position(|c| !c.is_ascii_whitespace())?;
        pdf[desde..].starts_with(b"<<").then_some(())?;
        Some(&pdf[desde..acaba(pdf, desde, 0)?])
    }
}

fn halla(b: &[u8], que: &[u8]) -> Option<usize> {
    b.windows(que.len()).position(|v| v == que)
}

fn numero(b: &[u8]) -> Option<usize> {
    std::str::from_utf8(b).ok()?.parse().ok()
}

/// «12 0 R».
fn referencia(b: &[u8]) -> Option<usize> {
    let mut p = b.split(u8::is_ascii_whitespace).filter(|p| !p.is_empty());
    let cual = numero(p.next()?)?;
    (p.next()? == b"0" && p.next()? == b"R" && p.next().is_none()).then_some(cual)
}

/// El nombre que lleva marcada: el dibujo suyo que no es el de sin marcar.
fn como_se_llama(dibujos: &[u8]) -> Option<Vec<u8>> {
    let normal = valor(dibujos, &claves(dibujos)?, b"/N")?;
    let suyas = claves(normal)?;
    let nombre = |(clave, _): &(Range<usize>, Range<usize>)| &normal[clave.clone()];
    let hay = suyas.iter().map(nombre).find(|n| *n != b"/Off");
    hay.map(<[u8]>::to_vec)
}

const fn separa(c: u8) -> bool {
    c.is_ascii_whitespace() || c == 0 || matches!(c, b'/' | b'<' | b'>' | b'[' | b']' | b'(' | b')')
}

fn sin_huecos(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(|c| c.is_ascii_whitespace() || *c == 0) {
        i += 1;
    }
    i
}

/// Dónde acaba lo que empieza en `i`.
fn acaba(b: &[u8], i: usize, hondo: u8) -> Option<usize> {
    if hondo > MAX_HONDO {
        return None;
    }
    match b.get(i)? {
        b'(' => {
            let (mut j, mut dentro) = (i, 0_usize);
            loop {
                match b.get(j)? {
                    b'\\' => j += 1,
                    b'(' => dentro += 1,
                    b')' => dentro -= 1,
                    _ => {}
                }
                j += 1;
                if dentro == 0 {
                    return Some(j);
                }
            }
        }
        b'<' if b.get(i + 1) != Some(&b'<') => {
            Some(i + b[i..].iter().position(|c| *c == b'>')? + 1)
        }
        abre @ (b'<' | b'[') => {
            let (mide, cierra): (usize, &[u8]) = if *abre == b'[' { (1, b"]") } else { (2, b">>") };
            let mut j = sin_huecos(b, i + mide);
            while !b[j..].starts_with(cierra) {
                j = sin_huecos(b, acaba(b, j, hondo + 1)?);
            }
            Some(j + cierra.len())
        }
        b'/' => Some(palabra(b, i + 1)),
        c if separa(*c) => None,
        _ => {
            // Un número puede ser el principio de «12 0 R».
            let una = palabra(b, i);
            let mut j = una;
            for _ in 0..2 {
                j = palabra(b, sin_huecos(b, j));
            }
            Some(if referencia(&b[i..j]).is_some() {
                j
            } else {
                una
            })
        }
    }
}

fn palabra(b: &[u8], i: usize) -> usize {
    i + b[i..].iter().take_while(|c| !separa(**c)).count()
}

/// Las claves de un diccionario, con el sitio de cada una y el de su valor.
fn claves(d: &[u8]) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    d.starts_with(b"<<").then_some(())?;
    let mut hay = Vec::new();
    let mut i = sin_huecos(d, 2);
    while !d[i..].starts_with(b">>") {
        if d.get(i) != Some(&b'/') {
            return None;
        }
        let clave = i..palabra(d, i + 1);
        let desde = sin_huecos(d, clave.end);
        let suyo = desde..acaba(d, desde, 0)?;
        i = sin_huecos(d, suyo.end);
        hay.push((clave, suyo));
    }
    Some(hay)
}

fn valor<'a>(
    d: &'a [u8],
    claves: &[(Range<usize>, Range<usize>)],
    clave: &[u8],
) -> Option<&'a [u8]> {
    let suya = claves.iter().find(|(k, _)| &d[k.clone()] == clave)?;
    Some(&d[suya.1.clone()])
}

/// El diccionario con esas claves cambiadas, o sin ellas.
fn cambiado(d: &[u8], cambios: &[(&[u8], Option<Vec<u8>>)]) -> Option<Vec<u8>> {
    let mut nuevo = b"<<".to_vec();
    for (clave, suyo) in claves(d)? {
        if cambios.iter().all(|(cual, _)| *cual != &d[clave.clone()]) {
            nuevo.push(b' ');
            nuevo.extend(&d[clave]);
            nuevo.push(b' ');
            nuevo.extend(&d[suyo]);
        }
    }
    for (clave, suyo) in cambios {
        if let Some(suyo) = suyo {
            nuevo.push(b' ');
            nuevo.extend(*clave);
            nuevo.push(b' ');
            nuevo.extend(suyo);
        }
    }
    nuevo.extend(b" >>");
    Some(nuevo)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn pdf(objetos: &[&str]) -> Vec<u8> {
        let mut b = b"%PDF-1.7\n".to_vec();
        let mut sitios = Vec::new();
        for (i, o) in objetos.iter().enumerate() {
            sitios.push(b.len());
            b.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let tabla = b.len();
        b.extend(format!("xref\n0 {}\n0000000000 65535 f \n", sitios.len() + 1).bytes());
        for s in sitios {
            b.extend(format!("{s:010} 00000 n \n").bytes());
        }
        b.extend(
            format!("trailer\n<< /Root 1 0 R /Size 9 >>\nstartxref\n{tabla}\n%%EOF\n").bytes(),
        );
        b
    }

    #[test]
    fn la_marcada_se_llama_como_su_dibujo_y_lo_dice_su_campo() {
        let antes = pdf(&[
            "<< /Type /Catalog >>",
            "<< /T (a \\) >> \\( ) /UndaloadCasilla /x0 /AS /Off /V /Off /AP << /N << /Off 8 0 R /S#ED 7 0 R >> >> >>",
            "<< /T (talla) /Kids [ 4 0 R 5 0 R ] /V /Off >>",
            "<< /Parent 3 0 R /AS /Off /UndaloadCasilla /x1 /AP << /N << /P 7 0 R >> >> >>",
            "<< /Parent 3 0 R /AS /G /UndaloadCasilla /x2 /AP << /N << /G 7 0 R >> >> >>",
        ]);
        let sale = poner(antes.clone(), &[true, true, false]).expect("se entiende");
        assert!(sale.starts_with(&antes), "lo de antes sigue como estaba");
        let detras = String::from_utf8(sale[antes.len()..].to_vec()).expect("letras");
        let objeto = |n: usize| {
            let i = detras.find(&format!("\n{n} 0 obj")).expect("cambiado");
            detras[i..].split("endobj").next().expect("acaba")
        };
        assert!(objeto(2).contains("/AS /S#ED /V /S#ED"), "{detras}");
        assert!(objeto(3).contains("/V /P"), "manda la marcada: {detras}");
        assert!(objeto(3).contains("/T (talla)") && !objeto(4).contains("/V"));
        assert!(objeto(4).contains("/AS /P") && objeto(5).contains("/AS /Off"));
        assert!(!detras.contains("Undaload") && detras.contains("/Prev "));
        // Cada sitio de la tabla nueva cae en su objeto.
        let t = Tabla::de(&antes).expect("tabla");
        assert_eq!(t.objeto(&antes, 1), Some(&b"<< /Type /Catalog >>"[..]));
        for linea in detras.split("xref\n").nth(1).expect("tabla").split('\n') {
            if let Some(sitio) = linea.strip_suffix(" 00000 n ") {
                let sitio: usize = sitio.parse().expect("número");
                assert!(
                    sale[sitio..].starts_with(b"2 0 obj")
                        || sale[sitio + 1..].starts_with(b" 0 obj")
                );
            }
        }
    }

    #[test]
    fn lo_que_no_se_entiende_no_se_escribe() {
        let bien = pdf(&["<< /UndaloadCasilla /x0 /AP << /N << /A 2 0 R >> >> >>"]);
        assert!(poner(bien.clone(), &[true]).is_some());
        // Falta una, o sobra.
        assert!(poner(bien.clone(), &[true, true]).is_none());
        assert!(poner(bien.clone(), &[]).is_none());
        assert!(poner(b"nada".to_vec(), &[]).is_none());
        for corta in 0..halla(&bien, b"startxref").expect("acaba") {
            assert!(poner(bien[..corta].to_vec(), &[true]).is_none());
        }
        let honda = format!("<< /UndaloadCasilla /x0 /AP {} >>", "[".repeat(5000));
        assert!(poner(pdf(&[&honda]), &[true]).is_none());
    }
}
