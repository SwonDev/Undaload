//! Citas (ICS) y contactos (VCF). Se enseñan; añadirlos al Calendario o a Contactos es cosa de la persona.

use crate::fichas::{Ficha, miles, recortado};

const MAX_COSAS: usize = 20_000;

/// Una línea con su nombre, sus señas y lo que vale.
struct Linea {
    nombre: String,
    senas: String,
    valor: String,
}

/// Junta las líneas partidas y separa cada una.
fn lineas(contenido: &str) -> Vec<Linea> {
    let mut enteras: Vec<String> = Vec::new();
    for l in contenido.lines() {
        let sigue = l.starts_with([' ', '\t']);
        match enteras.last_mut() {
            Some(anterior) if sigue => anterior.push_str(&l[1..]),
            // En los contactos de móviles antiguos una línea sigue si la anterior acaba en «=».
            Some(anterior)
                if anterior.ends_with('=')
                    && anterior.to_ascii_uppercase().contains("QUOTED-PRINTABLE") =>
            {
                anterior.pop();
                anterior.push_str(l);
            }
            _ => enteras.push(l.to_owned()),
        }
    }
    enteras
        .iter()
        .filter_map(|l| {
            let (cabeza, valor) = partir(l)?;
            let (nombre, senas) = cabeza.split_once(';').unwrap_or((cabeza, ""));
            // «item1.EMAIL»: el grupo no dice nada.
            let nombre = nombre.rsplit('.').next().unwrap_or(nombre);
            let senas = senas.to_ascii_uppercase();
            let valor = if senas.contains("QUOTED-PRINTABLE") {
                de_imprenta(valor)
            } else {
                valor.to_owned()
            };
            Some(Linea {
                nombre: nombre.to_ascii_uppercase(),
                senas,
                valor,
            })
        })
        .collect()
}

/// Por los dos puntos que no van entre comillas.
fn partir(linea: &str) -> Option<(&str, &str)> {
    let mut dentro = false;
    let donde = linea.find(|c| {
        dentro ^= c == '"';
        c == ':' && !dentro
    })?;
    Some((&linea[..donde], &linea[donde + 1..]))
}

fn de_imprenta(valor: &str) -> String {
    let b = valor.as_bytes();
    let mut sale = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let par = (b[i] == b'=')
            .then(|| valor.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        sale.push(par.unwrap_or(b[i]));
        i += if par.is_some() { 3 } else { 1 };
    }
    crate::texto::descifrar(&sale).0
}

/// Quita las barras con las que se escriben las comas y los saltos.
fn limpio(valor: &str) -> String {
    let mut sale = String::with_capacity(valor.len());
    let mut letras = valor.chars();
    while let Some(c) = letras.next() {
        match c {
            '\\' => match letras.next() {
                Some('n' | 'N') => sale.push(' '),
                Some(otra) => sale.push(otra),
                None => {}
            },
            c => sale.push(c),
        }
    }
    recortado(&sale)
}

/// «20270112T103000Z» es «12 ene 2027, 10:30 (hora universal)».
fn cuando(l: &Linea) -> String {
    let cifras: String = l.valor.chars().filter(char::is_ascii_digit).collect();
    let numero = |de: usize, a: usize| cifras.get(de..a).and_then(|n| n.parse::<i64>().ok());
    let (Some(ano), Some(mes), Some(dia)) = (numero(0, 4), numero(4, 6), numero(6, 8)) else {
        return recortado(&l.valor);
    };
    let Some(mes) = usize::try_from(mes).ok().filter(|m| (1..=12).contains(m)) else {
        return recortado(&l.valor);
    };
    let mut dicho = undaload_idioma::fecha(ano, mes, dia);
    if let (Some(h), Some(m)) = (cifras.get(8..10), cifras.get(10..12)) {
        dicho.push_str(&format!(", {h}:{m}"));
        if l.valor.ends_with('Z') {
            dicho.push_str(t!(" (hora universal)"));
        } else if let Some(zona) = l.senas.split("TZID=").nth(1) {
            let zona = zona.split(';').next().unwrap_or_default();
            // «EUROPE/MADRID», que ya va en mayúsculas: se dice la ciudad.
            let ciudad = zona
                .trim_matches('"')
                .rsplit('/')
                .next()
                .unwrap_or_default();
            if !ciudad.is_empty() {
                let ciudad = ciudad.to_lowercase().replace('_', " ");
                dicho.push_str(&tf!(" (hora de {})", mayuscula(&ciudad)));
            }
        }
    }
    dicho
}

fn mayuscula(texto: &str) -> String {
    let mut letras = texto.chars();
    letras.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(letras).collect::<String>()
    })
}

/// Cada cuánto se repite, con palabras.
fn repite(regla: &str) -> String {
    let de = |clave: &str| {
        regla
            .split(';')
            .find_map(|p| p.strip_prefix(clave)?.strip_prefix('='))
    };
    let cada: u32 = de("INTERVAL").and_then(|n| n.parse().ok()).unwrap_or(1);
    let (una, varias) = match de("FREQ") {
        Some("DAILY") => (t!("cada día"), t!("días")),
        Some("WEEKLY") => (t!("cada semana"), t!("semanas")),
        Some("MONTHLY") => (t!("cada mes"), t!("meses")),
        Some("YEARLY") => (t!("cada año"), t!("años")),
        _ => return recortado(regla),
    };
    let mut dicho = if cada > 1 {
        tf!("cada {cada} {varias}")
    } else {
        una.to_owned()
    };
    if let Some(n) = de("COUNT") {
        dicho.push_str(&tf!(", {n} veces"));
    }
    mayuscula(&dicho)
}

/// Lo de una cita o un contacto: su título, lo que se dice de él, y con qué se ordena.
struct Cosa {
    titulo: String,
    orden: String,
    corto: String,
    datos: Vec<(&'static str, String)>,
}

/// Lo que hay entre cada `BEGIN` y su `END`, sin lo que lleven dentro las alarmas.
fn trozos<'a>(lineas: &'a [Linea], de: &[&str]) -> Vec<&'a [Linea]> {
    let mut hay = Vec::new();
    let mut desde = None;
    for (i, l) in lineas.iter().enumerate() {
        let suyo = || de.iter().any(|d| l.valor.trim().eq_ignore_ascii_case(d));
        if l.nombre == "BEGIN" && suyo() {
            desde = Some(i + 1);
        } else if l.nombre == "END" && suyo() {
            hay.extend(desde.take().map(|d| &lineas[d..i]));
        }
        if hay.len() >= MAX_COSAS {
            return hay;
        }
    }
    // Cortado a la mitad: lo último que se llegó a escribir también vale.
    hay.extend(desde.map(|d| &lineas[d..]).filter(|t| !t.is_empty()));
    hay
}

pub(crate) fn citas(contenido: &str) -> Option<Ficha> {
    let lineas = lineas(contenido);
    let cosas = trozos(&lineas, &["VEVENT", "VTODO", "VJOURNAL"])
        .into_iter()
        .map(|suyas| {
            let hasta = suyas
                .iter()
                .position(|l| l.nombre == "BEGIN")
                .unwrap_or(suyas.len());
            let suyas = &suyas[..hasta];
            let de = |n: &str| suyas.iter().find(|l| l.nombre == n);
            let empieza = de("DTSTART").or_else(|| de("DUE"));
            let mut datos = Vec::new();
            let mut poner = |nombre, valor: Option<String>| {
                datos.extend(valor.filter(|v| !v.is_empty()).map(|v| (nombre, v)));
            };
            poner(t!("Empieza"), de("DTSTART").map(cuando));
            poner(t!("Acaba"), de("DTEND").or_else(|| de("DUE")).map(cuando));
            poner(t!("Se repite"), de("RRULE").map(|l| repite(&l.valor)));
            poner(t!("Sitio"), de("LOCATION").map(|l| limpio(&l.valor)));
            poner(t!("Quién invita"), de("ORGANIZER").map(persona));
            let invitados = suyas.iter().filter(|l| l.nombre == "ATTENDEE").count();
            poner(
                t!("Invitados"),
                (invitados > 0).then(|| invitados.to_string()),
            );
            poner(t!("Notas"), de("DESCRIPTION").map(|l| limpio(&l.valor)));
            Cosa {
                titulo: de("SUMMARY")
                    .map(|l| limpio(&l.valor))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| t!("Sin título").to_owned()),
                orden: empieza.map(|l| l.valor.clone()).unwrap_or_default(),
                corto: empieza.map(cuando).unwrap_or_default(),
                datos,
            }
        })
        .collect();
    let nombre = lineas
        .iter()
        .find(|l| l.nombre == "X-WR-CALNAME")
        .map(|l| limpio(&l.valor));
    ficha(t!("Calendario"), t!("Citas"), nombre, cosas)
}

/// «CN=Ana:mailto:ana@…» es Ana.
fn persona(l: &Linea) -> String {
    let correo = l
        .valor
        .trim_start_matches("mailto:")
        .trim_start_matches("MAILTO:");
    recortado(correo)
}

pub(crate) fn contactos(contenido: &str) -> Option<Ficha> {
    let lineas = lineas(contenido);
    let cosas = trozos(&lineas, &["VCARD"])
        .into_iter()
        .map(|suyas| {
            let de = |n: &str| {
                suyas
                    .iter()
                    .filter(|l| l.nombre == n)
                    .map(|l| limpio(&l.valor))
                    .find(|v| !v.trim_matches([';', ' ']).is_empty())
            };
            // Apellidos;nombre;segundo;tratamiento.
            let partido = de("N").map(|n| {
                let p: Vec<&str> = n.split(';').collect();
                let en = |i: usize| p.get(i).copied().unwrap_or_default();
                recortado(&format!("{} {} {}", en(1), en(2), en(0)))
            });
            let titulo = de("FN")
                .or(partido)
                .or_else(|| de("ORG"))
                .unwrap_or_else(|| t!("Sin nombre").to_owned());
            let mut datos = Vec::new();
            for l in suyas {
                let nombre = match l.nombre.as_str() {
                    "TEL" => t!("Teléfono"),
                    "EMAIL" => t!("Correo"),
                    "ORG" => t!("Empresa"),
                    "TITLE" => t!("Cargo"),
                    "ADR" => t!("Dirección"),
                    "URL" => t!("Web"),
                    "BDAY" => t!("Cumpleaños"),
                    "NOTE" => t!("Notas"),
                    _ => continue,
                };
                let valor = match l.nombre.as_str() {
                    "BDAY" => cuando(l),
                    "ADR" | "ORG" => {
                        let limpio = limpio(&l.valor);
                        let partes = limpio.split(';').map(str::trim);
                        partes
                            .filter(|p| !p.is_empty())
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                    _ => limpio(&l.valor),
                };
                if !valor.is_empty() && datos.len() < 64 {
                    datos.push((nombre, valor));
                }
            }
            let corto = [t!("Teléfono"), t!("Correo")]
                .iter()
                .find_map(|n| datos.iter().find(|(d, _)| d == n))
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            Cosa {
                orden: titulo.to_lowercase(),
                titulo,
                corto,
                datos,
            }
        })
        .collect();
    ficha(t!("Contactos"), t!("Personas"), None, cosas)
}

fn ficha(
    tipo: &str,
    de_la_lista: &str,
    nombre: Option<String>,
    mut cosas: Vec<Cosa>,
) -> Option<Ficha> {
    if cosas.is_empty() {
        return None;
    }
    cosas.sort_by(|a, b| a.orden.cmp(&b.orden));
    let mut f = Ficha::nueva(tipo);
    f.titulo = nombre.filter(|n| !n.is_empty());
    if let [sola] = &cosas[..] {
        f.titulo = Some(sola.titulo.clone());
        for (nombre, valor) in &sola.datos {
            f.dato(nombre, valor.clone());
        }
        return Some(f);
    }
    f.dato(de_la_lista, miles(cosas.len() as u64));
    f.de_la_lista = de_la_lista.to_owned();
    for c in cosas {
        f.en_lista(c.titulo, c.corto);
    }
    Some(f)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_cita_se_entera_de_cuando_y_donde() {
        let f = citas(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Marea\\, la\r\n  viva\r\nDTSTART;TZID=Europe/Madrid:20270112T103000\r\n\
             LOCATION:Muros\r\nRRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=5\r\nBEGIN:VALARM\r\nDESCRIPTION:no\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        )
        .expect("una cita");
        assert_eq!(f.titulo.as_deref(), Some("Marea, la viva"));
        let dicho: Vec<_> = f.datos.iter().map(|d| d.valor.as_str()).collect();
        assert_eq!(
            dicho,
            [
                "12 ene 2027, 10:30 (hora de Madrid)",
                "Cada 2 semanas, 5 veces",
                "Muros"
            ]
        );
    }

    #[test]
    fn los_contactos_salen_por_orden_y_con_sus_tildes() {
        let f = contactos(
            "BEGIN:VCARD\nVERSION:2.1\nN;ENCODING=QUOTED-PRINTABLE;CHARSET=UTF-8:P=C3=A9rez;Zo=C3=A9;;;\nTEL;CELL:600 000 000\nEND:VCARD\n\
             BEGIN:VCARD\nVERSION:3.0\nFN:Ana\nEMAIL:ana@ejemplo.invalid\nEND:VCARD\n",
        )
        .expect("contactos");
        let dicho: Vec<_> = f
            .lista
            .iter()
            .map(|d| (d.nombre.as_str(), d.valor.as_str()))
            .collect();
        assert_eq!(
            dicho,
            [("Ana", "ana@ejemplo.invalid"), ("Zoé Pérez", "600 000 000")]
        );
        assert!(contactos("nada").is_none());
    }
}
