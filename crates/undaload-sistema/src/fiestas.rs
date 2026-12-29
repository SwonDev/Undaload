//! Cuándo cae cada fiesta, sin preguntar a la red. Los días van contados desde 1970, como en [`crate::calendario`].
//!
//! Lo que depende de que alguien vea la luna no está: un día antes o después no es esa fiesta.

use crate::calendario::{dias, fecha};

/// El domingo de Pascua, por la cuenta de Meeus, Jones y Butcher.
#[must_use]
pub const fn pascua(año: i64) -> i64 {
    let (a, b, c) = (año % 19, año / 100, año % 100);
    let g = (b - (b + 8) / 25 + 1) / 3;
    let h = (19 * a + b - b / 4 - g + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    dias(año, (n / 31) as u32, (n % 31 + 1) as u32)
}

/// El de la Iglesia ortodoxa, que sigue el calendario juliano. Vale de 1900 a 2099: van trece días de diferencia.
#[must_use]
pub const fn pascua_ortodoxa(año: i64) -> i64 {
    let d = (19 * (año % 19) + 15) % 30;
    let e = (2 * (año % 4) + 4 * (año % 7) - d + 34) % 7;
    let n = d + e + 114;
    dias(año, (n / 31) as u32, (n % 31 + 1) as u32) + 13
}

/// El día de la semana: 0, lunes; 6, domingo.
#[must_use]
pub const fn de_la_semana(dia: i64) -> i64 {
    (dia + 3).rem_euclid(7)
}

/// El enésimo de un mes: el cuarto jueves, el segundo domingo. Con `cual` a cero, el último.
#[must_use]
pub const fn el_enesimo(año: i64, mes: u32, semana: i64, cual: i64) -> i64 {
    if cual == 0 {
        let fin = if mes == 12 {
            dias(año + 1, 1, 1) - 1
        } else {
            dias(año, mes + 1, 1) - 1
        };
        return fin - (de_la_semana(fin) - semana).rem_euclid(7);
    }
    let uno = dias(año, mes, 1);
    uno + (semana - de_la_semana(uno)).rem_euclid(7) + 7 * (cual - 1)
}

/// El primer día del año hebreo: el 1 de Tishréi. Es aritmética: el molad y sus cuatro aplazamientos.
#[must_use]
pub const fn año_hebreo(año: i64) -> i64 {
    /// El 1 de Tishréi del año 1, desde 1970.
    const DESDE: i64 = -2_092_590;
    const fn transcurridos(año: i64) -> i64 {
        let meses = (235 * año - 234).div_euclid(19);
        let partes = 12_084 + 13_753 * meses;
        let dia = 29 * meses + partes.div_euclid(25_920);
        if (3 * (dia + 1)).rem_euclid(7) < 3 {
            dia + 1
        } else {
            dia
        }
    }
    let (antes, este, luego) = (
        transcurridos(año - 1),
        transcurridos(año),
        transcurridos(año + 1),
    );
    let corrige = if luego - este == 356 {
        2
    } else if este - antes == 382 {
        1
    } else {
        0
    };
    DESDE + este + corrige
}

/// Las hebreas que hacen falta. El día es el de luz: empiezan la tarde anterior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hebrea {
    Pesaj,
    /// 27 de Nisán, corrido para que no toque el sábado.
    Shoah,
    /// La víspera de la Independencia.
    Zikaron,
    Independencia,
    RoshHashana,
    Kipur,
    Januca,
}

/// En qué día de ese año nuestro cae. Janucá puede empezar en uno y acabar en otro: cuenta el que empieza.
#[must_use]
pub const fn hebrea(cual: Hebrea, año: i64) -> i64 {
    // El que empieza en otoño de ese año.
    let empieza = año_hebreo(año + 3_761);
    // Del 15 de Nisán al 1 de Tishréi siempre van 163 días.
    let pesaj = empieza - 163;
    match cual {
        Hebrea::Pesaj => pesaj,
        Hebrea::Shoah => {
            let dia = pesaj + 12;
            match de_la_semana(dia) {
                4 => dia - 1,
                6 => dia + 1,
                _ => dia,
            }
        }
        Hebrea::Zikaron => hebrea(Hebrea::Independencia, año) - 1,
        Hebrea::Independencia => {
            // El 5 de Iyar.
            let dia = pesaj + 20;
            match de_la_semana(dia) {
                4 => dia - 1,
                5 => dia - 2,
                0 => dia + 1,
                _ => dia,
            }
        }
        Hebrea::RoshHashana => empieza,
        Hebrea::Kipur => empieza + 9,
        Hebrea::Januca => {
            // Jeshván puede tener 29 o 30 días, y eso lo dice lo que dura el año.
            let dura = año_hebreo(año + 3_762) - empieza;
            empieza + if dura % 10 == 5 { 84 } else { 83 }
        }
    }
}

/// El primer día del año chino y el del Medio Otoño, con la luna de Pekín; Holi y Diwali, con la de Delhi. Cada una está
/// comprobada con la hora de su luna. La que no sale clara no está: Diwali de 2037 cae a un lado o a otro por minutos, y las
/// fuentes no se ponen de acuerdo.
type DeLuna = (i64, [u32; 2], [u32; 2], [u32; 2], Option<[u32; 2]>);
const DE_LUNA: [DeLuna; 14] = [
    (2027, [2, 6], [9, 15], [3, 22], Some([10, 29])),
    (2028, [1, 26], [10, 3], [3, 11], Some([10, 17])),
    (2029, [2, 13], [9, 22], [3, 1], Some([11, 5])),
    (2030, [2, 3], [9, 12], [3, 20], Some([10, 26])),
    (2031, [1, 23], [10, 1], [3, 9], Some([11, 14])),
    (2032, [2, 11], [9, 19], [3, 27], Some([11, 2])),
    (2033, [1, 31], [9, 8], [3, 16], Some([10, 22])),
    (2034, [2, 19], [9, 27], [3, 5], Some([11, 10])),
    (2035, [2, 8], [9, 16], [3, 24], Some([10, 30])),
    (2036, [1, 28], [10, 4], [3, 12], Some([10, 18])),
    (2037, [2, 15], [9, 24], [3, 2], None),
    (2038, [2, 4], [9, 13], [3, 21], Some([10, 27])),
    (2039, [1, 24], [10, 2], [3, 11], Some([10, 17])),
    (2040, [2, 12], [9, 20], [3, 29], Some([11, 4])),
];

fn de_luna(año: i64, cual: fn(&DeLuna) -> Option<[u32; 2]>) -> Option<i64> {
    let [mes, dia] = cual(DE_LUNA.iter().find(|f| f.0 == año)?)?;
    Some(dias(año, mes, dia))
}

#[must_use]
pub fn año_nuevo_chino(año: i64) -> Option<i64> {
    de_luna(año, |f| Some(f.1))
}

#[must_use]
pub fn medio_otoño(año: i64) -> Option<i64> {
    de_luna(año, |f| Some(f.2))
}

#[must_use]
pub fn holi(año: i64) -> Option<i64> {
    de_luna(año, |f| Some(f.3))
}

#[must_use]
pub fn diwali(año: i64) -> Option<i64> {
    de_luna(año, |f| f.4)
}

/// El año nuevo de Corea. Es la misma luna, y dos años en Pekín aún es la víspera cuando en Seúl ya es de madrugada.
#[must_use]
pub fn seollal(año: i64) -> Option<i64> {
    Some(año_nuevo_chino(año)? + i64::from(matches!(año, 2027 | 2028)))
}

/// Chuseok, por lo mismo.
#[must_use]
pub fn chuseok(año: i64) -> Option<i64> {
    Some(medio_otoño(año)? + i64::from(año == 2040))
}

/// Cuándo se calla Undine.
#[derive(Clone, Copy, Debug)]
enum Callado {
    Fijo(u32, u32),
    /// Los días que van desde el domingo de Pascua, y desde el ortodoxo.
    Pascua(i64),
    Ortodoxa(i64),
    /// Mes, día de la semana y cuál, como en [`el_enesimo`].
    Semana(u32, i64, i64),
    /// Tantos domingos antes del primero de Adviento.
    AntesDeAdviento(i64),
    /// El sábado entre el 31 de octubre y el 6 de noviembre.
    AllaHelgon,
    /// Empieza la tarde anterior: los dos días.
    Hebreo(Hebrea),
    /// Depende de que se vea la luna. Para callarse basta con que pueda ser: un día de más por cada lado.
    Ashura,
    /// Qingming va con el sol y cae el 4 o el 5 de abril.
    Qingming,
}
use Callado::{
    AllaHelgon, AntesDeAdviento, Ashura, Fijo, Hebreo, Ortodoxa, Pascua, Qingming, Semana,
};

const VIERNES_SANTO: Callado = Pascua(-2);

/// Los días de luto o de memoria de cada país. Ese día no se celebra nada ni se hacen bromas, y tampoco se nombra: Undine
/// saluda como cualquier otro día.
const CALLADOS: &[(&str, &[Callado])] = &[
    ("AR", &[Fijo(3, 24)]),
    ("AU", &[Fijo(4, 25), Fijo(1, 26)]),
    ("BO", &[Fijo(3, 23), VIERNES_SANTO]),
    ("BR", &[Fijo(11, 2), VIERNES_SANTO]),
    ("CA", &[Fijo(9, 30), Fijo(11, 11)]),
    ("CH", &[VIERNES_SANTO, Semana(9, 6, 3)]),
    ("CL", &[Fijo(9, 11)]),
    ("CN", &[Qingming, Fijo(12, 13), Fijo(5, 12), Fijo(6, 4)]),
    ("CO", &[Fijo(4, 9)]),
    ("CR", &[VIERNES_SANTO]),
    ("CU", &[VIERNES_SANTO]),
    (
        "DE",
        &[VIERNES_SANTO, AntesDeAdviento(2), AntesDeAdviento(1)],
    ),
    ("DK", &[Fijo(4, 9), VIERNES_SANTO]),
    ("DO", &[VIERNES_SANTO]),
    ("EC", &[Fijo(11, 2)]),
    ("ES", &[Fijo(3, 11)]),
    ("FR", &[Fijo(11, 11), Fijo(5, 8), Fijo(11, 13)]),
    ("GB", &[Semana(11, 6, 2), Fijo(11, 11), Fijo(1, 27)]),
    ("GQ", &[VIERNES_SANTO]),
    ("GR", &[Ortodoxa(-2), Fijo(11, 17)]),
    ("GT", &[Fijo(2, 25), VIERNES_SANTO]),
    ("HN", &[VIERNES_SANTO]),
    (
        "IL",
        &[
            Hebreo(Hebrea::Shoah),
            Hebreo(Hebrea::Zikaron),
            Hebreo(Hebrea::Kipur),
        ],
    ),
    ("IN", &[Fijo(1, 30), Fijo(11, 26), Ashura]),
    ("IT", &[Fijo(1, 27), Fijo(4, 25)]),
    (
        "JP",
        &[
            Fijo(1, 17),
            Fijo(3, 11),
            Fijo(8, 6),
            Fijo(8, 9),
            Fijo(8, 15),
        ],
    ),
    ("KR", &[Fijo(6, 6), Fijo(4, 16)]),
    ("MX", &[Fijo(9, 19)]),
    ("NI", &[VIERNES_SANTO, Fijo(4, 18)]),
    ("NL", &[Fijo(5, 4)]),
    ("PA", &[Fijo(1, 9), Fijo(12, 20)]),
    ("PE", &[VIERNES_SANTO]),
    ("PR", &[VIERNES_SANTO, Fijo(9, 20)]),
    ("PY", &[Fijo(3, 1), VIERNES_SANTO]),
    ("SE", &[VIERNES_SANTO, AllaHelgon]),
    ("SG", &[Fijo(2, 15), VIERNES_SANTO]),
    ("SV", &[Fijo(11, 2), VIERNES_SANTO]),
    ("US", &[Semana(5, 0, 0), Fijo(9, 11), Fijo(12, 7)]),
    ("UY", &[VIERNES_SANTO, Fijo(5, 20)]),
    ("VE", &[VIERNES_SANTO]),
];

/// ¿Es un día para no festejar en ese país?
#[must_use]
pub fn se_calla(pais: &str, dia: i64) -> bool {
    let (año, mes, numero) = fecha(dia);
    let suyos = CALLADOS.iter().find(|(p, _)| *p == pais);
    suyos
        .into_iter()
        .flat_map(|(_, dias)| dias.iter())
        .any(|c| match *c {
            Fijo(m, d) => (mes, numero) == (m, d),
            Pascua(n) => dia == pascua(año) + n,
            Ortodoxa(n) => dia == pascua_ortodoxa(año) + n,
            Semana(m, semana, cual) => dia == el_enesimo(año, m, semana, cual),
            AntesDeAdviento(n) => {
                // El primero de Adviento, el domingo que cae del 27 de noviembre al 3 de diciembre.
                let desde = dias(año, 11, 27);
                dia == desde + (6 - de_la_semana(desde)) - 7 * n
            }
            AllaHelgon => {
                let desde = dias(año, 10, 31);
                dia == desde + (5 - de_la_semana(desde)).rem_euclid(7)
            }
            Hebreo(cual) => {
                let cae = hebrea(cual, año);
                (cae - 1..=cae).contains(&dia)
            }
            Ashura => ashura_por_encima(dia),
            Qingming => mes == 4 && (4..=5).contains(&numero),
        })
}

/// El 1 de Muharram del año 1, desde 1970.
pub(crate) const MUHARRAM: i64 = -492_148;

/// El 10 de Muharram del calendario tabular, con un día por cada lado.
const fn ashura_por_encima(dia: i64) -> bool {
    let año = (30 * (dia - MUHARRAM) + 10_646).div_euclid(10_631);
    let ashura = MUHARRAM + (año - 1) * 354 + (3 + 11 * año).div_euclid(30) + 9;
    dia >= ashura - 1 && dia <= ashura + 1
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const AÑOS: std::ops::RangeInclusive<i64> = 2027..=2040;

    fn el(dia: Option<i64>) -> (i64, u32, u32) {
        dia.map(fecha).unwrap_or_default()
    }

    #[test]
    fn las_dos_pascuas() {
        for (año, nuestra, suya) in [
            (2027, (3, 28), (5, 2)),
            (2028, (4, 16), (4, 16)),
            (2032, (3, 28), (5, 2)),
            (2038, (4, 25), (4, 25)),
            (2040, (4, 1), (5, 6)),
        ] {
            assert_eq!(pascua(año), dias(año, nuestra.0, nuestra.1), "{año}");
            assert_eq!(pascua_ortodoxa(año), dias(año, suya.0, suya.1), "{año}");
        }
        for año in 1900..2100 {
            assert_eq!(de_la_semana(pascua(año)), 6, "{año}");
            assert_eq!(de_la_semana(pascua_ortodoxa(año)), 6, "{año}");
        }
    }

    /// Las de 2027 y 2028 constan en hebcal.com; las reglas, en todos los años.
    #[test]
    fn el_calendario_hebreo() {
        assert_eq!(fecha(hebrea(Hebrea::Pesaj, 2027)), (2027, 4, 22));
        assert_eq!(fecha(hebrea(Hebrea::Pesaj, 2028)), (2028, 4, 11));
        assert_eq!(fecha(hebrea(Hebrea::RoshHashana, 2027)), (2027, 10, 2));
        assert_eq!(fecha(hebrea(Hebrea::Januca, 2027)), (2027, 12, 25));
        assert_eq!(fecha(hebrea(Hebrea::Independencia, 2028)), (2028, 5, 2));
        for año in 1970..2200 {
            let cae = |h| de_la_semana(hebrea(h, año));
            // Ni domingo, ni miércoles, ni viernes empieza el año; y Pésaj, ni lunes, ni miércoles, ni viernes.
            assert!(![6, 2, 4].contains(&cae(Hebrea::RoshHashana)), "{año}");
            assert!(![0, 2, 4].contains(&cae(Hebrea::Pesaj)), "{año}");
            assert!(![4, 5].contains(&cae(Hebrea::Independencia)), "{año}");
            let dura = año_hebreo(año + 3_762) - año_hebreo(año + 3_761);
            assert!([353, 354, 355, 383, 384, 385].contains(&dura), "{año}");
        }
    }

    #[test]
    fn corea_va_con_su_hora_y_lo_que_no_esta_claro_no_sale() {
        assert_eq!(el(año_nuevo_chino(2028)), (2028, 1, 26));
        assert_eq!(el(seollal(2028)), (2028, 1, 27));
        assert_eq!(seollal(2034), año_nuevo_chino(2034));
        assert_eq!(el(chuseok(2040)), (2040, 9, 21));
        assert_eq!(diwali(2037), None);
        assert!(AÑOS.clone().all(|a| año_nuevo_chino(a).is_some()));
        assert_eq!(año_nuevo_chino(2041), None, "más allá de la tabla, nada");
    }

    #[test]
    fn cada_pais_tiene_sus_dias_de_silencio() {
        for (pais, año, mes, dia) in [
            ("ES", 2027, 3, 11),
            ("NL", 2027, 5, 4),
            ("US", 2027, 5, 31),
            ("GB", 2027, 11, 14),
            ("DE", 2027, 11, 14),
            ("DE", 2027, 11, 21),
            ("CH", 2027, 9, 19),
            ("SE", 2027, 11, 6),
            ("GR", 2027, 4, 30),
            ("PE", 2027, 3, 26),
            ("CN", 2027, 4, 5),
            ("IL", 2027, 10, 11),
            ("IL", 2027, 10, 10),
            ("IN", 2027, 6, 16),
        ] {
            assert!(
                se_calla(pais, dias(año, mes, dia)),
                "{pais} {año}-{mes}-{dia}"
            );
        }
        assert!(!se_calla("ES", dias(2027, 5, 4)));
        assert!(!se_calla("JP", dias(2027, 3, 26)));
        assert!(!se_calla("??", dias(2027, 3, 11)));
        // Los cuarenta, y ninguno se calla sin motivo: como mucho, una semana al año.
        assert_eq!(CALLADOS.len(), 40);
        for (pais, _) in CALLADOS {
            for año in AÑOS {
                let todos = dias(año, 1, 1)..dias(año + 1, 1, 1);
                let cuantos = todos.filter(|d| se_calla(pais, *d)).count();
                assert!((1..=8).contains(&cuantos), "{pais} {año}: {cuantos}");
            }
        }
    }

    /// Lo que ya celebra la app no cae nunca en uno de esos días.
    #[test]
    fn ni_ano_nuevo_ni_reyes_caen_en_un_dia_de_silencio() {
        for (pais, _) in CALLADOS {
            for año in AÑOS {
                for dia in [1, 5, 6] {
                    assert!(!se_calla(pais, dias(año, 1, dia)), "{pais} {año}: {dia}");
                }
            }
        }
    }
}
