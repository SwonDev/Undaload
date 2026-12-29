//! Cómo se la ve hablar: la letra sale de una en una, la boca hace la forma de cada una y la cabeza acompaña. Se para en los
//! puntos y toma aire, da un botecito al empezar cada frase, se le va la cabeza en las palabras fuertes y en una pregunta la
//! ladea, alza las cejas y se queda esperando. Con voz va a su paso; sin ella, al suyo.
//!
//! Nunca hace esperar: si lo que contesta llega más deprisa de lo que se dice, acelera; y de un texto largo dice el
//! principio y el resto lo enseña según llega, moviendo la boca bajito.

use std::f32::consts::PI;

use undaload_brain::es_chino;

use super::figura::PIEZAS;

/// Letras por segundo, y en chino, donde cada una es una sílaba.
const LETRAS: f32 = 32.0;
const IDEOGRAMAS: f32 = 9.0;
/// Lo que se para, en segundos, detrás de una coma y de un punto.
const COMA: f32 = 0.10;
const PUNTO: f32 = 0.26;
/// Lo que puede quedar sin decir antes de darse prisa, en segundos de charla, y lo más que corre.
const HOLGURA: f32 = 3.2;
const CORRE: f32 = 9.0;
/// Lo que dice en voz alta de un texto largo, en segundos de charla. El resto lo dice bajito y deprisa.
const PRINCIPIO: f32 = 7.0;
const BAJITO: f32 = 0.45;
/// Lo que corre, por lo menos, con tarjetas que mirar.
const CON_TARJETAS: f32 = 1.5;
/// Cuánto espera a que siga llegando algo antes de darlo por acabado, y lo que dura la mirada del final.
const ESPERA: f32 = 0.5;
const CIERRA: f32 = 0.9;
/// Lo que se queda con cara de haber preguntado, si no le contestan.
const AGUARDA: f32 = 14.0;
/// Lo que espera a que se oiga la voz antes de ir a su paso: abierta tarda la mitad.
const LA_VOZ_TARDA: f32 = 0.08;
/// Lo que puede estar parado lo que se oye. La sílaba más larga, con su pausa, no llega: con más, la voz se ha quedado
/// colgada y la letra sigue sin ella.
const VOZ_PARADA: f32 = 0.5;
/// Lo que duran el botecito de cada frase y la caída de la cabeza, y lo que pasa entre una caída y la siguiente.
const BOTE: f32 = 0.42;
const GOLPE: f32 = 0.32;
const ENTRE_GOLPES: f32 = 0.36;
/// Letras de una palabra que pesa.
const PESA: usize = 5;

/// La forma de la boca: cuánto se abre, y si se redondea (1), como en la o, o se estira (-1), como en la i.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Boca {
    pub abre: f32,
    pub redonda: f32,
}

impl Boca {
    const fn de(abre: f32, redonda: f32) -> Self {
        Self { abre, redonda }
    }

    /// Va hacia otra. Abre más deprisa de lo que cierra: si no, a este paso no llegaría a abrirse.
    #[must_use]
    pub fn hacia(self, meta: Self, dt: f32) -> Self {
        let prisa = if meta.abre > self.abre { 34.0 } else { 24.0 };
        let paso = 1.0 - (-dt * prisa).exp();
        Self {
            abre: self.abre + (meta.abre - self.abre) * paso,
            redonda: self.redonda + (meta.redonda - self.redonda) * paso,
        }
    }

    /// La que pide una letra. En chino no se sabe cómo suena sin buscarlo: cada una, siempre la misma.
    pub fn de_letra(c: char) -> Self {
        match c.to_lowercase().next().unwrap_or(c) {
            'a' | 'á' | 'à' => Self::de(1.0, 0.0),
            'e' | 'é' | 'è' => Self::de(0.62, -0.55),
            'i' | 'í' | 'y' => Self::de(0.38, -1.0),
            'o' | 'ó' | 'ò' => Self::de(0.80, 1.0),
            'u' | 'ú' | 'ü' | 'w' => Self::de(0.46, 1.0),
            // Las que se dicen juntando los labios.
            'm' | 'b' | 'p' => Self::de(0.0, 0.0),
            'f' | 'v' => Self::de(0.14, -0.4),
            c if es_chino(c) => match c as u32 % 5 {
                0 => Self::de(1.0, 0.0),
                1 => Self::de(0.62, -0.55),
                2 => Self::de(0.38, -1.0),
                3 => Self::de(0.80, 1.0),
                _ => Self::de(0.46, 1.0),
            },
            c if c.is_ascii_digit() => Self::de(0.60, 0.2),
            c if c.is_alphabetic() => Self::de(0.26, -0.1),
            _ => Self::default(),
        }
    }
}

fn acaba_frase(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？' | '\n')
}

fn es_coma(c: char) -> bool {
    matches!(c, ',' | ';' | ':' | '，' | '；' | '：' | '、' | '—')
}

/// ¿Es para copiarlo o recorrerlo, más que para oírlo? Un enlace, un correo, una ruta, algo escrito para copiar tal cual o
/// una lista de tres puntos o más. Un año, un tamaño o una calidad, no: eso se dice.
pub fn se_consulta(texto: &str) -> bool {
    /// Letras de una clave o de una suma: ninguna palabra con cifras es tan larga.
    const CLAVE: usize = 16;
    let punto = |l: &&str| {
        let l = l.trim_start();
        let numero = l.trim_start_matches(|c: char| c.is_ascii_digit());
        l.starts_with(['•', '·', '|', '○', '✓'])
            || l.starts_with("- ")
            || l.starts_with("* ")
            || numero.len() < l.len() && numero.starts_with(['.', ')', '、'])
    };
    let suelta = |p: &str| {
        let p = p.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '/' | '~'));
        let de_correo = p.split_once('@');
        p.contains("://")
            || p.starts_with("magnet:")
            || p.starts_with("www.")
            || p.starts_with("~/")
            || p.starts_with('/') && p.len() > 1
            || de_correo.is_some_and(|(quien, donde)| !quien.is_empty() && donde.contains('.'))
            || p.len() >= CLAVE
                && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && p.chars().any(|c| c.is_ascii_digit())
                && p.chars().any(|c| c.is_ascii_alphabetic())
    };
    texto.contains('`')
        || texto.lines().filter(punto).count() > 2
        || texto.split_whitespace().any(suelta)
}

/// Lo que cuesta decir una letra, en segundos. `detras`, la siguiente: el punto de «1.080» no para a nadie.
fn cuesta(c: char, detras: Option<char>) -> f32 {
    // Las marcas de negrita no se ven ni se dicen.
    if c == '*' {
        return 0.0;
    }
    let letra = 1.0 / if es_chino(c) { IDEOGRAMAS } else { LETRAS };
    let suelta = detras.is_none_or(|d| d.is_whitespace() || es_chino(d) || acaba_frase(d));
    // En chino el signo va pegado a lo que sigue.
    if acaba_frase(c) && (suelta || !c.is_ascii()) {
        letra + PUNTO
    } else if es_coma(c) && (suelta || !c.is_ascii()) {
        letra + COMA
    } else {
        letra
    }
}

/// Por dónde va de lo que dice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paso {
    Habla,
    /// Ya lo ha dicho todo: una mirada, y a lo suyo.
    Cierra,
    /// Ha preguntado algo: se queda con la cara de preguntarlo.
    Aguarda,
}

/// Lo que se oye de ella en este momento.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voz {
    /// Hasta qué octeto del texto va.
    pub hasta: usize,
    /// La vocal que suena, si suena algo, y si es la fuerte de su palabra.
    pub vocal: Option<char>,
    pub fuerte: bool,
}

/// Cómo lleva el cuerpo lo que dice. Va con las letras, así que en la conversación y en el bocadillo es lo mismo.
#[derive(Clone, Copy, Debug)]
pub struct Compas {
    /// De 1 a 0: lo que queda del bote de la frase y de la caída de la cabeza, y hacia qué lado cae.
    bote: f32,
    golpe: f32,
    lado: f32,
    /// Lo que hace de la última caída.
    descansa: f32,
    /// La próxima letra empieza frase.
    empieza: bool,
    /// Acaba de llegar a un punto: toma aire y parpadea.
    aire: f32,
    /// De 0 a 1, la cara de estar preguntando.
    pregunta: f32,
}

impl Default for Compas {
    fn default() -> Self {
        Self {
            bote: 0.0,
            golpe: 0.0,
            lado: 1.0,
            descansa: ENTRE_GOLPES,
            empieza: true,
            aire: 0.0,
            pregunta: 0.0,
        }
    }
}

impl Compas {
    /// Empieza a decir otra cosa.
    pub fn otra(&mut self) {
        self.empieza = true;
    }

    /// Pasan `dt` segundos. `pregunta`, si va por una.
    pub fn pasar(&mut self, pregunta: bool, dt: f32) {
        for (v, tarda) in [
            (&mut self.bote, BOTE),
            (&mut self.golpe, GOLPE),
            (&mut self.aire, 0.34),
        ] {
            *v = (*v - dt / tarda).max(0.0);
        }
        self.descansa += dt;
        let (sube, prisa) = if pregunta { (1.0, 5.5) } else { (0.0, 4.0) };
        self.pregunta += (sube - self.pregunta) * (1.0 - (-dt * prisa).exp());
    }

    /// Dice la primera letra de `sigue`. `antes`, la de detrás.
    pub fn letra(&mut self, antes: Option<char>, sigue: &str) {
        let Some(c) = sigue.chars().next() else {
            return;
        };
        if !c.is_alphanumeric() {
            self.empieza |= acaba_frase(c);
            return;
        }
        if std::mem::take(&mut self.empieza) {
            (self.bote, self.descansa) = (1.0, 0.4 * ENTRE_GOLPES);
            return;
        }
        // En chino no se sabe dónde acaba una palabra: cae cada pocas letras.
        let pesa = es_chino(c) && self.descansa > 1.5 * ENTRE_GOLPES
            || !es_chino(c)
                && antes.is_none_or(|a| !a.is_alphanumeric())
                && (c.is_ascii_digit()
                    || sigue.chars().take_while(|c| c.is_alphanumeric()).count() >= PESA);
        if pesa {
            self.cae();
        }
    }

    /// La cabeza cae un poco, a un lado y a otro.
    fn cae(&mut self) {
        if self.descansa >= ENTRE_GOLPES {
            (self.golpe, self.descansa, self.lado) = (1.0, 0.0, -self.lado);
        }
    }

    pub fn respira(&mut self) {
        self.aire = 1.0;
    }

    /// Con esa boca, y con `fuerza` de lo de hablar.
    pub fn cara(&self, boca: Boca, fuerza: f32) -> Cara {
        // Se agacha un momento para coger impulso, y arriba se queda más que abajo.
        let s = 1.0 - self.bote;
        let bote = if s < 0.24 {
            -0.5 * (PI * s / 0.24).sin()
        } else {
            (PI * (s - 0.24) / 0.76).sin().powf(0.8)
        };
        Cara {
            boca,
            fuerza,
            aire: self.aire,
            pregunta: self.pregunta,
            bote: if self.bote > 0.0 { bote } else { 0.0 },
            // Cae deprisa y vuelve despacio.
            golpe: (PI * (1.0 - self.golpe).powf(0.6)).sin().max(0.0),
            lado: self.lado,
            mano: 0.0,
        }
    }
}

/// Lo que está diciendo de una respuesta que puede seguir llegando.
#[derive(Clone, Debug)]
pub struct Habla {
    /// Qué mensaje es.
    pub cual: usize,
    paso: Paso,
    /// Hasta qué octeto se ve ya, y lo que lleva dicho de la letra que sigue.
    hasta: usize,
    resto: f32,
    /// La persona ha dicho que ya: lo que llegue se ve entero.
    callada: bool,
    /// Se lee entera desde el principio. La boca y la voz van a lo suyo.
    pub entera: bool,
    /// Va con tarjetas: un poco más deprisa.
    pub viva: bool,
    /// Lo que lleva hablado, y lo que lleva sin nada nuevo que decir.
    dicho: f32,
    parada: f32,
    boca: Boca,
    compas: Compas,
    /// De 0 a 1: mueve la mano en lo que importa.
    mano: f32,
    /// La sílaba fuerte que se acaba de oír, por dónde va: para no contarla dos veces.
    oida: usize,
    /// Hasta dónde llega lo que se oye y lo que lleva sin cambiar, y si ya no se la espera.
    suena: (usize, f32),
    sin_voz: bool,
    /// Frases que lleva: en una de cada dos se apoya con la mano.
    frases: usize,
}

/// Cómo se la ve en ese momento.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cara {
    pub boca: Boca,
    pub pregunta: f32,
    pub mano: f32,
    pub aire: f32,
    /// Cuánto de esto se le nota: en la mirada del final se va.
    pub fuerza: f32,
    /// El botecito de la frase (por debajo de cero, se agacha), y lo que se le va la cabeza y hacia qué lado.
    pub bote: f32,
    pub golpe: f32,
    pub lado: f32,
}

impl Cara {
    /// Lo que cambia en la pose: se mece con lo que dice, y al preguntar ladea la cabeza, alza las cejas y abre los ojos.
    pub fn lleva(&self, meta: &mut [f32; PIEZAS], t: f32) {
        let (f, p) = (self.fuerza, self.pregunta);
        let mut a = |i: usize, donde: f32, k: f32| meta[i] += (donde - meta[i]) * k;
        a(5, 1.8, p);
        a(4, 1.08, 0.8 * p);
        for (i, donde) in [0.50, 0.58, 0.64, 0.28].into_iter().enumerate() {
            a(12 + i, donde, self.mano);
        }
        meta[0] += f * (0.022 * (t * 2.9).sin() + 0.012 * (t * 5.3).sin()) + 0.19 * p;
        meta[3] -= 0.45 * p;
        meta[5] += f * 0.10 * (t * 1.7).sin() * (1.0 - p);
    }

    /// Lo que se le ladea la cabeza, y lo que se encoge (o se estira, por debajo de cero). `brio`, de 0 a 1: triste o con
    /// sueño no da botes. Va tal cual, sin los muelles de la pose: se quedarían en nada.
    pub fn ladea(&self, brio: f32) -> f32 {
        0.075 * self.lado * self.golpe * brio
    }

    pub fn encoge(&self, brio: f32) -> f32 {
        // Al preguntar se inclina primero, y luego sube.
        let pregunta = 0.55 * (PI * self.pregunta).sin() - 0.45 * self.pregunta;
        brio * (0.45 * self.golpe - 1.05 * self.bote + pregunta)
    }
}

impl Habla {
    pub fn nueva(cual: usize) -> Self {
        Self {
            cual,
            paso: Paso::Habla,
            hasta: 0,
            resto: 0.0,
            callada: false,
            entera: false,
            viva: false,
            dicho: 0.0,
            parada: 0.0,
            boca: Boca::default(),
            compas: Compas::default(),
            mano: 0.0,
            oida: 0,
            suena: (0, 0.0),
            sin_voz: false,
            frases: 0,
        }
    }

    /// Lo que ya se lee de `texto`.
    pub fn se_lee<'a>(&self, texto: &'a str) -> &'a str {
        if self.entera {
            return texto;
        }
        let hasta = self.hasta.min(texto.len());
        // Si se ha reescrito, el corte puede caer a mitad de una letra.
        let hasta = (0..=hasta).rev().find(|i| texto.is_char_boundary(*i));
        &texto[..hasta.unwrap_or_default()]
    }

    /// Hasta dónde se lee, para saber si ha cambiado.
    pub fn leido(&self) -> usize {
        self.hasta
    }

    /// Lo enseña todo y se calla.
    pub fn callar(&mut self, texto: &str) {
        (self.hasta, self.callada) = (texto.len(), true);
        (self.paso, self.parada) = (Paso::Cierra, 0.0);
    }

    /// Pasan `dt` segundos. `llega`, si puede quedar algo por escribir. `voz`, lo que se oye; si aún no se oye pero está al
    /// caer, `por_oir`. Devuelve si sigue con ello.
    pub fn avanzar(
        &mut self,
        texto: &str,
        llega: bool,
        voz: Option<Voz>,
        por_oir: bool,
        dt: f32,
    ) -> bool {
        // Con algo distinto delante, lo que ya se leía se sigue leyendo.
        if self.hasta > texto.len() || !texto.is_char_boundary(self.hasta) {
            self.hasta = texto.len();
        }
        self.mano = (self.mano - dt / 0.75).max(0.0);
        if self.callada {
            self.hasta = texto.len();
        } else if self.hasta < texto.len() && self.paso != Paso::Habla {
            // Creía que había acabado, y sigue.
            (self.paso, self.parada) = (Paso::Habla, 0.0);
        }
        if self.paso != Paso::Habla {
            return self.cerrar(pregunta_al_final(texto), dt);
        }
        self.dicho += dt;
        let falta = &texto[self.hasta..];
        let queda = por_decir(falta);
        let mut prisa = 1.0 + (queda - HOLGURA).max(0.0) * 0.8;
        if self.dicho > PRINCIPIO {
            prisa = prisa.max(3.0);
        }
        if self.viva {
            prisa = prisa.max(CON_TARJETAS);
        }
        self.suena = match voz {
            Some(v) if v.hasta == self.suena.0 && v.hasta <= self.hasta => {
                (v.hasta, self.suena.1 + dt)
            }
            v => (v.map_or(0, |v| v.hasta), 0.0),
        };
        self.sin_voz |= self.suena.1 > VOZ_PARADA;
        let voz = voz.filter(|_| !self.sin_voz);
        // Lo que se oye manda: ni se le adelanta ni se queda atrás.
        let espera = voz.is_some_and(|v| v.hasta <= self.hasta)
            || voz.is_none() && por_oir && self.dicho < LA_VOZ_TARDA;
        if !espera {
            self.resto += dt * prisa.min(CORRE);
        }
        let mut ultima = None;
        let mut antes = texto[..self.hasta].chars().next_back();
        let mut letras = falta.char_indices().peekable();
        while let Some((i, c)) = letras.next() {
            let detras = letras.peek().map(|(_, c)| *c);
            // El punto del final puede ser el de «1.080»: hasta ver qué lleva detrás no se para en él.
            let precio = cuesta(c, detras);
            let oida = voz.is_some_and(|v| self.hasta + c.len_utf8() <= v.hasta);
            if !oida && (voz.is_some() || self.resto < precio) {
                break;
            }
            self.resto = if oida { 0.0 } else { self.resto - precio };
            self.hasta += c.len_utf8();
            self.compas.letra(antes, &falta[i..]);
            (antes, ultima) = (Some(c), Some(c));
            if acaba_frase(c) && precio > PUNTO {
                self.compas.respira();
                self.frases += 1;
            }
            if self.empieza_lo_que_importa(c, detras) {
                self.mano = 1.0;
            }
        }
        if let Some(v) = voz.filter(|v| v.fuerte && v.hasta != self.oida) {
            self.oida = v.hasta;
            self.compas.cae();
        }
        let quieta = self.hasta == texto.len();
        if quieta {
            // Lo que ha esperado no lo recupera luego de golpe.
            self.resto = 0.0;
        }
        self.parada = if quieta && ultima.is_none() {
            self.parada + dt
        } else {
            0.0
        };
        // La boca va a la letra que se está diciendo, no a la última dicha: así llega con ella y no detrás.
        let ahora = texto[self.hasta..].chars().next().or(ultima);
        let bajito = if self.dicho > PRINCIPIO { BAJITO } else { 1.0 };
        let mut meta = ahora
            .filter(|_| !quieta && !espera && self.compas.aire < 0.35)
            .map(Boca::de_letra)
            .unwrap_or_default();
        // En chino cada letra es una sílaba: entre una y otra, la boca vuelve.
        let va = ahora.map_or(0.0, |c| self.resto / cuesta(c, None).max(0.01));
        if ahora.is_some_and(es_chino) && va > 0.55 {
            meta.abre *= 0.15;
        }
        if let Some(v) = voz {
            meta = v.vocal.map(Boca::de_letra).unwrap_or_default();
        }
        meta.abre *= bajito;
        self.boca = self.boca.hacia(meta, dt);
        self.compas.pasar(en_pregunta(texto, self.hasta), dt);
        if quieta
            && voz.is_none_or(|v| v.vocal.is_none())
            && (!llega || self.parada > ESPERA * 6.0)
            && self.parada > 0.05
        {
            (self.paso, self.parada) = (Paso::Cierra, 0.0);
        }
        true
    }

    /// Ya no dice nada: la mirada del final y, si ha preguntado, la cara de esperar.
    fn cerrar(&mut self, pregunta: bool, dt: f32) -> bool {
        self.parada += dt;
        self.boca = self.boca.hacia(Boca::default(), dt);
        let aguarda = pregunta && !(self.paso == Paso::Aguarda && self.parada > AGUARDA);
        self.compas.pasar(aguarda, dt);
        if self.paso == Paso::Cierra && self.parada >= CIERRA {
            if !pregunta {
                return false;
            }
            (self.paso, self.parada) = (Paso::Aguarda, 0.0);
        }
        // Al cansarse de esperar se le va la cara, no se le cae.
        self.paso == Paso::Cierra || self.parada < AGUARDA + 1.2
    }

    /// Un título entre comillas, una cifra o una exclamación, una de cada dos frases: con más, no pararía quieta.
    fn empieza_lo_que_importa(&self, c: char, detras: Option<char>) -> bool {
        let algo = matches!(c, '«' | '“' | '¡' | '《')
            || c == ' ' && detras.is_some_and(|d| d.is_ascii_digit());
        algo && self.mano <= 0.0 && self.frases.is_multiple_of(2)
    }

    pub fn cara(&self) -> Cara {
        let fuerza = match self.paso {
            Paso::Habla => 1.0,
            Paso::Cierra => (1.0 - self.parada / 0.25).max(0.0),
            Paso::Aguarda => 0.0,
        };
        Cara {
            mano: (self.mano * PI).sin(),
            ..self.compas.cara(self.boca, fuerza)
        }
    }

    /// Acaba de terminar: mira a quien le ha hablado.
    pub fn cierra(&self) -> bool {
        self.paso != Paso::Habla
    }
}

/// Los segundos de charla que hay en un texto. De uno largo basta con saber que es largo.
fn por_decir(texto: &str) -> f32 {
    const BASTA: usize = 600;
    let mut letras = texto.chars().take(BASTA).peekable();
    let mut suma = 0.0;
    while let Some(c) = letras.next() {
        suma += cuesta(c, letras.peek().copied());
    }
    suma
}

fn pregunta_al_final(texto: &str) -> bool {
    let fin =
        texto.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '»' | '”' | ')'));
    fin.ends_with(['?', '？'])
}

/// ¿Va por el final de una pregunta? Sube la cara al acercarse, no desde el principio.
pub fn en_pregunta(texto: &str, hasta: usize) -> bool {
    const CERCA: usize = 22;
    let sigue = texto[hasta..].chars().take(CERCA);
    let mut fin = sigue.skip_while(|c| !acaba_frase(*c));
    let detras = texto[..hasta].chars().next_back();
    matches!(fin.next(), Some('?' | '？')) || matches!(detras, Some('?' | '？'))
}

/// En qué segundo sale cada letra de un bocadillo, por palabras, y cuándo acaba la última. Los espacios no salen, pero cuentan.
pub fn cuando(palabras: &[&str], empieza: f32) -> (Vec<f32>, f32) {
    let (mut van, mut t) = (vec![], empieza);
    for palabra in palabras {
        let mut letras = palabra.chars().peekable();
        while let Some(c) = letras.next() {
            van.push(t);
            t += cuesta(c, letras.peek().copied());
        }
        // En chino van pegadas: cada una ya cuenta lo suyo.
        if !palabra.chars().any(es_chino) {
            t += 1.0 / LETRAS;
        }
    }
    (van, t)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Lo dice entero y apunta en qué segundo se leía cada octeto.
    fn decir(texto: &str) -> (f32, Vec<(f32, usize, Cara)>) {
        let (mut h, mut t, mut van) = (Habla::nueva(0), 0.0, vec![]);
        while h.avanzar(texto, false, None, false, DT) {
            t += DT;
            van.push((t, h.se_lee(texto).len(), h.cara()));
            assert!(t < 60.0, "no acaba");
        }
        assert_eq!(h.se_lee(texto), texto);
        (t, van)
    }

    #[test]
    fn la_letra_sale_poco_a_poco_y_se_para_en_los_puntos() {
        let texto = "He encontrado tres copias. La mejor pesa 1.080 megas, y está en español.";
        let (tarda, van) = decir(texto);
        assert!((2.0..5.0).contains(&tarda), "{tarda}");
        let cuando = |octeto: usize| van.iter().find(|v| v.1 >= octeto).expect("llega").0;
        let punto = texto.find(". La").expect("está");
        let parada = cuando(punto + 2) - cuando(punto);
        assert!(parada > PUNTO, "se para {parada}");
        let cifra = texto.find(".080").expect("está");
        assert!(cuando(cifra + 1) - cuando(cifra) < 0.1, "en 1.080, no");
        // Nunca retrocede.
        assert!(van.windows(2).all(|v| v[0].1 <= v[1].1));
    }

    #[test]
    fn la_boca_se_abre_se_cierra_y_acaba_cerrada() {
        for texto in [
            "Ya está, y con subtítulos. ¿La pongo ahora?",
            "I found it. Want me to play it now?",
            "找到了，三个版本都是高清的。要现在播放吗？",
        ] {
            let (_, van) = decir(texto);
            let abre: Vec<f32> = van.iter().map(|v| v.2.boca.abre).collect();
            let (mut veces, mut abierta) = (0, false);
            for a in &abre {
                if !abierta && *a > 0.42 {
                    (veces, abierta) = (veces + 1, true);
                } else if abierta && *a < 0.30 {
                    abierta = false;
                }
            }
            assert!(veces >= 4, "«{texto}»: {veces} veces");
            assert!(abre.last().is_some_and(|a| *a < 0.02), "{texto}");
            let redonda = van.iter().map(|v| v.2.boca.redonda);
            let (min, max) = redonda.fold((0.0_f32, 0.0_f32), |(a, b), r| (a.min(r), b.max(r)));
            assert!(min < -0.2 && max > 0.2, "«{texto}»: {min} a {max}");
            assert!(van.iter().any(|v| v.2.pregunta > 0.8), "{texto}");
        }
        let (_, van) = decir("Ya está puesta en la lista de esta noche.");
        assert!(van.iter().all(|v| v.2.pregunta < 0.1), "no pregunta nada");
    }

    /// Llegue como llegue lo que contesta, no se queda más de dos segundos y pico por detrás.
    #[test]
    fn nunca_hace_esperar_a_nadie() {
        let texto = "Hay tres copias y una es la buena, con el sonido entero y los subtítulos en su sitio. ".repeat(30);
        for por_segundo in [60.0, 200.0, 900.0] {
            let (mut h, mut t) = (Habla::nueva(0), 0.0);
            loop {
                let hay = ((t * por_segundo) as usize).min(texto.len());
                let hay = (0..=hay).rev().find(|i| texto.is_char_boundary(*i));
                let llega = &texto[..hay.unwrap_or_default()];
                h.avanzar(llega, llega.len() < texto.len(), None, false, DT);
                t += DT;
                assert!(
                    t < 120.0,
                    "{por_segundo}: {} de {} {h:?}",
                    h.hasta,
                    texto.len()
                );
                if h.se_lee(&texto).len() == texto.len() {
                    break;
                }
            }
            let tardo = texto.len() as f32 / por_segundo;
            // Lo que llega de golpe se lee entero en unos segundos, sin aguardar a que lo diga.
            assert!(
                t - tardo < 13.0,
                "a {por_segundo} por segundo, {} s tarde",
                t - tardo
            );
        }
    }

    #[test]
    fn se_calla_al_momento_y_lo_ensena_todo() {
        let texto = "Esto es largo, y a la persona ya le vale con leerlo.";
        let mut h = Habla::nueva(0);
        for _ in 0..12 {
            h.avanzar(texto, false, None, false, DT);
        }
        assert!(h.se_lee(texto).len() < 12);
        h.callar(texto);
        assert_eq!(h.se_lee(texto), texto);
        let mut t = 0.0;
        while h.avanzar(texto, false, None, false, DT) {
            t += DT;
        }
        assert!(t <= CIERRA + DT && h.cara().boca.abre < 0.02);
    }

    /// Con voz, la letra va donde va la voz, ni antes ni después, y la boca pone la vocal que suena.
    #[test]
    fn va_al_paso_de_la_voz() {
        let texto = "He encontrado la que buscabas y está en español.";
        let mut h = Habla::nueva(0);
        for i in 1..=60 {
            let hasta = 3 + i / 3;
            let voz = Voz {
                hasta,
                vocal: Some('o'),
                fuerte: false,
            };
            h.avanzar(texto, false, Some(voz), false, DT);
            assert!(h.se_lee(texto).len().abs_diff(hasta) <= 2, "{i}");
        }
        assert!(h.cara().boca.redonda > 0.8);
        // Si se la espera, no echa a andar sin ella; y si no llega, tampoco se queda muda.
        let mut h = Habla::nueva(0);
        h.avanzar(texto, false, None, true, 0.07);
        assert_eq!(h.se_lee(texto), "");
        for _ in 0..20 {
            h.avanzar(texto, false, None, true, DT);
        }
        assert!(h.se_lee(texto).len() > 3);
    }

    #[test]
    fn lo_que_se_copia_se_ve_entero_y_lo_demas_se_dice() {
        for texto in [
            "Tengo tres:\n- El maquinista\n- Siete ocasiones\n- El cameraman",
            "1. Buscarla\n2. Bajarla\n3. Verla",
            "Está en https://archive.org/details/x",
            "Lo he dejado en ~/Movies.",
            "Mira en «/Volumes/Cine».",
            "Escribe a hola@ejemplo.org.",
            "Escribe `brew install mpv`.",
            "Su suma es 9f86d081884c7d659a2feaa0c55ad015.",
        ] {
            assert!(se_consulta(texto), "{texto}");
            let mut h = Habla::nueva(0);
            h.entera = true;
            assert_eq!(h.se_lee(texto), texto);
            // Y aun así se la ve decirlo.
            let mut abre = 0.0_f32;
            for _ in 0..60 {
                h.avanzar(texto, false, None, false, DT);
                abre = abre.max(h.cara().boca.abre);
            }
            assert!(abre > 0.3, "{texto}: {abre}");
        }
        for texto in [
            "Es de 1927, pesa 1,4 GB y está en 1080p.",
            "He encontrado 2 copias, y/o una más. ¿La bajo?",
            "Tengo dos:\n- El maquinista\n- Siete ocasiones",
            "Dura 1:27:03 - y se ve bien.",
            "有1080p的版本，1.4 GB。",
        ] {
            assert!(!se_consulta(texto), "{texto}");
        }
    }

    /// Con tarjetas delante corre más, y nunca al revés.
    #[test]
    fn con_tarjetas_va_mas_vivo() {
        let texto = "Esta es la que mejor se ve, y además está en español. ¿La bajo?";
        let tarda = |viva| {
            let (mut h, mut t) = (Habla::nueva(0), 0.0);
            h.viva = viva;
            while h.leido() < texto.len() {
                h.avanzar(texto, false, None, false, DT);
                t += DT;
            }
            t
        };
        let (normal, viva) = (tarda(false), tarda(true));
        assert!((0.55..0.8).contains(&(viva / normal)), "{normal} y {viva}");
    }

    /// La voz se queda colgada, en cualquier sitio: la letra sigue y acaba sola.
    #[test]
    fn si_la_voz_se_para_el_texto_sale_igual() {
        let texto = "He encontrado la que buscabas y está en español. Son dos horas y pico, con buena imagen.";
        for hasta in [0, 3, 20] {
            let mut h = Habla::nueva(0);
            let voz = Voz {
                hasta,
                vocal: None,
                fuerte: false,
            };
            let mut t = 0.0;
            while h.leido() < texto.len() {
                h.avanzar(texto, false, Some(voz), true, DT);
                t += DT;
                assert!(t < 4.0, "parada en {hasta}: se lee «{}»", h.se_lee(texto));
            }
        }
    }

    /// El cuerpo acompaña: un bote por frase, la cabeza en las palabras que pesan, y al preguntar se queda esperando.
    #[test]
    fn el_cuerpo_va_con_lo_que_dice() {
        for (texto, frases) in [
            (
                "He encontrado tres copias. Una está restaurada y pesa poco.",
                2,
            ),
            (
                "I found three copies. One of them is restored and quite small.",
                2,
            ),
            ("找到了三个版本。其中一个是修复过的，体积也不大。", 2),
        ] {
            let (tarda, van) = decir(texto);
            let sube = |que: &dyn Fn(&Cara) -> bool| {
                van.windows(2)
                    .filter(|v| !que(&v[0].2) && que(&v[1].2))
                    .count()
            };
            assert_eq!(sube(&|c| c.bote > 0.5), frases, "{texto}");
            let caidas = sube(&|c| c.golpe > 0.5);
            assert!(
                caidas >= 2 && (caidas as f32) < tarda / ENTRE_GOLPES,
                "{texto}: {caidas}"
            );
            let ultima = van.last().expect("algo").2;
            assert!(ultima.encoge(1.0).abs() < 0.02 && ultima.ladea(1.0).abs() < 0.01);
        }
        let (tarda, van) = decir("Aquí está. ¿La pongo ahora?");
        assert!((AGUARDA..AGUARDA + 6.0).contains(&tarda), "{tarda}");
        let espera = van
            .iter()
            .filter(|v| v.2.fuerza == 0.0 && v.2.pregunta > 0.9);
        assert!(
            espera.count() as f32 * DT > AGUARDA * 0.8,
            "se queda con la cara"
        );
        assert!(
            van.last().is_some_and(|v| v.2.pregunta < 0.05),
            "y se le va"
        );
    }

    /// Las marcas de negrita ni se dicen ni paran a nadie.
    #[test]
    fn la_negrita_no_cuesta() {
        let (con, _) = decir("Hay **tres copias** y una es *buena*.");
        let (sin, _) = decir("Hay tres copias y una es buena.");
        assert!((con - sin).abs() < 0.05, "{con} y {sin}");
    }

    /// Lo que se reescribe mientras lo dice no la hace volver atrás ni partir una letra.
    #[test]
    fn si_cambia_el_texto_no_se_parte_una_letra() {
        let mut h = Habla::nueva(0);
        for texto in ["Sí, está", "Sí, ésta es", "¿Y", "找到了"] {
            for _ in 0..30 {
                h.avanzar(texto, true, None, false, DT);
                let _ = h.se_lee(texto);
            }
        }
    }
}
