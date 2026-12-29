//! Cuándo se oye algo: los sonidos de la app, la voz de Undine y la música del primer día. Cómo suena cada cosa está
//! en `undaload-voz`; aquí se decide si toca. Casi todo sale de comparar cómo estaba la app con cómo está.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use undaload_sources::red_privada::EstadoTor;
use undaload_voz::oidos::Estorba;
use undaload_voz::{
    Altavoz, Animo, Charla, Como, Cuando, Escrito, Gesto, Idioma, Medida, Motivo, Ratos, Seguida,
    Silaba, Sonido, TOPE, Volumen,
};

use crate::runtime::Orden;
use crate::state::{Mensaje, Pantalla, Rol, State};
use crate::vista::undine::oida::{Oida, Origen, tono};

/// De noche no se oye nada: de estas horas en adelante, y hasta estas.
const DE_NOCHE: u32 = 23;
const DE_DIA: u32 = 8;

/// Si la persona ha tocado algo hace menos de esto, está a lo suyo: Undine no empieza a hablar.
const A_LO_SUYO: f64 = 1.0;

#[derive(Default)]
pub struct Sonidos {
    altavoz: Altavoz,
    /// Lo que se ha pedido desde la última vuelta.
    pedidos: Vec<Sonido>,
    /// La persona está probando un volumen.
    prueba: Option<Prueba>,
    antes: Option<Antes>,
    charla: Charla,
    ratos: Ratos,
    oida: Oida,
    /// De qué texto es cada frase de las últimas que se han dicho.
    trozos: VecDeque<Trozo>,
    /// El primer mensaje que aún no se ha mirado. Nada, si se ha abierto otra conversación: de lo que ya traía no se
    /// dice nada.
    por_mirar: Option<usize>,
    /// La respuesta que está diciendo.
    dice: Option<Respuesta>,
    /// Cuándo ha dicho algo por última vez.
    ha_hablado: Option<f64>,
    /// La persona ha pulsado algo desde la última vuelta, y cuándo fue la última vez.
    tocada: bool,
    tocada_en: Option<f64>,
    /// Está sonando la música del primer día.
    entradilla: bool,
    /// La persona ya ha pulsado algo desde que se abrió la app: antes no suena nada, para no hablarle de golpe.
    despierta: bool,
    /// Por qué no sonaría nada ahora. Solo se mira con Ajustes delante.
    calla: Option<Calla>,
    /// Cuándo toca volver a mirarlo.
    otra_mirada: f64,
}

/// Por qué no suena nada en este momento.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Calla {
    Tranquilo,
    /// Se está viendo u oyendo algo en la app.
    Viendo,
    /// Es cosa del Mac o de otra app.
    Fuera(Estorba),
    DeNoche,
}

/// Qué se prueba en Ajustes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prueba {
    Sonidos,
    Voz,
    Entradilla,
}

/// Cómo estaba lo que tiene sonido.
#[derive(Debug, PartialEq)]
struct Antes {
    privada: bool,
    tor: EstadoTor,
    en_el_asistente: bool,
    busqueda: Option<(u64, bool)>,
    en_la_tele: bool,
    se_presenta: bool,
    /// Dónde se está: si cambia, Undine se calla.
    pantalla: Pantalla,
}

/// Cómo está lo que se escribe, visto ahora.
#[derive(Clone, Copy, Debug)]
struct Visto<'a> {
    texto: &'a str,
    escrito: Escrito,
    ha_fallado: bool,
    /// Entera, y acaba preguntando algo.
    pregunta: bool,
}

/// Lo que se ha mandado decir de una vez.
#[derive(Clone, Copy, Debug)]
struct Trozo {
    /// Su número en el altavoz.
    frase: u64,
    /// El mensaje del que sale. Nada, si es el bocadillo.
    mensaje: Option<usize>,
    /// El octeto de ese texto donde empieza.
    desde: usize,
}

/// Lo que se está oyendo ahora de Undine.
#[derive(Clone, Debug)]
pub(crate) struct Diciendo {
    /// El mensaje, o nada si es el bocadillo.
    pub mensaje: Option<usize>,
    /// El octeto de ese texto donde empieza el trozo que suena: sus sílabas cuentan desde ahí.
    pub desde: usize,
    /// Los segundos que lleva. Bajo cero, lo que falta para que se empiece a oír.
    pub segundos: f32,
    pub guion: Arc<[Silaba]>,
}

/// Una respuesta de Undine que se está diciendo mientras se escribe.
#[derive(Debug)]
struct Respuesta {
    /// Qué mensaje es.
    cual: usize,
    seguida: Seguida,
    animo: Animo,
    /// Cuánto toca decir. Nada, si aún no ha empezado.
    toca: Option<Medida>,
    /// Lo que medía la última vez que se miró.
    largo: usize,
}

impl Antes {
    fn de(s: &State) -> Self {
        Self {
            privada: s.preferencias.privada,
            tor: s.tor.clone(),
            en_el_asistente: s.pantalla == Pantalla::Asistente && s.preferencias.undine,
            busqueda: s.busqueda.as_ref().map(|b| (b.id, !b.brutos.is_empty())),
            en_la_tele: s
                .viendo
                .as_ref()
                .is_some_and(crate::reproduccion::Viendo::en_la_tele),
            se_presenta: s.encuentro.se_presenta(),
            pantalla: s.pantalla,
        }
    }
}

impl Sonidos {
    /// Que se oiga en la próxima vuelta, si toca.
    pub(crate) fn pedir(&mut self, sonido: Sonido) {
        self.pedidos.push(sonido);
    }

    /// La persona ha pulsado el ratón o una tecla, dé en algo o no: la música del primer día se corta, y si Undine está
    /// hablando, se calla.
    pub(crate) fn tocar(&mut self) {
        (self.despierta, self.tocada) = (true, true);
        if std::mem::take(&mut self.entradilla) {
            self.altavoz.silencio();
        } else {
            self.que_se_calle();
        }
    }

    /// Undine deja lo que esté diciendo, y no lo retoma.
    fn que_se_calle(&mut self) {
        self.altavoz.que_se_calle();
        self.dejar_de_decir();
    }

    fn silencio(&mut self) {
        self.altavoz.silencio();
        self.dejar_de_decir();
    }

    fn dejar_de_decir(&mut self) {
        if let Some(r) = self.dice.take() {
            self.por_mirar = self.por_mirar.map(|n| n.max(r.cual + 1));
        }
        self.ha_hablado = None;
    }

    /// Se ha dejado esta conversación, o se ha abierto otra: lo que traiga ya se dijo en su día.
    pub(crate) fn otra_conversacion(&mut self) {
        self.que_se_calle();
        self.por_mirar = None;
    }

    /// Apunta de qué texto es lo que se acaba de mandar decir.
    fn apuntar(&mut self, frase: u64, mensaje: Option<usize>, desde: usize, ahora: f64) {
        /// Los mismos que guarda el altavoz.
        const CABEN: usize = 8;
        if self.trozos.len() == CABEN {
            self.trozos.pop_front();
        }
        self.trozos.push_back(Trozo {
            frase,
            mensaje,
            desde,
        });
        self.ha_hablado = Some(ahora);
    }

    /// Está hablando, o a punto de seguir.
    fn hablando(&self, ahora: f64) -> bool {
        self.dice.is_some() || self.ha_hablado.is_some_and(|t| ahora - t < f64::from(TOPE))
    }
}

/// Lo que se está oyendo de ella en este momento, para que la letra y la boca vayan a la vez. Nada, si no se la oye: por
/// estar apagada, por no tocar o por haber dicho ya lo suyo.
pub(crate) fn diciendo(s: &State) -> Option<Diciendo> {
    let va = s.sonidos.altavoz.va()?;
    let trozo = s.sonidos.trozos.iter().find(|t| t.frase == va.frase)?;
    Some(Diciendo {
        mensaje: trozo.mensaje,
        desde: trozo.desde,
        segundos: va.segundos,
        guion: va.guion,
    })
}

/// Que se oiga en la próxima vuelta, si toca.
pub fn pedir(s: &mut State, sonido: Sonido) {
    s.sonidos.pedir(sonido);
}

/// Lo que se manda hacer con una descarga.
pub(crate) fn al_ordenar(s: &mut State, orden: Orden) {
    pedir(
        s,
        match orden {
            Orden::Pausar => Sonido::Para,
            Orden::Seguir | Orden::Primera => Sonido::Sigue,
            Orden::Quitar | Orden::Papelera => Sonido::Papelera,
        },
    );
}

/// Enciende o apaga a la vez los sonidos y la voz. Al encenderlos se la oye.
pub(crate) fn elegir(s: &mut State, puesto: bool) {
    crate::runtime::preferir(s, |p| p.elegir_sonidos(puesto, puesto));
    if puesto {
        probar(
            s,
            if s.preferencias.habla_undine() {
                Prueba::Voz
            } else {
                Prueba::Sonidos
            },
        );
    } else {
        s.sonidos.silencio();
    }
}

/// Para oír cómo queda lo que se acaba de cambiar en Ajustes.
pub(crate) fn probar(s: &mut State, que: Prueba) {
    s.sonidos.prueba = Some(que);
}

/// En qué idioma lee.
fn idioma() -> Idioma {
    match undaload_idioma::actual() {
        undaload_idioma::Idioma::Ingles => Idioma::Ingles,
        undaload_idioma::Idioma::Chino => Idioma::Chino,
        undaload_idioma::Idioma::Espanol | undaload_idioma::Idioma::Marcas => Idioma::Espanol,
    }
}

/// Lo que hay que respetar siempre: el modo tranquilo y lo que se esté viendo u oyendo aquí. De lo de fuera se ocupa
/// el altavoz, que pregunta a macOS justo antes de sonar.
fn en_silencio(s: &State) -> bool {
    let viendo = s
        .viendo
        .as_ref()
        .is_some_and(|v| !v.de_audio || !v.parado());
    s.tranquilo || viendo || !s.cine.otras.is_empty()
}

fn es_de_noche() -> bool {
    !(DE_DIA..DE_NOCHE).contains(&crate::formato::hora_del_dia())
}

/// Con Ajustes delante, mira cada poco por qué no sonaría nada ahora, para contarlo ahí. Dice si ha cambiado y, si acaba
/// de mirar, cuánto falta para volver.
pub(crate) fn mirar_por_que_calla(
    s: &mut State,
    ahora: f64,
    visible: bool,
) -> (bool, Option<Duration>) {
    /// Lo que tarda en contestar el altavoz, de sobra.
    const CONTESTA: f64 = 0.5;
    const CADA: f64 = 3.0;
    if !visible || s.pantalla != Pantalla::Ajustes || !crate::sistema::con_ventana() {
        return (false, None);
    }
    let calla = if s.tranquilo {
        Some(Calla::Tranquilo)
    } else if en_silencio(s) {
        Some(Calla::Viendo)
    } else {
        let fuera = s.sonidos.altavoz.que_estorba().map(Calla::Fuera);
        fuera.or_else(|| es_de_noche().then_some(Calla::DeNoche))
    };
    let cambia = s.sonidos.calla != calla;
    s.sonidos.calla = calla;
    if ahora < s.sonidos.otra_mirada {
        return (cambia, None);
    }
    // Una vuelta para mirar y otra para recoger lo visto.
    let nueva = ahora - s.sonidos.otra_mirada > CADA;
    let falta = if nueva { CONTESTA } else { CADA };
    s.sonidos.altavoz.mirar();
    s.sonidos.otra_mirada = ahora + falta;
    (cambia, Some(Duration::from_secs_f64(falta + 0.05)))
}

/// Por qué no suena nada ahora, para contarlo en Ajustes. Nada, si puede sonar o está todo apagado.
pub(crate) fn por_que_calla(s: &State) -> Option<String> {
    if !s.preferencias.sonidos && !s.preferencias.habla_undine() {
        return None;
    }
    let sin_nombre = match s.sonidos.calla.as_ref()? {
        Calla::Fuera(Estorba::Suena(Some(app))) => {
            return Some(tf!("Ahora calla porque {app} está usando el altavoz."));
        }
        Calla::Fuera(Estorba::Microfono(Some(app))) => {
            return Some(tf!("Ahora calla porque {app} está usando el micrófono."));
        }
        Calla::Fuera(Estorba::Suena(None)) => {
            t!("Ahora calla porque otra app está usando el altavoz.")
        }
        Calla::Fuera(Estorba::Microfono(None)) => {
            t!("Ahora calla porque otra app está usando el micrófono.")
        }
        Calla::Fuera(Estorba::SinVolumen) => t!("Ahora calla porque el Mac está en silencio."),
        Calla::Fuera(Estorba::SinEfectos) => t!(
            "Ahora calla porque los efectos de sonido de la interfaz están apagados en Ajustes del Sistema."
        ),
        Calla::Tranquilo => t!("Ahora calla porque está puesto el modo tranquilo."),
        Calla::Viendo => t!("Ahora calla porque tienes algo puesto en Undaload."),
        Calla::DeNoche => t!("Ahora calla porque es de noche: vuelve a sonar a las 8."),
    };
    Some(sin_nombre.to_owned())
}

/// En cada vuelta: mira qué ha cambiado y hace sonar lo que toca.
pub(crate) fn atender(s: &mut State, ahora: f64, visible: bool) {
    let nuevo = Antes::de(s);
    let Some(antes) = s.sonidos.antes.replace(nuevo) else {
        if s.preferencias.sonidos || s.preferencias.habla_undine() {
            preparar(s);
        }
        s.sonidos.por_mirar = Some(s.mensajes.len());
        return;
    };
    let (gesto, bocadillo) = {
        let mut oida = std::mem::take(&mut s.sonidos.oida);
        let visto = (oida.mirar(s), oida.bocadillo(s));
        s.sonidos.oida = oida;
        visto
    };
    let mut pedidos = std::mem::take(&mut s.sonidos.pedidos);
    let prueba = s.sonidos.prueba.take();
    // Las pruebas y las capturas no tienen ventana, y al desarrollar se trabaja en silencio.
    let callado = undaload_sistema::desarrollo::solo_en_este_mac()
        && std::env::var_os("UNDALOAD_CON_SONIDO").is_none();
    if callado || !crate::sistema::con_ventana() {
        return;
    }
    if let Some(que) = prueba {
        hacer_la_prueba(s, que);
        return;
    }
    if !s.sonidos.despierta {
        s.sonidos.por_mirar = Some(s.mensajes.len());
        return;
    }
    if std::mem::take(&mut s.sonidos.tocada) {
        s.sonidos.tocada_en = Some(ahora);
    }
    cortar(s, &antes);
    let de_noche = es_de_noche();
    if en_silencio(s) {
        s.sonidos.silencio();
        s.sonidos.por_mirar = Some(s.mensajes.len());
        return;
    }
    // Encima del lector de pantalla no se habla.
    let habla = visible
        && !de_noche
        && s.pantalla == Pantalla::Asistente
        && s.preferencias.habla_undine()
        && !s.voz.se_oye();
    let escribiendo = crate::directo::escribiendo(s);
    if decir_lo_que_contesta(s, ahora, habla, escribiendo) {
        pedidos.push(Sonido::Envia);
    }
    if !visible || de_noche {
        // El de terminar, si la persona quiere que la avise siempre.
        pedidos.retain(|p| *p == Sonido::Termina && s.preferencias.terminar_siempre);
    } else {
        pedidos.extend(lo_que_ha_cambiado(s, &antes));
        hablar(s, ahora, gesto, bocadillo);
    }
    if !s.preferencias.sonidos {
        return;
    }
    if crate::vista::undine::delicada(s) {
        // Se habla de algo triste: lo que se celebra se ve, y no se oye.
        pedidos.retain(|p| *p != Sonido::Logro);
    }
    let volumen = Volumen::de(s.preferencias.volumen_sonidos);
    for sonido in pedidos {
        s.sonidos
            .altavoz
            .suena(sonido, volumen, Cuando::SiNoEstorba);
    }
}

fn preparar(s: &State) {
    let callado = undaload_sistema::desarrollo::solo_en_este_mac()
        && std::env::var_os("UNDALOAD_CON_SONIDO").is_none();
    if !callado && crate::sistema::con_ventana() {
        s.sonidos.altavoz.preparar();
    }
}

/// Irse a otra parte o abrir algo es seguir con lo de uno: Undine se calla, y la música del primer día también. De los
/// clics y las teclas se ocupa [`Sonidos::tocar`].
fn cortar(s: &mut State, antes: &Antes) {
    let Some(hoy) = &s.sonidos.antes else { return };
    let (se_va, se_presenta) = (hoy.pantalla != antes.pantalla, hoy.se_presenta);
    if se_va {
        s.sonidos.que_se_calle();
    }
    if s.sonidos.entradilla && !se_presenta {
        s.sonidos.entradilla = false;
        s.sonidos.silencio();
    }
}

/// Los sonidos que salen de cómo estaba y cómo está.
fn lo_que_ha_cambiado(s: &mut State, antes: &Antes) -> Vec<Sonido> {
    let mut suenan = Vec::new();
    let Some(hoy) = &s.sonidos.antes else {
        return suenan;
    };
    match (antes.privada, hoy.privada) {
        (false, true) => suenan.push(Sonido::PrivadoSi),
        (true, false) => suenan.push(Sonido::PrivadoNo),
        _ => {}
    }
    // Apagarlo no es perderlo, y al volver a intentarlo no se repite.
    match (&antes.tor, &hoy.tor) {
        (a, EstadoTor::Lista) if *a != EstadoTor::Lista => suenan.push(Sonido::TorSi),
        (
            EstadoTor::Lista | EstadoTor::Conectando(_),
            EstadoTor::Fallo(_) | EstadoTor::Volviendo,
        ) => {
            suenan.push(Sonido::TorNo);
        }
        _ => {}
    }
    match (antes.en_el_asistente, hoy.en_el_asistente) {
        (false, true) => suenan.push(Sonido::UndineSale),
        (true, false) => suenan.push(Sonido::UndineEntra),
        _ => {}
    }
    match (antes.busqueda, hoy.busqueda) {
        (a, Some((id, _))) if a.is_none_or(|(otra, _)| otra != id) => suenan.push(Sonido::Busca),
        (Some((_, false)), Some((_, true))) => suenan.push(Sonido::Llega),
        _ => {}
    }
    if hoy.en_la_tele && !antes.en_la_tele {
        suenan.push(Sonido::Tele);
    }
    if hoy.se_presenta && !antes.se_presenta {
        s.sonidos.entradilla = true;
        suenan.push(Sonido::Entradilla);
    }
    suenan
}

/// Undine dice lo de su bocadillo, o se le oye lo que hace. Lo dicho va antes que el gesto.
fn hablar(s: &mut State, ahora: f64, gesto: Option<(Gesto, Origen)>, bocadillo: Option<String>) {
    if !s.preferencias.habla_undine() || s.voz.se_oye() || s.sonidos.hablando(ahora) {
        return;
    }
    // La música del primer día ya trae su saludo. Y con algo delicado delante, ni risitas ni suspiros.
    if s.sonidos.entradilla || crate::vista::undine::delicada(s) {
        return;
    }
    if let Some(texto) = bocadillo {
        let saluda = s.sonidos.charla.toca(Motivo::Saluda, ahora).is_some();
        if saluda || s.sonidos.ratos.toca(ahora) {
            let como = como(s, Animo::Contenta, Medida::Frase);
            let frase = s.sonidos.altavoz.dice(texto, como, Cuando::SiNoEstorba);
            s.sonidos.apuntar(frase, None, 0, ahora);
            return;
        }
    }
    let Some((gesto, origen)) = gesto else {
        return;
    };
    if origen == Origen::Responde || s.sonidos.ratos.toca(ahora) {
        let volumen = Volumen::de(s.preferencias.volumen_voz);
        s.sonidos
            .altavoz
            .suena(Sonido::Undine(gesto), volumen, Cuando::SiNoEstorba);
    }
}

fn como(s: &State, animo: Animo, medida: Medida) -> Como {
    let volumen = Volumen::de(s.preferencias.volumen_voz);
    Como {
        idioma: idioma(),
        animo,
        medida,
        volumen: match medida {
            // Cuando ya ha hablado bastante, más bajo.
            Medida::Poco => volumen.menos(s.sonidos.charla.baja()),
            Medida::Frase | Medida::Trozo => volumen,
        },
    }
}

fn pregunta(texto: &str) -> bool {
    texto.trim_end().ends_with(['?', '？'])
}

/// Corrige algo que la persona ya ha leído. Lo escribe el modelo, en el idioma de ella.
fn rectifica(texto: &str) -> bool {
    ["Rectifico", "Correction", "更正"]
        .iter()
        .any(|p| texto.trim_start().starts_with(p))
}

/// Lo que dice ella con sus palabras. Las tarjetas, los recibos y los pasos de una tarea los escribe la app, y ya se
/// ven.
pub(crate) fn se_dice(m: &Mensaje) -> bool {
    let de_la_app = m.busqueda.is_some()
        || m.consejo.is_some()
        || m.veredicto.is_some()
        || m.para_bajar.is_some()
        || m.texto.starts_with(['○', '✓']);
    m.rol == Rol::Fallo || !de_la_app
}

/// Lo que va contestando, según se escribe. `escribiendo` es el mensaje que aún puede crecer. Dice si la persona acaba de
/// enviar algo. Sin poder hablar se da por leído: luego no se dice lo de antes.
fn decir_lo_que_contesta(
    s: &mut State,
    ahora: f64,
    habla: bool,
    escribiendo: Option<usize>,
) -> bool {
    let hay = s.mensajes.len();
    let Some(desde) = s.sonidos.por_mirar.filter(|n| *n <= hay) else {
        s.sonidos.dice = None;
        s.sonidos.por_mirar = Some(hay);
        return false;
    };
    let (mut envia, mut vistos) = (false, desde);
    // Una tarjeta puede llenarse después, o quitarse: hasta que haya algo detrás no se da por vista.
    for i in desde..hay {
        let m = &s.mensajes[i];
        if m.rol == Rol::Usuario {
            envia |= !m.desde_movil;
            s.sonidos.que_se_calle();
            s.sonidos.tocada_en = None;
            if habla {
                // Que la voz esté abierta cuando llegue la primera letra.
                s.sonidos.altavoz.va_a_hablar(idioma());
            }
            vistos = i + 1;
        } else if se_dice(m) && !m.texto.trim().is_empty() {
            // La de antes ya no va a crecer: lo que quede de ella se dice primero.
            seguir(s, ahora, escribiendo);
            let ocupada = s.sonidos.tocada_en.is_some_and(|t| ahora - t < A_LO_SUYO);
            s.sonidos.dice = (habla && !ocupada).then(|| Respuesta {
                cual: i,
                seguida: Seguida::default(),
                animo: Animo::Contenta,
                toca: None,
                largo: 0,
            });
            vistos = i + 1;
        }
    }
    s.sonidos.por_mirar = Some(vistos);
    if !habla && s.sonidos.dice.is_some() {
        s.sonidos.que_se_calle();
    }
    seguir(s, ahora, escribiendo);
    envia
}

/// Dice lo que haya de nuevo en la respuesta que está diciendo.
fn seguir(s: &mut State, ahora: f64, escribiendo: Option<usize>) {
    let Some(mut r) = s.sonidos.dice.take() else {
        return;
    };
    let Some(m) = s.mensajes.get(r.cual) else {
        return;
    };
    let entera = escribiendo != Some(r.cual);
    if entera || m.texto.len() != r.largo {
        r.largo = m.texto.len();
        let texto = m.texto.clone();
        let visto = Visto {
            texto: &texto,
            escrito: if entera {
                Escrito::Entero
            } else {
                Escrito::Creciendo
            },
            ha_fallado: m.rol == Rol::Fallo,
            pregunta: entera && (!m.opciones.is_empty() || pregunta(&texto)),
        };
        decir_mas(s, &mut r, visto, ahora);
    }
    if !entera && !r.seguida.acabada() {
        s.sonidos.dice = Some(r);
    }
}

fn decir_mas(s: &mut State, r: &mut Respuesta, visto: Visto<'_>, ahora: f64) {
    let desde = r.seguida.lleva();
    let medida = r.toca.unwrap_or(Medida::Frase);
    let Some(trozo) = r
        .seguida
        .toma(visto.texto, idioma(), medida, visto.escrito)
        .filter(|t| !t.is_empty())
    else {
        return;
    };
    let frase = if r.toca.is_some() {
        let como = como(s, r.animo, medida);
        s.sonidos.altavoz.sigue(trozo.to_owned(), como)
    } else {
        // Una rectificación se dice siempre entera, por mucho que haya hablado.
        let motivo;
        (motivo, r.animo) = if visto.ha_fallado || rectifica(trozo) {
            (Motivo::NoSale, Animo::Apenada)
        } else {
            let (motivo, animo) = if visto.pregunta || pregunta(trozo) {
                (Motivo::Pregunta, Animo::Curiosa)
            } else {
                (Motivo::Contesta, Animo::Contenta)
            };
            // Si el modelo ha dicho cómo le sienta, con ese tono.
            (motivo, tono(s).unwrap_or(animo))
        };
        r.toca = s.sonidos.charla.toca(motivo, ahora);
        let Some(medida) = r.toca else { return };
        let como = como(s, r.animo, medida);
        s.sonidos
            .altavoz
            .dice(trozo.to_owned(), como, Cuando::SiNoEstorba)
    };
    s.sonidos.apuntar(frase, Some(r.cual), desde, ahora);
}

fn hacer_la_prueba(s: &State, que: Prueba) {
    let sonidos = Volumen::de(s.preferencias.volumen_sonidos);
    match que {
        Prueba::Sonidos => s
            .sonidos
            .altavoz
            .suena(Sonido::Termina, sonidos, Cuando::APrueba),
        Prueba::Entradilla => s
            .sonidos
            .altavoz
            .suena(Sonido::Entradilla, sonidos, Cuando::APrueba),
        Prueba::Voz => {
            let como = como(s, Animo::Contenta, Medida::Frase);
            s.sonidos
                .altavoz
                .dice(t!("Hola, soy Undine.").to_owned(), como, Cuando::APrueba);
        }
    }
}

/// Para medir la boca: dice lo que contesta por el altavoz de verdad, con el volumen a cero.
#[cfg(test)]
pub(crate) fn decir_sin_que_se_oiga(s: &mut State, ahora: f64) {
    s.preferencias.volumen_voz = 0;
    s.sonidos.por_mirar.get_or_insert(0);
    decir_lo_que_contesta(s, ahora, true, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(cambia: impl FnOnce(&mut State)) -> (State, Antes) {
        let mut s = State::default();
        let antes = Antes::de(&s);
        cambia(&mut s);
        s.sonidos.antes = Some(Antes::de(&s));
        (s, antes)
    }

    #[test]
    fn vienen_encendidos_y_cada_uno_se_apaga_por_su_lado() {
        let mut p = crate::preferencias::Preferencias::default();
        assert!(p.sonidos && p.habla_undine() && !p.sonidos_elegidos);
        p.elegir_sonidos(true, false);
        assert!(p.sonidos && !p.habla_undine() && p.sonidos_elegidos);
        p.elegir_sonidos(false, true);
        assert!(!p.sonidos && p.habla_undine());
        p.undine = false;
        assert!(!p.habla_undine(), "sin Undine no hay voz");
    }

    #[test]
    fn ajustes_dice_por_que_calla_y_que_app_es() {
        let mut s = State::default();
        assert_eq!(por_que_calla(&s), None, "si puede sonar no se cuenta nada");
        s.sonidos.calla = Some(Calla::Fuera(Estorba::Suena(Some("Música".into()))));
        assert_eq!(
            por_que_calla(&s).as_deref(),
            Some("Ahora calla porque Música está usando el altavoz.")
        );
        s.sonidos.calla = Some(Calla::Fuera(Estorba::Microfono(None)));
        assert_eq!(
            por_que_calla(&s).as_deref(),
            Some("Ahora calla porque otra app está usando el micrófono.")
        );
        s.preferencias.elegir_sonidos(false, false);
        assert_eq!(por_que_calla(&s), None, "apagado del todo, no hace falta");
    }

    #[test]
    fn al_abrir_no_suena_nada_hasta_que_se_pulsa_algo() {
        let mut s = State::default();
        assert!(!s.sonidos.despierta);
        s.sonidos.tocar();
        assert!(s.sonidos.despierta);
    }

    #[test]
    fn suena_lo_que_cambia() {
        let (mut s, antes) = con(|s| s.preferencias.privada = true);
        assert_eq!(lo_que_ha_cambiado(&mut s, &antes), [Sonido::PrivadoSi]);
        let (mut s, antes) = con(|s| s.tor = EstadoTor::Lista);
        assert_eq!(lo_que_ha_cambiado(&mut s, &antes), [Sonido::TorSi]);
        let (mut s, antes) = con(|_| {});
        assert!(
            lo_que_ha_cambiado(&mut s, &antes).is_empty(),
            "en reposo, nada"
        );
    }

    /// Una conversación a medias, con Undine escribiendo, y lo que lleva dicho de lo que escribe.
    struct Escena {
        s: State,
        ahora: f64,
        /// El que se está escribiendo.
        escribe: Option<usize>,
    }

    impl Escena {
        fn nueva() -> Self {
            let mut s = State {
                pantalla: Pantalla::Asistente,
                ..State::default()
            };
            s.sonidos.altavoz = Altavoz::mudo();
            s.mensajes
                .push(Mensaje::nuevo(Rol::Asistente, "Lo de ayer."));
            let mut e = Self {
                s,
                ahora: 10.0,
                escribe: None,
            };
            assert!(!e.mira(true), "lo de antes no se dice");
            e
        }

        fn mira(&mut self, habla: bool) -> bool {
            self.ahora += 0.1;
            decir_lo_que_contesta(&mut self.s, self.ahora, habla, self.escribe)
        }

        fn pide(&mut self) {
            self.s
                .mensajes
                .push(Mensaje::nuevo(Rol::Usuario, "una de Buster Keaton"));
            assert!(self.mira(true), "se oye que se envía");
        }

        /// Lo que lleva escrito de la respuesta.
        fn escribe(&mut self, texto: &str) {
            let ultimo = self.s.mensajes.len() - 1;
            if self.s.mensajes[ultimo].rol == Rol::Usuario {
                self.s.mensajes.push(Mensaje::nuevo(Rol::Asistente, texto));
                self.escribe = Some(ultimo + 1);
            } else {
                self.s.mensajes[ultimo].texto = texto.to_owned();
            }
            self.mira(true);
        }

        /// Una respuesta que llega entera.
        fn contesta(&mut self, texto: &str) {
            self.escribe = None;
            self.s.mensajes.push(Mensaje::nuevo(Rol::Asistente, texto));
            self.mira(true);
        }

        /// Por dónde empezaba cada trozo dicho del último mensaje.
        fn dichos(&self) -> Vec<usize> {
            let ultimo = self.s.mensajes.len() - 1;
            let suyos = self.s.sonidos.trozos.iter();
            suyos
                .filter(|t| t.mensaje == Some(ultimo))
                .map(|t| t.desde)
                .collect()
        }

        fn va(&self) -> Option<(bool, Option<Medida>)> {
            let r = self.s.sonidos.dice.as_ref()?;
            Some((r.seguida.empezada(), r.toca))
        }
    }

    #[test]
    fn habla_segun_se_escribe_y_no_repite() {
        let mut e = Escena::nueva();
        e.pide();
        e.escribe("He encon");
        assert_eq!(e.va(), Some((false, None)), "ni una palabra a medias");
        e.escribe("He encontrado tres copias, y la me");
        assert_eq!(e.va(), Some((true, Some(Medida::Frase))));
        e.escribe("He encontrado tres copias, y la mejor es esta. ¿La baj");
        assert_eq!(e.va(), None, "acabada la primera frase, calla");
        e.escribe("He encontrado tres copias, y la mejor es esta. ¿La bajo?");
        assert_eq!(e.va(), None);
        assert_eq!(e.dichos(), [0, 26], "cada trozo sabe dónde empieza");
    }

    #[test]
    fn si_la_persona_toca_algo_se_calla_y_no_lo_retoma() {
        let mut e = Escena::nueva();
        e.pide();
        e.escribe("He encontrado tres copias, y la me");
        e.s.sonidos.tocar();
        assert_eq!(e.va(), None);
        e.escribe("He encontrado tres copias, y la mejor es esta.");
        assert_eq!(e.va(), None, "sigue callada en esta respuesta");
        e.pide();
        e.contesta("Hecho, ya está bajando.");
        assert_eq!(
            e.s.sonidos.ha_hablado,
            Some(e.ahora),
            "en la siguiente, habla"
        );
    }

    #[test]
    fn lo_que_sale_sin_poder_hablar_no_se_dice_luego() {
        let mut e = Escena::nueva();
        e.pide();
        e.s.mensajes
            .push(Mensaje::nuevo(Rol::Asistente, "Ya está bajando. "));
        e.mira(false);
        e.mira(true);
        assert_eq!((e.va(), e.s.sonidos.ha_hablado), (None, None));
    }

    #[test]
    fn de_otra_conversacion_no_se_dice_nada() {
        let mut e = Escena::nueva();
        e.s.sonidos.otra_conversacion();
        e.s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "¿y aquella?"));
        e.s.mensajes
            .push(Mensaje::nuevo(Rol::Asistente, "Era El maquinista. "));
        assert!(!e.mira(true), "ni que se envía");
        assert_eq!(e.s.sonidos.ha_hablado, None);
    }

    #[test]
    fn los_pasos_y_las_tarjetas_no_se_leen() {
        assert!(!se_dice(&Mensaje::nuevo(
            Rol::Asistente,
            "✓ Buscarla\n○ Bajarla"
        )));
        let mut tarjeta = Mensaje::nuevo(Rol::Asistente, "Buscando");
        tarjeta.busqueda = Some(3);
        assert!(!se_dice(&tarjeta));
        assert!(se_dice(&Mensaje::nuevo(Rol::Asistente, "Hola.")));
    }

    #[test]
    fn tras_muchas_seguidas_dice_muy_poco_y_si_pregunta_o_se_corrige_todo() {
        let mut e = Escena::nueva();
        let mut medidas = Vec::new();
        for _ in 0..5 {
            e.pide();
            e.escribe("Ya está bajando, y tar");
            medidas.extend(e.va().and_then(|v| v.1));
        }
        assert_eq!(
            medidas,
            [
                Medida::Frase,
                Medida::Trozo,
                Medida::Trozo,
                Medida::Poco,
                Medida::Poco
            ]
        );
        assert!(
            como(&e.s, Animo::Contenta, Medida::Poco).volumen
                != como(&e.s, Animo::Contenta, Medida::Trozo).volumen
        );
        let antes = e.s.sonidos.charla;
        for texto in [
            "Rectifico: está en inglés, no en español.",
            "Hay dos. ¿Cuál quieres?",
        ] {
            e.pide();
            e.contesta(texto);
            assert_eq!(e.dichos(), [0], "{texto}");
            assert!(e.va().is_none(), "entera, sale de una vez");
        }
        let mut c = antes;
        c.toca(Motivo::Pregunta, e.ahora);
        assert_eq!(c, e.s.sonidos.charla, "ninguna de las dos gasta turno");
    }

    /// Un clic que no da en nada también vale: lo que se mira es que se ha pulsado, no dónde.
    #[test]
    fn cualquier_clic_o_tecla_corta_la_entradilla() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::default());
        rt.frame(1.0 / 60.0);
        rt.state.sonidos.entradilla = true;
        // El borde de abajo de la portada, donde solo hay mar.
        rt.pointer_down(700.0, 730.0);
        rt.frame(0.0);
        assert!(!rt.state.sonidos.entradilla);
        rt.state.sonidos.entradilla = true;
        rt.key(rune::KeyEvent {
            key: rune::Key::Down,
            mods: rune::Mods::default(),
        });
        rt.frame(0.0);
        assert!(!rt.state.sonidos.entradilla);
    }

    #[test]
    fn con_el_modo_tranquilo_silencio_total() {
        let mut s = State::default();
        assert!(!en_silencio(&s));
        s.tranquilo = true;
        assert!(en_silencio(&s));
    }
}
