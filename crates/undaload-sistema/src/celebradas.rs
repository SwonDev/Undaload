//! Qué se celebra cada día en cada país, y en qué estación está. Sale de la fecha y del país: no pregunta a la red.
//!
//! Lo que allí se trata con cuidado no está, y los días de silencio son cosa de [`crate::fiestas::se_calla`].

use crate::calendario::{dias, en_la_hora_de_aqui, fecha};
use crate::fiestas::{self, Hebrea, el_enesimo, hebrea, pascua};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Estacion {
    Primavera,
    Verano,
    Otoño,
    Invierno,
}

impl Estacion {
    const NORTE: [Self; 4] = [Self::Primavera, Self::Verano, Self::Otoño, Self::Invierno];

    const fn en_el_sur(self) -> Self {
        match self {
            Self::Primavera => Self::Otoño,
            Self::Verano => Self::Invierno,
            Self::Otoño => Self::Primavera,
            Self::Invierno => Self::Verano,
        }
    }
}

/// Donde el verano es en diciembre.
const DEL_SUR: &[&str] = &[
    "AR", "AU", "BO", "BR", "BW", "CL", "FK", "LS", "MG", "MU", "MW", "MZ", "NA", "NC", "NZ", "PE",
    "PF", "PY", "RE", "SZ", "UY", "ZA", "ZM", "ZW",
];
/// Cerca del ecuador no hay cuatro: hay lluvias y seca, y cada sitio las suyas.
const SIN_ESTACIONES: &[&str] = &[
    "AG", "AO", "AW", "BB", "BF", "BI", "BJ", "BN", "BS", "BZ", "CD", "CF", "CG", "CI", "CM", "CO",
    "CR", "CU", "CV", "CW", "DJ", "DM", "DO", "EC", "ER", "ET", "FJ", "FM", "GA", "GD", "GF", "GH",
    "GM", "GN", "GP", "GQ", "GT", "GW", "GY", "HN", "HT", "ID", "IN", "JM", "KE", "KH", "KI", "KM",
    "KN", "LA", "LC", "LK", "LR", "MH", "ML", "MM", "MQ", "MR", "MV", "MY", "NE", "NG", "NI", "NR",
    "PA", "PG", "PH", "PR", "PW", "RW", "SB", "SC", "SG", "SL", "SN", "SO", "SR", "SS", "ST", "SV",
    "TD", "TG", "TH", "TL", "TO", "TT", "TV", "TZ", "UG", "VC", "VE", "VN", "VU", "WS", "YE",
];

/// El instante en que el sol pasa por el equinoccio o el solsticio: 0, el de marzo; 3, el de diciembre. Es la cuenta de
/// Meeus sin sus términos pequeños: se va, como mucho, un cuarto de hora.
fn paso_del_sol(año: i64, cual: usize) -> i64 {
    const CUENTA: [[f64; 5]; 4] = [
        [
            2_451_623.809_84,
            365_242.374_04,
            0.051_69,
            -0.004_11,
            -0.000_57,
        ],
        [
            2_451_716.567_67,
            365_241.626_03,
            0.003_25,
            0.008_88,
            -0.000_30,
        ],
        [
            2_451_810.217_15,
            365_242.017_67,
            -0.115_75,
            0.003_37,
            0.000_78,
        ],
        [
            2_451_900.059_52,
            365_242.740_49,
            -0.062_23,
            -0.008_23,
            0.000_32,
        ],
    ];
    /// El 1 de enero de 1970, en días julianos, y lo que el reloj del sol adelanta al nuestro, en segundos.
    const DESDE: f64 = 2_440_587.5;
    const ADELANTA: f64 = 72.0;
    let y = (año - 2_000) as f64 / 1_000.0;
    let juliano = CUENTA[cual].iter().rev().fold(0.0, |suma, c| suma * y + c);
    ((juliano - DESDE) * 86_400.0 - ADELANTA) as i64
}

/// El día en que empieza cada estación, en la hora de este Mac.
fn empieza(año: i64, cual: usize) -> i64 {
    en_la_hora_de_aqui(paso_del_sol(año, cual)).div_euclid(86_400)
}

/// La estación de ese día en ese país. Cerca del ecuador, ninguna.
#[must_use]
pub fn estacion(pais: &str, dia: i64) -> Option<Estacion> {
    if SIN_ESTACIONES.contains(&pais) {
        return None;
    }
    let (año, ..) = fecha(dia);
    let van = (0..4).filter(|i| empieza(año, *i) <= dia).count();
    // Hasta marzo sigue el invierno del año de antes.
    let del_norte = Estacion::NORTE[(van + 3) % 4];
    Some(if DEL_SUR.contains(&pais) {
        del_norte.en_el_sur()
    } else {
        del_norte
    })
}

/// Lo que se celebra.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fiesta {
    AñoNuevo,
    VisperaDeReyes,
    Reyes,
    SanValentin,
    Carnaval,
    SanPatricio,
    LibroYRosa,
    Libro,
    /// El 4 de mayo.
    Galaxia,
    Oceanos,
    Midsommar,
    SanJuan,
    Tanabata,
    Animales,
    Halloween,
    AccionDeGracias,
    SanNicolas,
    Nochebuena,
    Navidad,
    Uvas,
    Nochevieja,
    AñoNuevoLunar,
    MedioOtoño,
    Holi,
    Diwali,
    AñoNuevoHebreo,
    Januca,
    /// De estos dos se saluda con respeto y nada más: ni fuegos ni disfraz.
    Ramadan,
    Eid,
    /// Empieza una estación.
    Empieza(Estacion),
}

impl Fiesta {
    /// De las que paran el país.
    #[must_use]
    pub const fn grande(self) -> bool {
        matches!(
            self,
            Self::AñoNuevo
                | Self::VisperaDeReyes
                | Self::Reyes
                | Self::Nochebuena
                | Self::Navidad
                | Self::Uvas
                | Self::Nochevieja
                | Self::AñoNuevoLunar
                | Self::Diwali
                | Self::AñoNuevoHebreo
                | Self::AccionDeGracias
                | Self::Midsommar
                | Self::Ramadan
                | Self::Eid
        )
    }
}

enum Cuando {
    Fijo(u32, u32),
    /// Los días que van desde el domingo de Pascua.
    Pascua(i64),
    /// Mes, día de la semana y cuál, como en [`el_enesimo`].
    Semana(u32, i64, i64),
    Calculado(fn(i64) -> Option<i64>),
}
use Cuando::{Calculado, Fijo, Pascua, Semana};

enum Donde {
    EnTodas,
    En(&'static [&'static str]),
    Menos(&'static [&'static str]),
}
use Donde::{En, EnTodas, Menos};

/// Donde los Reyes son costumbre viva y general.
pub const CON_REYES: [&str; 8] = ["ES", "AD", "AR", "MX", "PY", "PR", "DO", "UY"];
const LUNARES: &[&str] = &["CN", "HK", "MO", "MY", "SG", "TW"];
const MUSULMANES: &[&str] = &[
    "AE", "AF", "AZ", "BD", "BH", "BN", "DJ", "DZ", "EG", "ID", "IQ", "IR", "JO", "KW", "KZ", "LB",
    "LY", "MA", "ML", "MR", "MV", "MY", "NE", "OM", "PK", "PS", "QA", "SA", "SD", "SN", "SO", "SY",
    "TN", "TR", "UZ", "YE",
];
/// Donde la Navidad no es fiesta, o cae en enero.
const SIN_NAVIDAD: &[&str] = &[
    "AE", "AF", "AZ", "BD", "BH", "BN", "BY", "CN", "DJ", "DZ", "EG", "ER", "ET", "GE", "IL", "IQ",
    "IR", "KW", "KZ", "LY", "MA", "MR", "MV", "NE", "OM", "PK", "QA", "RS", "RU", "SA", "SD", "SO",
    "TN", "TR", "UZ", "YE",
];

/// Lo que cae el mismo día va por orden: sale la primera.
const FIESTAS: &[(Fiesta, Cuando, Donde)] = &[
    (Fiesta::AñoNuevo, Fijo(1, 1), EnTodas),
    (Fiesta::VisperaDeReyes, Fijo(1, 5), En(&CON_REYES)),
    (Fiesta::Reyes, Fijo(1, 6), En(&CON_REYES)),
    (
        Fiesta::AñoNuevoLunar,
        Calculado(fiestas::año_nuevo_chino),
        En(&["CN", "HK", "MO", "MY", "SG", "TW", "VN"]),
    ),
    (
        Fiesta::AñoNuevoLunar,
        Calculado(fiestas::seollal),
        En(&["KR"]),
    ),
    // Sale el día siguiente al de la cuenta: con la luna, antes se puede fallar, y el Ramadán dura un mes y el Eid, tres días.
    (
        Fiesta::Ramadan,
        Calculado(|a| Some(islamica(a, 9, 1)? + 1)),
        En(MUSULMANES),
    ),
    (
        Fiesta::Eid,
        Calculado(|a| Some(islamica(a, 10, 1)? + 1)),
        En(MUSULMANES),
    ),
    (
        Fiesta::Eid,
        Calculado(|a| Some(islamica(a, 12, 10)? + 1)),
        En(MUSULMANES),
    ),
    (Fiesta::Holi, Calculado(fiestas::holi), En(&["IN", "NP"])),
    (
        Fiesta::Diwali,
        Calculado(fiestas::diwali),
        En(&["IN", "MY", "SG"]),
    ),
    (
        Fiesta::AñoNuevoHebreo,
        Calculado(|a| Some(hebrea(Hebrea::RoshHashana, a))),
        En(&["IL"]),
    ),
    (
        Fiesta::Januca,
        Calculado(|a| Some(hebrea(Hebrea::Januca, a))),
        En(&["IL"]),
    ),
    (
        Fiesta::MedioOtoño,
        Calculado(fiestas::medio_otoño),
        En(LUNARES),
    ),
    (Fiesta::MedioOtoño, Calculado(fiestas::chuseok), En(&["KR"])),
    (
        Fiesta::Carnaval,
        Pascua(-47),
        En(&["AR", "BO", "BR", "CO", "EC", "ES", "IT", "PA", "PT", "UY"]),
    ),
    // El lunes, que es el suyo.
    (Fiesta::Carnaval, Pascua(-48), En(&["DE"])),
    // En Brasil los enamorados van en junio, y en Colombia, en septiembre.
    (
        Fiesta::SanValentin,
        Fijo(2, 14),
        Menos(&["BR", "CO", "ID", "IR", "IL", "MY", "PK", "SA", "BO", "UZ"]),
    ),
    (Fiesta::SanValentin, Fijo(6, 12), En(&["BR"])),
    (Fiesta::SanValentin, Semana(9, 5, 3), En(&["CO"])),
    (Fiesta::SanPatricio, Fijo(3, 17), En(&["IE", "US"])),
    (Fiesta::LibroYRosa, Fijo(4, 23), En(&["ES", "AD"])),
    // En las islas británicas es en marzo.
    (Fiesta::Libro, Fijo(4, 23), Menos(&["GB", "IE"])),
    (Fiesta::Galaxia, Fijo(5, 4), EnTodas),
    (Fiesta::Oceanos, Fijo(6, 8), EnTodas),
    (
        Fiesta::Midsommar,
        // El viernes entre el 19 y el 25 de junio.
        Calculado(|a| {
            Some(dias(a, 6, 25) - (fiestas::de_la_semana(dias(a, 6, 25)) - 4).rem_euclid(7))
        }),
        En(&["SE", "FI"]),
    ),
    (
        Fiesta::SanJuan,
        Fijo(6, 23),
        En(&["AD", "BO", "BR", "ES", "PT", "PY", "VE"]),
    ),
    (Fiesta::Tanabata, Fijo(7, 7), En(&["JP"])),
    // En Argentina es en abril.
    (Fiesta::Animales, Fijo(10, 4), Menos(&["AR"])),
    (Fiesta::Animales, Fijo(4, 29), En(&["AR"])),
    (
        Fiesta::Halloween,
        Fijo(10, 31),
        En(&[
            "AR", "AT", "AU", "BE", "CA", "CH", "CL", "CO", "CR", "DE", "DK", "ES", "FI", "FR",
            "GB", "GT", "IE", "IT", "JP", "KR", "MX", "NL", "NO", "NZ", "PA", "PE", "PR", "PT",
            "SE", "US", "UY", "VE",
        ]),
    ),
    (Fiesta::AccionDeGracias, Semana(11, 3, 4), En(&["US"])),
    (Fiesta::AccionDeGracias, Semana(10, 0, 2), En(&["CA"])),
    (Fiesta::SanNicolas, Fijo(12, 5), En(&["NL"])),
    (Fiesta::Nochebuena, Fijo(12, 24), Menos(SIN_NAVIDAD)),
    (Fiesta::Navidad, Fijo(12, 25), Menos(SIN_NAVIDAD)),
    (Fiesta::Uvas, Fijo(12, 31), En(&["ES", "AD"])),
    (Fiesta::Nochevieja, Fijo(12, 31), EnTodas),
];

/// Un día del calendario islámico tabular que cae en ese año nuestro.
fn islamica(año: i64, mes: i64, dia: i64) -> Option<i64> {
    let de = |suyo: i64| {
        fiestas::MUHARRAM
            + (suyo - 1) * 354
            + (3 + 11 * suyo).div_euclid(30)
            + (59 * (mes - 1) + 1).div_euclid(2)
            + dia
            - 1
    };
    // Sus años son más cortos: van once días por delante cada vez.
    let cerca = (año - 622) * 33 / 32;
    (cerca - 1..=cerca + 2).map(de).find(|d| fecha(*d).0 == año)
}

/// Lo que se celebra ese día allí, si hay algo. Los días de silencio, nada.
#[must_use]
pub fn de(pais: &str, dia: i64) -> Option<Fiesta> {
    if fiestas::se_calla(pais, dia) {
        return None;
    }
    let (año, mes, numero) = fecha(dia);
    let hoy = |c: &Cuando| match *c {
        Fijo(m, d) => (mes, numero) == (m, d),
        Pascua(n) => dia == pascua(año) + n,
        Semana(m, semana, cual) => dia == el_enesimo(año, m, semana, cual),
        Calculado(cuando) => cuando(año) == Some(dia),
    };
    let alli = |d: &Donde| match d {
        EnTodas => true,
        En(cuales) => cuales.contains(&pais),
        Menos(cuales) => !cuales.contains(&pais),
    };
    let suya = FIESTAS.iter().find(|(_, c, d)| alli(d) && hoy(c));
    suya.map(|f| f.0).or_else(|| {
        let ahora = estacion(pais, dia)?;
        (estacion(pais, dia - 1)? != ahora).then_some(Fiesta::Empieza(ahora))
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_estaciones_van_con_el_hemisferio_y_en_el_ecuador_no_hay() {
        let navidad = dias(2027, 12, 25);
        assert_eq!(estacion("ES", navidad), Some(Estacion::Invierno));
        assert_eq!(estacion("AR", navidad), Some(Estacion::Verano));
        assert_eq!(estacion("CO", navidad), None);
        assert_eq!(estacion("MX", dias(2027, 2, 1)), Some(Estacion::Invierno));
        assert_eq!(estacion("NZ", dias(2027, 7, 1)), Some(Estacion::Invierno));
    }

    /// Los instantes que da el observatorio naval, al cuarto de hora.
    #[test]
    fn el_sol_pasa_cuando_dicen_los_observatorios() {
        for (año, cual, mes, dia, hora, minuto) in [
            (2024, 0, 3, 20, 3, 6),
            (2024, 1, 6, 20, 20, 51),
            (2025, 2, 9, 22, 18, 19),
            (2025, 3, 12, 21, 15, 3),
        ] {
            let suyo = dias(año, mes, dia) * 86_400 + hora * 3_600 + minuto * 60;
            let va = (paso_del_sol(año, cual) - suyo).abs();
            assert!(va < 16 * 60, "{año} {cual}: se va {va} s");
        }
    }

    #[test]
    fn cada_pais_celebra_lo_suyo() {
        use Fiesta as F;
        for (pais, año, mes, dia, cual) in [
            ("ES", 2027, 1, 5, Some(F::VisperaDeReyes)),
            ("US", 2027, 1, 5, None),
            ("ES", 2027, 2, 9, Some(F::Carnaval)),
            ("DE", 2027, 2, 8, Some(F::Carnaval)),
            ("CO", 2027, 2, 14, None),
            ("CO", 2027, 9, 18, Some(F::SanValentin)),
            ("CN", 2027, 2, 6, Some(F::AñoNuevoLunar)),
            ("KR", 2027, 2, 6, None),
            ("KR", 2027, 2, 7, Some(F::AñoNuevoLunar)),
            ("ES", 2027, 2, 6, None),
            ("ES", 2027, 4, 23, Some(F::LibroYRosa)),
            ("MX", 2027, 4, 23, Some(F::Libro)),
            ("GB", 2027, 4, 23, None),
            ("NL", 2027, 5, 4, None),
            ("SE", 2027, 6, 25, Some(F::Midsommar)),
            ("US", 2027, 11, 25, Some(F::AccionDeGracias)),
            ("CA", 2027, 10, 11, Some(F::AccionDeGracias)),
            ("SA", 2027, 12, 25, None),
            ("CN", 2027, 12, 25, None),
            ("ES", 2027, 12, 31, Some(F::Uvas)),
            ("GB", 2027, 12, 31, Some(F::Nochevieja)),
            ("IN", 2027, 10, 29, Some(F::Diwali)),
            ("IL", 2027, 12, 25, Some(F::Januca)),
        ] {
            assert_eq!(
                de(pais, dias(año, mes, dia)),
                cual,
                "{pais} {año}-{mes}-{dia}"
            );
        }
    }

    /// El Ramadán de 2027 empieza hacia el 8 de febrero, el Eid cae hacia el 9 de marzo y el otro, hacia el 16 de mayo.
    /// Se saluda ese día o alguno de los siguientes, nunca antes.
    #[test]
    fn el_ramadan_y_el_eid_no_se_adelantan() {
        let del = |cual: Fiesta| -> Vec<i64> {
            let todo = dias(2027, 1, 1)..dias(2028, 1, 1);
            todo.filter(|d| de("MA", *d) == Some(cual)).collect()
        };
        let cae = |d: &[i64], cual: usize, mes: u32, dia: u32| {
            let va = d[cual] - dias(2027, mes, dia);
            assert!((0..=2).contains(&va), "a los {va} días");
        };
        let (ramadan, eid) = (del(Fiesta::Ramadan), del(Fiesta::Eid));
        assert_eq!((ramadan.len(), eid.len()), (1, 2));
        cae(&ramadan, 0, 2, 8);
        cae(&eid, 0, 3, 9);
        cae(&eid, 1, 5, 16);
    }

    /// Cuatro estaciones al año, y ni una donde no las hay.
    #[test]
    fn cada_estacion_empieza_una_vez() {
        for (pais, cuantas) in [("CZ", 4), ("CL", 4), ("EC", 0)] {
            for año in 2027..=2040 {
                let empieza = (dias(año, 1, 1)..dias(año + 1, 1, 1))
                    .filter(|d| estacion(pais, *d) != estacion(pais, *d - 1))
                    .count();
                assert_eq!(empieza, cuantas, "{pais} {año}");
            }
        }
    }
}
