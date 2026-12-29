//! Horas y fechas, echando la cuenta. De memoria, Oslo iba seis horas por delante de Madrid.

use serde::Deserialize;
use undaload_brain::agente::cerebro::Llamada;
use undaload_sistema::calendario;

use super::Hace;

const UN_DIA: i64 = 86_400;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pide {
    zona: String,
    fecha: String,
    mas: i64,
    unidad: String,
}

pub(super) fn hacer(l: &Llamada) -> Option<Hace> {
    (l.nombre == "horas_y_fechas").then(|| {
        let p: Pide = serde_json::from_str(&l.argumentos).unwrap_or_default();
        Hace::Sabe(contar(&p, crate::consultor::ahora()))
    })
}

fn contar(p: &Pide, ahora: i64) -> String {
    let aqui = calendario::en_la_hora_de_aqui(ahora);
    let mut dice = vec![format!("Here it is {}.", momento(aqui))];
    let zona = p.zona.trim();
    if !zona.is_empty() {
        dice.push(match calendario::desfase(zona, ahora) {
            Some(suyo) => en_otra_parte(zona, ahora + suyo, aqui),
            None => format!(
                "There is no time zone called \"{zona}\": use its IANA name, like America/Bogota."
            ),
        });
    }
    let hoy = aqui.div_euclid(UN_DIA);
    let desde = if p.fecha.trim().is_empty() {
        Some(hoy)
    } else {
        leer(p.fecha.trim())
    };
    match desde {
        None => dice.push(format!(
            "\"{}\" is not a date: write it as 2027-03-14.",
            p.fecha.trim()
        )),
        Some(_) if p.fecha.trim().is_empty() && p.mas == 0 => {}
        Some(desde) => match sumar(desde, p.mas, p.unidad.trim()) {
            Some(d) => dice.push(format!("{} is {}.", dia(d), lejos(d - hoy))),
            None => dice.push("That date cannot be worked out.".to_owned()),
        },
    }
    dice.join(" ")
}

fn momento(local: i64) -> String {
    let minutos = local.rem_euclid(UN_DIA) / 60;
    format!(
        "{}, {:02}:{:02}",
        dia(local.div_euclid(UN_DIA)),
        minutos / 60,
        minutos % 60
    )
}

fn en_otra_parte(zona: &str, alli: i64, aqui: i64) -> String {
    let minutos = (alli - aqui) / 60;
    let (h, m) = (minutos.abs() / 60, minutos.abs() % 60);
    let cuanto = if m == 0 {
        format!("{h} h")
    } else {
        format!("{h} h {m} min")
    };
    let va = match minutos.signum() {
        0 => "the same time as here".to_owned(),
        1 => format!("{cuanto} ahead of here"),
        _ => format!("{cuanto} behind here"),
    };
    format!("In {zona} it is {}: {va}.", momento(alli))
}

fn dia(dias: i64) -> String {
    // El 1 de enero de 1970 fue jueves.
    const SEMANA: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    let (año, mes, dia) = calendario::fecha(dias);
    let cual = usize::try_from(dias.rem_euclid(7)).unwrap_or_default();
    format!("{} {año}-{mes:02}-{dia:02}", SEMANA[cual])
}

fn lejos(dias: i64) -> String {
    match dias {
        0 => "today".to_owned(),
        1 => "tomorrow".to_owned(),
        -1 => "yesterday".to_owned(),
        d if d > 0 => format!("{d} days from today"),
        d => format!("{} days ago", -d),
    }
}

fn leer(fecha: &str) -> Option<i64> {
    let mut partes = fecha.splitn(3, '-').map(str::parse::<u32>);
    let (año, mes, dia) = (
        partes.next()?.ok()?,
        partes.next()?.ok()?,
        partes.next()?.ok()?,
    );
    let d = calendario::dias(i64::from(año.min(9_999)), mes.clamp(1, 12), dia.min(31));
    // El 30 de febrero no es ningún día.
    (calendario::fecha(d) == (i64::from(año), mes, dia)).then_some(d)
}

fn sumar(desde: i64, mas: i64, unidad: &str) -> Option<i64> {
    const TOPE: i64 = 1_000_000;
    let mas = Some(mas).filter(|m| m.abs() <= TOPE)?;
    let meses = match unidad {
        "semanas" => return Some(desde + mas * 7),
        "meses" => mas,
        "años" | "anos" => mas * 12,
        _ => return Some(desde + mas),
    };
    let (año, mes, dia) = calendario::fecha(desde);
    let total = año * 12 + i64::from(mes) - 1 + meses;
    let (año, mes) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    // Un mes después del 31 de enero es el último de febrero.
    (28..=dia.max(28))
        .rev()
        .map(|d| (d.min(dia), calendario::dias(año, mes, d.min(dia))))
        .find(|(d, cuando)| calendario::fecha(*cuando) == (año, mes, *d))
        .map(|(_, cuando)| cuando)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn dias(año: i64, mes: u32, dia: u32) -> i64 {
        calendario::dias(año, mes, dia)
    }

    #[test]
    fn las_fechas_se_cuentan() {
        assert_eq!(dia(dias(2026, 12, 29)), "Tuesday 2026-12-29");
        assert_eq!(
            leer("2027-03-14").map(dia).as_deref(),
            Some("Sunday 2027-03-14")
        );
        for mal in ["2027-02-30", "2027-13-01", "mañana", "2027-03", "-1-2-3"] {
            assert_eq!(leer(mal), None, "{mal}");
        }
        assert_eq!(
            sumar(dias(2027, 1, 31), 1, "meses"),
            Some(dias(2027, 2, 28))
        );
        assert_eq!(sumar(dias(2024, 2, 29), 1, "años"), Some(dias(2025, 2, 28)));
        assert_eq!(
            sumar(dias(2026, 12, 29), -2, "semanas"),
            Some(dias(2026, 12, 15))
        );
        assert_eq!(sumar(0, i64::MAX, "meses"), None);
    }

    #[test]
    fn la_hora_de_otro_sitio_se_mira() {
        // El 29 de diciembre de 2026, a las 12:00 UTC.
        let ahora = dias(2026, 12, 29) * UN_DIA + 43_200;
        let (oslo, madrid) = ("Europe/Oslo", "Europe/Madrid");
        assert_eq!(calendario::desfase(oslo, ahora), Some(3_600));
        assert_eq!(
            calendario::desfase(oslo, ahora),
            calendario::desfase(madrid, ahora)
        );
        let alli = ahora + 5 * 3_600 + 1_800;
        assert_eq!(
            en_otra_parte("Asia/Kolkata", alli, ahora + 3_600),
            "In Asia/Kolkata it is Tuesday 2026-12-29, 17:30: 4 h 30 min ahead of here."
        );
        let p = Pide {
            zona: "Narnia".to_owned(),
            ..Pide::default()
        };
        assert!(contar(&p, ahora).contains("no time zone called"));
    }
}
