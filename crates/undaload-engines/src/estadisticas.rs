//! Estadísticas de tráfico y totales históricos de descargas.
//!
//! El almacén registra los incrementos de tráfico por hora en la tabla SQLite
//! `trafico(hora_unix, bajado, subido, dia)` usando cursores por descarga para evitar
//! contar dos veces tras un reinicio o restablecimiento de contadores.
//!
//! El día es el de este Mac al apuntarlo. Lo de versiones anteriores no lo lleva y se queda
//! en el que tenía, que era el de la hora universal.

use undaload_sistema::calendario;

/// Agrupación temporal para consultar el historial de tráfico.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Paso {
    /// Intervalos de una hora.
    Hora,
    /// Intervalos de un día natural.
    Dia,
    /// Intervalos de un mes natural.
    Mes,
}

/// Punto agregado de tráfico para una franja temporal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Punto {
    /// Inicio de la franja, en segundos desde la época UNIX. El de un día o un mes es una fecha suelta: sus 0:00, sin
    /// mover de hora.
    pub inicio: i64,
    /// Bytes bajados en la franja.
    pub bajado: u64,
    /// Bytes subidos en la franja.
    pub subido: u64,
}

/// Totales acumulados de uso de Undaload.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Totales {
    /// Total histórico de bytes bajados.
    pub bajado: u64,
    /// Total histórico de bytes subidos.
    pub subido: u64,
    /// Relación `subido / bajado` (`0.0` si aún no se ha bajado nada).
    pub ratio: f64,
    /// Número total de descargas completadas registradas.
    pub terminadas: u64,
}

/// Alinea una marca temporal UNIX al inicio de su hora en este Mac: donde van con media hora de más, la de la medianoche no
/// tiene minutos de dos días.
#[must_use]
pub fn inicio_hora(unix: i64) -> i64 {
    unix.saturating_sub(calendario::en_la_hora_de_aqui(unix).rem_euclid(3600))
}

/// Las 0:00 de un día suelto, en segundos.
#[must_use]
pub const fn inicio_dia(segundos: i64) -> i64 {
    segundos.div_euclid(86_400) * 86_400
}

/// El día en este Mac de un instante, como fecha suelta.
#[must_use]
pub fn dia_de_aqui(unix: i64) -> i64 {
    inicio_dia(calendario::en_la_hora_de_aqui(unix))
}

/// Las 0:00 del día 1 del mes de un día suelto.
#[must_use]
pub const fn inicio_mes(segundos: i64) -> i64 {
    let dias = segundos.div_euclid(86_400);
    let (anio, mes, _) = calendario::fecha(dias);
    calendario::dias(anio, mes, 1) * 86_400
}

/// La cubeta de lo apuntado a esa hora de ese día, según el `paso`.
#[must_use]
pub const fn inicio_cubeta(hora: i64, dia: i64, paso: Paso) -> i64 {
    match paso {
        Paso::Hora => hora,
        Paso::Dia => inicio_dia(dia),
        Paso::Mes => inicio_mes(dia),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alineacion_hora_dia_y_mes() {
        // 2026-03-15 14:35:22 UTC
        let ts = calendario::dias(2026, 3, 15) * 86_400 + 14 * 3600 + 35 * 60 + 22;
        assert_eq!(
            inicio_hora(ts),
            calendario::dias(2026, 3, 15) * 86_400 + 14 * 3600
        );
        assert_eq!(inicio_dia(ts), calendario::dias(2026, 3, 15) * 86_400);
        assert_eq!(inicio_mes(ts), calendario::dias(2026, 3, 1) * 86_400);
    }

    #[test]
    fn bisiesto_ida_y_vuelta() {
        let feb29 = calendario::dias(2024, 2, 29);
        assert_eq!(calendario::fecha(feb29), (2024, 2, 29));
        let ts = feb29 * 86_400 + 23 * 3600 + 59;
        assert_eq!(inicio_mes(ts), calendario::dias(2024, 2, 1) * 86_400);
    }
}
