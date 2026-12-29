//! Ver una publicación de una plataforma sin descargarla, y seguirla otro día por donde iba.
//!
//! Casi todas se piden a su web por donde se quieren ver, y se manejan como un archivo. Las que no se dejan van
//! llegando: para seguir por un segundo hay que esperar a que llegue hasta él o, si tarda, volver a traerla desde ahí.
//! De esas, lo que dice el reproductor que dura es solo lo que había al abrirla; lo que dura de verdad lo dice su
//! página o, cuando ha llegado entera, su lista.

use std::path::Path;
use std::time::Duration;

use rune::Tx;
use undaload_engines::manager::Viendose;
use undaload_engines::store::{Mirada, Vista};
use undaload_reproductor::Orden;
use undaload_sources::{Category, SourceKind, rank};

use super::{Fase, Material, Viendo, cerrar, recoger};
use crate::consultor;
use crate::continuar::MINIMO;
use crate::errores::Sujeto;
use crate::runtime::Evento;
use crate::state::{Resultado, State, Tono};

/// Con lo que empieza el identificador de lo que se ve sin estar descargado.
pub const EN_LINEA: &str = "linea:";
/// Con lo que sigue, si es un episodio de un pódcast.
pub(crate) const EPISODIO: &str = "episodio:";
/// Segundos que tiene que haber por delante de donde se salta.
const POR_DELANTE: f64 = 3.0;
/// Sin llegar nada en este rato, ya no lo trae nadie.
const CALLADA: std::time::Duration = std::time::Duration::from_secs(12);
/// Cada cuánto se mira cuánto ha llegado mientras se espera.
const ENTRE_MIRADAS: Duration = Duration::from_millis(250);

/// Lo que se espera a que llegue el segundo al que se quiere ir antes de traerla desde ahí.
const PACIENCIA: Duration = Duration::from_secs(2);

/// Cada cuánto se mira qué suena en una emisora.
const ENTRE_TITULOS: Duration = Duration::from_secs(2);

textos! { /// Por qué con la búsqueda privada no se ve nada sin tenerlo.
const SIN_TOR: &str = t!("Verlo sin descargar no va por Tor: su web vería tu dirección"); }

/// Algo que se está emitiendo: no se acaba, no se retoma y no se apunta como visto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Directo {
    /// Una emisora, por su dirección.
    Radio,
    /// Lo que se ve: una emisión `.m3u8` o una cámara.
    Imagen,
}

/// Una publicación que se puede ver.
#[derive(Clone, Debug, PartialEq)]
pub struct Publicacion {
    /// Su página.
    pub pagina: String,
    /// Cómo se llama.
    pub titulo: String,
    /// Solo suena.
    pub de_audio: bool,
    /// Lo que dura, si lo dice su página.
    pub duracion: Option<f64>,
    /// Es para adultos: no se enseña fuera de su sitio.
    pub adulta: bool,
    /// Se está emitiendo.
    pub directo: Option<Directo>,
    /// Es un episodio de un pódcast: su dirección es la del sonido, y no la de una página.
    pub episodio: bool,
}

impl Publicacion {
    /// La de un resultado, si viene de una plataforma.
    pub fn de(s: &State, r: &Resultado) -> Option<Self> {
        let pagina = consultor::pagina_de_video(&r.hit)?.to_owned();
        let segundos = r.hit.video.as_ref().and_then(|v| v.segundos);
        Some(Self {
            adulta: Self::es_adulta(s, r, &pagina),
            pagina,
            titulo: r.hit.title.clone(),
            de_audio: r.hit.category == Category::Music,
            duracion: segundos.map(f64::from),
            directo: None,
            episodio: false,
        })
    }

    /// ¿Es para adultos ese resultado, que se ve en `donde`?
    pub(crate) fn es_adulta(s: &State, r: &Resultado, donde: &str) -> bool {
        r.hit.category == Category::Adult
            || undaload_engines::video::web_de_adultos(donde)
            || rank::es_adulto(r.hit.category, &r.hit.title)
            || s.es_de_busqueda_de_adultos(&r.clave())
            || s.sale_entre_los_de_adultos(r)
    }

    /// Un vídeo suelto, por su dirección.
    pub(crate) fn de_un_archivo(url: String, titulo: String, adulta: bool) -> Self {
        Self {
            pagina: url,
            titulo,
            de_audio: false,
            duracion: None,
            adulta,
            directo: None,
            episodio: false,
        }
    }

    /// La que se dejó a medias.
    pub(crate) fn dejada(m: &Mirada) -> Option<Self> {
        let pagina = m.obra.strip_prefix(EN_LINEA)?;
        let de_podcast = pagina.strip_prefix(EPISODIO);
        Some(Self {
            episodio: de_podcast.is_some(),
            pagina: de_podcast.unwrap_or(pagina).to_owned(),
            titulo: m.titulo.clone(),
            de_audio: m.de_audio,
            duracion: m.duracion,
            adulta: m.adulta,
            directo: None,
        })
    }

    /// Algo que se emite, por su dirección.
    pub(crate) fn emitida(pagina: String, titulo: String, directo: Directo) -> Self {
        Self {
            pagina,
            titulo,
            de_audio: directo == Directo::Radio,
            duracion: None,
            adulta: false,
            directo: Some(directo),
            episodio: false,
        }
    }

    /// Con qué se apunta.
    pub(crate) fn obra(&self) -> String {
        let clase = if self.episodio { EPISODIO } else { "" };
        format!("{EN_LINEA}{clase}{}", self.pagina)
    }
}

/// Lo que se sabe de una publicación mientras se ve.
#[derive(Clone, Debug)]
pub struct EnVuelo {
    /// Cuál es.
    pub publicacion: Publicacion,
    /// Se puede ir a cualquier segundo.
    salta: bool,
    /// Se puede volver a traer desde otro segundo.
    por_tramos: bool,
    /// Segundo desde el que se ha traído.
    desde: f64,
    /// Hasta qué segundo se puede ver.
    pub llegado: f64,
    /// Se quiere ir a ese segundo desde entonces, y si ya se está trayendo desde ahí.
    espera: Option<(f64, std::time::Instant, bool)>,
    /// Ya no va a llegar más: es todo lo que hay.
    entera: bool,
    /// Segundo al que se irá en cuanto llegue.
    pub hacia: Option<f64>,
    /// Cuándo se ha pedido lo último mientras se arrastra la barra.
    arrastrado: Option<std::time::Instant>,
    /// Desde cuándo no llega nada de lo que se espera.
    callada: Option<std::time::Instant>,
    /// Se espera a algo que ya no trae nadie.
    pub nadie: bool,
    /// De qué ficha es, para poner al menos su principio si su web no deja verlo entero.
    pub(super) de_ficha: Option<(SourceKind, Option<String>)>,
}

impl EnVuelo {
    /// Una de mentira, para las escenas.
    pub(crate) fn de_muestra(publicacion: Publicacion, llegado: f64, hacia: f64) -> Self {
        Self {
            llegado,
            hacia: Some(hacia),
            ..Self::nueva(publicacion)
        }
    }

    /// Una de la que aún no se sabe nada.
    fn nueva(publicacion: Publicacion) -> Self {
        Self {
            publicacion,
            salta: false,
            por_tramos: false,
            desde: 0.0,
            llegado: 0.0,
            espera: None,
            entera: false,
            hacia: None,
            arrastrado: None,
            callada: None,
            nadie: false,
            de_ficha: None,
        }
    }

    /// Lo que se quiere ver no puede llegar antes que si se espera desde el principio.
    pub fn solo_desde_el_principio(&self) -> bool {
        !self.por_tramos
    }

    /// Parte de lo que se espera que ya ha llegado, de 0 a 1.
    pub fn parte(&self) -> Option<f32> {
        let hacia = self.hacia.filter(|h| *h >= self.desde)?;
        Some((self.llegado / (hacia + POR_DELANTE)).clamp(0.0, 1.0) as f32)
    }

    pub(super) fn hay(&self, segundo: f64) -> bool {
        let ha_llegado =
            segundo + POR_DELANTE <= self.llegado || self.entera && segundo < self.llegado;
        self.salta || segundo >= self.desde && ha_llegado
    }

    /// Mientras se arrastra la barra, ¿sigue la imagen al puntero? Cada sitio es una petición a su web, y algunas las
    /// cuentan: de una en una por segundo. Al soltar se va siempre.
    pub(super) fn sigue_al_puntero(&mut self, segundo: f64) -> bool {
        const ENTRE: std::time::Duration = std::time::Duration::from_secs(1);
        if !self.hay(segundo) {
            return false;
        }
        if !self.salta {
            return true;
        }
        let toca = self.arrastrado.is_none_or(|c| c.elapsed() >= ENTRE);
        if toca {
            self.arrastrado = Some(std::time::Instant::now());
        }
        toca
    }
}

/// Ve una publicación de una plataforma sin descargarla. Si falta lo de vídeo se instala al
/// pedirlo: el botón dice antes cuánto es.
pub fn ver_en_linea(s: &mut State, publicacion: Publicacion) {
    empezar(s, publicacion, None);
}

/// ¿Se tiene ya, o se está bajando?
pub(crate) fn se_tiene(s: &State, p: &Publicacion) -> bool {
    let id =
        undaload_engines::video::id_para(&p.pagina, undaload_engines::video::Calidad::default());
    s.altas.get(&p.pagina).is_some_and(|a| a.fallo.is_none()) || s.fila_por_id(&id).is_some()
}

/// La baja sin dejar de verla.
pub(crate) fn bajar(s: &mut State, p: &Publicacion) {
    if se_tiene(s, p) {
        return;
    }
    if (p.episodio || undaload_engines::video::es_un_archivo(&p.pagina))
        && let Some(enlace) = crate::enlace::Enlace::leer(&p.pagina)
    {
        crate::runtime::anadir_uno(s, crate::lote::Pedida::simple(enlace, None));
        return;
    }
    // Una emisión se graba, y hasta cuándo lo dice la persona en su cuadro.
    if p.directo.is_some() || !s.entorno.motores().videos().is_some_and(|v| v.listo()) {
        crate::runtime::abrir_enlace(s, &p.pagina);
        return;
    }
    if p.adulta {
        crate::continuar::marcar_adulta(s, &p.pagina);
    }
    crate::paginas::bajar_lo_que_se_ve(s, &p.pagina, &p.titulo);
    s.avisar_de(Tono::Bien, t!("Descargando"), &p.titulo);
}

/// Sigue una que se dejó a medias, sin volver a preguntar.
pub(crate) fn seguir_en_linea(s: &mut State, publicacion: Publicacion) {
    let desde = por_donde(s, &publicacion).unwrap_or_default();
    empezar(s, publicacion, Some(desde));
}

/// Se va a encender la búsqueda privada. Lo de hasta ahora se apunta, y lo de después, no. Lo que se está viendo de una
/// web no llega por Tor, y se suelta.
pub(crate) fn al_encender_privada(s: &mut State) {
    super::otras::con_todas(s, |s| {
        super::apuntar(s, false);
        super::servidor::acaba(s);
    });
    if s.viendo.as_ref().is_some_and(|v| v.en_linea.is_some()) {
        cerrar(s);
        s.avisar(Tono::Bien, *SIN_TOR);
    }
}

/// Se va a apagar. Lo que se empezó con ella puesta no se apunta ni al apagarla.
pub(crate) fn al_apagar_privada(s: &mut State) {
    super::otras::con_todas(s, |s| {
        if let Some(v) = &mut s.viendo {
            v.en_privado = true;
        }
    });
    if s.viendo.as_ref().is_some_and(Viendo::es_musica) {
        s.musica.en_privado = true;
    }
}

/// El vídeo que está suelto en la web de una ficha, entero y sin descargarlo. Si su web no deja, su principio.
pub(crate) fn ver_de_una_ficha(
    s: &mut State,
    publicacion: Publicacion,
    kind: SourceKind,
    pagina: Option<String>,
) {
    empezar(s, publicacion, None);
    if let Some(e) = s.viendo.as_mut().and_then(|v| v.en_linea.as_mut()) {
        e.de_ficha = Some((kind, pagina));
    }
}

/// Otra vez la misma, por donde iba.
pub(super) fn reintentar(s: &mut State) {
    let Some((publicacion, desde)) = s.viendo.as_ref().and_then(|v| {
        let e = v.en_linea.as_ref()?;
        Some((e.publicacion.clone(), e.hacia.unwrap_or(v.tiempo)))
    }) else {
        return;
    };
    empezar(s, publicacion, Some(desde));
}

fn por_donde(s: &State, p: &Publicacion) -> Option<f64> {
    if p.directo.is_some() {
        return None;
    }
    crate::continuar::por_donde(s, &p.obra(), Path::new("")).map(|v| v.segundo)
}

/// Con `desde` ya se ha elegido por dónde; sin él, si se dejó a medias se pregunta.
fn empezar(s: &mut State, publicacion: Publicacion, desde: Option<f64>) {
    // Lo trae `yt-dlp`, que no va por Tor: su web y el operador verían quién lo mira.
    if s.preferencias.privada {
        s.avisar_de(
            Tono::Mal(Sujeto::llamado(&publicacion.titulo)),
            *SIN_TOR,
            t!("Apaga la búsqueda privada para verlo"),
        );
        return;
    }
    recoger(s);
    cerrar(s);
    s.aparte = None;
    s.por_abrir = None;
    let numero = s.entorno.numero();
    let mut viendo = Viendo::nuevo(numero, &publicacion.obra(), 0, Path::new(""));
    viendo.titulo.clone_from(&publicacion.titulo);
    viendo.de_audio = publicacion.de_audio;
    viendo.duracion = publicacion.duracion;
    viendo.de_corrido = desde.is_some();
    let segundo = desde
        .or_else(|| por_donde(s, &publicacion))
        .unwrap_or_default();
    let (pagina, episodio) = (publicacion.pagina.clone(), publicacion.episodio);
    let suena = episodio || publicacion.directo == Some(Directo::Radio);
    viendo.en_linea = Some(EnVuelo::nueva(publicacion));
    s.viendo = Some(viendo);
    s.foco = None;
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let traida = if suena {
            // Para llegar aquí sin cifrar la persona ya lo ha aceptado.
            let en_claro = undaload_engines::directa::va_en_claro(&pagina);
            motores.oir(&pagina, episodio, en_claro).await
        } else {
            motores.ver_publicacion(&pagina).await
        };
        let material = traida
            .map(|t| material(t, segundo))
            .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Material(numero, material));
    });
}

fn material(traida: Viendose, segundo: f64) -> Material {
    Material {
        emision: traida.emision,
        sonido_en_linea: traida.sonido,
        enlinea: Some(Box::new(traida.enlinea)),
        subtitulos: Vec::new(),
        sonidos: Vec::new(),
        vista: Vista {
            segundo,
            retraso: 0.0,
        },
        disco: None,
        dolby: true,
    }
}

/// Trae desde `segundo` lo que solo se puede ir trayendo. Lo de ahora sigue llegando: si llega antes, no hace falta.
fn traer_desde(s: &mut State, segundo: f64) {
    let Some(v) = &s.viendo else { return };
    let Some(e) = &v.en_linea else { return };
    let (numero, pagina) = (v.numero, e.publicacion.pagina.clone());
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let traida = motores.ver_publicacion_desde(&pagina, segundo as u32).await;
        let tramo = traida
            .map(|t| material(t, segundo))
            .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Tramo(numero, tramo));
    });
}

/// Ha llegado lo que se quería ver, traído desde ahí. Se cambia por lo que había, si se sigue esperando.
pub(crate) fn recibir_tramo(s: &mut State, numero: u64, tramo: Result<Material, String>) {
    if let Some(clave) = super::otras::de_quien(s, numero) {
        super::otras::con(s, &clave, |s| recibir_tramo(s, numero, tramo));
        return;
    }
    let otro = s.entorno.numero();
    let Some(v) = s.viendo.as_mut().filter(|v| v.numero == numero) else {
        return;
    };
    let Some(e) = &mut v.en_linea else { return };
    let tramo = match tramo {
        Ok(tramo) => tramo,
        // Lo de antes sigue llegando: se espera a ello.
        Err(motivo) => {
            undaload_sistema::diario::anotar("ver sin descargar", motivo);
            e.por_tramos = false;
            return;
        }
    };
    let segundo = tramo.vista.segundo;
    if e.hacia != Some(segundo) {
        return;
    }
    (e.hacia, e.espera) = (None, None);
    // Lo último que diga el reproductor de antes ya no cuenta.
    v.numero = otro;
    v.reproductor = None;
    v.listo = false;
    v.previa = super::previa::Previa::default();
    v.material = Some(tramo);
    v.lo_que_dice_su_pagina();
    v.desde = segundo;
    v.tiempo = segundo;
    v.apuntado = segundo;
    v.pausa = false;
    super::preparar(s);
}

impl Viendo {
    /// Coloca una publicación que se va a abrir. Empieza siempre por el principio; por donde iba, cuando llegue.
    pub(super) fn retomar_en_linea(&mut self, segundo: f64) {
        self.lo_que_dice_su_pagina();
        if self.en_linea.as_ref().is_some_and(|e| e.salta) {
            // Como un archivo: se abre por donde iba, y se pregunta si no se ha dicho ya.
            let vista = Vista {
                segundo: if segundo < MINIMO { 0.0 } else { segundo },
                retraso: 0.0,
            };
            self.retomar(vista, true);
            if self.de_corrido {
                self.ofrece = None;
                self.pausa = false;
            }
            return;
        }
        self.desde = 0.0;
        self.tiempo = 0.0;
        self.apuntado = 0.0;
        if segundo < MINIMO {
            return;
        }
        self.pausa = true;
        if self.de_corrido {
            self.aun_no_llega(segundo);
        } else {
            self.ofrece = Some(segundo);
        }
    }

    /// Apunta lo que se sabe de cómo llega: cuánto dura y por dónde se puede ir.
    fn lo_que_dice_su_pagina(&mut self) {
        let (Some(e), Some(l)) = (
            &mut self.en_linea,
            self.material.as_ref().and_then(|m| m.enlinea.as_ref()),
        ) else {
            return;
        };
        e.salta = l.a_cualquier_segundo();
        e.por_tramos = l.por_tramos() && e.publicacion.directo.is_none();
        e.desde = l.desde();
        e.entera = false;
        e.llegado = l.llegado();
        if e.publicacion.directo.is_none() {
            self.duracion = l.dura().or(self.duracion);
        }
    }

    /// Va llegando de corrido: el reproductor no sabe cuánto dura.
    pub(super) fn va_llegando(&self) -> bool {
        self.en_linea.as_ref().is_some_and(|e| !e.salta)
    }

    /// Lo que se ha traído no empieza por el principio.
    pub(super) fn empieza_a_medias(&self) -> bool {
        self.en_linea.as_ref().is_some_and(|e| e.desde > 0.0)
    }

    /// Se ha quedado sin vídeo lejos del final: su web ha dejado de darlo.
    pub(super) fn su_web_se_ha_cortado(&self) -> bool {
        self.en_linea.as_ref().is_some_and(|e| e.salta)
            && self
                .duracion
                .is_some_and(|d| self.tiempo < (d - 60.0).max(d * 0.9))
    }

    /// Le cuenta al reproductor lo que no va en el archivo que abre.
    pub(super) fn antes_de_abrir(&self) {
        let sonido = self
            .material
            .as_ref()
            .and_then(|m| m.sonido_en_linea.as_ref())
            .map(|e| e.url().to_owned());
        let a_medias = self.empieza_a_medias();
        let leer_poco = self
            .material
            .as_ref()
            .is_some_and(|m| m.disco.is_none() && m.emision.con_leer_poco_basta());
        if sonido.is_some() || a_medias || leer_poco {
            self.ordenar(Orden::AntesDeAbrir {
                sonido,
                a_medias,
                leer_poco,
            });
        }
    }

    /// Segundo al que se irá en cuanto llegue, si se está esperando a alguno.
    pub fn espera_a_que_llegue(&self) -> Option<f64> {
        self.en_linea.as_ref()?.hacia
    }

    /// Si ese segundo aún no ha llegado, se queda en pausa hasta que llegue. Deja de esperar a cualquier otro.
    pub(super) fn aun_no_llega(&mut self, segundo: f64) -> bool {
        let en_la_tele = self.en_la_tele();
        self.mirar_cuanto_hay();
        let Some(e) = &mut self.en_linea else {
            return false;
        };
        let falta = segundo > 0.0 && !e.hay(segundo) && !e.entera && !en_la_tele;
        e.hacia = falta.then_some(segundo);
        e.espera = falta.then(|| (segundo, std::time::Instant::now(), false));
        e.callada = falta.then(std::time::Instant::now);
        e.nadie = false;
        if falta {
            self.ofrece = None;
            self.pausa = true;
            self.ordenar(Orden::Pausa(true));
        }
        falta
    }

    /// Pone al día cuánto ha llegado. Dice si hay algo más.
    fn mirar_cuanto_hay(&mut self) -> bool {
        let (Some(e), Some(llega)) = (
            &mut self.en_linea,
            self.material.as_ref().and_then(|m| m.enlinea.as_ref()),
        ) else {
            return false;
        };
        let antes = std::mem::replace(&mut e.llegado, llega.llegado());
        if antes < e.llegado && e.callada.is_some() {
            e.callada = Some(std::time::Instant::now());
            e.nadie = false;
        }
        e.entera = llega.entera();
        if e.entera {
            self.duracion = Some(e.llegado);
        }
        antes < e.llegado
    }

    /// De lo que se ve con la búsqueda privada puesta no se escribe nada, sea de una web o de este Mac.
    pub(super) fn sin_rastro(&self, s: &State) -> bool {
        self.es_un_trozo
            || s.cine.sin_apuntar
            || self.se_emite()
            || self.en_privado
            || s.preferencias.privada
    }

    /// Es una emisora o una emisión.
    pub fn se_emite(&self) -> bool {
        self.en_linea
            .as_ref()
            .is_some_and(|e| e.publicacion.directo.is_some())
    }

    /// Pone delante de la emisora lo que dice que suena. Dice si ha cambiado.
    fn mirar_que_suena(&mut self) -> bool {
        let Some(e) = self.en_linea.as_ref().filter(|_| self.se_emite()) else {
            return false;
        };
        let suena = self
            .material
            .as_ref()
            .and_then(|m| m.enlinea.as_ref()?.suena());
        let titulo = match suena {
            Some(suena) => format!("{suena} · {}", e.publicacion.titulo),
            None => e.publicacion.titulo.clone(),
        };
        let cambia = titulo != self.titulo;
        self.titulo = titulo;
        cambia
    }

    /// Lo que se está esperando no se ha visto: por dónde va es adonde se va.
    pub(super) fn segundo_que_cuenta(&self) -> f64 {
        self.en_linea
            .as_ref()
            .and_then(|e| e.hacia.or(self.ofrece))
            .unwrap_or(self.tiempo)
    }
}

/// Mira cuánto ha llegado y salta adonde se esperaba. Devuelve si hay que volver a pintar.
pub(super) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    let Some(v) = &mut s.viendo else { return false };
    let mas = v.mirar_cuanto_hay() | v.mirar_que_suena();
    if v.se_emite() {
        crate::reloj::Reloj::EnLinea.en(tx, ENTRE_TITULOS);
    }
    let abierto = v.fase == Fase::Abierto;
    let parada = v
        .material
        .as_ref()
        .and_then(|m| m.enlinea.as_ref())
        .is_some_and(|e| e.parada());
    let Some(e) = &mut v.en_linea else {
        return false;
    };
    let Some(hacia) = e.hacia.filter(|_| abierto) else {
        return false;
    };
    if e.hay(hacia) {
        e.hacia = None;
        ir(v, hacia);
        return true;
    }
    let trayendo = e.espera.is_some_and(|(_, _, ya)| ya);
    if let Some((_, desde, ya)) = &mut e.espera
        && e.por_tramos
        && !*ya
        // Lo de antes de donde empieza no va a llegar nunca.
        && (hacia < e.desde || desde.elapsed() >= PACIENCIA)
    {
        *ya = true;
        traer_desde(s, hacia);
        crate::reloj::Reloj::EnLinea.en(tx, ENTRE_MIRADAS);
        return true;
    }
    // Se dice y se ofrece volver a pedirla: esperar a nadie no se acaba nunca.
    let nadie = parada || e.callada.is_some_and(|c| c.elapsed() >= CALLADA);
    if nadie && !e.entera {
        let cambia = !std::mem::replace(&mut e.nadie, true);
        if cambia {
            undaload_sistema::diario::anotar("ver sin descargar", "ha dejado de llegar");
        }
        crate::reloj::Reloj::EnLinea.en(tx, ENTRE_MIRADAS);
        return cambia || mas;
    }
    if e.entera && !(trayendo && e.por_tramos) {
        // O dura menos de lo que decía, o su página ha dejado de enviarla.
        no_esperar(s);
        s.avisar(
            Tono::Mal(Sujeto::puesto(s)),
            t!("No ha llegado hasta ahí: sigue por donde estaba"),
        );
        return true;
    }
    crate::reloj::Reloj::EnLinea.en(tx, ENTRE_MIRADAS);
    mas
}

/// Deja de esperar y sigue por donde estaba; recién abierta, por el principio.
pub fn no_esperar(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    if let Some(e) = &mut v.en_linea {
        e.hacia = None;
        let aqui = v.tiempo;
        ir(v, aqui);
    }
}

fn ir(v: &mut Viendo, segundo: f64) {
    v.tiempo = segundo;
    v.apuntado = segundo;
    v.pausa = false;
    v.poner_reloj();
    v.ordenar(Orden::Ir {
        segundo,
        exacto: true,
    });
    v.ordenar(Orden::Pausa(false));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continuar;
    use crate::reproduccion::{apuntar, ir_a, seguir};

    const PAGINA: &str = "https://www.youtube.com/watch?v=a";

    fn publicacion() -> Publicacion {
        Publicacion {
            pagina: PAGINA.to_owned(),
            titulo: "Paseo en barca".to_owned(),
            de_audio: false,
            duracion: Some(900.0),
            adulta: false,
            directo: None,
            episodio: false,
        }
    }

    #[test]
    fn un_episodio_a_medias_se_retoma_como_episodio() {
        let p = Publicacion {
            episodio: true,
            ..publicacion()
        };
        let a_medias = Mirada {
            obra: p.obra(),
            titulo: p.titulo.clone(),
            de_audio: p.de_audio,
            duracion: p.duracion,
            adulta: p.adulta,
            ..Mirada::default()
        };
        assert_eq!(Publicacion::dejada(&a_medias), Some(p));
        assert!(
            !Publicacion::dejada(&Mirada {
                obra: publicacion().obra(),
                ..a_medias
            })
            .expect("es")
            .episodio
        );
    }

    /// Abierta, con `llegado` segundos y pidiendo seguir por `segundo`.
    fn abierta(segundo: f64, llegado: f64, de_corrido: bool) -> State {
        let mut s = State::default();
        let p = publicacion();
        let mut v = Viendo::nuevo(7, &p.obra(), 0, Path::new(""));
        v.duracion = p.duracion;
        v.de_corrido = de_corrido;
        v.en_linea = Some(EnVuelo {
            llegado,
            ..EnVuelo::nueva(p)
        });
        v.retomar_en_linea(segundo);
        v.fase = Fase::Abierto;
        s.viendo = Some(v);
        s
    }

    fn v(s: &mut State) -> &mut Viendo {
        s.viendo.as_mut().expect("abierto")
    }

    fn llega(s: &mut State, segundos: f64) {
        v(s).en_linea.as_mut().expect("en línea").llegado = segundos;
        latir(s, &mut Tx::default());
    }

    #[test]
    fn se_sigue_cuando_ha_llegado_y_entretanto_no_se_pierde_por_donde_iba() {
        let mut s = abierta(300.0, 10.0, true);
        let ordenes = v(&mut s).escuchar_ordenes();
        assert_eq!(v(&mut s).espera_a_que_llegue(), Some(300.0));
        assert!(v(&mut s).pausa);
        llega(&mut s, 150.0);
        assert!(ordenes.borrow().is_empty(), "aún no hay a dónde ir");
        apuntar(&mut s, false);
        let guardado = continuar::por_donde(&s, &publicacion().obra(), Path::new(""));
        assert_eq!(guardado.map(|g| g.segundo), Some(300.0));
        llega(&mut s, 304.0);
        assert_eq!(v(&mut s).espera_a_que_llegue(), None);
        assert_eq!((v(&mut s).ahora(), v(&mut s).pausa), (300.0, false));
        assert!(ordenes.borrow().contains(&Orden::Ir {
            segundo: 300.0,
            exacto: true
        }));
    }

    #[test]
    fn de_una_emisora_no_se_apunta_por_donde_se_iba() {
        let mut s = abierta(0.0, 400.0, false);
        let radio = Publicacion::emitida(
            "https://radio.example/a".into(),
            "Radio Sur".into(),
            Directo::Radio,
        );
        let vista = v(&mut s);
        vista.en_linea.as_mut().expect("en línea").publicacion = radio.clone();
        vista.tiempo = 300.0;
        assert!(vista.se_emite() && radio.de_audio);
        apuntar(&mut s, false);
        assert!(continuar::por_donde(&s, &radio.obra(), Path::new("")).is_none());
        assert!(por_donde(&s, &radio).is_none());
    }

    #[test]
    fn al_pedirla_otra_vez_pregunta_y_se_puede_empezar_de_cero() {
        let mut s = abierta(300.0, 10.0, false);
        assert_eq!(v(&mut s).ofrece, Some(300.0));
        seguir(&mut s);
        assert_eq!(v(&mut s).espera_a_que_llegue(), Some(300.0));
        // El botón de reproducir, que en la ventanita es la única salida.
        super::super::alternar_pausa(&mut s);
        let v = v(&mut s);
        assert_eq!(
            (v.espera_a_que_llegue(), v.pausa, v.ahora()),
            (None, false, 0.0)
        );
    }

    #[test]
    fn saltar_mas_alla_de_lo_que_hay_espera_y_volver_atras_no() {
        let mut s = abierta(0.0, 120.0, false);
        ir_a(&mut s, 500.0, true);
        assert_eq!(v(&mut s).espera_a_que_llegue(), Some(500.0));
        assert_eq!(v(&mut s).ahora(), 0.0, "sigue donde estaba");
        ir_a(&mut s, 60.0, true);
        assert_eq!(v(&mut s).espera_a_que_llegue(), None);
        assert_eq!(v(&mut s).ahora(), 60.0);
    }

    #[test]
    fn si_su_web_deja_saltar_se_va_a_cualquier_segundo_sin_esperar() {
        let mut s = abierta(0.0, 0.0, false);
        v(&mut s).en_linea.as_mut().expect("en línea").salta = true;
        let ordenes = v(&mut s).escuchar_ordenes();
        for segundo in [500.0, 60.0, 880.0] {
            ir_a(&mut s, segundo, true);
            assert_eq!(v(&mut s).espera_a_que_llegue(), None);
            assert_eq!(v(&mut s).ahora(), segundo);
            let va = Orden::Ir {
                segundo,
                exacto: true,
            };
            assert!(ordenes.borrow().contains(&va), "{segundo}");
        }
        assert!(!v(&mut s).va_llegando(), "lo que dura lo dice el archivo");
    }

    /// Wikimedia deja de contestar a quien le pide diez sitios seguidos.
    #[test]
    fn arrastrar_la_barra_no_le_pide_a_su_web_cada_sitio_por_el_que_pasa() {
        let mut s = abierta(0.0, 0.0, false);
        v(&mut s).en_linea.as_mut().expect("en línea").salta = true;
        let ordenes = v(&mut s).escuchar_ordenes();
        for n in 0..50 {
            super::super::arrastrar(&mut s, f64::from(n) * 10.0, false);
        }
        super::super::arrastrar(&mut s, 500.0, true);
        let van: Vec<Orden> = (ordenes.borrow().iter())
            .filter(|o| matches!(o, Orden::Ir { .. }))
            .cloned()
            .collect();
        let va = |segundo, exacto| Orden::Ir { segundo, exacto };
        assert_eq!(van, [va(0.0, false), va(500.0, true)]);
        assert_eq!(v(&mut s).ahora(), 500.0);
    }

    /// En la app instalada se quedaba «Llegando hasta 5:16» sin que lo trajera nadie.
    #[test]
    fn si_no_llega_nada_se_dice_y_se_ofrece_pedirla_otra_vez_por_ahi() {
        let mut s = abierta(0.0, 10.0, false);
        ir_a(&mut s, 316.0, true);
        latir(&mut s, &mut Tx::default());
        assert!(!v(&mut s).en_linea.as_ref().expect("en línea").nadie);
        let e = v(&mut s).en_linea.as_mut().expect("en línea");
        e.callada = std::time::Instant::now().checked_sub(CALLADA);
        assert!(latir(&mut s, &mut Tx::default()), "se pinta otra vez");
        let e = v(&mut s).en_linea.as_ref().expect("en línea");
        assert!(e.nadie);
        assert_eq!(e.hacia, Some(316.0), "se vuelve a pedir por el mismo sitio");
        // Seguir donde estaba lo olvida.
        ir_a(&mut s, 5.0, true);
        assert!(!v(&mut s).en_linea.as_ref().expect("en línea").nadie);
    }

    /// Lo de antes de donde se trajo no va a llegar, y lo de después puede tardar.
    #[test]
    fn traida_desde_un_segundo_lo_de_antes_no_esta() {
        let mut s = abierta(0.0, 460.0, false);
        let e = v(&mut s).en_linea.as_mut().expect("en línea");
        e.desde = 400.0;
        assert!(e.hay(420.0) && !e.hay(100.0) && !e.hay(800.0));
        ir_a(&mut s, 100.0, true);
        assert_eq!(v(&mut s).espera_a_que_llegue(), Some(100.0));
        let e = v(&mut s).en_linea.as_ref().expect("en línea");
        assert_eq!(e.parte(), None, "de lo de antes no hay cuánto falta");
    }

    #[test]
    fn si_se_acaba_antes_sigue_donde_estaba_y_lo_dice() {
        let mut s = abierta(300.0, 200.0, true);
        v(&mut s).en_linea.as_mut().expect("en línea").entera = true;
        latir(&mut s, &mut Tx::default());
        assert_eq!(
            (v(&mut s).espera_a_que_llegue(), v(&mut s).ahora()),
            (None, 0.0)
        );
        assert!(s.aviso.is_some());
    }

    #[test]
    fn con_la_busqueda_privada_no_se_ve_nada_de_una_web() {
        let mut s = State::default();
        s.preferencias.privada = true;
        ver_en_linea(&mut s, publicacion());
        assert!(s.viendo.is_none() && s.aviso.is_some());
        let mut s = abierta(0.0, 400.0, false);
        al_encender_privada(&mut s);
        assert!(s.viendo.is_none(), "lo que ya se veía se suelta");
    }

    #[test]
    fn en_privado_no_queda_nada_de_lo_que_se_ve_en_linea() {
        let mut s = abierta(0.0, 400.0, false);
        s.preferencias.privada = true;
        v(&mut s).tiempo = 200.0;
        apuntar(&mut s, false);
        assert!(s.viendo.as_ref().is_some_and(|v| v.sin_rastro(&s)));
        assert!(continuar::por_donde(&s, &publicacion().obra(), Path::new("")).is_none());
        s.preferencias.privada = false;
        apuntar(&mut s, false);
        assert!(continuar::por_donde(&s, &publicacion().obra(), Path::new("")).is_some());
    }

    /// «Ver sin apuntarlo» vale hasta cerrar el reproductor, sin tener que encender la búsqueda privada.
    #[test]
    fn lo_que_se_ve_sin_apuntar_no_deja_rastro() {
        let mut s = abierta(0.0, 400.0, false);
        crate::reproduccion::sin_apuntar(&mut s);
        v(&mut s).tiempo = 200.0;
        apuntar(&mut s, false);
        assert!(s.viendo.as_ref().is_some_and(|v| v.sin_rastro(&s)));
        let por_donde = |s: &State| continuar::por_donde(s, &publicacion().obra(), Path::new(""));
        assert!(por_donde(&s).is_none());
        s.cine.sin_apuntar = false;
        apuntar(&mut s, false);
        assert!(por_donde(&s).is_some());
    }

    /// Lo que se puede ver sin bajarlo también se puede bajar, venga de la web que venga.
    #[test]
    fn todo_lo_que_se_ve_en_linea_se_puede_descargar() {
        use crate::escenas::resultado;
        use undaload_sources::SourceKind;
        let s = State::default();
        for fuente in SourceKind::ALL.into_iter().filter(|f| f.es_plataforma()) {
            let mut r = resultado("Paseo", fuente, Category::Otros, 0, 0);
            r.hit.magnet = None;
            r.hit.torrent_url = None;
            r.hit.source_url = Some(PAGINA.to_owned());
            let p = Publicacion::de(&s, &r).expect("se ve");
            assert!(r.descargable(), "{fuente:?} se ve y no se deja bajar");
            assert!(!se_tiene(&s, &p));
        }
    }
}
