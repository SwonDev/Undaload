//! De días contados desde 1970 a fecha, y al revés, y la hora de este Mac. Son las cuentas de Howard Hinnant: los años empiezan en marzo, y el
//! día que sobra en los bisiestos queda al final.

/// Año, mes (1 a 12) y día (1 a 31) de los días contados desde el 1 de enero de 1970.
#[must_use]
pub const fn fecha(dias: i64) -> (i64, u32, u32) {
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let de_la_era = z.rem_euclid(146_097);
    let año = (de_la_era - de_la_era / 1_460 + de_la_era / 36_524 - de_la_era / 146_096) / 365;
    let del_año = de_la_era - (365 * año + año / 4 - año / 100);
    let desde_marzo = (5 * del_año + 2) / 153;
    let dia = del_año - (153 * desde_marzo + 2) / 5 + 1;
    let mes = if desde_marzo < 10 {
        desde_marzo + 3
    } else {
        desde_marzo - 9
    };
    let pasa = if mes <= 2 { 1 } else { 0 };
    (año + era * 400 + pasa, mes as u32, dia as u32)
}

/// Los días que van del 1 de enero de 1970 a una fecha.
#[must_use]
pub const fn dias(año: i64, mes: u32, dia: u32) -> i64 {
    let y = if mes <= 2 { año - 1 } else { año };
    let era = y.div_euclid(400);
    let de_la_era = y.rem_euclid(400);
    let desde_marzo = (if mes > 2 { mes - 3 } else { mes + 9 }) as i64;
    let del_año = (153 * desde_marzo + 2) / 5 + dia as i64 - 1;
    era * 146_097 + de_la_era * 365 + de_la_era / 4 - de_la_era / 100 + del_año - 719_468
}

/// Un instante, puesto en la hora de este Mac. De aquí salen el día y la hora: si cada uno hiciera su cuenta, de noche se
/// diría el día de otro.
#[must_use]
pub fn en_la_hora_de_aqui(unix: i64) -> i64 {
    // SAFETY: `libc::tm` son enteros y un puntero que `localtime_r` rellena; a cero es un valor válido.
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: los dos punteros son de variables locales que viven durante la llamada.
    unsafe { libc::localtime_r(&raw const unix, &raw mut t) };
    unix.saturating_add(t.tm_gmtoff)
}

/// Lo que lleva esa zona («Europe/Oslo») sobre la hora universal en ese instante, en segundos y con su hora de verano. Nada, si ninguna se
/// llama así.
#[must_use]
pub fn desfase(zona: &str, unix: i64) -> Option<i64> {
    use std::ffi::c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithBytes(
            reserva: *const c_void,
            bytes: *const u8,
            cuantos: isize,
            codifica: u32,
            con_marca: u8,
        ) -> *const c_void;
        fn CFTimeZoneCreateWithName(
            reserva: *const c_void,
            nombre: *const c_void,
            abreviada: u8,
        ) -> *const c_void;
        fn CFTimeZoneGetSecondsFromGMT(zona: *const c_void, cuando: f64) -> f64;
        fn CFRelease(que: *const c_void);
    }
    const UTF8: u32 = 0x0800_0100;
    /// Del 1 de enero de 1970 al de 2001, que es donde empieza a contar macOS.
    const HASTA_2001: i64 = 978_307_200;
    if zona.is_empty() || !zona.is_ascii() {
        return None;
    }
    let cuantos = isize::try_from(zona.len()).ok()?;
    // SAFETY: `zona` vive durante la llamada y se pasa con su largo. Las funciones «Create» dan algo nuestro, o nulo, y se suelta una vez.
    let nombre =
        unsafe { CFStringCreateWithBytes(std::ptr::null(), zona.as_ptr(), cuantos, UTF8, 0) };
    if nombre.is_null() {
        return None;
    }
    // SAFETY: `nombre` no es nulo y sigue siendo nuestro hasta soltarlo aquí.
    let suya = unsafe {
        let suya = CFTimeZoneCreateWithName(std::ptr::null(), nombre, 0);
        CFRelease(nombre);
        suya
    };
    if suya.is_null() {
        return None;
    }
    // SAFETY: `suya` no es nula, y no se usa después de soltarla.
    let segundos = unsafe {
        let segundos = CFTimeZoneGetSecondsFromGMT(suya, (unix - HASTA_2001) as f64);
        CFRelease(suya);
        segundos
    };
    Some(segundos as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_zona_lleva_la_suya_y_su_verano() {
        let a_las_doce = |año, mes, dia| dias(año, mes, dia) * 86_400 + 43_200;
        let (enero, julio) = (a_las_doce(2027, 1, 15), a_las_doce(2027, 7, 15));
        assert_eq!(desfase("Europe/Oslo", enero), Some(3_600));
        assert_eq!(desfase("Europe/Oslo", julio), Some(7_200));
        assert_eq!(desfase("Asia/Kolkata", julio), Some(19_800));
        for no in ["Narnia", "", "奥斯陆"] {
            assert_eq!(desfase(no, enero), None, "{no:?}");
        }
    }

    #[test]
    fn ida_y_vuelta_de_mil_anos_dia_a_dia() {
        assert_eq!(fecha(0), (1970, 1, 1));
        assert_eq!(fecha(-1), (1969, 12, 31));
        assert_eq!(fecha(20_811), (2026, 12, 24));
        assert_eq!(dias(2024, 2, 29) + 1, dias(2024, 3, 1));
        assert_eq!(dias(2100, 2, 28) + 1, dias(2100, 3, 1), "no es bisiesto");
        let mut antes = fecha(-200_001);
        for d in -200_000..200_000 {
            let (año, mes, dia) = fecha(d);
            assert_eq!(dias(año, mes, dia), d);
            assert!((1..=12).contains(&mes) && (1..=31).contains(&dia));
            assert!((año, mes, dia) > antes, "{d}");
            antes = (año, mes, dia);
        }
    }
}
