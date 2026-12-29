//! Una canción detrás de otra: sin cortes, con fundido o a saltos por la cola.
//!
//! Lo que suena es un [`Viendo`] más, así que la tele, las salidas y el Centro de control no distinguen.
//! Aquí se le cambia el archivo sin cerrarlo: el mismo proceso ya tiene detrás el siguiente y pasa a él sin
//! silencio. Solo un fundido necesita dos a la vez, y el segundo se abre unos segundos antes, en pausa.

use std::time::Duration;

use undaload_engines::detalle::Archivo;
use undaload_engines::emision::Emision;
use undaload_engines::store::Vista;
use undaload_reproductor::{Orden, Reproductor, Suceso};

use super::elegir::{de_suyo, indice_de_ruta};
use super::{
    Clase, Fase, Material, SUYO, Siguiente, Viendo, abrir_en_su_sitio, apuntar, con_malware,
    lanzador, volumen,
};
use crate::descarga::{Acceso, acceso_de_visto};
use crate::errores::Sujeto;
use crate::musica::cola::Tema;
use crate::musica::{self, Dormir, Noticia};
use crate::runtime::Evento;
use crate::state::{State, Tono};

/// Con cuánto se abre el segundo proceso antes de que haga falta.
const ANTES: f64 = 7.0;
/// Canciones seguidas que no se pueden oír hasta que se deja de intentar.
const FALLOS: u8 = 6;
/// Pasado esto, «anterior» vuelve al principio de la misma.
const VOLVER: f64 = 3.0;
/// Tan pasado el final del capítulo no se llega oyéndolo: se ha saltado.
const PASADO: f64 = 1.0;

/// Lo que hay preparado detrás de lo que suena.
#[derive(Debug, Default)]
pub struct Enlace {
    /// La de la cola que se va a abrir ahora.
    pub(crate) pedida: Option<u64>,
    /// Segundo en el que empieza, si se sabe, y si se queda en pausa.
    pub(crate) desde: Option<(f64, bool)>,
    /// Número de la petición en marcha y para qué es.
    pidiendo: Option<(u64, u64, Para)>,
    detras: Option<Detras>,
    relevo: Option<Relevo>,
    saliente: Option<(u64, Reproductor, Emision)>,
    fallos: u8,
    /// Cada cuánto cuenta el tiempo ahora mismo.
    cadencia: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Para {
    /// Va detrás sin cortes.
    Detras,
    /// Suena ya.
    Ya,
    /// Entrará fundiéndose.
    Relevo,
}

/// Lo que el proceso tiene ya detrás.
#[derive(Debug)]
struct Detras {
    n: u64,
    emision: Emision,
}

/// El segundo proceso de un fundido.
#[derive(Debug)]
struct Relevo {
    numero: u64,
    n: u64,
    emision: Emision,
    reproductor: Reproductor,
    listo: bool,
}

impl Viendo {
    /// Se le puede cambiar el archivo sin volver a arrancar nada.
    fn se_encadena(&self) -> bool {
        self.de_audio
            && self.listo
            && self.tele.is_none()
            && self.en_linea.is_none()
            && self.con_proceso()
            && !matches!(self.fase, Fase::Instalando | Fase::Revisando(_))
    }

    fn con_proceso(&self) -> bool {
        #[cfg(test)]
        if self.ordenes.is_some() {
            return true;
        }
        self.reproductor.is_some()
    }

    /// Dónde está en el disco lo que suena.
    pub(crate) fn en_disco(&self) -> Option<std::path::PathBuf> {
        self.material.as_ref()?.emision.origen().ruta()
    }

    /// Con qué proceso suena, para las pruebas en vivo.
    pub fn numero_en_vivo(&self) -> u64 {
        self.numero
    }

    /// A cuántas veces su velocidad va.
    pub(crate) fn velocidad(&self) -> f64 {
        self.velocidad
    }
}

/// La descarga y el número con los que se abre una canción.
fn senas(t: &Tema) -> (String, usize) {
    let id = match &t.pieza.descarga {
        Some(id) => id.clone(),
        None => de_suyo(&t.pieza.ruta),
    };
    let indice = t.indice.unwrap_or_else(|| indice_de_ruta(&t.pieza.ruta));
    (id, indice)
}

/// ¿Se puede oír? Lo que el análisis no da por bueno no entra solo en la cola de nadie.
fn se_puede(s: &State, t: &Tema) -> bool {
    let Some(id) = &t.pieza.descarga else {
        return true;
    };
    let limpia = || {
        s.fila_por_id(id)
            .is_none_or(|f| match acceso_de_visto(s, &f, &t.pieza.ruta) {
                Acceso::Libre => true,
                Acceso::ConCuidado => s.a_sabiendas.contains(id),
                Acceso::No => false,
            })
    };
    !con_malware(s, id) && limpia()
}

/// Se va a abrir un audio: si no viene de la cola, la cola pasa a ser lo que hay con él.
pub(super) fn al_abrir(s: &mut State, v: &mut Viendo, archivos: &[Archivo]) {
    s.musica.enlace.soltar();
    // Lo que suena se ve, venga de donde venga: la barra pudo cerrarse con lo de antes.
    s.musica.guardada = false;
    let suya = s
        .musica
        .enlace
        .pedida
        .take()
        .filter(|n| s.musica.cola.actual().is_some_and(|t| t.n == *n));
    if suya.is_none() {
        let descarga = (!v.id.starts_with(SUYO)).then(|| v.id.clone());
        let mut suyos: Vec<&Archivo> = archivos
            .iter()
            .filter(|a| a.elegido && Clase::de(&a.ruta) == Some(Clase::Audio))
            .collect();
        suyos.sort_by_key(|a| super::natural(&crate::formato::llano(&a.ruta.to_string_lossy())));
        let puesto = suyos.iter().position(|a| a.indice == v.indice);
        let temas: Vec<Tema> = suyos
            .iter()
            .map(|a| {
                let pieza = undaload_engines::musica::Pieza {
                    ruta: a.ruta.clone(),
                    descarga: descarga.clone(),
                    tamano: a.tamano,
                    ..Default::default()
                };
                Tema {
                    indice: descarga.is_some().then_some(a.indice),
                    ..s.musica.tema_de(pieza)
                }
            })
            .collect();
        s.musica.cola.poner(temas, puesto.unwrap_or_default());
        s.musica.en_privado = s.preferencias.privada;
        crate::visor::documento::soltar_si_sobra(s);
    }
    if let Some(t) = s.musica.cola.actual() {
        v.tema = Some(t.n);
        v.titulo.clone_from(&t.titulo);
        v.duracion = t.dura;
    }
    v.siguiente = lo_de_detras(s);
}

/// Por dónde empieza lo que se abre, y si se queda en pausa.
pub(super) fn por_donde(s: &mut State, vista: &Vista) -> (f64, bool) {
    if let Some(desde) = s.musica.enlace.desde.take() {
        return desde;
    }
    (musica::donde_se_dejo(s).unwrap_or(vista.segundo), false)
}

/// Lo que va después, para decirlo.
fn lo_de_detras(s: &mut State) -> Option<Siguiente> {
    musica::parecida::alargar(s);
    let t = s.musica.cola.detras(false)?;
    let (_, indice) = senas(&t);
    Some(Siguiente {
        indice,
        titulo: t.titulo,
        en_otra: None,
        de_la_cola: None,
    })
}

impl Enlace {
    /// Se cierra lo que suena.
    pub(crate) fn dejar(&mut self) {
        self.soltar();
        self.cadencia = 0.0;
    }

    /// Olvida lo preparado. Lo que se estuviera yendo se corta.
    fn soltar(&mut self) {
        self.pidiendo = None;
        self.detras = None;
        self.relevo = None;
        self.saliente = None;
    }
}

/// La cola ha cambiado, o cómo se recorre: lo de detrás puede ser otro.
pub(crate) fn repensar(s: &mut State) {
    let siguiente = lo_de_detras(s);
    let detras = s.musica.cola.detras(true).map(|t| t.n);
    let e = &mut s.musica.enlace;
    // La que se ha pedido y aún no ha empezado también espera ahí: esa no sobra.
    let pedida = e.pedida;
    let sobra = e
        .detras
        .as_ref()
        .is_some_and(|d| Some(d.n) != detras && Some(d.n) != pedida);
    e.relevo.take_if(|r| Some(r.n) != detras);
    e.pidiendo
        .take_if(|(_, n, para)| *para != Para::Ya && Some(*n) != detras);
    if sobra {
        e.detras = None;
    }
    if let Some(v) = s.viendo.as_mut().filter(|v| v.es_musica()) {
        v.siguiente = siguiente;
        if sobra {
            v.ordenar(Orden::SinDespues);
        }
    }
    preparar(s);
}

/// Deja detrás la que toca, si tiene que sonar sin cortes.
pub(super) fn preparar(s: &mut State) {
    let e = &s.musica.enlace;
    let listo = s
        .viendo
        .as_ref()
        .is_some_and(|v| v.se_encadena() && v.fase == Fase::Abierto);
    if !listo || e.detras.is_some() || e.pidiendo.is_some() || e.relevo.is_some() {
        return;
    }
    // Se para al acabar esta: con otra detrás, se oiría su principio.
    if matches!(s.musica.dormir, Some(Dormir::AlAcabar)) {
        return;
    }
    let Some(t) = s.musica.cola.detras(true) else {
        return;
    };
    let se_funde =
        s.preferencias.musica.fundido > 0.0 && s.musica.cola.actual().is_some_and(|a| !a.sigue(&t));
    if !se_funde {
        pedir(s, &t, Para::Detras);
    }
}

fn pedir(s: &mut State, t: &Tema, para: Para) {
    if !se_puede(s, t) {
        if para == Para::Ya {
            saltarla(s, t!("El análisis no la da por buena"));
        }
        return;
    }
    let numero = s.entorno.numero();
    s.musica.enlace.pidiendo = Some((numero, t.n, para));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let ((id, indice), ruta, de_ella) = (senas(t), t.pieza.ruta.clone(), t.indice.is_some());
    s.entorno.lanzar(async move {
        let emision = if de_ella {
            motores.emitir(&id, indice).await
        } else {
            motores.emitir_hecho(&id, &ruta).await
        }
        .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Musica(Noticia::Sirve(numero, emision)));
    });
}

/// Ya se puede leer la que se pidió, o no.
pub(crate) fn recibir_emision(s: &mut State, numero: u64, emision: Result<Emision, String>) {
    let Some((_, n, para)) = s
        .musica
        .enlace
        .pidiendo
        .take_if(|(pedido, ..)| *pedido == numero)
    else {
        return;
    };
    let emision = match emision {
        Ok(e) => e,
        Err(motivo) if para == Para::Ya => {
            saltarla(s, &motivo);
            return;
        }
        // Al acabar esta se vuelve a intentar, y entonces se dice.
        Err(_) => return,
    };
    let Some(v) = s.viendo.as_mut().filter(|v| v.se_encadena()) else {
        // Entre tanto se ha cerrado, o se ha ido a la tele: se abre como siempre.
        if para == Para::Ya {
            de_nuevo(s);
        }
        return;
    };
    let mismo_puerto = v
        .material
        .as_ref()
        .is_some_and(|m| m.emision.puerto() == emision.puerto());
    if !mismo_puerto {
        // El proceso está encerrado con un solo puerto.
        if para == Para::Ya {
            de_nuevo(s);
        }
        return;
    }
    match para {
        Para::Detras | Para::Ya => {
            v.ordenar(Orden::Despues {
                url: emision.url().to_owned(),
            });
            if para == Para::Ya {
                v.ordenar(Orden::Pasar);
                v.ordenar(Orden::Pausa(v.pausa));
            }
            s.musica.enlace.detras = Some(Detras { n, emision });
        }
        Para::Relevo => abrir_relevo(s, n, emision),
    }
}

/// Pone lo que pide la cola. En el mismo proceso si se puede, que es al momento.
pub(crate) fn sonar(s: &mut State, desde: Option<f64>, pausa: bool) {
    let Some(t) = s.musica.cola.actual().cloned() else {
        return;
    };
    s.musica.enlace.desde = desde.map(|d| (d, pausa)).or(pausa.then_some((0.0, true)));
    s.musica.enlace.pedida = Some(t.n);
    let encadena = s.viendo.as_ref().is_some_and(Viendo::se_encadena);
    if !encadena {
        de_nuevo(s);
        return;
    }
    contar_oida(s);
    apuntar(s, false);
    s.musica.enlace.soltar();
    if let Some(v) = &mut s.viendo {
        v.pausa = pausa;
        v.ofrece = None;
        // Lo de antes calla ya: que no siga sonando mientras llega la otra.
        v.ordenar(Orden::Pausa(true));
    }
    ensenar(s, &t);
    pedir(s, &t, Para::Ya);
}

/// Abre la de la cola desde cero, en el sitio en el que se estuviera.
fn de_nuevo(s: &mut State) {
    let Some(t) = s.musica.cola.actual().cloned() else {
        return;
    };
    s.musica.enlace.pedida = Some(t.n);
    let (id, indice) = senas(&t);
    let ruta = t.pieza.ruta;
    let suyo = Archivo {
        indice,
        ruta: ruta.clone(),
        tamano: t.pieza.tamano,
        bajado: t.pieza.tamano,
        elegido: true,
        prioritario: false,
        recuperable: None,
    };
    abrir_en_su_sitio(s, &id, indice, &ruta, vec![suyo]);
}

/// Enseña ya la que va a sonar, aunque aún no haya llegado.
fn ensenar(s: &mut State, t: &Tema) {
    let (id, indice) = senas(t);
    let siguiente = lo_de_detras(s);
    let Some(v) = &mut s.viendo else { return };
    v.obra = crate::continuar::identificar(&t.pieza.ruta).obra(&id);
    (v.id, v.indice, v.tema) = (id, indice, Some(t.n));
    v.ruta.clone_from(&t.pieza.ruta);
    v.titulo.clone_from(&t.titulo);
    v.archivos = vec![Archivo {
        indice,
        ruta: t.pieza.ruta.clone(),
        tamano: t.pieza.tamano,
        bajado: t.pieza.tamano,
        elegido: true,
        prioritario: false,
        recuperable: None,
    }];
    v.siguiente = siguiente;
    v.duracion = t.dura;
    (v.tiempo, v.apuntado, v.desde) = (0.0, 0.0, 0.0);
    v.arrastre = None;
    v.saltos = super::saltos::Saltos::default();
    v.acabado = false;
    v.esperando = false;
    v.pistas.clear();
    v.capitulos.clear();
    v.fase = Fase::Abierto;
    v.leido.set(0.0);
    v.poner_reloj();
    musica::al_cambiar(s);
}

/// El proceso ha abierto un archivo. ¿Era el que iba detrás?
pub(super) fn al_empezar(s: &mut State, url: &str) -> bool {
    let Some(d) = s.musica.enlace.detras.take_if(|d| d.emision.url() == url) else {
        return false;
    };
    s.musica.enlace.fallos = 0;
    let a_mano = s.musica.enlace.pedida.take() == Some(d.n);
    if !a_mano {
        // Ha llegado aquí sola: la anterior se ha oído hasta el final.
        contar_oida(s);
        if let Some(v) = &mut s.viendo {
            v.acabado = true;
        }
        apuntar(s, false);
        s.musica.cola.ir_a(d.n);
        if let Some(t) = s.musica.cola.actual().cloned() {
            ensenar(s, &t);
        }
        desde_su_principio(s);
    }
    poner_material(s, d.emision);
    al_sonar(s);
    true
}

/// Se llega oyendo la de antes hasta el final. De un libro, la parte que sigue empieza por su principio aunque alguna vez
/// se dejara a medias: si no, se saltaría un trozo.
fn desde_su_principio(s: &mut State) {
    s.musica.enlace.desde = Some((0.0, false));
}

fn poner_material(s: &mut State, emision: Emision) {
    if let Some(v) = &mut s.viendo {
        v.material = Some(Material {
            emision,
            enlinea: None,
            sonido_en_linea: None,
            subtitulos: Vec::new(),
            sonidos: Vec::new(),
            vista: Vista::default(),
            disco: None,
            dolby: false,
        });
    }
}

/// Ya suena otra: su velocidad, por dónde iba y lo que va detrás.
fn al_sonar(s: &mut State) {
    let (desde, pausa) = por_donde(s, &Vista::default());
    let velocidad = musica::velocidad(s);
    if let Some(v) = &mut s.viendo {
        if (v.velocidad - velocidad).abs() > 1e-6 {
            v.velocidad = velocidad;
            v.ordenar(Orden::Velocidad(velocidad));
        }
        if desde >= 1.0 {
            v.tiempo = desde;
            v.ordenar(Orden::Ir {
                segundo: desde,
                exacto: true,
            });
        }
        if v.pausa != pausa {
            v.pausa = pausa;
        }
        v.ordenar(Orden::Pausa(v.pausa));
        v.poner_reloj();
    }
    musica::al_tener_archivo(s);
    preparar(s);
}

/// Se ha abierto la primera, con un proceso recién arrancado.
pub(super) fn al_arrancar(s: &mut State) {
    s.musica.enlace.fallos = 0;
    musica::al_tener_archivo(s);
    preparar(s);
}

/// Lo que se le dice a un proceso de sonido antes de que abra nada.
pub(super) fn al_estar_listo(s: &State, ordenar: impl Fn(Orden)) {
    let m = &s.preferencias.musica;
    ordenar(Orden::Nivelar(m.nivelar));
    ordenar(Orden::Ecualizar(m.bandas));
}

/// Pasa a la siguiente porque se ha pedido.
pub(crate) fn siguiente(s: &mut State) {
    if s.musica.cola.avanzar(false).is_some() {
        sonar(s, None, false);
    }
}

/// Vuelve al principio de esta o, si acaba de empezar, a la anterior.
pub(crate) fn anterior(s: &mut State) {
    let empezada = s.viendo.as_ref().is_some_and(|v| v.tiempo > VOLVER);
    if empezada || s.musica.cola.retroceder().is_none() {
        super::ir_a(s, 0.0, true);
        return;
    }
    sonar(s, None, false);
}

/// La de la cola ha llegado al final en la tele, que no tiene nada detrás: aquí no lo cuenta el reproductor.
pub(crate) fn acabada_en_la_tele(s: &State) -> bool {
    s.viendo
        .as_ref()
        .is_some_and(|v| v.tema.is_some() && v.en_la_tele() && v.acabado)
}

/// Ha llegado al final sin nada detrás.
pub(crate) fn al_acabar(s: &mut State) {
    // Mientras se pide otra, el final que llega es el de la de antes.
    if s.musica
        .enlace
        .pidiendo
        .is_some_and(|(.., p)| p == Para::Ya)
    {
        return;
    }
    contar_oida(s);
    if matches!(s.musica.dormir, Some(Dormir::AlAcabar)) {
        s.musica.dormir = None;
        // En la tele no se puede dejar otra puesta sin que suene: se queda al final de esta.
        if s.viendo.as_ref().is_some_and(Viendo::en_la_tele) {
            return;
        }
        s.musica.cola.avanzar(true);
        // Sigue por la que tocaba cuando se le vuelva a dar.
        sonar(s, None, true);
        return;
    }
    if s.musica.cola.avanzar(true).is_some() {
        sonar(s, None, false);
    }
}

/// Lo que iba detrás no se puede oír.
pub(super) fn no_abre(s: &mut State, url: &str, motivo: &str) {
    let suya = s.musica.enlace.detras.take_if(|d| d.emision.url() == url);
    if suya.is_none() {
        return;
    }
    if let Some(d) = suya {
        s.musica.cola.ir_a(d.n);
    }
    let motivo = super::explicar(motivo);
    saltarla(s, &motivo);
}

/// La actual no se puede oír: se dice y se pasa a la siguiente. Si fallan muchas seguidas, se para.
pub(super) fn saltarla(s: &mut State, motivo: &str) {
    s.musica.enlace.fallos += 1;
    let titulo = s
        .musica
        .cola
        .actual()
        .map(|t| t.titulo.clone())
        .unwrap_or_default();
    s.avisar(
        Tono::Mal(Sujeto::llamado(&titulo)),
        tf!("«{titulo}» no se puede oír. {motivo}"),
    );
    let queda = s.musica.enlace.fallos < FALLOS && s.musica.cola.quedan() > 0;
    if queda && s.musica.cola.avanzar(false).is_some() {
        sonar(s, None, false);
    } else {
        s.musica.enlace.fallos = 0;
        s.viendo = None;
        s.musica.enlace.soltar();
    }
}

/// Al próximo fallo de la música se para, en vez de pasar a la siguiente.
#[cfg(test)]
pub(crate) fn al_borde_de_rendirse(s: &mut State) {
    s.musica.enlace.fallos = FALLOS - 1;
}

/// Apunta que se ha oído, si se ha oído de verdad.
fn contar_oida(s: &mut State) {
    let Some(v) = s.viendo.as_ref().filter(|v| v.es_musica()) else {
        return;
    };
    let (t, dura) = (v.tiempo, v.duracion.unwrap_or(0.0));
    // Lo mismo que cuentan los demás: la mitad, o cuatro minutos.
    if v.fase == Fase::Abierto && t >= 1.0 && (t >= dura * 0.5 || t >= 240.0) {
        musica::apuntar_oida(s);
    }
}

/// Avanza lo que suena: puede tocar fundirlo con lo siguiente.
pub(super) fn al_tiempo(s: &mut State) {
    let fundido = f64::from(s.preferencias.musica.fundido);
    let Some(v) = s.viendo.as_ref().filter(|v| v.se_encadena() && !v.pausa) else {
        return;
    };
    if let Some(Dormir::AlCapitulo(fin)) = s.musica.dormir
        && v.tiempo > fin + PASADO
        && let Some(otro) = musica::fin_del_capitulo(s)
    {
        // Se ha saltado a otro: se para al acabar ese, y no nada más llegar.
        s.musica.dormir = Some(Dormir::AlCapitulo(otro));
        return;
    }
    if let Some(Dormir::AlCapitulo(fin)) = s.musica.dormir
        && v.tiempo >= fin - 0.2
    {
        s.musica.dormir = None;
        super::alternar_pausa(s);
        return;
    }
    let Some(dura) = v.duracion.filter(|d| fundido > 0.0 && *d > fundido * 3.0) else {
        return;
    };
    let falta = (dura - v.tiempo) / v.velocidad.max(0.1);
    if falta > fundido + ANTES || s.musica.dormir == Some(Dormir::AlAcabar) {
        return;
    }
    let e = &s.musica.enlace;
    if let Some(r) = &e.relevo {
        if r.listo && falta <= fundido {
            relevar(s, falta.clamp(0.3, fundido));
        }
        return;
    }
    if e.pidiendo.is_none()
        && e.detras.is_none()
        && let Some(t) = s.musica.cola.detras(true)
    {
        pedir(s, &t, Para::Relevo);
    }
}

/// Arranca el segundo proceso, callado y en pausa.
fn abrir_relevo(s: &mut State, n: u64, emision: Emision) {
    let Some(lanzador) = lanzador(s) else { return };
    let numero = s.entorno.numero();
    let buzon = s.entorno.buzon();
    let contar = move |suceso| buzon.enviar(Evento::Reproductor(numero, suceso));
    // Si no arranca, al acabar esta se abre la otra sin fundir.
    if let Ok(reproductor) = Reproductor::arrancar(&lanzador, emision.puerto(), contar, None) {
        s.musica.enlace.relevo = Some(Relevo {
            numero,
            n,
            emision,
            reproductor,
            listo: false,
        });
    }
}

/// Lo que cuenta el segundo proceso. Dice si era de él.
pub(super) fn recibir_del_relevo(s: &mut State, numero: u64, suceso: &Suceso) -> bool {
    let e = &s.musica.enlace;
    if e.saliente
        .as_ref()
        .is_some_and(|(suyo, ..)| *suyo == numero)
    {
        return true;
    }
    let Some(r) = e.relevo.as_ref().filter(|r| r.numero == numero) else {
        return false;
    };
    match suceso {
        Suceso::Listo => {
            let ordenar = |o| r.reproductor.ordenar(o);
            al_estar_listo(s, ordenar);
            ordenar(Orden::Desfase(super::desfase(s)));
            if let Some(orden) = super::salidas::al_empezar(s) {
                ordenar(orden);
            }
            if s.preferencias.cine.sin_tocar {
                ordenar(Orden::SinTocar(true));
            }
            ordenar(Orden::Fundir {
                hasta: 0.0,
                segundos: 0.0,
            });
            ordenar(Orden::Abrir {
                url: r.emision.url().to_owned(),
                desde: 0.0,
                volumen: f64::from(volumen(s)),
                pausa: true,
                lista: false,
                de_audio: true,
            });
        }
        Suceso::Abierto(_) => {
            if let Some(r) = &mut s.musica.enlace.relevo {
                r.listo = true;
            }
        }
        Suceso::Fallo(_) | Suceso::Muerto => s.musica.enlace.relevo = None,
        _ => {}
    }
    true
}

/// Cambia un proceso por el otro: el de antes se va fundiendo y este entra a la vez.
fn relevar(s: &mut State, segundos: f64) {
    let Some(r) = s.musica.enlace.relevo.take() else {
        return;
    };
    contar_oida(s);
    if let Some(v) = &mut s.viendo {
        v.acabado = true;
    }
    apuntar(s, false);
    let anterior = s.viendo.as_mut().and_then(|v| {
        let emision = v.material.take()?.emision;
        let numero = std::mem::replace(&mut v.numero, r.numero);
        let suyo = v.reproductor.replace(r.reproductor)?;
        suyo.ordenar(Orden::Fundir {
            hasta: 0.0,
            segundos,
        });
        Some((numero, suyo, emision))
    });
    let silencio = s.viendo.as_ref().is_some_and(|v| v.silencio);
    s.musica.cola.ir_a(r.n);
    if let Some(t) = s.musica.cola.actual().cloned() {
        ensenar(s, &t);
    }
    desde_su_principio(s);
    poner_material(s, r.emision);
    if let Some(v) = &mut s.viendo {
        // Es otro proceso: no sabe nada de lo que se le dijo al de antes.
        v.velocidad = 1.0;
        v.ordenar(Orden::Silencio(silencio));
        v.ordenar(Orden::Cadencia(s.musica.enlace.cadencia.max(0.2)));
        v.ordenar(Orden::Fundir {
            hasta: 1.0,
            segundos,
        });
    }
    if let Some(suyo) = anterior {
        let (numero, buzon) = (suyo.0, s.entorno.buzon());
        s.musica.enlace.saliente = Some(suyo);
        s.entorno.lanzar(async move {
            tokio::time::sleep(Duration::from_secs_f64(segundos + 0.4)).await;
            buzon.enviar(Evento::Musica(Noticia::Callada(numero)));
        });
    }
    al_sonar(s);
}

/// Lo mismo que se le dice al que suena, para el que espera su turno.
pub(super) fn al_relevo(s: &State, orden: Orden) {
    if let Some(r) = &s.musica.enlace.relevo {
        r.reproductor.ordenar(orden);
    }
}

/// El que se iba ya no se oye.
pub(crate) fn callar(s: &mut State, numero: u64) {
    s.musica
        .enlace
        .saliente
        .take_if(|(suyo, ..)| *suyo == numero);
}

/// Se ha pausado: lo que se estuviera yendo no sigue sonando.
pub(super) fn al_pausar(s: &mut State) {
    if s.musica.enlace.saliente.take().is_some()
        && let Some(v) = &s.viendo
    {
        v.ordenar(Orden::Fundir {
            hasta: 1.0,
            segundos: 0.0,
        });
    }
}

/// Cambia lo de cada canción por lo mismo en todas: nivelado, bandas.
pub(crate) fn al_ajustar(s: &State) {
    let v = s.viendo.as_ref().filter(|v| v.es_musica() && v.listo);
    if let Some(v) = v {
        al_estar_listo(s, |o| v.ordenar(o));
    }
    if let Some(r) = &s.musica.enlace.relevo {
        al_estar_listo(s, |o| r.reproductor.ordenar(o));
    }
}

/// Baja el sonido poco a poco y pausa. Al volver, suena como antes.
pub(crate) fn dormirse(s: &mut State, segundos: f64) {
    let Some(v) = s.viendo.as_ref().filter(|v| !v.pausa) else {
        return;
    };
    v.ordenar(Orden::Fundir {
        hasta: 0.0,
        segundos,
    });
    let (numero, buzon) = (v.numero, s.entorno.buzon());
    s.entorno.lanzar(async move {
        tokio::time::sleep(Duration::from_secs_f64(segundos + 0.2)).await;
        buzon.enviar(Evento::Musica(Noticia::Dormida(numero)));
    });
}

/// Se ha dormido: en pausa, y con el sonido en su sitio para cuando siga.
pub(crate) fn dormida(s: &mut State, numero: u64) {
    if s.viendo
        .as_ref()
        .is_some_and(|v| v.numero == numero && !v.pausa)
    {
        super::alternar_pausa(s);
    }
    if let Some(v) = &s.viendo {
        v.ordenar(Orden::Fundir {
            hasta: 1.0,
            segundos: 0.0,
        });
    }
}

/// Cuenta el tiempo más despacio si no lo mira nadie.
pub(crate) fn ajustar_cadencia(s: &mut State, visible: bool) {
    let preciso = matches!(s.musica.dormir, Some(Dormir::AlCapitulo(_)));
    let quiere = match (visible, preciso || s.preferencias.musica.fundido > 0.0) {
        (true, _) => 0.2,
        (false, true) => 0.5,
        (false, false) => 2.0,
    };
    let e = &mut s.musica.enlace;
    let v = s.viendo.as_ref().filter(|v| v.es_musica() && v.listo);
    let Some(v) = v else {
        e.cadencia = 0.0;
        return;
    };
    if (e.cadencia - quiere).abs() > 1e-6 {
        e.cadencia = quiere;
        v.ordenar(Orden::Cadencia(quiere));
    }
}

/// Lo que ya no se puede oír sale de la cola y de detrás.
pub(crate) fn purgar(s: &mut State, id: &str) {
    let suena = s
        .musica
        .cola
        .conservar(|t| t.pieza.descarga.as_deref() != Some(id));
    if suena {
        s.musica.enlace.soltar();
    }
    repensar(s);
}

/// Deja preparada la de detrás, que se sirve de verdad. Da su dirección.
#[cfg(test)]
pub(crate) fn de_prueba_detras(s: &mut State) -> String {
    let n = s.musica.cola.detras(true).expect("hay otra").n;
    let motores = s.entorno.motores();
    let ruta = std::env::current_exe().expect("este programa");
    let emision = s
        .entorno
        .asa()
        .block_on(motores.emitir_hecho("suyo:prueba", &ruta))
        .expect("se sirve");
    let url = emision.url().to_owned();
    s.musica.enlace.pidiendo = None;
    s.musica.enlace.detras = Some(Detras { n, emision });
    url
}
