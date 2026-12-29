//! Música de AHX y HivelyTracker: ondas sencillas, filtradas y recortadas al vuelo por un programa que lleva cada
//! instrumento. Es el reproductor de HivelyTracker (BSD-3-Clause, © Pete Gordon) pasado a Rust.

use std::sync::LazyLock;

use crate::bytes::{be16, nombre, trozo, u8_en};
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;
/// El reloj del chip de sonido de un Amiga europeo.
const RELOJ: f64 = 3_546_895.0;
/// Lo que dura una onda, repetida las veces que quepa.
const ONDA: usize = 0x280;
const VUELTA: u32 = (ONDA as u32) << 16;
const RUIDO: usize = ONDA * 3;
/// Todas las ondas con un mismo filtro: triángulos y sierras de seis largos, 32 cuadradas y el ruido.
const JUEGO: usize = 0xFC + 0xFC + 0x80 * 0x1F + 0x80 + RUIDO;
const SIERRAS: usize = 0xFC;
const CUADRADAS: usize = 0xFC * 2;
const RUIDOS: usize = CUADRADAS + 0x80 * 0x20;
/// Dónde empieza, entre las de su forma, la de cada largo.
const LARGOS: [usize; 6] = [0, 4, 12, 28, 60, 124];
/// Sin filtro. Por debajo se quitan los agudos y por encima, los graves.
const ABIERTO: i32 = 32;
/// Al cambiar de nota deja de mandar.
const SIN_TRASPORTE: i32 = 1000;
const TRIANGULO: u8 = 0;
const SIERRA: u8 = 1;
const CUADRADA: u8 = 2;
const DE_RUIDO: u8 = 3;

const PERIODOS: [u16; 61] = [
    0x0000, 0x0D60, 0x0CA0, 0x0BE8, 0x0B40, 0x0A98, 0x0A00, 0x0970, 0x08E8, 0x0868, 0x07F0, 0x0780,
    0x0714, 0x06B0, 0x0650, 0x05F4, 0x05A0, 0x054C, 0x0500, 0x04B8, 0x0474, 0x0434, 0x03F8, 0x03C0,
    0x038A, 0x0358, 0x0328, 0x02FA, 0x02D0, 0x02A6, 0x0280, 0x025C, 0x023A, 0x021A, 0x01FC, 0x01E0,
    0x01C5, 0x01AC, 0x0194, 0x017D, 0x0168, 0x0153, 0x0140, 0x012E, 0x011D, 0x010D, 0x00FE, 0x00F0,
    0x00E2, 0x00D6, 0x00CA, 0x00BE, 0x00B4, 0x00AA, 0x00A0, 0x0097, 0x008F, 0x0087, 0x007F, 0x0078,
    0x0071,
];

const VIBRATO: [i16; 32] = [
    0, 24, 49, 74, 97, 120, 141, 161, 180, 197, 212, 224, 235, 244, 250, 253, 255, 253, 250, 244,
    235, 224, 212, 197, 180, 161, 141, 120, 97, 74, 49, 24,
];

/// Los 63 juegos de ondas: 31 sin agudos, el abierto y 31 sin graves.
static ONDAS: LazyLock<Vec<i8>> = LazyLock::new(ondas);

fn ondas() -> Vec<i8> {
    let mut base = Vec::with_capacity(JUEGO);
    for n in 2..8 {
        triangulo(&mut base, 1 << n);
    }
    for n in 2..8 {
        let largo = 1_i32 << n;
        base.extend((0..largo).map(|i| (-128 + i * (256 / (largo - 1))) as i8));
    }
    for i in 1..=0x20 {
        base.extend(std::iter::repeat_n(-128, (0x40 - i) * 2));
        base.extend(std::iter::repeat_n(127, i * 2));
    }
    ruido(&mut base);
    let mut todas = vec![0; JUEGO * 63];
    todas[JUEGO * 31..JUEGO * 32].copy_from_slice(&base);
    let largos = (2..8)
        .chain(2..8)
        .map(|n| 1 << n)
        .chain([0x80; 32])
        .chain([RUIDO]);
    let tramos: Vec<_> = largos
        .scan(0, |va, n| {
            *va += n;
            Some(*va - n..*va)
        })
        .collect();
    for filtro in 0..31 {
        let fuerza = 25 + 9 * filtro as i32;
        for t in &tramos {
            let (mut medio, mut bajo) = (0, 0);
            // La primera vuelta es para que el filtro coja carrerilla.
            for guarda in [false, true] {
                for i in t.clone() {
                    let alto = recorta((i32::from(base[i]) << 16) - medio - bajo);
                    medio = recorta(medio + (alto >> 8) * fuerza);
                    bajo = recorta(bajo + (medio >> 8) * fuerza);
                    if guarda {
                        todas[JUEGO * filtro + i] = (bajo >> 16) as i8;
                        todas[JUEGO * (filtro + 32) + i] = (alto >> 16) as i8;
                    }
                }
            }
        }
    }
    todas
}

fn recorta(v: i32) -> i32 {
    match v >> 16 {
        128.. => 127 << 16,
        ..-128 => -(128 << 16),
        _ => v,
    }
}

fn triangulo(b: &mut Vec<i8>, largo: usize) {
    let desde = b.len();
    let cuarto = largo / 4;
    let paso = 128 / cuarto;
    b.extend((0..cuarto).map(|i| (i * paso) as i8));
    b.push(127);
    b.extend((1..cuarto).map(|i| (128 - i * paso) as i8));
    for i in desde..desde + largo / 2 {
        let v = b[i];
        b.push(if v == 127 { -128 } else { -v });
    }
}

fn ruido(b: &mut Vec<i8>) {
    let mut r = 0x4159_5321_u32;
    for _ in 0..RUIDO {
        b.push(match (r & 0x100 != 0, r & 0x8000 != 0) {
            (false, _) => r as i8,
            (true, true) => -128,
            (true, false) => 127,
        });
        r = r.rotate_right(5) ^ 0x9A;
        let antes = r as u16;
        r = r.rotate_left(2);
        let ahora = r as u16;
        r = r & 0xFFFF_0000 | u32::from(ahora ^ antes.wrapping_add(ahora));
        r = r.rotate_right(3);
    }
}

/// Lo que se oye por cada lado, según dónde cae la voz.
fn lados(donde: i32) -> [i32; 2] {
    match donde {
        0 => [255, 0],
        255 => [0, 255],
        _ => {
            let a = f64::from(donde) / 256.0 * std::f64::consts::FRAC_PI_2;
            [(a.cos() * 255.0) as i32, (a.sin() * 255.0) as i32]
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Casilla {
    nota: u8,
    instrumento: u8,
    efectos: [(u8, u8); 2],
}

/// Una línea del programa de un instrumento.
#[derive(Clone, Copy, Default)]
struct Linea {
    nota: u8,
    onda: u8,
    fija: bool,
    ordenes: [(u8, u8); 2],
}

/// Cuánto tarda cada parte y a qué volumen llega.
#[derive(Clone, Copy, Default)]
struct Envolvente {
    sube: (i32, i32),
    baja: (i32, i32),
    sostiene: i32,
    suelta: (i32, i32),
}

#[derive(Clone, Default)]
struct Instrumento {
    volumen: u8,
    largo: usize,
    filtro: [u8; 2],
    filtro_cada: u8,
    cuadrada: [u8; 2],
    cuadrada_cada: u8,
    vibrato_espera: u8,
    vibrato_ritmo: u8,
    vibrato_hondo: u8,
    corta_suelta: bool,
    corta: u8,
    envolvente: Envolvente,
    cada: u8,
    programa: Vec<Linea>,
}

struct Pieza {
    version: u8,
    canales: usize,
    /// Por posición: qué tira toca cada canal y cuánto la sube.
    posiciones: Vec<Vec<(u8, i8)>>,
    tiras: Vec<Vec<Casilla>>,
    filas: usize,
    instrumentos: Vec<Instrumento>,
    vuelve: usize,
    /// Dónde empieza cada canción.
    canciones: Vec<usize>,
    /// Veces por cada cincuentavo de segundo que se mueve todo.
    veces: u32,
    ganancia: i32,
    /// A qué lado caen los canales, a pares cruzados.
    reparto: [i32; 2],
    titulo: String,
}

pub fn lo_es(cabeza: &[u8]) -> bool {
    let version = cabeza.get(3).copied().unwrap_or(255);
    cabeza.starts_with(b"THX") && version < 3 || cabeza.starts_with(b"HVL") && version < 2
}

fn leer(b: &[u8]) -> Res<Pieza> {
    let de_amiga = b.starts_with(b"THX");
    let c = trozo(b, 0, if de_amiga { 14 } else { 16 })?;
    let posiciones = usize::from(be16(c, 6)? & 0xFFF);
    let (filas, tiras, instrumentos, canciones) =
        (usize::from(c[10]), c[11], usize::from(c[12]), c[13]);
    let sin_primera = c[6] & 0x80 != 0;
    if posiciones == 0 || posiciones > 1000 || !(1..=64).contains(&filas) || instrumentos > 64 {
        return Err(Falla::Danado);
    }
    let (canales, vuelve, ganancia, abre) = if de_amiga {
        (4, usize::from(be16(c, 8)?), 76, 2)
    } else {
        let vuelve = usize::from(be16(c, 8)? & 0x3FF);
        (
            usize::from(c[8] >> 2) + 4,
            vuelve,
            i32::from(c[14]),
            c[15].min(4),
        )
    };
    if canales > 16 {
        return Err(Falla::Danado);
    }
    let mut p = Pieza {
        version: c[3],
        canales,
        posiciones: Vec::with_capacity(posiciones),
        tiras: Vec::with_capacity(usize::from(tiras) + 1),
        filas,
        instrumentos: vec![Instrumento::default()],
        vuelve: vuelve.min(posiciones - 1),
        canciones: vec![0],
        veces: u32::from(c[6] >> 5 & 3) + 1,
        ganancia: ganancia * 256 / 100,
        reparto: [
            [128, 96, 64, 32, 0][usize::from(abre)],
            [128, 160, 193, 225, 255][usize::from(abre)],
        ],
        titulo: nombre(b.get(usize::from(be16(c, 4)?)..).unwrap_or_default()),
    };
    let mut va = c.len();
    for _ in 0..canciones {
        let d = usize::from(be16(b, va)?);
        p.canciones.push(if d < posiciones { d } else { 0 });
        va += 2;
    }
    for _ in 0..posiciones {
        let t = trozo(b, va, canales * 2)?;
        va += canales * 2;
        p.posiciones.push(
            t.as_chunks::<2>()
                .0
                .iter()
                .map(|x| (x[0], x[1] as i8))
                .collect(),
        );
    }
    for n in 0..=tiras {
        let mut tira = vec![Casilla::default(); filas];
        if n > 0 || !sin_primera {
            for x in &mut tira {
                if de_amiga {
                    let t = trozo(b, va, 3)?;
                    va += 3;
                    x.nota = t[0] >> 2;
                    x.instrumento = (t[0] & 3) << 4 | t[1] >> 4;
                    x.efectos[0] = (t[1] & 15, t[2]);
                } else if u8_en(b, va)? == 0x3F {
                    va += 1;
                } else {
                    let t = trozo(b, va, 5)?;
                    va += 5;
                    (x.nota, x.instrumento) = (t[0], t[1]);
                    x.efectos = [(t[2] >> 4, t[3]), (t[2] & 15, t[4])];
                }
                x.nota = x.nota.min(60);
            }
        }
        p.tiras.push(tira);
    }
    for _ in 0..instrumentos {
        let t = trozo(b, va, 22)?;
        va += 22;
        let mut i = Instrumento {
            volumen: t[0].min(64),
            largo: usize::from(t[1] & 7).min(5),
            filtro: [t[12] & 0x7F, t[19] & 0x3F],
            filtro_cada: t[1] >> 3 | t[12] >> 2 & 0x20,
            cuadrada: [t[16], t[17]],
            cuadrada_cada: t[18],
            vibrato_espera: t[13],
            vibrato_ritmo: t[15],
            vibrato_hondo: t[14] & 15,
            corta_suelta: t[14] & 0x80 != 0,
            corta: t[14] >> 4 & 7,
            envolvente: Envolvente {
                sube: (t[2].into(), t[3].into()),
                baja: (t[4].into(), t[5].into()),
                sostiene: t[6].into(),
                suelta: (t[7].into(), t[8].into()),
            },
            cada: t[20],
            programa: Vec::with_capacity(t[21].into()),
        };
        for _ in 0..t[21] {
            i.programa.push(if de_amiga {
                let t = trozo(b, va, 4)?;
                va += 4;
                let orden = |n: u8, con: u8| {
                    let n = match n & 7 {
                        6 => 12,
                        7 => 15,
                        n => n,
                    };
                    // Los de la primera versión no tenían filtros: el que lo pida, por error.
                    (n, if c[3] == 0 && n == 4 { con & 15 } else { con })
                };
                Linea {
                    nota: t[1] & 0x3F,
                    onda: t[0] << 1 & 6 | t[1] >> 7,
                    fija: t[1] & 0x40 != 0,
                    ordenes: [orden(t[0] >> 2, t[2]), orden(t[0] >> 5, t[3])],
                }
            } else {
                let t = trozo(b, va, 5)?;
                va += 5;
                Linea {
                    nota: t[2] & 0x3F,
                    onda: t[1] & 7,
                    fija: t[2] & 0x40 != 0,
                    ordenes: [(t[0] & 15, t[3]), (t[1] >> 3 & 15, t[4])],
                }
            });
        }
        p.instrumentos.push(i);
    }
    Ok(p)
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let p = leer(b)?;
    let suya = Pista::default();
    let una = p.canciones.len() == 1;
    let mut pistas = vec![suya; p.canciones.len()];
    if una {
        pistas[0].titulo.clone_from(&p.titulo);
    }
    Ok(Cartel {
        formato: if b.starts_with(b"THX") {
            "Música de AHX"
        } else {
            "Música de HivelyTracker"
        }
        .to_owned(),
        album: if una { String::new() } else { p.titulo },
        pistas,
        ..Cartel::default()
    })
}

/// La voz de anillo: otra onda que multiplica a la primera.
#[derive(Default)]
struct Anillo {
    onda: Vec<i8>,
    forma: u8,
    nueva: bool,
    base: i32,
    fijo: bool,
    fase: u32,
    paso: u32,
}

struct Voz {
    /// Qué instrumento lleva; el cero no es ninguno.
    instrumento: usize,
    trasporte: i32,
    trasporte_fijo: i32,
    siguiente: usize,
    tira: usize,
    nivel: i32,
    envolvente: Envolvente,
    nota: i32,
    nota_suya: i32,
    fija: bool,
    volumen: i32,
    volumen_programa: i32,
    volumen_canal: i32,
    sube: i32,
    baja: i32,
    forma: u8,
    nueva: bool,
    planta: bool,
    largo: usize,
    corta: i32,
    corta_suelta: bool,
    corta_queda: i32,
    /// Lo que resbala la nota: cuánto cada vez, por dónde va y hasta dónde.
    resbala: bool,
    resbala_tope: bool,
    resbala_paso: i32,
    resbala_va: i32,
    resbala_hasta: i32,
    programa_resbala: bool,
    programa_paso: i32,
    programa_va: i32,
    vibrato: i32,
    vibrato_fase: usize,
    vibrato_espera: i32,
    vibrato_ritmo: usize,
    vibrato_hondo: i32,
    cuadrada: Barrido,
    deja_cuadrada: bool,
    planta_cuadrada: bool,
    filtro: Barrido,
    filtro_cada: i32,
    deja_filtro: i32,
    linea: usize,
    linea_cada: i32,
    linea_espera: i32,
    retraso: Option<i32>,
    corte: Option<i32>,
    azar: u32,
    lados: [i32; 2],
    lados_puestos: [i32; 2],
    periodo: i32,
    sale: i32,
    onda: Vec<i8>,
    fase: u32,
    paso: u32,
    anillo: Option<Anillo>,
}

/// Algo que va y viene entre dos topes.
#[derive(Default)]
struct Barrido {
    puesto: bool,
    empieza: bool,
    espera: i32,
    va: i32,
    topes: [i32; 2],
    signo: i32,
    /// Está entrando desde fuera: el primer tope que toque no lo da la vuelta.
    entra: bool,
}

impl Barrido {
    fn alternar(&mut self, hacia_abajo: bool) {
        self.puesto = !self.puesto;
        self.empieza = self.puesto;
        self.signo = if hacia_abajo { -1 } else { 1 };
    }

    fn arrancar(&mut self) {
        if std::mem::take(&mut self.empieza) {
            if self.va <= self.topes[0] {
                (self.entra, self.signo) = (true, 1);
            } else if self.va >= self.topes[1] {
                (self.entra, self.signo) = (true, -1);
            }
        }
    }

    fn mover(&mut self) {
        if self.topes.contains(&self.va) && !std::mem::take(&mut self.entra) {
            self.signo = -self.signo;
        }
        self.va += self.signo;
    }
}

impl Voz {
    fn nueva(lado: i32) -> Self {
        let lados = lados(lado);
        Self {
            instrumento: 0,
            trasporte: 0,
            trasporte_fijo: SIN_TRASPORTE,
            siguiente: 0,
            tira: 0,
            nivel: 0,
            envolvente: Envolvente::default(),
            nota: 0,
            nota_suya: 0,
            fija: false,
            volumen: 0,
            volumen_programa: 0,
            volumen_canal: 64,
            sube: 0,
            baja: 0,
            forma: TRIANGULO,
            nueva: false,
            planta: false,
            largo: 0,
            corta: 0,
            corta_suelta: false,
            corta_queda: 0,
            resbala: false,
            resbala_tope: false,
            resbala_paso: 0,
            resbala_va: 0,
            resbala_hasta: 0,
            programa_resbala: false,
            programa_paso: 0,
            programa_va: 0,
            vibrato: 0,
            vibrato_fase: 0,
            vibrato_espera: 0,
            vibrato_ritmo: 0,
            vibrato_hondo: 0,
            cuadrada: Barrido::default(),
            deja_cuadrada: false,
            planta_cuadrada: false,
            filtro: Barrido {
                va: ABIERTO,
                ..Barrido::default()
            },
            filtro_cada: 0,
            deja_filtro: 0,
            linea: 0,
            linea_cada: 0,
            linea_espera: 0,
            retraso: None,
            corte: None,
            azar: 0x280,
            lados,
            lados_puestos: lados,
            periodo: 0,
            sale: 0,
            onda: vec![0; ONDA],
            fase: 0,
            paso: 1,
            anillo: None,
        }
    }

    /// Una nota nueva con su instrumento: todo vuelve a empezar.
    fn estrenar(&mut self, cual: usize, i: &Instrumento) {
        let e = i.envolvente;
        let reparte = |(cuadros, hasta): (i32, i32), desde: i32| {
            (cuadros, (hasta - desde) * 256 / cuadros.max(1))
        };
        self.instrumento = cual;
        self.lados = self.lados_puestos;
        (self.resbala_paso, self.resbala_va, self.resbala_hasta) = (0, 0, 0);
        (self.volumen_programa, self.nivel, self.fase) = (64, 0, 0);
        self.envolvente = Envolvente {
            sube: reparte(e.sube, 0),
            baja: reparte(e.baja, e.sube.1),
            sostiene: e.sostiene,
            suelta: reparte(e.suelta, e.baja.1),
        };
        (self.largo, self.volumen) = (i.largo, i.volumen.into());
        (self.vibrato, self.vibrato_fase) = (0, 0);
        self.vibrato_espera = i.vibrato_espera.into();
        self.vibrato_hondo = i.vibrato_hondo.into();
        self.vibrato_ritmo = i.vibrato_ritmo.into();
        (self.corta_suelta, self.corta) = (i.corta_suelta, i.corta.into());
        self.deja_cuadrada = false;
        let mut topes = i.cuadrada.map(|t| i32::from(t) >> (5 - i.largo));
        topes.sort_unstable();
        self.cuadrada = Barrido {
            va: self.cuadrada.va,
            signo: self.cuadrada.signo,
            topes,
            ..Barrido::default()
        };
        let mut topes = i.filtro.map(i32::from);
        topes.sort_unstable();
        self.filtro = Barrido {
            va: ABIERTO,
            signo: self.filtro.signo,
            topes,
            ..Barrido::default()
        };
        self.deja_filtro = 0;
        self.filtro_cada = i.filtro_cada.into();
        (self.linea, self.linea_espera, self.linea_cada) = (0, 0, i.cada.into());
        self.anillo = None;
    }

    /// Lo que se hace con la nota antes de ponerla. Si es un resbalón hasta ella, no se pone.
    fn antes_de_la_nota(&mut self, (que, con): (u8, u8), nota: &mut i32) {
        match que {
            9 => {
                self.cuadrada.va = i32::from(con) >> (5 - self.largo);
                self.deja_cuadrada = true;
            }
            3 | 5 => {
                if que == 3 && con != 0 {
                    self.resbala_paso = con.into();
                }
                if *nota != 0 {
                    let falta = periodo(self.nota) - periodo(*nota);
                    if falta + self.resbala_va != 0 {
                        self.resbala_hasta = -falta;
                    }
                }
                (self.resbala, self.resbala_tope) = (true, true);
                *nota = 0;
            }
            _ => {}
        }
    }

    fn despues_de_la_nota(&mut self, (que, con): (u8, u8), version: u8) {
        let (bajo, con_signo) = (i32::from(con & 15), i32::from(con));
        match que {
            1 | 2 => {
                self.resbala_paso = if que == 1 { -con_signo } else { con_signo };
                (self.resbala, self.resbala_tope) = (true, false);
            }
            4 => match con {
                1..=0x3F => self.deja_filtro = con_signo,
                0x41..0x80 => self.filtro.va = con_signo - 0x40,
                _ => {}
            },
            12 => match con {
                0..=0x40 => self.volumen = con_signo,
                0xA0..=0xE0 => self.volumen_canal = con_signo - 0xA0,
                _ => {}
            },
            14 => match con >> 4 {
                1 | 2 => {
                    self.resbala_va += if con >> 4 == 1 { -bajo } else { bajo };
                    self.planta = true;
                }
                4 => self.vibrato_hondo = bajo,
                10 => self.volumen = (self.volumen + bajo).min(64),
                11 => self.volumen = (self.volumen - bajo).max(0),
                15 if version > 0 && bajo == 1 => self.trasporte_fijo = self.trasporte,
                _ => {}
            },
            _ => {}
        }
    }

    /// Una orden del programa del instrumento.
    fn orden(&mut self, (que, con): (u8, u8)) {
        let entero = i32::from(con);
        match que {
            0 if (1..0x40).contains(&con) => {
                self.filtro.va = if self.deja_filtro != 0 {
                    std::mem::take(&mut self.deja_filtro)
                } else {
                    entero
                };
                self.nueva = true;
            }
            1 | 2 => {
                self.programa_paso = if que == 1 { entero } else { -entero };
                self.programa_resbala = true;
            }
            3 => {
                if !std::mem::take(&mut self.deja_cuadrada) {
                    self.cuadrada.va = entero >> (5 - self.largo);
                }
            }
            4 => {
                if con == 0 || con & 15 != 0 {
                    self.cuadrada.alternar(con & 15 == 15);
                }
                if con & 0xF0 != 0 {
                    self.filtro.alternar(con & 0xF0 == 0xF0);
                }
            }
            5 => self.linea = con.into(),
            7 | 8 => {
                self.anillo = match con {
                    1..=0x3C | 0x81..=0xBC => {
                        let antes = self.anillo.take().unwrap_or_default();
                        Some(Anillo {
                            forma: if que == 7 { TRIANGULO } else { SIERRA },
                            nueva: true,
                            base: entero & 0x7F,
                            fijo: con < 0x80,
                            ..antes
                        })
                    }
                    _ => None,
                };
            }
            9 => self.lados = lados(i32::from(con as i8) + 128),
            12 => match con {
                0..=0x40 => self.volumen = entero,
                0x50..=0x90 => self.volumen_programa = entero - 0x50,
                0xA0..=0xE0 => self.volumen_canal = entero - 0xA0,
                _ => {}
            },
            15 => (self.linea_cada, self.linea_espera) = (entero, entero),
            _ => {}
        }
    }

    fn envolver(&mut self, e: &Envolvente) {
        let v = &mut self.envolvente;
        for (parte, llega) in [(&mut v.sube, e.sube.1), (&mut v.baja, e.baja.1)] {
            if parte.0 > 0 {
                self.nivel += parte.1;
                parte.0 -= 1;
                if parte.0 == 0 {
                    self.nivel = llega << 8;
                }
                return;
            }
        }
        if v.sostiene > 0 {
            v.sostiene -= 1;
        } else if v.suelta.0 > 0 {
            self.nivel += v.suelta.1;
            v.suelta.0 -= 1;
            if v.suelta.0 == 0 {
                self.nivel = e.suelta.1 << 8;
            }
        }
    }

    fn resbalar(&mut self) {
        if !self.resbala {
            return;
        }
        if !self.resbala_tope {
            self.resbala_va = (self.resbala_va + self.resbala_paso).clamp(-0x7FFF, 0x7FFF);
            self.planta = true;
            return;
        }
        let falta = self.resbala_va - self.resbala_hasta;
        if falta == 0 {
            return;
        }
        let paso = if falta > 0 {
            -self.resbala_paso
        } else {
            self.resbala_paso
        };
        self.resbala_va = if (falta + paso) ^ falta >= 0 {
            self.resbala_va + paso
        } else {
            self.resbala_hasta
        };
        self.planta = true;
    }

    /// Una línea del programa del instrumento, si le toca.
    fn seguir_programa(&mut self, i: &Instrumento) {
        let Some(l) = i.programa.get(self.linea) else {
            if self.linea_espera != 0 {
                self.linea_espera -= 1;
            } else {
                self.programa_paso = 0;
            }
            return;
        };
        let da_la_vuelta = self.linea_espera == 128;
        self.linea_espera -= 1;
        if !da_la_vuelta && self.linea_espera as i8 > 0 {
            return;
        }
        self.linea += 1;
        self.linea_espera = self.linea_cada;
        if l.onda != 0 {
            self.forma = (l.onda - 1).min(DE_RUIDO);
            self.nueva = true;
            (self.programa_paso, self.programa_va) = (0, 0);
        }
        self.programa_resbala = false;
        for o in l.ordenes {
            self.orden(o);
        }
        if l.nota != 0 {
            (self.nota_suya, self.fija) = (l.nota.into(), l.fija);
            self.planta = true;
        }
    }

    fn mover_filtro(&mut self) {
        if !self.filtro.puesto {
            return;
        }
        self.filtro.espera -= 1;
        if self.filtro.espera > 0 {
            return;
        }
        self.filtro.arrancar();
        for _ in 0..(5 - self.filtro_cada).max(1) {
            self.filtro.mover();
        }
        self.filtro.va = self.filtro.va.clamp(1, 63);
        self.nueva = true;
        self.filtro.espera = (self.filtro_cada - 3).max(1);
    }

    /// Un periodo, contando lo que lo mueve.
    fn periodo_de(&self, base: i32, fijo: bool) -> i32 {
        let mut n = base;
        if !fijo {
            let sube = if self.trasporte_fijo == SIN_TRASPORTE {
                self.trasporte
            } else {
                self.trasporte_fijo
            };
            n += sube + self.nota - 1;
        }
        let resbala = if fijo { 0 } else { self.resbala_va };
        (periodo(n) + resbala + self.programa_va + self.vibrato).clamp(0x71, 0xD60)
    }

    /// Las ondas que suenan desde ahora, si han cambiado.
    fn plantar(&mut self) {
        let mide = 4 << self.largo;
        let filtro = JUEGO * (self.filtro.va - 1).clamp(0, 62) as usize;
        if self.forma == CUADRADA || self.planta_cuadrada {
            let ancho = self.cuadrada.va << (5 - self.largo);
            let ancho = if ancho > 0x20 { 0x40 - ancho } else { ancho };
            let desde = filtro + CUADRADAS + ((ancho - 1).clamp(0, 31) as usize) * 0x80;
            let salto = 32 >> self.largo;
            repetir(&mut self.onda, mide, |i| ONDAS[desde + i * salto]);
            (self.forma, self.planta_cuadrada, self.nueva) = (CUADRADA, false, false);
        } else if self.forma == DE_RUIDO {
            let desde = filtro + RUIDOS + (self.azar as usize & 0x4FE);
            self.onda.copy_from_slice(&ONDAS[desde..desde + ONDA]);
            let r = self.azar.wrapping_add(2_239_384).rotate_right(8);
            self.azar = (r.wrapping_add(782_323) ^ 75).wrapping_sub(6735);
            self.nueva = false;
        } else if std::mem::take(&mut self.nueva) {
            let forma = if self.forma == SIERRA { SIERRAS } else { 0 };
            let desde = filtro + forma + LARGOS[self.largo];
            repetir(&mut self.onda, mide, |i| ONDAS[desde + i]);
        }
        if let Some(a) = &mut self.anillo
            && std::mem::take(&mut a.nueva)
        {
            let forma = if a.forma == SIERRA { SIERRAS } else { 0 };
            let desde = JUEGO * (ABIERTO - 1) as usize + forma + LARGOS[self.largo];
            a.onda.resize(ONDA, 0);
            repetir(&mut a.onda, mide, |i| ONDAS[desde + i]);
        }
    }

    /// Una muestra, entre los dos lados.
    fn muestra(&mut self) -> [i32; 2] {
        let mut v = i32::from(self.onda[(self.fase >> 16) as usize]);
        self.fase = (self.fase + self.paso) % VUELTA;
        if let Some(a) = &mut self.anillo
            && !a.onda.is_empty()
        {
            v = (v * i32::from(a.onda[(a.fase >> 16) as usize])) >> 7;
            a.fase = (a.fase + a.paso) % VUELTA;
        }
        self.lados.map(|l| (v * self.sale * l) >> 7)
    }
}

fn repetir(onda: &mut [i8], mide: usize, de: impl Fn(usize) -> i8) {
    for (i, v) in onda.iter_mut().enumerate() {
        *v = de(i % mide);
    }
}

fn periodo(nota: i32) -> i32 {
    PERIODOS[nota.clamp(0, 60) as usize].into()
}

fn paso(periodo: i32) -> u32 {
    let p = RELOJ * 65_536.0 / f64::from(periodo.max(1)) / f64::from(RITMO);
    (p as u32 % VUELTA).max(1)
}

struct Hively {
    p: Pieza,
    voces: Vec<Voz>,
    posicion: usize,
    fila: usize,
    cada: i32,
    espera: i32,
    /// A dónde se salta al acabar la fila.
    salta: Option<(usize, usize)>,
    /// Las centenas de un salto lejano, que se dicen aparte.
    centenas: usize,
    otra_posicion: bool,
    acabada: bool,
    faltan: u32,
}

pub fn maquina(b: &[u8], cual: usize) -> Res<Box<dyn Maquina>> {
    let p = leer(b)?;
    let voces = (0..p.canales)
        .map(|n| Voz::nueva(p.reparto[usize::from(matches!(n % 4, 1 | 2))]))
        .collect();
    Ok(Box::new(Hively {
        posicion: *p.canciones.get(cual).ok_or(Falla::NoEs)?,
        voces,
        fila: 0,
        cada: 6,
        espera: 0,
        salta: None,
        centenas: 0,
        otra_posicion: true,
        acabada: false,
        faltan: 0,
        p,
    }))
}

impl Hively {
    fn casilla(&self, tira: usize, fila: usize) -> Casilla {
        let t = self.p.tiras.get(tira).and_then(|t| t.get(fila));
        t.copied().unwrap_or_default()
    }

    /// Lo de esta fila en un canal.
    fn leer_fila(&mut self, n: usize) {
        self.voces[n].sube = 0;
        self.voces[n].baja = 0;
        let c = self.casilla(self.voces[n].tira, self.fila);
        // Una nota que llega tarde se deja para su momento.
        let tarde = c.efectos.iter().find(|e| e.0 == 14 && e.1 >> 4 == 13);
        if let Some((_, con)) = tarde {
            let v = &mut self.voces[n];
            let espera = i32::from(con & 15);
            if v.retraso.take().is_none() && espera > 0 && espera < self.cada {
                v.retraso = Some(espera);
                return;
            }
        }
        if c.nota != 0 {
            self.voces[n].trasporte_fijo = SIN_TRASPORTE;
        }
        for e in c.efectos {
            self.efecto(n, e);
        }
        let v = &mut self.voces[n];
        let cual = usize::from(c.instrumento);
        if cual != 0
            && let Some(i) = self.p.instrumentos.get(cual)
        {
            v.estrenar(cual, i);
        }
        v.resbala = false;
        let mut nota = c.nota.into();
        for e in c.efectos {
            v.antes_de_la_nota(e, &mut nota);
        }
        if nota != 0 {
            (v.nota, v.planta) = (nota, true);
        }
        for e in c.efectos {
            self.voces[n].despues_de_la_nota(e, self.p.version);
            // El volumen de todos a la vez.
            if e.0 == 12 && (0x50..=0x90).contains(&e.1) {
                for v in &mut self.voces {
                    v.volumen_canal = i32::from(e.1) - 0x50;
                }
            }
        }
    }

    fn efecto(&mut self, n: usize, (que, con): (u8, u8)) {
        let decimal = usize::from(con >> 4) * 10 + usize::from(con & 15);
        let v = &mut self.voces[n];
        match que {
            0 if (1..=9).contains(&(con & 15)) => self.centenas = (con & 15).into(),
            5 | 10 => (v.baja, v.sube) = (i32::from(con & 15), i32::from(con >> 4)),
            7 => {
                v.lados = lados(i32::from(con as i8) + 128);
                v.lados_puestos = v.lados;
            }
            11 => {
                let a = std::mem::take(&mut self.centenas) * 100 + decimal;
                self.salta = Some((a, 0));
            }
            13 => {
                let fila = if decimal > self.p.filas { 0 } else { decimal };
                self.salta = Some((self.posicion + 1, fila));
            }
            14 if con >> 4 == 12 => {
                let espera = i32::from(con & 15);
                if espera > 0 && espera < self.cada {
                    (v.corte, v.corta_suelta) = (Some(espera), false);
                }
            }
            15 => {
                self.cada = con.into();
                self.acabada |= con == 0;
            }
            _ => {}
        }
    }

    /// Lo que se mueve cada vez en un canal.
    fn mover(&mut self, n: usize) {
        match self.voces[n].retraso {
            Some(q) if q <= 0 => self.leer_fila(n),
            Some(q) => self.voces[n].retraso = Some(q - 1),
            None => {}
        }
        if self.voces[n].corta != 0 {
            let v = &self.voces[n];
            let sigue = if self.fila + 1 < self.p.filas {
                self.casilla(v.tira, self.fila + 1)
            } else {
                self.casilla(v.siguiente, 0)
            };
            if sigue.instrumento != 0 {
                let v = &mut self.voces[n];
                if v.corte.is_none() {
                    let espera = (self.cada - v.corta).max(0);
                    v.corte = Some(espera);
                    v.corta_queda = self.cada - espera;
                } else {
                    v.corta = 0;
                }
            }
        }
        let v = &mut self.voces[n];
        let nada = Instrumento::default();
        let i = self.p.instrumentos.get(v.instrumento).unwrap_or(&nada);
        match v.corte {
            Some(q) if q <= 0 => {
                v.corte = None;
                if v.corta_suelta {
                    let queda = v.corta_queda;
                    let baja = v.nivel - (i.envolvente.suelta.1 << 8);
                    v.envolvente = Envolvente {
                        suelta: (queda, if queda > 0 { -baja / queda } else { 0 }),
                        ..Envolvente::default()
                    };
                } else {
                    v.volumen = 0;
                }
            }
            Some(q) => v.corte = Some(q - 1),
            None => {}
        }
        v.envolver(&i.envolvente);
        v.volumen = (v.volumen + v.sube - v.baja).clamp(0, 64);
        v.resbalar();
        if v.vibrato_hondo != 0 {
            if v.vibrato_espera <= 0 {
                let onda = i32::from(VIBRATO[v.vibrato_fase & 31]);
                let onda = if v.vibrato_fase & 32 != 0 {
                    -onda
                } else {
                    onda
                };
                v.vibrato = (onda * v.vibrato_hondo) >> 7;
                v.planta = true;
                v.vibrato_fase = (v.vibrato_fase + v.vibrato_ritmo) & 63;
            } else {
                v.vibrato_espera -= 1;
            }
        }
        if v.instrumento != 0 {
            v.seguir_programa(i);
        }
        if v.programa_resbala {
            v.programa_va = (v.programa_va - v.programa_paso).clamp(-0x7FFF, 0x7FFF);
            v.planta |= v.programa_va != 0;
        }
        if v.forma == CUADRADA && v.cuadrada.puesto {
            v.cuadrada.espera -= 1;
            if v.cuadrada.espera <= 0 {
                v.cuadrada.arrancar();
                v.cuadrada.mover();
                v.planta_cuadrada = true;
                v.cuadrada.espera = i.cuadrada_cada.into();
            }
        }
        v.mover_filtro();
        v.plantar();
        if let Some((base, fijo)) = v.anillo.as_ref().map(|a| (a.base, a.fijo)) {
            let p = paso(v.periodo_de(base, fijo));
            if let Some(a) = &mut v.anillo {
                a.paso = p;
            }
        }
        if std::mem::take(&mut v.planta) || v.periodo == 0 {
            v.periodo = v.periodo_de(v.nota_suya, v.fija);
            v.paso = paso(v.periodo);
        }
        let por = |a: i32, b: i32| (a * b) >> 6;
        v.sale = por(
            por(por(v.nivel >> 8, v.volumen), v.volumen_programa),
            v.volumen_canal,
        )
        .clamp(0, 64);
    }

    /// Un paso de todo.
    fn avanzar(&mut self) {
        if self.espera <= 0 {
            if std::mem::take(&mut self.otra_posicion) {
                let despues = (self.posicion + 1) % self.p.posiciones.len();
                for (n, v) in self.voces.iter_mut().enumerate() {
                    let (tira, sube) = self.p.posiciones[self.posicion][n];
                    (v.tira, v.trasporte) = (tira.into(), sube.into());
                    v.siguiente = self.p.posiciones[despues][n].0.into();
                }
            }
            for n in 0..self.voces.len() {
                self.leer_fila(n);
            }
            self.espera = self.cada.max(1);
        }
        for n in 0..self.voces.len() {
            self.mover(n);
        }
        self.espera -= 1;
        if self.espera > 0 {
            return;
        }
        self.fila += 1;
        if self.fila >= self.p.filas && self.salta.is_none() {
            self.salta = Some((self.posicion + 1, 0));
        }
        if let Some((a, fila)) = self.salta.take() {
            // Volver atrás es empezar otra vuelta.
            self.acabada |= a <= self.posicion;
            (self.posicion, self.fila) = (a, fila.min(self.p.filas - 1));
            if a >= self.p.posiciones.len() {
                self.acabada = true;
                self.posicion = self.p.vuelve;
            }
            self.centenas = 0;
            self.otra_posicion = true;
        }
    }
}

impl Maquina for Hively {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            if self.faltan == 0 {
                self.avanzar();
                self.faltan = RITMO / 50 / self.p.veces;
            }
            if self.acabada {
                *s = [0; 2];
                continue;
            }
            self.faltan -= 1;
            let mut suma = [0; 2];
            for v in &mut self.voces {
                let m = v.muestra();
                suma = [suma[0] + m[0], suma[1] + m[1]];
            }
            *s = suma.map(|v| ((v * self.p.ganancia) >> 8).clamp(-32_768, 32_767) as i16);
        }
    }

    fn acabada(&self) -> bool {
        self.acabada
    }
}
