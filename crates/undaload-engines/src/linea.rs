//! Que bajar a tope no deje sin línea a los demás.
//!
//! TCP llena la línea y después la cola del router, y quien navega, juega o ve algo en directo espera detrás de
//! ella: con 20 Mb/s es casi medio segundo. Aquí se mira lo que tarda en ir y volver cada conexión de la app, que
//! macOS ya mide con lo que ella misma recibe, y si dice que hay cola se le estrecha la ventana de recepción, que
//! es lo que el servidor puede tener de camino. Con la línea para nosotros solos basta para ocuparla entera con
//! una cola corta, y si alguien ve un directo o juega, le queda lo suyo sin esperar.
//!
//! A veces la cola no es nuestra y no baja por mucho que nos apartemos: alguien baja a tope, y se le deja la mitad,
//! o alguien sube a tope, y apartarse no le sirve de nada. Desde aquí se ven igual, así que se abre la mano un
//! momento: si volvemos a bajar todo lo que da la línea, por la bajada no compite nadie.
//!
//! macOS no baja la ventana de unos 24 KB: con muchas conexiones en una línea corta siguen siendo demasiado de
//! camino. Entonces, además, se lee más despacio de todas a la vez.
//!
//! No se envía nada para medir. eD2k va en otro programa, al que solo se le puede poner un tope: se decide con lo
//! que dicen las demás conexiones.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::directa::{LimitadorBajada, bloquear, esperar_turno};

mod sistema;

/// Cada cuánto se mira mientras se baja.
const CADA: Duration = Duration::from_millis(200);
/// Por debajo de esto, en bytes por segundo, no se llena ninguna línea y no se mira.
pub(crate) const MERECE: u64 = 50_000;
/// Lo que se sigue mirando sin que baje nada.
const REPOSO: Duration = Duration::from_secs(10);
/// La cola que se deja, en milisegundos: la justa para que la línea no se quede nunca sin nada que traer. Con un
/// servidor lejano, que tarda más en enterarse de los cambios, esta parte de lo que tarda sin cola.
const COLA: f64 = 35.0;
const COLA_LEJOS: f64 = 0.6;
/// Y algo más cuando además hay que leer despacio, que se ajusta peor.
const COLA_DESPACIO: f64 = 1.3;
/// Miradas de las que vale la menor: un paquete que se repite o un tirón de la Wi-Fi no son una cola.
const SEGUIDAS: usize = 3;
/// La ventana que macOS da por su cuenta como mucho. Con ella no se estrecha nada.
const ANCHA: f64 = (4 << 20) as f64;
/// La menor que se le pide, y la que da de verdad.
const ESTRECHA: f64 = 4_344.0;
const PISO: f64 = 24_000.0;
/// Por debajo, a esa conexión no le llegaría ni un paquete en cada ida y vuelta.
const MINIMA: f64 = 1_448.0;
/// Lo que se quedan las descargas cuando otro quiere la línea entera.
const PARTE: f64 = 0.5;
/// Y lo que se quedan mientras no se sabe si la quiere entera, o le basta con más de la mitad.
const DE_MOMENTO: f64 = 0.3;
/// Lo que tiene que durar una cola que no baja para darla por ajena: un trozo de un vídeo que se ve en la web tarda
/// menos, y a ese se le deja pasar entero.
const AJENA: Duration = Duration::from_secs(3);
/// Lo que se abre la mano para saber de quién es, y cada cuánto se vuelve a mirar. Con mucha cola se tarda más en
/// volver a ir deprisa: mientras se vaya a más, se espera.
const PRUEBA: Duration = Duration::from_millis(2_500);
const PRUEBA_MAX: Duration = Duration::from_secs(12);
const OTRA_PRUEBA: Duration = Duration::from_secs(30);
/// Lo que se está sin estrechar nada cuando la cola no es de la bajada. Poco la primera vez, por si quien bajaba
/// acabó justo mientras se probaba; si se repite, cada vez más.
const ABIERTA: Duration = Duration::from_secs(10);
const ABIERTA_MAX: Duration = Duration::from_secs(90);
/// Lo que vale el retardo más corto que se ha visto. Después se vacía la cola un momento y se mide otra vez: el
/// camino puede haber cambiado.
const REPASO: Duration = Duration::from_secs(180);
const VACIADO: Duration = Duration::from_millis(800);
/// Lo que se da de más al abrir la mano.
const HOLGURA: f64 = 1.5;
/// Sin recibir nada en este rato, una conexión ya no está bajando.
const CALLADA: Duration = Duration::from_secs(1);
/// Con más que esto sin leer, una conexión espera por nosotros.
const SIN_LEER: usize = 4 * 1024;
/// Lo que tiene que durar para decir que se deja sitio, o que ya no.
const CONSTA: Duration = Duration::from_secs(4);

/// Lo que se está haciendo para no estorbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Respiro {
    /// No hace falta nada.
    #[default]
    Libre,
    /// Se baja a tope con la cola del router corta.
    SinCola,
    /// Alguien más usa la línea y las descargas van más despacio.
    DejaSitio,
}

/// De dónde a dónde va una conexión.
type Cual = (SocketAddr, SocketAddr);

/// Lo que se sabe de una conexión al mirarla.
#[derive(Clone, Copy, Debug)]
struct Mirada {
    cual: Cual,
    /// Lo último que ha tardado en ir y volver, y lo que tardaba al enviar, en milisegundos.
    retardo: u32,
    al_enviar: u32,
    /// Bytes que le han llegado desde que se abrió.
    recibido: u64,
    /// Bytes que ya han llegado y nadie ha leído.
    sin_leer: usize,
}

/// De quién es la cola.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Cola {
    /// Nuestra: al apartarnos, baja.
    #[default]
    Nuestra,
    /// No baja desde entonces.
    NoBaja(Instant),
    /// Se ha abierto la mano para saberlo.
    Probando(Instant),
    /// De alguien que baja a tope, desde entonces.
    DeOtro(Instant),
    /// De alguien que sube, o de más allá: desde entonces no se estrecha nada.
    DeOtroLado(Instant),
}

/// Lo más bajo, o lo más alto, de este rato y del anterior.
#[derive(Clone, Copy, Debug)]
struct DosRatos(f64, f64);

impl DosRatos {
    fn menor(self) -> f64 {
        self.0.min(self.1)
    }

    fn mayor(self) -> f64 {
        self.0.max(self.1)
    }

    fn otro_rato(&mut self, desde: f64) {
        *self = Self(desde, self.0);
    }
}

#[derive(Debug)]
struct Conexion {
    recibido: u64,
    visto: Instant,
    retardos: VecDeque<u32>,
    velocidad: f64,
    /// La de la última mirada: al empezar, la media aún no sabe lo que da.
    al_llegar: f64,
    /// Lo más deprisa que ha ido.
    pico: DosRatos,
    /// La que le toca; ninguna mientras vale la suya.
    ventana: Option<f64>,
    /// La última que se le ha puesto de verdad: por una diferencia pequeña no se le cambia.
    puesta: f64,
    /// Espera a que se la lea, por un límite de la persona: lo que tarda no es culpa de la línea.
    esperando: bool,
}

/// Decide la ventana de cada conexión.
#[derive(Debug, Default)]
struct Control {
    conexiones: HashMap<Cual, Conexion>,
    /// Lo que tarda en ir y volver cada servidor sin cola.
    bases: HashMap<IpAddr, DosRatos>,
    pico: Option<DosRatos>,
    total: f64,
    /// Lo mismo de media en unos segundos: sin las ráfagas.
    sostenido: f64,
    visto: Option<Instant>,
    /// Lo que baja eD2k, por la misma línea.
    aparte: f64,
    /// Un límite de la persona está haciendo esperar a alguna.
    limitada: bool,
    pico_aparte: f64,
    tope_aparte: Option<f64>,
    /// La cola de la línea, si alguna conexión la dice: la que se quiere dejar es siempre `COLA`.
    cola: Option<f64>,
    /// La de los últimos momentos: va a saltos, y uno suelto no dice si hay alguien más.
    cola_media: f64,
    /// Lo que pueden leer entre todas, si con las ventanas no basta.
    tope: Option<f64>,
    de_quien: Cola,
    /// A cuánto se iba en la prueba, y cuándo.
    probado: Option<(Instant, f64)>,
    /// Cuánto se estará la próxima vez sin estrechar nada.
    abierta: Option<Duration>,
    repasado: Option<Instant>,
    vaciando: Option<Instant>,
    deja_sitio: bool,
    /// Desde cuándo parece lo contrario.
    al_reves: Option<Instant>,
}

impl Control {
    /// Toma lo que se ha visto y devuelve las ventanas que hay que cambiar.
    fn vuelta(&mut self, ahora: Instant, miradas: &[Mirada]) -> Vec<(Cual, u32)> {
        let rato = self
            .visto
            .map_or(0.0, |v| ahora.duration_since(v).as_secs_f64());
        self.apuntar(ahora, miradas);
        let mut cambios = Vec::new();
        if self.repasar(ahora, &mut cambios) {
            return cambios;
        }
        let abierta = matches!(self.de_quien, Cola::Probando(_) | Cola::DeOtroLado(_));
        let ajena = matches!(self.de_quien, Cola::DeOtro(_));
        let nos_queda = (self.total + self.aparte) / self.lo_que_da().max(1.0);
        let ya_basta = match self.de_quien {
            Cola::DeOtro(_) => nos_queda <= PARTE,
            Cola::NoBaja(_) => nos_queda <= DE_MOMENTO,
            _ => false,
        };
        // Al leer despacio, a la que espera su turno le parece que tarda más: por el mismo camino, la que menos.
        let mut colas: HashMap<IpAddr, f64> = HashMap::new();
        // Una que no recibe no sabe cómo está la línea ahora.
        let al_dia = |c: &&Conexion| c.visto == ahora && c.retardos.len() == SEGUIDAS;
        for (cual, c) in self.conexiones.iter().filter(|(_, c)| al_dia(c)) {
            let ip = cual.1.ip();
            let base = self.bases.get(&ip).map_or(0.0, |b| b.menor());
            let retardo = c.retardos.iter().min().map_or(0.0, |r| f64::from(*r));
            let cola = colas.entry(ip).or_insert(f64::INFINITY);
            *cola = cola.min((retardo - base).max(0.0));
        }
        if colas.is_empty() {
            // Nadie ha recibido nada en esta mirada: sigue todo como estaba, salvo que ya no baje ninguna.
            let baja = |c: &Conexion| ahora.duration_since(c.visto) <= CALLADA;
            self.tope = self.tope.filter(|_| self.conexiones.values().any(baja));
            if self.conexiones.values().any(|c| c.esperando) {
                // Con lo que deja bajar la persona no se llena.
                (self.tope, self.cola, self.cola_media) = (None, Some(0.0), 0.0);
                self.decidir_si_deja_sitio(ahora);
            }
            self.decidir_de_quien_es(ahora);
            return cambios;
        }
        // Leer más despacio tarda más en notarse que estrechar: se cambia menos cada vez, salvo que sobre línea.
        let calma = if self.tope.is_some() { 0.4 } else { 1.0 };
        let sobra = self.total + self.aparte < self.lo_que_da() * 0.9;
        let crece = if sobra { 1.0 } else { calma };
        let despacio = if self.tope.is_some() {
            COLA_DESPACIO
        } else {
            1.0
        };
        let la_justa = |base: f64| COLA.max(base * COLA_LEJOS) * despacio;
        let (mut entre_todas, mut no_basta) = (0.0, false);
        // Una ventana dada no se puede retirar: al abrir la mano, la que hace falta para ocupar la línea y un poco más.
        // Con la de siempre, el servidor seguiría mandando megas un buen rato. Al probar, casi ni de más: quien también
        // baja tiene que poder quitarnos sitio para que se note.
        let holgura = match self.de_quien {
            Cola::Probando(_) => 1.1,
            _ => HOLGURA,
        };
        let bajan = |c: &&Conexion| ahora.duration_since(c.visto) <= CALLADA;
        let cuantas = self.conexiones.values().filter(bajan).count().max(1) as f64;
        let de_sobra = self.lo_que_da() * holgura / cuantas;
        for (cual, c) in &mut self.conexiones {
            let ip = cual.1.ip();
            let (Some(cola), Some(base)) = (colas.get(&ip), self.bases.get(&ip)) else {
                continue;
            };
            if ahora.duration_since(c.visto) > CALLADA || c.esperando {
                continue;
            }
            let (cola, base) = (*cola, base.menor());
            let (retardo, justa) = (base + cola, la_justa(base));
            let nueva = match c.ventana {
                _ if abierta => de_sobra.max(c.velocidad * holgura) * retardo / 1_000.0,
                None if cola <= justa => continue,
                // La cola va a seguir ahí: con la ventana de no tenerla se quedaría en nada.
                None if ajena => c.velocidad * retardo * PARTE / 1_000.0,
                None => c.velocidad.max(c.al_llegar) * (base + justa) / 1_000.0,
                Some(v) if cola > justa && ya_basta => v * 1.1,
                Some(v) if cola > justa => v * ((base + justa) / retardo).max(0.7).powf(calma),
                Some(v) => {
                    v * (1.0 + (justa - cola) / (retardo + 1.0) * 0.5)
                        .min(1.5)
                        .powf(crece)
                }
            };
            let nueva = nueva.clamp(MINIMA, ANCHA);
            c.ventana = (nueva < ANCHA).then_some(nueva);
            entre_todas += nueva / retardo * 1_000.0;
            no_basta |= nueva < PISO && !abierta;
            let nueva = nueva.max(ESTRECHA);
            if (nueva - c.puesta).abs() > c.puesta * 0.02 {
                c.puesta = nueva;
                cambios.push((*cual, nueva as u32));
            }
        }
        self.tope = no_basta.then_some(entre_todas);
        // La cola del router la ven todas; la de un servidor, solo las suyas.
        self.cola = colas
            .into_iter()
            .map(|(ip, cola)| {
                let base = self.bases.get(&ip).map_or(0.0, |b| b.menor());
                cola * COLA / la_justa(base)
            })
            .min_by(f64::total_cmp);
        self.cola_media += (self.cola.unwrap_or(0.0) - self.cola_media) * (rato / 1.5).min(1.0);
        self.decidir_de_quien_es(ahora);
        self.decidir_si_deja_sitio(ahora);
        cambios
    }

    fn decidir_de_quien_es(&mut self, ahora: Instant) {
        let (va, da) = (self.sostenido + self.aparte, self.lo_que_da());
        let cola = self.cola.unwrap_or(0.0);
        let hace = |desde: Instant| ahora.duration_since(desde);
        // La que ponemos nosotros se queda en `COLA`, y entonces bajamos todo lo que nos dejan.
        let no_es_nuestra = cola > COLA * 2.0 && va < da * 0.9;
        self.de_quien = match self.de_quien {
            Cola::Nuestra if no_es_nuestra => Cola::NoBaja(ahora),
            Cola::NoBaja(_) if !no_es_nuestra => {
                self.abierta = None;
                Cola::Nuestra
            }
            Cola::NoBaja(desde) if hace(desde) >= AJENA => Cola::Probando(ahora),
            Cola::Probando(desde) if hace(desde) >= PRUEBA => {
                let (visto, iba) = *self.probado.get_or_insert((ahora, va));
                if va <= da * 0.85 && hace(desde) < PRUEBA_MAX {
                    if hace(visto) < PRUEBA / 2 {
                        return;
                    }
                    if va > iba * 1.05 {
                        self.probado = Some((ahora, va));
                        return;
                    }
                }
                self.probado = None;
                if va > da * 0.85 {
                    Cola::DeOtroLado(ahora)
                } else {
                    (self.deja_sitio, self.al_reves) = (true, None);
                    Cola::DeOtro(ahora)
                }
            }
            Cola::DeOtro(_) if cola < COLA * 1.3 => Cola::Nuestra,
            Cola::DeOtro(desde) if hace(desde) >= OTRA_PRUEBA => Cola::Probando(ahora),
            // Sin estrechar nada no se ve si ahora sería nuestra: se vuelve a empezar.
            Cola::DeOtroLado(desde)
                if cola < COLA || hace(desde) >= self.abierta.unwrap_or(ABIERTA) =>
            {
                let otra_vez = self.abierta.unwrap_or(ABIERTA) * 3;
                self.abierta = Some(otra_vez.min(ABIERTA_MAX));
                Cola::Nuestra
            }
            igual => igual,
        };
    }

    fn apuntar(&mut self, ahora: Instant, miradas: &[Mirada]) {
        self.conexiones
            .retain(|cual, _| miradas.iter().any(|m| m.cual == *cual));
        for m in miradas {
            let menor = f64::from(m.retardo.min(match m.al_enviar {
                0 => u32::MAX,
                r => r,
            }));
            let c = self.conexiones.entry(m.cual).or_insert_with(|| Conexion {
                recibido: m.recibido,
                visto: ahora,
                retardos: VecDeque::new(),
                velocidad: 0.0,
                al_llegar: 0.0,
                pico: DosRatos(0.0, 0.0),
                ventana: None,
                puesta: ANCHA,
                esperando: false,
            });
            let rato = ahora.duration_since(c.visto).as_secs_f64();
            let llegado = m.recibido.saturating_sub(c.recibido);
            if rato <= 0.0 {
                continue;
            }
            // Media de un segundo: lo que llega en una mirada suelta va a ráfagas.
            let peso = (rato * 2.0).min(1.0);
            c.al_llegar = llegado as f64 / rato;
            c.velocidad += (llegado as f64 / rato - c.velocidad) * peso;
            if llegado == 0 {
                continue;
            }
            (c.recibido, c.visto) = (m.recibido, ahora);
            c.pico.0 = c.pico.0.max(c.velocidad);
            c.esperando = self.limitada && m.sin_leer > SIN_LEER;
            if c.esperando {
                c.retardos.clear();
                continue;
            }
            if m.retardo == 0 {
                continue;
            }
            if c.retardos.len() == SEGUIDAS {
                c.retardos.pop_front();
            }
            c.retardos.push_back(m.retardo);
            let base = self
                .bases
                .entry(m.cual.1.ip())
                .or_insert(DosRatos(menor, f64::INFINITY));
            base.0 = base.0.min(menor);
        }
        self.total = self.conexiones.values().map(|c| c.velocidad).sum();
        let rato = self
            .visto
            .replace(ahora)
            .map_or(0.0, |v| ahora.duration_since(v).as_secs_f64());
        self.sostenido += (self.total - self.sostenido) * rato.min(1.0);
        let pico = self.pico.get_or_insert(DosRatos(0.0, 0.0));
        pico.0 = pico.0.max(self.sostenido + self.aparte);
    }

    /// Lo que da la línea, por lo que se ha visto. Si entre las que quedan nunca han bajado tanto, no es la línea
    /// lo que las frena.
    fn lo_que_da(&self) -> f64 {
        let suma: f64 = self.conexiones.values().map(|c| c.pico.mayor()).sum();
        self.pico
            .map_or(0.0, DosRatos::mayor)
            .min(suma + self.pico_aparte)
    }

    /// De vez en cuando se vacía la cola y se empieza a contar otra vez. Cierto mientras dura.
    fn repasar(&mut self, ahora: Instant, cambios: &mut Vec<(Cual, u32)>) -> bool {
        if let Some(desde) = self.vaciando {
            if ahora.duration_since(desde) < VACIADO {
                return true;
            }
            self.vaciando = None;
            for (cual, c) in &mut self.conexiones {
                if let Some(v) = c.ventana {
                    c.puesta = v.max(ESTRECHA);
                    cambios.push((*cual, c.puesta as u32));
                }
            }
            return true;
        }
        if ahora.duration_since(*self.repasado.get_or_insert(ahora)) < REPASO {
            return false;
        }
        self.tope = self.tope.map(|t| t * 0.6);
        self.repasado = Some(ahora);
        // De un servidor con el que ya no se habla no queda nada que recordar.
        let quedan = |ip: &IpAddr| self.conexiones.keys().any(|c| c.1.ip() == *ip);
        self.bases.retain(|ip, _| quedan(ip));
        for base in self.bases.values_mut() {
            base.otro_rato(f64::INFINITY);
        }
        // Cediendo, lo que se ha visto en este rato no es lo que da la línea.
        if !self.deja_sitio && self.de_quien == Cola::Nuestra {
            if let Some(pico) = &mut self.pico {
                pico.otro_rato(0.0);
            }
            for c in self.conexiones.values_mut() {
                c.pico.otro_rato(0.0);
            }
        }
        for (cual, c) in &self.conexiones {
            let base = self.bases.get(&cual.1.ip()).map_or(0.0, |b| b.menor());
            if c.ventana.is_some() {
                let casi_nada = (c.velocidad * base / 1_000.0 * 0.6).clamp(ESTRECHA, ANCHA);
                cambios.push((*cual, casi_nada as u32));
                self.vaciando = Some(ahora);
            }
        }
        self.vaciando.is_some()
    }

    fn estrecha_alguna(&self) -> bool {
        self.conexiones
            .values()
            .any(|c| c.ventana.is_some() && !c.esperando)
    }

    fn decidir_si_deja_sitio(&mut self, ahora: Instant) {
        if matches!(self.de_quien, Cola::Probando(_)) {
            return;
        }
        let (va, da) = (self.sostenido + self.aparte, self.lo_que_da());
        let estrechada = self.estrecha_alguna();
        let parece = if self.deja_sitio {
            estrechada && va < da * 0.9 && self.cola_media > COLA * 0.1
        } else {
            // Si es su servidor el que da menos, no hay ninguna. Para empezar a creerlo hace falta algo más.
            let asoma = if self.al_reves.is_some() { 0.1 } else { 0.3 };
            estrechada && va < da * 0.8 && self.cola_media > COLA * asoma
        };
        if parece == self.deja_sitio {
            self.al_reves = None;
        } else if ahora.duration_since(*self.al_reves.get_or_insert(ahora)) >= CONSTA {
            self.deja_sitio = parece;
            self.al_reves = None;
        }
    }

    /// eD2k va ahora a `va`: decide su tope. Solo si baja algo más: así lo que él deja lo aprovechan las demás, y la
    /// línea no se queda a medias por una cola que ponía él solo.
    fn anotar_aparte(&mut self, va: u64) {
        self.aparte = va as f64;
        self.pico_aparte = self.pico_aparte.max(self.aparte);
        let las_demas: f64 = self.conexiones.values().map(|c| c.pico.mayor()).sum();
        let acompanado = las_demas > self.pico_aparte * 0.25;
        self.tope_aparte = match (self.cola, self.tope_aparte) {
            (Some(q), tope) if acompanado && q > COLA * 2.0 && va > MERECE / 2 => Some(
                (tope.unwrap_or(self.aparte).min(self.aparte) * 0.85)
                    .max(self.pico_aparte * PARTE)
                    .max(MERECE as f64 / 2.0),
            ),
            (Some(q), Some(tope)) if acompanado && q > COLA * 1.5 => Some(tope),
            // Con holgura ya no le frena el tope, y sobra.
            (_, Some(tope)) if tope < self.aparte * 1.5 => Some(tope * 1.15),
            _ => None,
        };
        if va == 0 {
            (self.pico_aparte, self.tope_aparte) = (0.0, None);
        }
    }

    /// Un torrent pide con un par de segundos de adelanto, y lo que se le frene se nota tarde: mientras la cola sea
    /// nuestra, solo lo justo para que se vaya vaciando.
    fn suelo_de_torrents(&self) -> f64 {
        match self.de_quien {
            Cola::Nuestra => self.lo_que_da() * 0.93,
            _ => 0.0,
        }
    }

    fn respiro(&self) -> Respiro {
        if self.deja_sitio {
            Respiro::DejaSitio
        } else if self.estrecha_alguna() {
            Respiro::SinCola
        } else {
            Respiro::Libre
        }
    }

    /// Deja de mandar: las que siguen abiertas recuperan su ventana.
    fn soltar(&mut self) -> Vec<Cual> {
        let estrechadas = self
            .conexiones
            .drain()
            .filter(|(_, c)| c.ventana.is_some())
            .map(|(cual, _)| cual)
            .collect();
        *self = Self::default();
        estrechadas
    }
}

/// El que mira la línea mientras se baja. Sin nada bajando no se despierta.
#[derive(Clone)]
pub(crate) struct Linea {
    control: Arc<Mutex<Control>>,
    mirando: Arc<AtomicBool>,
    /// Por donde pasa lo que se lee de las webs y los vídeos.
    puerta: Arc<Mutex<LimitadorBajada>>,
    /// Lo que dejan pasar.
    tope: Arc<Mutex<Option<NonZeroU32>>>,
    torrents: Arc<Mutex<Torrents>>,
    /// Cuándo hizo esperar a alguna un límite de la persona.
    limitada: Arc<Mutex<Option<Instant>>>,
}

/// La sesión de torrents, que tiene su propia puerta.
#[derive(Default)]
struct Torrents {
    sesion: Weak<librqbit::Session>,
    /// Lo que pueden bajar por los límites de la persona.
    cuota: Option<NonZeroU32>,
    /// Qué parte de todo lo que baja es suya.
    parte: f64,
    /// Ahora mismo se la frena para no llenar la línea.
    frenada: bool,
}

impl Default for Linea {
    fn default() -> Self {
        Self {
            control: Arc::default(),
            mirando: Arc::default(),
            puerta: Arc::new(Mutex::new(LimitadorBajada::nuevo())),
            tope: Arc::default(),
            torrents: Arc::default(),
            limitada: Arc::default(),
        }
    }
}

impl Linea {
    /// Hay algo bajando: si no estaba mirando, empieza.
    pub(crate) fn vigilar(&self, donde: &tokio::runtime::Handle) {
        if self.mirando.swap(true, Ordering::AcqRel) {
            return;
        }
        let yo = self.clone();
        donde.spawn(async move {
            let mut ultimo = Instant::now();
            while ultimo.elapsed() < REPOSO {
                tokio::time::sleep(CADA).await;
                let abiertas = sistema::abiertas();
                let miradas: Vec<Mirada> = abiertas.iter().map(|a| a.mirada).collect();
                let ahora = Instant::now();
                let limitada = bloquear(&yo.limitada).is_some_and(|l| l.elapsed() < CALLADA);
                let (cambios, tope) = {
                    let mut control = bloquear(&yo.control);
                    control.limitada = limitada;
                    let cambios = control.vuelta(ahora, &miradas);
                    if control.total >= MERECE as f64 {
                        ultimo = ahora;
                    }
                    (cambios, control.tope)
                };
                yo.fijar_tope(tope, bloquear(&yo.control).suelo_de_torrents());
                for (cual, ventana) in cambios {
                    if let Some(a) = abiertas.iter().find(|a| a.mirada.cual == cual) {
                        a.poner_ventana(ventana);
                    }
                }
            }
            yo.fijar_tope(None, 0.0);
            let estrechadas = bloquear(&yo.control).soltar();
            for a in sistema::abiertas() {
                if estrechadas.contains(&a.mirada.cual) {
                    a.poner_ventana(ANCHA as u32);
                }
            }
            yo.mirando.store(false, Ordering::Release);
        });
    }

    /// Reparte `tope` entre los torrents, que no bajan de `suelo`, y lo demás.
    fn fijar_tope(&self, tope: Option<f64>, suelo: f64) {
        let entero = |t: f64| NonZeroU32::new(t.clamp(1.0, f64::from(u32::MAX)) as u32);
        let mut torrents = bloquear(&self.torrents);
        let suya = torrents.parte;
        // El que no bajaba nada en la última lista no tiene parte: hasta que salga en ella va suelto.
        *bloquear(&self.tope) = tope
            .filter(|_| suya < 1.0)
            .and_then(|t| entero(t * (1.0 - suya)));
        if let Some(sesion) = torrents.sesion.upgrade() {
            let suyo = tope
                .filter(|_| suya > 0.0)
                .and_then(|t| entero(t.max(suelo) * suya));
            torrents.frenada = suyo.is_some();
            let nuevo = suyo.into_iter().chain(torrents.cuota).min();
            let puesto = sesion.ratelimits.get_download_bps();
            // Cada cambio vacía su cubo: por una diferencia pequeña no compensa.
            let parecido = nuevo
                .zip(puesto)
                .is_some_and(|(n, p)| n.get().abs_diff(p.get()) < p.get() / 30);
            if nuevo != puesto && !parecido {
                sesion.ratelimits.set_download_bps(nuevo);
            }
        }
    }

    /// Los torrents pueden bajar `cuota` por los límites de la persona.
    pub(crate) fn con_torrents(&self, sesion: &Arc<librqbit::Session>, cuota: Option<NonZeroU32>) {
        let mut torrents = bloquear(&self.torrents);
        (torrents.sesion, torrents.cuota) = (Arc::downgrade(sesion), cuota);
    }

    /// Qué parte de lo que baja es de los torrents.
    pub(crate) fn anotar_torrents(&self, suyo: u64, todo: u64) {
        bloquear(&self.torrents).parte = suyo as f64 / todo.max(1) as f64;
    }

    /// ¿Se está leyendo más despacio de las webs para no llenar la línea? Abrir más conexiones no serviría.
    pub(crate) fn frena(&self) -> bool {
        bloquear(&self.tope).is_some()
    }

    /// Lo mismo, con los torrents: el límite de su sesión lo lleva ahora esta línea.
    pub(crate) fn frena_torrents(&self) -> bool {
        bloquear(&self.torrents).frenada
    }

    /// Espera lo que toque después de recibir `bytes`. `limitada` es si ya ha tenido que esperar por un límite de la
    /// persona.
    pub(crate) async fn pasar(&self, bytes: u64, limitada: bool) {
        if limitada {
            *bloquear(&self.limitada) = Some(Instant::now());
        }
        esperar_turno(&self.puerta, bytes, || *bloquear(&self.tope)).await;
    }

    pub(crate) fn respiro(&self) -> Respiro {
        bloquear(&self.control).respiro()
    }

    /// A cuánto va eD2k ahora.
    pub(crate) fn anotar_ed2k(&self, va: u64) {
        if self.mirando.load(Ordering::Acquire) {
            bloquear(&self.control).anotar_aparte(va);
        }
    }

    /// Lo que puede bajar como mucho eD2k; nada si no hace falta frenarlo.
    pub(crate) fn tope_de_ed2k(&self) -> Option<NonZeroU32> {
        let tope = bloquear(&self.control).tope_aparte?;
        NonZeroU32::new(tope.min(f64::from(u32::MAX)) as u32)
    }
}

#[cfg(test)]
mod tests;
