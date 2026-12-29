//! Control de velocidad (modo silencioso y horario) y carpetas por tipo de contenido.

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Categoría de contenido para organizar descargas en subcarpetas dentro de descargas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TipoContenido {
    /// Películas (`Películas`).
    Peliculas,
    /// Series (`Series`).
    Series,
    /// Música (`Música`).
    Musica,
    /// Juegos (`Juegos`).
    Juegos,
    /// Libros (`Libros`).
    Libros,
    /// Programas (`Programas`).
    Programas,
    /// Modelos (`Modelos`).
    Modelos,
    /// Otros contenidos (`Otros`).
    Otros,
}

impl TipoContenido {
    /// Todos los tipos de contenido disponibles.
    pub const TODOS: [Self; 8] = [
        Self::Peliculas,
        Self::Series,
        Self::Musica,
        Self::Juegos,
        Self::Libros,
        Self::Programas,
        Self::Modelos,
        Self::Otros,
    ];

    /// Nombre de la subcarpeta dentro de la carpeta de descargas.
    #[must_use]
    pub const fn nombre_carpeta(self) -> &'static str {
        match self {
            Self::Peliculas => "Películas",
            Self::Series => "Series",
            Self::Musica => "Música",
            Self::Juegos => "Juegos",
            Self::Libros => "Libros",
            Self::Programas => "Programas",
            Self::Modelos => "Modelos",
            Self::Otros => "Otros",
        }
    }
}

/// Franja horaria con límites de velocidad propios (hora local del equipo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Horario {
    /// Minuto del día en que empieza la franja (`0..=1439`).
    pub desde_min: u16,
    /// Minuto del día en que termina la franja (`0..=1439`; si es menor o igual a `desde_min`,
    /// cruza la medianoche).
    pub hasta_min: u16,
    /// Máscara de días de la semana: bit 0 = lunes … bit 6 = domingo (`0x7F` = todos los días).
    pub dias: u8,
    /// Límite de bajada en bytes/s durante la franja (`None` = sin límite).
    pub bajada: Option<NonZeroU32>,
    /// Límite de subida en bytes/s durante la franja (`None` = sin límite).
    pub subida: Option<NonZeroU32>,
}

impl Horario {
    /// Comprueba si la franja está activa para `dia_lunes_0` (`0..=6`, lunes = 0) y
    /// `minuto_del_dia` (`0..=1439`).
    #[must_use]
    pub const fn activo_en(&self, dia_lunes_0: u8, minuto_del_dia: u16) -> bool {
        if dia_lunes_0 >= 7 || self.dias == 0 {
            return false;
        }
        let bit_hoy = 1u8 << dia_lunes_0;
        let bit_ayer = 1u8 << ((dia_lunes_0 + 6) % 7);
        if self.desde_min < self.hasta_min {
            (self.dias & bit_hoy) != 0
                && minuto_del_dia >= self.desde_min
                && minuto_del_dia < self.hasta_min
        } else if self.desde_min > self.hasta_min {
            // Franja nocturna que cruza medianoche.
            ((self.dias & bit_hoy) != 0 && minuto_del_dia >= self.desde_min)
                || ((self.dias & bit_ayer) != 0 && minuto_del_dia < self.hasta_min)
        } else {
            // Mismo minuto de inicio y fin: cubre las 24 h de los días marcados.
            (self.dias & bit_hoy) != 0
        }
    }
}

/// Lo que puede bajar y subir un motor, en bytes por segundo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cuota {
    pub(crate) bajada: Option<NonZeroU32>,
    pub(crate) subida: Option<NonZeroU32>,
}

/// El límite total, repartido entre los motores: la suma nunca lo pasa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cuotas {
    pub(crate) torrents: Cuota,
    pub(crate) ed2k: Cuota,
    pub(crate) directas: Cuota,
    pub(crate) videos: Cuota,
    /// Las carpetas que se comparten por Tor.
    pub(crate) privadas: Cuota,
    /// Las carpetas que se comparten con cualquiera, que van en otra sesión de torrents.
    pub(crate) publicas: Cuota,
}

impl Cuotas {
    /// En el orden de [`Usos`].
    fn lista(self) -> [Cuota; MOTORES] {
        [
            self.torrents,
            self.ed2k,
            self.directas,
            self.videos,
            self.privadas,
            self.publicas,
        ]
    }

    /// Ninguna cambia más de una décima parte.
    fn se_parecen(self, otras: Self) -> bool {
        let lista = |c: Self| c.lista().map(|c| [c.bajada, c.subida]);
        lista(self)
            .into_iter()
            .flatten()
            .zip(lista(otras).into_iter().flatten())
            .all(|par| match par {
                (Some(a), Some(b)) => a.get().abs_diff(b.get()) <= b.get() / 10,
                (a, b) => a == b,
            })
    }
}

/// Lo que está haciendo un motor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Uso {
    /// Está en esta app: sin él no se le guarda nada.
    pub(crate) existe: bool,
    pub(crate) baja: bool,
    pub(crate) sube: bool,
    pub(crate) bajada: u64,
    pub(crate) subida: u64,
}

/// Los que se reparten el límite.
pub(crate) const MOTORES: usize = 6;

/// Torrents, eD2k, directas, vídeos, carpetas privadas y carpetas públicas, en ese orden.
pub(crate) type Usos = [Uso; MOTORES];

/// El límite más bajo que se puede cumplir entre todos: aMule cuenta en KiB enteros y cero es sin límite,
/// así que por debajo de uno para cada motor la suma se pasaría.
pub(crate) const MINIMO: NonZeroU32 = NonZeroU32::new(4 * 1024).unwrap();
/// aMule, en el orden de [`Usos`].
const ED2K: usize = 1;
/// De cuánto en cuánto se le puede dar a cada motor.
const GRANO: [u64; MOTORES] = [1, 1024, 1, 1, 1, 1];

/// Reparte `total`, que no baja de [`MINIMO`], entre los motores, que piden según `usos` (activo y a cuánto
/// va). `antes` es lo que tenía cada uno: quien no gasta lo suyo deja el resto a los demás, y lo recupera al
/// pedirlo. A cada uno se le da algo que sabe cumplir.
fn repartir(
    total: Option<NonZeroU32>,
    existen: [bool; MOTORES],
    usos: [(bool, u64); MOTORES],
    antes: [Option<NonZeroU32>; MOTORES],
) -> [Option<NonZeroU32>; MOTORES] {
    let Some(total) = total else {
        return [None; MOTORES];
    };
    // Lo mínimo de cada uno sale antes de repartir.
    let minimos: [u64; MOTORES] = std::array::from_fn(|i| if existen[i] { GRANO[i] } else { 0 });
    let total = u64::from(total.max(MINIMO).get()) - minimos.iter().sum::<u64>();
    // Para que uno parado pueda arrancar antes de que se le dé su parte.
    let reserva = (total / 50).max(1);
    let hay_activos = (0..MOTORES).any(|i| existen[i] && usos[i].0);
    let mut pide = [0; MOTORES];
    for i in 0..MOTORES {
        let (activo, velocidad) = usos[i];
        pide[i] = match antes[i].map(|a| u64::from(a.get())) {
            _ if !existen[i] => 0,
            _ if hay_activos && !activo => reserva,
            Some(tenia) if hay_activos && velocidad < tenia / 10 * 9 => {
                (velocidad + velocidad / 3 + total / 20).max(reserva)
            }
            _ => total,
        };
    }
    // Primero los que piden menos que su parte; lo que dejan, para los que quedan.
    let mut orden: [usize; MOTORES] = std::array::from_fn(|i| i);
    orden.sort_by_key(|i| pide[*i]);
    let (mut queda, mut dado) = (total, [0; MOTORES]);
    let mut faltan = pide.iter().filter(|p| **p > 0).count() as u64;
    for i in orden {
        if pide[i] > 0 {
            dado[i] = pide[i].min(queda / faltan.max(1));
            queda -= dado[i];
            faltan -= 1;
        }
    }
    // Lo que no ha pedido nadie, a medias entre los activos: así nadie espera una vuelta para subir.
    let activos: Vec<usize> = (0..MOTORES)
        .filter(|i| existen[*i] && (usos[*i].0 || !hay_activos))
        .collect();
    for i in &activos {
        dado[*i] += queda / activos.len() as u64;
    }
    for i in 0..MOTORES {
        dado[i] += minimos[i];
    }
    let suelto = dado[ED2K] % GRANO[ED2K];
    dado[ED2K] -= suelto;
    // Lo que no llega a un KiB, para otro que lo use; si no hay más que aMule, no se gasta.
    if let Some(otro) = activos.iter().find(|i| **i != ED2K) {
        dado[*otro] += suelto;
    }
    // Un motor que no existe tampoco puede quedarse «sin límite».
    dado.map(|d| NonZeroU32::new(u32::try_from(d.max(1)).unwrap_or(u32::MAX)))
}

/// El más parecido que se puede cumplir.
fn cumplible(limite: Option<NonZeroU32>) -> Option<NonZeroU32> {
    limite.map(|l| l.max(MINIMO))
}

/// El más bajo de los dos; sin ninguno, sin límite.
fn el_menor(a: Option<NonZeroU32>, b: Option<NonZeroU32>) -> Option<NonZeroU32> {
    a.into_iter().chain(b).min()
}

/// Estado interno de límites de velocidad, modo silencioso y horario.
#[derive(Default)]
pub(crate) struct ControlVelocidad {
    usos: Usos,
    cuotas: Cuotas,
    /// Con qué límites se repartió la última vez; nada si desde entonces ha cambiado lo que baja.
    repartido: Option<(Option<NonZeroU32>, Option<NonZeroU32>)>,
    /// Los límites del último reparto, haya cambiado o no lo que baja.
    repartido_con: Option<(Option<NonZeroU32>, Option<NonZeroU32>)>,
    bajada_usuario: Option<NonZeroU32>,
    subida_usuario: Option<NonZeroU32>,
    silencioso: bool,
    previo_silencioso: Option<(Option<NonZeroU32>, Option<NonZeroU32>)>,
    medida_bajada: u64,
    medida_subida: u64,
    muestras_bajada: Muestras,
    muestras_subida: Muestras,
    horario: Option<Horario>,
    /// Las horas a las que se baja; nada es a cualquiera.
    horas_de_bajar: Option<Horario>,
    ultimo_reloj: Option<(Instant, u8, u16)>,
}

impl ControlVelocidad {
    pub(crate) fn fijar_usuario(&mut self, bajada: Option<NonZeroU32>, subida: Option<NonZeroU32>) {
        let (bajada, subida) = (cumplible(bajada), cumplible(subida));
        self.bajada_usuario = bajada;
        self.subida_usuario = subida;
        if self.silencioso {
            // Si la persona cambia los límites durante el modo silencioso, al apagarlo volverán
            // los nuevos límites que acaba de indicar.
            self.previo_silencioso = Some((bajada, subida));
        }
    }

    pub(crate) fn registrar_medida(&mut self, bajada: u64, subida: u64) {
        self.registrar_medida_en(bajada, subida, Instant::now());
    }

    fn registrar_medida_en(&mut self, bajada: u64, subida: u64, ahora: Instant) {
        // En modo tranquilo la velocidad ya va frenada: tomarla de referencia la frenaría otra vez,
        // y otra.
        if self.silencioso {
            return;
        }
        if let Some(medida) = self.muestras_bajada.anotar(bajada, ahora) {
            self.medida_bajada = medida;
        }
        if let Some(medida) = self.muestras_subida.anotar(subida, ahora) {
            self.medida_subida = medida;
        }
    }

    pub(crate) fn fijar_horario(&mut self, horario: Option<Horario>) {
        self.horario = horario.map(|h| Horario {
            bajada: cumplible(h.bajada),
            subida: cumplible(h.subida),
            ..h
        });
    }

    pub(crate) fn fijar_horas_de_bajar(&mut self, horas: Option<Horario>) {
        self.horas_de_bajar = horas;
    }

    /// ¿Es una hora a la que no se baja nada?
    pub(crate) fn cerrado(&mut self) -> bool {
        let (dia, min) = self.ahora_local();
        self.horas_de_bajar.is_some_and(|h| !h.activo_en(dia, min))
    }

    pub(crate) fn en_franja(&mut self) -> bool {
        let (dia, min) = self.ahora_local();
        self.horario.is_some_and(|h| h.activo_en(dia, min))
    }

    pub(crate) fn modo_silencioso(&mut self, activo: bool) {
        let (dia, min) = self.ahora_local();
        self.modo_silencioso_en(activo, dia, min);
    }

    pub(crate) fn modo_silencioso_en(
        &mut self,
        activo: bool,
        dia_lunes_0: u8,
        minuto_del_dia: u16,
    ) {
        if activo && !self.silencioso {
            let previos = self.limites_base_en(dia_lunes_0, minuto_del_dia);
            self.previo_silencioso = Some(previos);
            self.silencioso = true;
        } else if !activo && self.silencioso {
            self.silencioso = false;
            self.previo_silencioso = None;
        }
    }

    pub(crate) fn limites_efectivos(&mut self) -> (Option<NonZeroU32>, Option<NonZeroU32>) {
        let (dia, min) = self.ahora_local();
        self.limites_efectivos_en(dia, min)
    }

    pub(crate) fn limites_efectivos_en(
        &self,
        dia_lunes_0: u8,
        minuto_del_dia: u16,
    ) -> (Option<NonZeroU32>, Option<NonZeroU32>) {
        let base = self.limites_base_en(dia_lunes_0, minuto_del_dia);
        if !self.silencioso {
            return base;
        }
        let ref_bajada = if self.medida_bajada > 0 {
            self.medida_bajada
        } else {
            self.previo_silencioso
                .and_then(|(b, _)| b)
                .or(base.0)
                .map_or(0, |v| u64::from(v.get()))
        };
        let ref_subida = if self.medida_subida > 0 {
            self.medida_subida
        } else {
            self.previo_silencioso
                .and_then(|(_, s)| s)
                .or(base.1)
                .map_or(0, |v| u64::from(v.get()))
        };

        // Encendido sin haber bajado nada no hay velocidad que rebajar: sin este tope no frenaría.
        let bajada_sil = escalar_bps(ref_bajada, 50).or(NonZeroU32::new(TRANQUILO_BAJADA));
        let subida_sil = escalar_bps(ref_subida, 10).or(NonZeroU32::new(TRANQUILO_SUBIDA));

        (el_menor(bajada_sil, base.0), el_menor(subida_sil, base.1))
    }

    /// Qué está haciendo cada motor, para repartir entre los que bajan o suben de verdad.
    pub(crate) fn anotar_usos(&mut self, usos: Usos) {
        self.usos = usos;
        self.repartido = None;
    }

    pub(crate) fn usos(&self) -> Usos {
        self.usos
    }

    /// Qué motores hay, sin cambiar lo que se sabe de ellos.
    pub(crate) fn anotar_existen(&mut self, existen: [bool; MOTORES]) {
        if self.usos.map(|u| u.existe) != existen {
            for (uso, existe) in self.usos.iter_mut().zip(existen) {
                uso.existe = existe;
            }
            self.repartido = None;
        }
    }

    /// Lo que toca ahora a cada motor.
    pub(crate) fn cuotas(&mut self) -> Cuotas {
        let limites = self.limites_efectivos();
        // Con la misma medida no se reparte dos veces: aún no se ha visto qué ha hecho la primera.
        if self.repartido == Some(limites) {
            return self.cuotas;
        }
        let los_de_antes = self.repartido_con == Some(limites);
        (self.repartido, self.repartido_con) = (Some(limites), Some(limites));
        let (bajada, subida) = limites;
        let (u, c) = (self.usos, self.cuotas);
        // Las directas y los vídeos no suben nada.
        let suben = [
            u[0].existe,
            u[1].existe,
            false,
            false,
            u[4].existe,
            u[5].existe,
        ];
        let b = repartir(
            bajada,
            u.map(|u| u.existe),
            u.map(|u| (u.baja, u.bajada)),
            c.lista().map(|c| c.bajada),
        );
        let s = repartir(
            subida,
            suben,
            u.map(|u| (u.sube, u.subida)),
            c.lista().map(|c| c.subida),
        );
        let de = |i: usize| Cuota {
            bajada: b[i],
            subida: s[i],
        };
        self.cuotas = Cuotas {
            torrents: de(0),
            ed2k: de(ED2K),
            directas: de(2),
            videos: de(3),
            privadas: de(4),
            publicas: de(5),
        };
        // Por una diferencia pequeña no se cambia nada: los motores tardan en asentarse en cada límite.
        if los_de_antes && self.cuotas.se_parecen(c) {
            self.cuotas = c;
        }
        self.cuotas
    }

    fn limites_base_en(
        &self,
        dia_lunes_0: u8,
        minuto_del_dia: u16,
    ) -> (Option<NonZeroU32>, Option<NonZeroU32>) {
        // El horario es para ir más despacio: si el límite de siempre es menor, manda él.
        match self.horario {
            Some(h) if h.activo_en(dia_lunes_0, minuto_del_dia) => (
                el_menor(h.bajada, self.bajada_usuario),
                el_menor(h.subida, self.subida_usuario),
            ),
            _ => (self.bajada_usuario, self.subida_usuario),
        }
    }

    /// Como si fuera esa hora, durante un rato.
    #[cfg(test)]
    pub(crate) fn es_la_hora(&mut self, dia: u8, min: u16) {
        self.ultimo_reloj = Some((Instant::now(), dia, min));
    }

    fn ahora_local(&mut self) -> (u8, u16) {
        let ahora = Instant::now();
        if let Some((inst, dia, min)) = self.ultimo_reloj
            && ahora.duration_since(inst) < Duration::from_secs(15)
        {
            return (dia, min);
        }
        let (dia, min) = dia_y_minuto_local();
        self.ultimo_reloj = Some((ahora, dia, min));
        (dia, min)
    }
}

/// Cuánto vale una velocidad medida como referencia del modo tranquilo.
const VIGENCIA_MEDIDA: Duration = Duration::from_secs(10 * 60);
/// Cuántas se guardan: unos dos minutos de descarga.
const MUESTRAS: usize = 120;

/// Las últimas velocidades vistas. La referencia es la del medio: ni el pico con el que estrena una
/// descarga ni la cola lenta con la que acaba dicen lo que da la conexión.
#[derive(Default)]
struct Muestras(VecDeque<(Instant, u64)>);

impl Muestras {
    fn anotar(&mut self, velocidad: u64, ahora: Instant) -> Option<u64> {
        if velocidad == 0 {
            return None;
        }
        self.0
            .retain(|(t, _)| ahora.duration_since(*t) <= VIGENCIA_MEDIDA);
        if self.0.len() == MUESTRAS {
            self.0.pop_front();
        }
        self.0.push_back((ahora, velocidad));
        let mut ordenadas: Vec<u64> = self.0.iter().map(|(_, v)| *v).collect();
        ordenadas.sort_unstable();
        ordenadas.get((ordenadas.len() - 1) / 2).copied()
    }
}

/// Topes del modo tranquilo mientras no se conoce la conexión, en bytes por segundo.
const TRANQUILO_BAJADA: u32 = 512 << 10;
const TRANQUILO_SUBIDA: u32 = 128 << 10;

fn escalar_bps(base: u64, porcentaje: u64) -> Option<NonZeroU32> {
    if base == 0 {
        return None;
    }
    let calculado = (base.saturating_mul(porcentaje) / 100)
        .max(u64::from(MINIMO.get()))
        .min(u64::from(u32::MAX));
    NonZeroU32::new(calculado as u32)
}

/// Día de la semana (`0` = lunes … `6` = domingo) y minuto del día (`0..=1439`) en hora local.
pub(crate) fn dia_y_minuto_local() -> (u8, u16) {
    let segs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    en_hora_local(i64::try_from(segs).unwrap_or_default())
}

/// Lo mismo, de un momento en segundos Unix. Se mira cada pocos segundos: sin lanzar ningún programa.
fn en_hora_local(unix: i64) -> (u8, u16) {
    // SAFETY: `libc::tm` son enteros y un puntero que `localtime_r` rellena; a cero es un valor válido.
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: los dos punteros son de variables locales que viven durante la llamada.
    unsafe { libc::localtime_r(&raw const unix, &raw mut t) };
    // En C la semana empieza en domingo.
    let dia = (t.tm_wday + 6).rem_euclid(7);
    (dia as u8, (t.tm_hour * 60 + t.tm_min) as u16)
}

/// Guarda de bloqueo tolerante a pánicos para `ControlVelocidad`.
pub(crate) fn bloquear_control(
    m: &Mutex<ControlVelocidad>,
) -> std::sync::MutexGuard<'_, ControlVelocidad> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_hora_es_la_de_este_mac() {
        // En invierno y en verano, y a los dos lados de la medianoche y de la semana.
        for unix in [
            1_700_000_000_i64,
            1_720_000_000,
            1_704_063_599,
            1_704_067_200,
        ] {
            let dicho = std::process::Command::new("/bin/date")
                .args(["-r", &unix.to_string(), "+%u %H %M"])
                .output()
                .expect("date");
            let dicho = String::from_utf8_lossy(&dicho.stdout).into_owned();
            let n: Vec<u16> = dicho
                .split_whitespace()
                .map(|x| x.parse().expect("número"))
                .collect();
            let (dia, minuto) = en_hora_local(unix);
            assert_eq!(
                (u16::from(dia) + 1, minuto),
                (n[0], n[1] * 60 + n[2]),
                "{unix}"
            );
        }
    }

    #[test]
    fn ni_el_pico_del_principio_ni_la_cola_lenta_fijan_la_referencia() {
        let mut ctrl = ControlVelocidad::default();
        let antes = Instant::now();
        let segundo = |n| antes + Duration::from_secs(n);
        ctrl.registrar_medida_en(30_000_000, 1_000_000, segundo(0));
        for n in 1..20 {
            ctrl.registrar_medida_en(10_000_000, 1_000_000, segundo(n));
        }
        ctrl.registrar_medida_en(40_000, 5_000, segundo(20));
        ctrl.modo_silencioso_en(true, 0, 600);
        let (bajada, subida) = ctrl.limites_efectivos_en(0, 600);
        assert_eq!(bajada, NonZeroU32::new(5_000_000));
        assert_eq!(subida, NonZeroU32::new(100_000));
        // Pasado un rato, lo viejo no cuenta: la red puede haber cambiado.
        ctrl.modo_silencioso_en(false, 0, 600);
        ctrl.registrar_medida_en(2_000_000, 0, segundo(20) + VIGENCIA_MEDIDA * 2);
        ctrl.modo_silencioso_en(true, 0, 600);
        assert_eq!(
            ctrl.limites_efectivos_en(0, 600).0,
            NonZeroU32::new(1_000_000)
        );
    }

    /// La suma no pasa del total en ningún caso, y quien pide más que los demás se queda con lo que sobra.
    #[test]
    fn el_reparto_suma_lo_que_hay_y_no_desperdicia_nada() {
        let suma = |r: [Option<NonZeroU32>; MOTORES], existen: [bool; MOTORES]| -> u64 {
            r.iter()
                .zip(existen)
                .filter(|(_, e)| *e)
                .map(|(c, _)| u64::from(c.expect("con límite").get()))
                .sum()
        };
        let velocidades = [0, 5_000, 400_000, 3_000_000];
        for total in [MINIMO.get(), 5_000, 30_000, 100_000, 524_288, 10_485_760] {
            for mascara in 1..64_u8 {
                let existen: [bool; MOTORES] = std::array::from_fn(|i| mascara & (1 << i) != 0);
                for activos in 0..64_u8 {
                    for giro in 0..4 {
                        let usos: [(bool, u64); MOTORES] = std::array::from_fn(|i| {
                            (activos & (1 << i) != 0, velocidades[(i + giro) % 4])
                        });
                        let mut antes = [None; MOTORES];
                        // Vuelta tras vuelta, con cada uno bajando lo que se le deja.
                        for _ in 0..4 {
                            let vistos: [(bool, u64); MOTORES] = std::array::from_fn(|i| {
                                let tope =
                                    antes[i].map_or(u64::MAX, |a: NonZeroU32| a.get().into());
                                let (activo, puede) = usos[i];
                                (activo, puede.min(tope))
                            });
                            antes = repartir(NonZeroU32::new(total), existen, vistos, antes);
                            let suma = suma(antes, existen);
                            assert!(suma <= u64::from(total), "{suma} de {total}: {usos:?}");
                            let de_amule = antes[ED2K].expect("con límite").get();
                            assert!(!existen[ED2K] || de_amule % 1024 == 0, "{de_amule}");
                            let hay = (0..MOTORES).any(|i| existen[i] && usos[i].0);
                            if hay {
                                // Solo con aMule se pierde lo que no llega a un KiB.
                                let entero = u64::from(total).saturating_sub(1023);
                                assert!(suma * 100 >= entero * 93, "{suma} de {total}");
                            }
                        }
                    }
                }
            }
        }
        // Uno atascado no se lleva la mitad de la conexión.
        let n = NonZeroU32::new;
        let quietos = [
            (true, 0),
            (false, 0),
            (true, 450_000),
            (false, 0),
            (false, 0),
            (false, 0),
        ];
        let r = repartir(
            n(1_000_000),
            [true; MOTORES],
            quietos,
            [n(480_000); MOTORES],
        );
        assert!(r[2].expect("tope").get() > 850_000, "{r:?}");
        assert_eq!(repartir(None, [true; MOTORES], quietos, r), [None; MOTORES]);
    }

    /// Con 1 B/s para todos, a aMule se le daba 1 KiB/s y se pasaba.
    #[test]
    fn un_limite_que_no_se_puede_cumplir_sube_al_minimo_y_la_suma_lo_respeta() {
        for pedido in [1, 512, 1_023, 1_024, 4_096, 4_097] {
            let mut ctrl = ControlVelocidad::default();
            let pedido = NonZeroU32::new(pedido);
            ctrl.fijar_usuario(pedido, pedido);
            ctrl.anotar_existen([true; MOTORES]);
            let (bajada, subida) = ctrl.limites_efectivos();
            assert_eq!(bajada, pedido.max(Some(MINIMO)));
            let c = ctrl.cuotas();
            let suma = |lista: &[Option<NonZeroU32>]| -> u32 {
                lista.iter().map(|c| c.expect("con límite").get()).sum()
            };
            assert!(suma(&c.lista().map(|c| c.bajada)) <= bajada.expect("tope").get());
            let suben = [c.torrents, c.ed2k, c.privadas, c.publicas].map(|c| c.subida);
            assert!(suma(&suben) <= subida.expect("tope").get());
        }
        // El modo tranquilo y el horario tampoco piden menos.
        let mut ctrl = ControlVelocidad::default();
        ctrl.fijar_horario(Some(Horario {
            desde_min: 0,
            hasta_min: 0,
            dias: 0x7F,
            bajada: NonZeroU32::new(10),
            subida: None,
        }));
        assert_eq!(ctrl.limites_efectivos_en(0, 600).0, Some(MINIMO));
        ctrl.fijar_horario(None);
        ctrl.registrar_medida(2_000, 2_000);
        ctrl.modo_silencioso_en(true, 0, 600);
        let minimos = (Some(MINIMO), Some(MINIMO));
        assert_eq!(ctrl.limites_efectivos_en(0, 600), minimos);
    }

    #[test]
    fn el_modo_tranquilo_frena_aunque_no_se_conozca_la_conexion() {
        let mut ctrl = ControlVelocidad::default();
        ctrl.modo_silencioso_en(true, 0, 600);
        let topes = (
            NonZeroU32::new(TRANQUILO_BAJADA),
            NonZeroU32::new(TRANQUILO_SUBIDA),
        );
        assert_eq!(ctrl.limites_efectivos_en(0, 600), topes);
        // Lo que se mide ya frenado no se toma por la velocidad de la conexión.
        ctrl.registrar_medida(1 << 20, 128 << 10);
        assert_eq!(ctrl.limites_efectivos_en(0, 600), topes);
        ctrl.modo_silencioso_en(false, 0, 600);
        assert_eq!(ctrl.limites_efectivos_en(0, 600), (None, None));
    }

    #[test]
    fn carpetas_por_tipo_tienen_nombres_en_espanol() {
        assert_eq!(TipoContenido::TODOS.len(), 8);
        assert_eq!(TipoContenido::Peliculas.nombre_carpeta(), "Películas");
        assert_eq!(TipoContenido::Series.nombre_carpeta(), "Series");
        assert_eq!(TipoContenido::Musica.nombre_carpeta(), "Música");
        assert_eq!(TipoContenido::Juegos.nombre_carpeta(), "Juegos");
        assert_eq!(TipoContenido::Libros.nombre_carpeta(), "Libros");
        assert_eq!(TipoContenido::Programas.nombre_carpeta(), "Programas");
        assert_eq!(TipoContenido::Modelos.nombre_carpeta(), "Modelos");
        assert_eq!(TipoContenido::Otros.nombre_carpeta(), "Otros");
    }

    #[test]
    fn horario_mismo_dia_y_cruce_de_medianoche() {
        // Lunes a viernes, 09:00 a 17:00.
        let oficina = Horario {
            desde_min: 9 * 60,
            hasta_min: 17 * 60,
            dias: 0b001_1111,
            bajada: NonZeroU32::new(1_000_000),
            subida: NonZeroU32::new(200_000),
        };
        assert!(oficina.activo_en(0, 9 * 60));
        assert!(oficina.activo_en(4, 16 * 60 + 59));
        assert!(!oficina.activo_en(0, 17 * 60));
        assert!(!oficina.activo_en(5, 12 * 60)); // sábado

        // Domingo por la noche a lunes por la mañana (23:00 -> 07:00).
        let nocturno = Horario {
            desde_min: 23 * 60,
            hasta_min: 7 * 60,
            dias: 1 << 6, // domingo
            bajada: None,
            subida: None,
        };
        assert!(nocturno.activo_en(6, 23 * 60));
        assert!(nocturno.activo_en(0, 6 * 60 + 59));
        assert!(!nocturno.activo_en(0, 7 * 60));
        assert!(!nocturno.activo_en(0, 23 * 60));
    }

    #[test]
    fn modo_silencioso_aplica_50_y_10_por_ciento_y_restaura() {
        let mut ctrl = ControlVelocidad::default();
        let usr_b = NonZeroU32::new(10_000_000);
        let usr_s = NonZeroU32::new(5_000_000);
        ctrl.fijar_usuario(usr_b, usr_s);
        ctrl.registrar_medida(1_000_000, 500_000);

        ctrl.modo_silencioso_en(true, 0, 600);
        let (b, s) = ctrl.limites_efectivos_en(0, 600);
        assert_eq!(b, NonZeroU32::new(500_000));
        assert_eq!(s, NonZeroU32::new(50_000));
        // Ya frenada, no se frena sobre lo frenado.
        for _ in 0..3 {
            ctrl.registrar_medida(500_000, 50_000);
            assert_eq!(ctrl.limites_efectivos_en(0, 600), (b, s));
        }

        ctrl.modo_silencioso_en(false, 0, 600);
        assert_eq!(ctrl.limites_efectivos_en(0, 600), (usr_b, usr_s));
    }

    #[test]
    fn horario_interactua_con_modo_silencioso() {
        let mut ctrl = ControlVelocidad::default();
        let usr_b = NonZeroU32::new(8_000_000);
        ctrl.fijar_usuario(usr_b, None);
        ctrl.fijar_horario(Some(Horario {
            desde_min: 540,
            hasta_min: 1020,
            dias: 0x7F,
            bajada: NonZeroU32::new(2_000_000),
            subida: NonZeroU32::new(100_000),
        }));
        assert_eq!(
            ctrl.limites_efectivos_en(2, 600),
            (NonZeroU32::new(2_000_000), NonZeroU32::new(100_000))
        );
        assert_eq!(ctrl.limites_efectivos_en(2, 1200), (usr_b, None));

        // Encender y apagar modo silencioso dentro del horario devuelve el límite del horario.
        ctrl.registrar_medida(1_000_000, 200_000);
        ctrl.modo_silencioso_en(true, 2, 600);
        assert_eq!(
            ctrl.limites_efectivos_en(2, 600),
            (NonZeroU32::new(500_000), NonZeroU32::new(20_000))
        );
        ctrl.modo_silencioso_en(false, 2, 600);
        assert_eq!(
            ctrl.limites_efectivos_en(2, 600),
            (NonZeroU32::new(2_000_000), NonZeroU32::new(100_000))
        );
    }
}
