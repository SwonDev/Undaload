//! El Jellyfin o el Emby de casa: entrar en él, tener al día lo suyo en la Biblioteca y que lo visto conste en los dos
//! sitios.
//!
//! Uno apagado no estorba: lo suyo no sale, no se avisa de nada y se le vuelve a preguntar de vez en cuando con la
//! ventana delante. Lo que se vea o se marque mientras tanto se le cuenta cuando vuelva.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::TextEdit;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use undaload_engines::claves::Clave;
use undaload_engines::fallos::{Diciendo as _, HaFallado as _};
use undaload_engines::manager::EngineManager;
use undaload_engines::servidores::{
    Aviso, Certificado, Fallo, Hallado, Marca, Pega, Pieza, Repaso, Servidor, de_que_servidor,
    es_de_servidor,
};
use undaload_engines::store::{Vista, Visto};

use crate::biblioteca::Ficha;
use crate::biblioteca::acciones::Cuadro;
use crate::continuar;
use crate::errores::Sujeto;
use crate::reproduccion::{SUYO, indice_en_su_carpeta};
use crate::runtime::{Buzon, Evento, LLAVERO};
use crate::state::{Dialogo, State, Tono};
use crate::vistos;

/// Lo que se espera a los que hay en la red mientras se añade uno.
const BUSCANDO: Duration = Duration::from_secs(4);
/// Lo que vale lo que se sabe de uno que contesta, y de uno que no.
const AL_DIA: Duration = Duration::from_secs(30 * 60);
const APAGADO: Duration = Duration::from_secs(2 * 60);
/// Lo mismo al volver a la ventana: puede haberse encendido, o haberse visto algo en la tele.
const AL_VOLVER: Duration = Duration::from_secs(5 * 60);
const APAGADO_AL_VOLVER: Duration = Duration::from_secs(20);

/// Lo que tarda una red nueva en servir para algo.
const ASENTARSE: Duration = Duration::from_secs(2);

textos! { /// Se dice al enterarse y, mientras siga así, en Ajustes.
pub const ANULADO: &str = t!("Su certificado está anulado por quien lo hizo. No se le dice nada hasta que tenga otro"); }

/// Cómo está uno.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Como {
    /// Aún no ha contestado desde que se abrió la app.
    #[default]
    Preguntando,
    /// Contesta, y lo suyo está en la Biblioteca.
    Listo,
    NoContesta,
    /// Pide volver a entrar.
    SinPermiso,
    /// Su certificado no vale: solo la persona sabe si es el suyo.
    Certificado,
    /// Quien hizo su certificado lo ha anulado: hasta que tenga otro no hay nada que hacer. Se le sigue preguntando.
    Anulado,
}

/// Uno en el que se ha entrado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suyo {
    pub de: Servidor,
    pub como: Como,
    /// Cuántas cosas tiene.
    pub cosas: usize,
    /// El que no vale, si es eso lo que le pasa.
    pub certificado: Option<Certificado>,
}

/// Lo que se escribe para entrar en uno.
pub struct Entrada {
    pub direccion: TextEdit,
    pub usuario: TextEdit,
    pub contrasena: TextEdit,
    /// Los que hay en la red; nada mientras se busca.
    pub hallados: Option<Vec<Hallado>>,
    pub entrando: bool,
    /// Ya se sabe cuál es: solo falta volver a entrar.
    pub vuelve: bool,
    pub fallo: Option<String>,
    /// El certificado que no vale, y la dirección en la que estaba escrito.
    certificado: Option<(String, Certificado)>,
    /// El que la persona ha dicho que es el suyo: en qué dirección, y su huella.
    fiado: Option<(String, String)>,
    vez: u64,
}

impl Clone for Entrada {
    /// La contraseña no se copia.
    fn clone(&self) -> Self {
        Self {
            direccion: self.direccion.clone(),
            usuario: self.usuario.clone(),
            contrasena: TextEdit::new("").secure(),
            hallados: self.hallados.clone(),
            entrando: self.entrando,
            vuelve: self.vuelve,
            fallo: self.fallo.clone(),
            certificado: self.certificado.clone(),
            fiado: self.fiado.clone(),
            vez: self.vez,
        }
    }
}

impl std::fmt::Debug for Entrada {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entrada").finish_non_exhaustive()
    }
}

impl Entrada {
    pub(crate) fn nueva(direccion: &str, usuario: &str) -> Self {
        Self {
            direccion: TextEdit::new(direccion),
            usuario: TextEdit::new(usuario),
            contrasena: TextEdit::new("").secure(),
            hallados: None,
            entrando: false,
            vuelve: false,
            fallo: None,
            certificado: None,
            fiado: None,
            vez: 0,
        }
    }

    /// El que hay que mirar antes de entrar. Si se ha cambiado la dirección, ya no viene a cuento.
    pub fn por_confiar(&self) -> Option<&Certificado> {
        let (donde, cual) = self.certificado.as_ref()?;
        (donde == self.direccion.text.trim() && !self.entrando).then_some(cual)
    }

    pub(crate) fn con_certificado(mut self, cual: Certificado) -> Self {
        self.certificado = Some((self.direccion.text.trim().to_owned(), cual));
        self
    }

    pub fn se_puede(&self) -> bool {
        !self.entrando
            && !self.direccion.text.trim().is_empty()
            && !self.usuario.text.trim().is_empty()
    }
}

/// Lo que se le dice a quien los vigila.
enum Toque {
    /// Hay uno nuevo, o lo pide la persona: preguntar a todos.
    Ahora,
    /// Hay otra red. Al cambiar suele avisar varias veces seguidas.
    Red,
    Ventana(bool),
}

/// Todo lo de los servidores.
#[derive(Default)]
pub struct Servidores {
    pub suyos: Vec<Suyo>,
    vigia: Option<UnboundedSender<Toque>>,
    cartero: Option<UnboundedSender<(PathBuf, Aviso)>>,
    veces: u64,
}

/// Lo que llega de ellos.
#[expect(
    clippy::large_enum_variant,
    reason = "van de una en una y no se guardan"
)]
pub enum Noticia {
    Repasado(String, Result<Repaso, Fallo>),
    Hallados(u64, Vec<Hallado>),
    Dentro(u64, Result<Servidor, String>),
    /// Su certificado no vale. La contraseña no ha salido de aquí: vuelve a su sitio.
    PorConfiar(u64, Certificado, TextEdit),
    /// Ha dejado de contestar mientras se le contaba algo.
    Cortado,
    Quitado(Result<(), String>),
}

impl std::fmt::Debug for Noticia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Noticia de un servidor")
    }
}

fn cuenta(servidor: &str) -> String {
    format!("servidor-{servidor}")
}

/// Al abrir la app. Sin ninguno no se abre nada: ni el Llavero ni la red.
pub fn empezar(s: &mut State) {
    let suyos = s.entorno.motores().store().servidores();
    let suyos = suyos
        .inspect_err(|e| undaload_sistema::diario::anotar("servidores", e))
        .unwrap_or_default();
    if suyos.is_empty() {
        return;
    }
    s.servidores.suyos = suyos
        .into_iter()
        .map(|de| Suyo {
            de,
            ..Suyo::default()
        })
        .collect();
    vigilar(s);
}

/// Pone a trabajar a quien pregunta y a quien cuenta, si no lo están ya.
fn vigilar(s: &mut State) {
    if s.servidores.vigia.is_some() {
        return;
    }
    let delante = s.oceano.en_foco.get();
    let (vigia, toques) = unbounded_channel();
    let (cartero, cartas) = unbounded_channel();
    (s.servidores.vigia, s.servidores.cartero) = (Some(vigia), Some(cartero));
    let (motores, buzon, llavero) = (s.entorno.motores(), s.entorno.buzon(), s.entorno.llavero());
    let ids: Vec<String> = s.servidores.suyos.iter().map(|x| x.de.id.clone()).collect();
    let (de_cartas, avisa) = (motores.clone(), buzon.clone());
    s.entorno.lanzar(repartir(de_cartas, avisa, cartas));
    s.entorno.lanzar(async move {
        let suyos = motores.clone();
        // El Llavero puede preguntar algo a la persona: nunca en el hilo de la interfaz.
        let _ = tokio::task::spawn_blocking(move || {
            for id in ids {
                let guardado = llavero.read_account(LLAVERO, &cuenta(&id));
                let testigo = guardado
                    .diciendo("llavero", t!("no deja leerlo"))
                    .ok()
                    .flatten()
                    .and_then(|c| String::from_utf8(c.secret().to_vec()).ok())
                    .and_then(|t| Clave::nueva(&t).ok());
                if let Some(testigo) = testigo {
                    suyos.dar_testigo(&id, testigo);
                }
            }
        })
        .await;
        preguntar(motores, buzon, toques, delante).await;
    });
}

/// Pregunta a cada uno cuando toca. Detrás de otra ventana no se pregunta a nadie.
async fn preguntar(
    motores: Arc<EngineManager>,
    buzon: Buzon,
    mut toques: UnboundedReceiver<Toque>,
    mut delante: bool,
) {
    let mut cuando: HashMap<String, Instant> = HashMap::new();
    // Al que ha dicho que no, no se le insiste: hay que volver a entrar.
    let mut echados: HashSet<String> = HashSet::new();
    let mut primera = true;
    loop {
        let ids: Vec<String> = motores
            .store()
            .servidores()
            .unwrap_or_default()
            .into_iter()
            .map(|x| x.id)
            .filter(|id| !echados.contains(id))
            .collect();
        let vale = |id: &str| {
            if motores.contesta_el_servidor(id) {
                AL_DIA
            } else {
                APAGADO
            }
        };
        if delante || primera {
            for id in &ids {
                if cuando.get(id).is_some_and(|c| c.elapsed() < vale(id)) {
                    continue;
                }
                let fin = motores.repasar_servidor(id).await;
                if matches!(fin, Err(Fallo::SinPermiso | Fallo::Certificado(_))) {
                    echados.insert(id.clone());
                }
                cuando.insert(id.clone(), Instant::now());
                buzon.enviar(Evento::Servidores(Noticia::Repasado(id.clone(), fin)));
            }
            primera = false;
        }
        let falta = ids
            .iter()
            .filter_map(|id| Some(vale(id).saturating_sub(cuando.get(id)?.elapsed())))
            .min()
            .filter(|_| delante);
        let toque = match falta {
            Some(falta) => match tokio::time::timeout(falta, toques.recv()).await {
                Ok(toque) => toque,
                Err(_) => continue,
            },
            None => toques.recv().await,
        };
        match toque {
            None => return,
            Some(toque @ (Toque::Ahora | Toque::Red)) => {
                if matches!(toque, Toque::Red) {
                    tokio::time::sleep(ASENTARSE).await;
                    while let Ok(otro) = toques.try_recv() {
                        if let Toque::Ventana(ahora) = otro {
                            delante = ahora;
                        }
                    }
                }
                cuando.clear();
                echados.clear();
                primera = true;
            }
            Some(Toque::Ventana(ahora)) => {
                if ahora && !delante {
                    cuando.retain(|id, c| {
                        let vale = if motores.contesta_el_servidor(id) {
                            AL_VOLVER
                        } else {
                            APAGADO_AL_VOLVER
                        };
                        c.elapsed() < vale
                    });
                }
                delante = ahora;
            }
        }
    }
}

/// Les cuenta lo que se ve, de uno en uno y en su orden: que se ha acabado no puede llegar antes que haber empezado.
async fn repartir(
    motores: Arc<EngineManager>,
    buzon: Buzon,
    mut cartas: UnboundedReceiver<(PathBuf, Aviso)>,
) {
    while let Some((ruta, aviso)) = cartas.recv().await {
        match motores.contar_al_servidor(&ruta, aviso).await {
            Ok(false) => {}
            Ok(true) => buzon.enviar(Evento::Servidores(Noticia::Cortado)),
            Err(e) => undaload_sistema::diario::anotar("servidores", e),
        }
    }
}

fn tocar(s: &State, toque: Toque) {
    if let Some(vigia) = &s.servidores.vigia {
        let _ = vigia.send(toque);
    }
}

/// La ventana pasa delante o detrás.
pub(crate) fn ventana(s: &State, delante: bool) {
    tocar(s, Toque::Ventana(delante));
}

/// Hay otra red: los de casa pueden estar ahora, o ya no.
pub(crate) fn otra_red(s: &State) {
    tocar(s, Toque::Red);
}

/// Preguntar ya a todos.
pub fn preguntar_ya(s: &mut State) {
    for x in &mut s.servidores.suyos {
        if x.como != Como::Listo {
            x.como = Como::Preguntando;
        }
    }
    tocar(s, Toque::Ahora);
}

/// Cómo se llama el servidor en el que está algo.
pub(crate) fn nombre_de<'a>(s: &'a State, ruta: &Path) -> Option<&'a str> {
    let id = de_que_servidor(ruta)?;
    let suyo = s.servidores.suyos.iter().find(|x| x.de.id == id)?;
    Some(&suyo.de.nombre)
}

/// Abre el cuadro para entrar en uno, y busca los que haya en la red.
pub fn anadir(s: &mut State) {
    abrir_cuadro(s, Entrada::nueva("", ""));
}

/// Vuelve a entrar en uno que ya no deja.
pub fn volver_a_entrar(s: &mut State, id: &str) {
    let suyo = s.servidores.suyos.iter().find(|x| x.de.id == id);
    if let Some(suyo) = suyo {
        let entrada = Entrada {
            vuelve: true,
            fiado: (suyo.de.huella.clone()).map(|h| (suyo.de.direccion.clone(), h)),
            ..Entrada::nueva(&suyo.de.direccion, &suyo.de.usuario_nombre)
        };
        abrir_cuadro(s, entrada);
    }
}

fn abrir_cuadro(s: &mut State, mut entrada: Entrada) {
    s.servidores.veces += 1;
    let vez = s.servidores.veces;
    entrada.vez = vez;
    let buscar = !entrada.vuelve;
    s.abrir(Dialogo::Biblioteca(Cuadro::Servidor(Box::new(entrada))));
    if buscar {
        let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
        s.entorno.lanzar(async move {
            let hallados = motores.buscar_servidores(BUSCANDO).await;
            buzon.enviar(Evento::Servidores(Noticia::Hallados(vez, hallados)));
        });
    }
}

/// El cuadro que hay delante, si es este.
pub(crate) fn entrada(s: &mut State) -> Option<&mut Entrada> {
    match &mut s.dialogo {
        Some(Dialogo::Biblioteca(Cuadro::Servidor(e))) => Some(e),
        _ => None,
    }
}

/// Se elige uno de los que hay en la red.
pub fn elegir(s: &mut State, hallado: &Hallado) {
    if let Some(e) = entrada(s) {
        e.direccion = TextEdit::new(&hallado.direccion);
        e.fallo = None;
    }
}

/// Entra con lo que se ha escrito. La contraseña se va con la petición, y lo que se guarda es el testigo.
pub fn entrar(s: &mut State) {
    let Some(e) = entrada(s).filter(|e| e.se_puede()) else {
        return;
    };
    e.entrando = true;
    e.fallo = None;
    let vez = e.vez;
    let (direccion, usuario) = (e.direccion.text.clone(), e.usuario.text.clone());
    let contrasena = std::mem::replace(&mut e.contrasena, TextEdit::new("").secure());
    e.certificado = None;
    let escrita = direccion.trim().to_owned();
    let fiado = (e.fiado.clone()).and_then(|(donde, huella)| (donde == escrita).then_some(huella));
    let (motores, buzon, llavero) = (s.entorno.motores(), s.entorno.buzon(), s.entorno.llavero());
    s.entorno.lanzar(async move {
        let entra = motores
            .entrar_en_servidor(&direccion, &usuario, &contrasena.text, fiado.as_deref())
            .await;
        if let Err(e) = &entra
            && let Some(Fallo::Certificado(cual)) = e.downcast_ref::<Fallo>()
        {
            let noticia = Noticia::PorConfiar(vez, (**cual).clone(), contrasena);
            buzon.enviar(Evento::Servidores(noticia));
            return;
        }
        drop(contrasena);
        let fin = async {
            let (servidor, testigo) = entra.map_err(undaload_engines::fallos::en_frase)?;
            let id = servidor.id.clone();
            let guardado = tokio::task::spawn_blocking(move || {
                llavero
                    .write_account(LLAVERO, &cuenta(&id), testigo.en_claro().as_bytes())
                    .ha_fallado("llavero")
            })
            .await;
            if guardado.unwrap_or(true) {
                // Sin guardarlo habría que entrar cada vez, y el servidor se quedaría con una sesión que no usa nadie.
                let _ = motores.quitar_servidor(&servidor.id).await;
                return Err(t!("No se ha podido guardar en el Llavero").to_owned());
            }
            Ok(servidor)
        }
        .await;
        buzon.enviar(Evento::Servidores(Noticia::Dentro(vez, fin)));
    });
}

/// La persona dice que el certificado es el suyo: se entra con él, y desde ahí no vale otro.
pub fn confiar_y_entrar(s: &mut State) {
    let Some(e) = entrada(s) else { return };
    let Some(huella) = e.por_confiar().map(|c| c.huella.clone()) else {
        return;
    };
    e.fiado = Some((e.direccion.text.trim().to_owned(), huella));
    e.certificado = None;
    entrar(s);
}

/// Enseña el certificado de uno en el que ya se había entrado.
pub fn ver_el_certificado(s: &mut State, id: &str) {
    let suyo = s.servidores.suyos.iter().find(|x| x.de.id == id);
    if let Some(cual) = suyo.and_then(|x| x.certificado.clone()) {
        s.abrir(Dialogo::Biblioteca(Cuadro::Certificado {
            servidor: id.to_owned(),
            cual,
        }));
    }
}

/// Desde ahora vale ese certificado y ningún otro. Sin ninguno, decide macOS.
fn fiarse(s: &mut State, id: &str, huella: Option<String>) -> bool {
    let hecho = (s.entorno.motores()).fiarse_del_servidor(id, huella.clone());
    if let Err(e) = hecho {
        let suyo = s.servidores.suyos.iter().find(|x| x.de.id == id);
        let suyo = suyo.map_or(t!("Servidores"), |x| &x.de.nombre);
        let de = Sujeto::llamado(suyo);
        s.avisar(Tono::Mal(de), undaload_engines::fallos::en_frase(e));
        return false;
    }
    if let Some(suyo) = s.servidores.suyos.iter_mut().find(|x| x.de.id == id) {
        suyo.de.huella = huella;
        suyo.como = Como::Preguntando;
        suyo.certificado = None;
    }
    preguntar_ya(s);
    true
}

/// Lo que se responde en el cuadro del certificado.
pub fn confiar(s: &mut State) {
    let Some(Dialogo::Biblioteca(Cuadro::Certificado { servidor, cual })) = &s.dialogo else {
        return;
    };
    let (id, huella) = (servidor.clone(), cual.huella.clone());
    s.dialogo = None;
    if fiarse(s, &id, Some(huella)) {
        s.avisar(
            Tono::Bien,
            t!("Hecho. Desde ahora solo vale ese certificado; se cambia en Ajustes, en la Biblioteca"),
        );
    }
}

/// Se arrepiente: el certificado vuelve a tener que valerle a macOS.
pub fn dejar_de_confiar(s: &mut State, id: &str) {
    if fiarse(s, id, None) {
        s.avisar(
            Tono::Bien,
            t!("Ya no te fías de su certificado. Si a macOS no le vale, se te volverá a preguntar"),
        );
    }
}

/// Lo que hay que saber de un certificado antes de darlo por bueno.
pub fn por_que_no_vale(c: &Certificado) -> String {
    let donde = &c.donde;
    match c.pega {
        Pega::Desconocido => tf!(
            "Nadie de quien se fíe macOS responde por el certificado de {donde}. Es lo normal si se lo ha hecho el propio servidor."
        ),
        Pega::Caducado => tf!("El certificado de {donde} ha caducado."),
        Pega::OtroNombre => tf!("El certificado de {donde} es de otra dirección."),
        Pega::HaCambiado => tf!(
            "{donde} enseña otro certificado, y no el que dijiste que era el tuyo. Si no lo has cambiado tú, no sigas: puede ser otro aparato haciéndose pasar por él."
        ),
    }
}

/// Deja de usar uno. Lo que se ha visto de él sigue visto.
pub fn quitar(s: &mut State, id: &str) {
    if s.viendo
        .as_ref()
        .is_some_and(|v| de_que_servidor(&v.ruta) == Some(id))
    {
        crate::reproduccion::cerrar(s);
    }
    s.servidores.suyos.retain(|x| x.de.id != id);
    let (motores, buzon, llavero, id) = (
        s.entorno.motores(),
        s.entorno.buzon(),
        s.entorno.llavero(),
        id.to_owned(),
    );
    s.entorno.lanzar(async move {
        let fin = motores
            .quitar_servidor(&id)
            .await
            .map_err(undaload_engines::fallos::en_frase);
        let _ = tokio::task::spawn_blocking(move || {
            let _ = llavero
                .delete_account(LLAVERO, &cuenta(&id))
                .ha_fallado("llavero");
        })
        .await;
        buzon.enviar(Evento::Servidores(Noticia::Quitado(fin)));
    });
}

fn releer(s: &State) {
    if let Some(obrero) = &s.biblioteca.obrero {
        obrero.releer();
    }
}

pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Repasado(id, fin) => repasado(s, &id, fin),
        Noticia::Hallados(vez, hallados) => {
            if let Some(e) = entrada(s).filter(|e| e.vez == vez) {
                // Con uno solo no hay nada que elegir.
                if let ([uno], true) = (&hallados[..], e.direccion.text.is_empty()) {
                    e.direccion = TextEdit::new(&uno.direccion);
                }
                e.hallados = Some(hallados);
            }
        }
        Noticia::Dentro(vez, Ok(servidor)) => {
            if entrada(s).is_some_and(|e| e.vez == vez) {
                s.dialogo = None;
            }
            s.avisar_de(
                Tono::Bien,
                t!("Ya está. Lo suyo irá saliendo en la Biblioteca"),
                &servidor.nombre,
            );
            let suyos = &mut s.servidores.suyos;
            suyos.retain(|x| x.de.id != servidor.id);
            suyos.push(Suyo {
                de: servidor,
                ..Suyo::default()
            });
            if s.servidores.vigia.is_some() {
                preguntar_ya(s);
            } else {
                vigilar(s);
            }
        }
        Noticia::Dentro(vez, Err(motivo)) => {
            if let Some(e) = entrada(s).filter(|e| e.vez == vez) {
                e.entrando = false;
                e.fallo = Some(motivo);
            } else {
                s.avisar(Tono::Mal(Sujeto::llamado(t!("Servidores"))), motivo);
            }
        }
        Noticia::PorConfiar(vez, cual, contrasena) => {
            if let Some(e) = entrada(s).filter(|e| e.vez == vez) {
                e.entrando = false;
                e.contrasena = contrasena;
                e.certificado = Some((e.direccion.text.trim().to_owned(), cual));
            }
        }
        // No se avisa: si ha sido un momento, en un momento estará otra vez.
        Noticia::Cortado => tocar(s, Toque::Ahora),
        Noticia::Quitado(fin) => {
            if let Err(motivo) = fin {
                s.avisar(Tono::Mal(Sujeto::llamado(t!("Servidores"))), motivo);
            }
            releer(s);
        }
    }
}

fn repasado(s: &mut State, id: &str, fin: Result<Repaso, Fallo>) {
    let Some(suyo) = s.servidores.suyos.iter_mut().find(|x| x.de.id == id) else {
        return;
    };
    let antes = suyo.como;
    match fin {
        Ok(repaso) => {
            suyo.como = Como::Listo;
            suyo.cosas = repaso.cuantas;
            suyo.certificado = None;
            traer_lo_visto(s, repaso.vistas);
            if repaso.cambia || antes != Como::Listo {
                releer(s);
            }
        }
        Err(e) => {
            suyo.como = match e {
                Fallo::SinPermiso => Como::SinPermiso,
                Fallo::NoContesta => Como::NoContesta,
                Fallo::Anulado => Como::Anulado,
                Fallo::Certificado(cual) => {
                    suyo.certificado = Some(*cual);
                    Como::Certificado
                }
                Fallo::Otro(motivo) => {
                    undaload_sistema::diario::anotar("servidores", motivo);
                    if antes == Como::Listo {
                        return;
                    }
                    Como::NoContesta
                }
            };
            let nombre = suyo.de.nombre.clone();
            // Se dice una vez, y solo lo que tiene que arreglar la persona.
            if suyo.como == Como::SinPermiso && antes != Como::SinPermiso {
                s.avisar(
                    Tono::Mal(Sujeto::llamado(&nombre)),
                    t!("Pide volver a entrar. Hazlo en Ajustes, en la Biblioteca"),
                );
            } else if suyo.como == Como::Anulado && antes != Como::Anulado {
                s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), *ANULADO);
            }
            let certificado = s.servidores.suyos.iter().find(|x| x.de.id == id);
            let certificado = certificado.filter(|x| x.como == Como::Certificado);
            if let Some(c) = certificado.and_then(|x| x.certificado.as_ref())
                && antes != Como::Certificado
            {
                let dicho = if c.pega == Pega::HaCambiado {
                    t!(
                        "Enseña otro certificado y no se le ha dicho nada. Míralo en Ajustes, en la Biblioteca"
                    )
                } else {
                    t!("Su certificado no vale. Míralo en Ajustes, en la Biblioteca")
                };
                s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), dicho);
            }
            if antes == Como::Listo {
                releer(s);
            }
        }
    }
}

/// Lo visto en otro aparato pasa a constar aquí. Manda lo último que se hizo, sea donde sea.
fn traer_lo_visto(s: &mut State, vistas: Vec<(Pieza, Option<Marca>)>) {
    let mut marcas = Vec::new();
    let mut sitios = Vec::new();
    let mut vistas = vistas;
    // De una serie se recuerda el último que se vio: que sea el último de verdad.
    vistas.sort_by_key(|(p, _)| p.marca.cuando);
    for (p, antes) in vistas {
        // De lo que se está viendo aquí se sabe más que él.
        if s.viendo.as_ref().is_some_and(|v| v.ruta == p.ruta) {
            continue;
        }
        let id = format!("{SUYO}{}", p.ruta.display());
        let clave = continuar::clave_de_visto(&id, &p.ruta);
        let dicho = s.vistos.dicho(&clave);
        let (ya, cuando) = dicho.map_or((false, 0), |v| (v.visto, v.cuando));
        let deja = antes.is_some_and(|a| a.visto) && !p.marca.visto;
        let nueva = if p.marca.visto {
            !ya && (dicho.is_none() || p.marca.cuando > cuando)
        } else {
            deja && ya
        };
        if nueva {
            let visto = Visto {
                visto: p.marca.visto,
                cuando: if p.marca.visto { p.marca.cuando } else { 0 },
                titulo: s.titulo_de_archivo(&id, &p.ruta, &[]),
                ruta: p.ruta.clone(),
                descarga: None,
                adulto: continuar::es_adulta(s, &id, &p.ruta),
            };
            marcas.push((clave, Some(visto)));
        }
        let indice = indice_en_su_carpeta(&p.ruta);
        let llave = (id, indice);
        let retraso = s.por_donde_iba.get(&llave).map_or(0.0, |v| v.retraso);
        let vista = Vista {
            segundo: p.marca.segundo,
            retraso,
        };
        s.por_donde_iba.insert(llave.clone(), vista);
        sitios.push((llave, vista));
        if p.marca.cuando > 0 {
            continuar::visto_en_otro(s, &p);
        }
    }
    vistos::poner(s, marcas);
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || {
        for ((id, indice), vista) in sitios {
            let _ = almacen
                .guardar_vista(&id, indice, vista, almacen.siguiente_orden())
                .ha_fallado("servidores");
        }
    });
}

/// Cuenta algo de lo que se está viendo, si es de un servidor.
pub(crate) fn contar(s: &State, ruta: &Path, aviso: Aviso) {
    if es_de_servidor(ruta)
        && let Some(cartero) = &s.servidores.cartero
    {
        let _ = cartero.send((ruta.to_owned(), aviso));
    }
}

/// Lo que se marca aquí, también la copia que hay en el Mac de algo que está en un servidor, consta en él.
pub(crate) fn contar_marcas(s: &State, cambian: &[(String, bool)]) {
    if s.servidores.suyos.is_empty() || cambian.is_empty() {
        return;
    }
    for f in s.biblioteca.fichas.iter().filter(|f| f.de_servidor()) {
        let id = format!("{SUYO}{}", f.e.ruta.display());
        let clave = continuar::clave_de_visto(&id, &f.e.ruta);
        if let Some((_, visto)) = cambian.iter().find(|(c, _)| *c == clave) {
            contar(s, &f.e.ruta, Aviso::Visto(*visto));
        }
    }
}

/// ¿Está en la Biblioteca, y su servidor contesta?
pub(crate) fn se_llega(s: &State, ruta: &Path) -> bool {
    s.biblioteca.fichas.iter().any(|f| f.e.ruta == ruta)
}

impl Ficha {
    /// ¿Está en un servidor de casa, y no en este Mac?
    pub fn de_servidor(&self) -> bool {
        es_de_servidor(&self.e.ruta)
    }
}

#[cfg(test)]
#[path = "../../undaload-engines/src/servidores/de_mentira.rs"]
mod de_mentira;
#[cfg(test)]
mod tests;
