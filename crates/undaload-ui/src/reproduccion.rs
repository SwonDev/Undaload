//! Ver una descarga dentro de la ventana, aunque aún esté bajando.
//!
//! [`ver`] pide el archivo a los motores, que son quienes niegan lo que tiene malware, y abre el
//! reproductor en su propio proceso. Si en este Mac no se puede incrustar, se abre mpv en su
//! ventana sin que haya que elegir nada. Todo lo que ocupa vive en [`Viendo`]: al cerrarlo, cambiar
//! de vídeo o quitar la descarga se sueltan el proceso, el servidor y la memoria gráfica.

pub mod ajenos;
pub(crate) mod antes;
pub mod arreglar;
pub mod aspecto;
pub mod capitulos;
pub mod captura;
pub mod ceder;
pub(crate) mod centro;
pub mod cine;
mod como;
mod desfase;
pub mod detras;
mod elegir;
pub(crate) mod encadenar;
mod enlinea;
mod flotante;
mod guardar;
mod idiomas;
mod mando;
pub mod mandos;
pub mod medidas;
mod montajes;
pub mod oido;
pub mod otras;
pub mod previa;
pub mod repetir;
pub mod revelado;
pub mod rueda;
pub mod salidas;
pub mod saltos;
mod seguir;
mod servidor;
mod subtitulos;
pub mod tecnica;
pub(crate) mod tele;
pub mod traer;
pub mod tramos;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::Duration;

use rune::{Key, KeyEvent, Live, LiveText, NativeSurface, Tx};
use tokio::sync::oneshot;
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_engines::detalle::Archivo;
use undaload_engines::disco::{self, Disco};
use undaload_engines::emision::Emision;
use undaload_engines::formatos::{self, Familia};
use undaload_engines::para_tele::{self, Encargo, Flujo, Para, ParaTele};
use undaload_engines::store::Vista;
use undaload_engines::video::EnLinea;
use undaload_reproductor::tele::{Jugador, Selector};
use undaload_reproductor::{
    Capitulo, Lanzador, LuzDelVideo, Medidas, Montaje, Orden, Pista, Reproductor, Suceso, Tipo,
    VOLUMEN_MAXIMO, Voces,
};
use undaload_sources::SourceKind;

use crate::descarga::{self, Acceso, acceso};
use crate::errores::Sujeto;
use crate::formato;
use crate::mios::{self, DeOtro};
use crate::runtime::{Evento, preferir};
use crate::sistema::Desvelo;
use crate::state::{Luego, State, Tono, Verificacion};
pub use centro::{EnElCentro, recibir_mando};
pub(crate) use como::empezar as leer_como_se_ven;
pub use como::{Como, VELOCIDADES, poner_velocidad, tamano, velocidad, velocidad_escrita, volumen};
use como::{Subtitulado, de_la_obra, mover_velocidad, recordar, senas};
use desfase::vigilar_salida;
pub use desfase::{PASO_DESFASE, Salida, Salidas, desfase, desfase_escrito, mover_desfase};
pub use elegir::{
    Clase, PorAbrir, SUYO, que_ver, seguir_archivo, seguir_suyo, ver_archivo, ver_de_descarga,
    ver_descarga, ver_en_otra, ver_en_segundo, ver_hecho, ver_suyo,
};
pub(crate) use elegir::{indice_en_su_carpeta, recibir_archivos};
pub(crate) use enlinea::EPISODIO;
pub use enlinea::{Directo, EN_LINEA, EnVuelo, Publicacion, no_esperar, ver_en_linea};
pub(crate) use enlinea::{
    al_apagar_privada, al_encender_privada, bajar, recibir_tramo, se_tiene, seguir_en_linea,
    ver_de_una_ficha,
};
pub(crate) use flotante::de_muestra as sacar_de_muestra;
pub use flotante::{
    Esquina, Flotante, LADO as LADO_FLOTANTE, Marco, alternar as alternar_flotante, apuntar_a,
    en_la_ventana, sacar, se_puede_sacar, volver,
};
pub(crate) use flotante::{MINIMO as FLOTANTE_MINIMO, despertador_de_la_imagen, iman};
use flotante::{cuadrar, recoger};
pub use idiomas::{Mios, idioma_en_frase, nombradas, nombre_de_idioma, para_buscar};
pub use mandos::salto;
use seguir::apuntar;
pub use seguir::{
    Siguiente, al_salir, desde_el_principio, seguir, seguir_por_aqui, ver_anterior, ver_siguiente,
};
pub(crate) use seguir::{Trozo, es_muestra, natural};
pub use subtitulos::{
    PASO_LARGO, PASO_RETRASO, PASO_TAMANO, Suelto, TAMANOS, cambiar_tamano, mover_subtitulos,
    recibir_suelto, retraso_escrito,
};
use subtitulos::{Subtitulos, subtitulos_de, vigilar};
pub use tele::{
    Aparato, Buscando, CON_VPN, Corte, Nombre, abrir_panel_tele, buscar_teles, dar_permiso,
    elegir_tele, no_salen_los_subtitulos, no_se_ve_bien, nombre as nombre_de_tele, por_que_no,
    recibir_teles, reintentar_tele, seguir_aqui, sonido,
};
pub(crate) use tele::{despedir_la_tele, dicho_al_asistente};

/// Un salto que tarda más que esto se dice: la imagen de antes, quieta, parece colgada.
const SE_NOTA: Duration = Duration::from_millis(300);
/// Lo que se espera al soltar que no ha llegado.
const SIN_SOLTAR: Duration = Duration::from_millis(250);
/// Segundos sin mover el puntero hasta que se esconden los controles.
const SIN_TOCAR: f64 = 2.6;
/// Lo que se espera a que la ventana deje de cambiar de tamaño antes de pintar al nuevo.
const ASENTADA: f64 = 0.12;
/// Cada cuánto se mira cómo va lo que se ve en la tele.
const MIRADA_TELE: f64 = 0.25;
/// Al cambiar de trozo la tele se desconecta un momento: hasta aquí no se da por terminado.
const GRACIA_TELE: f64 = 6.0;
/// Lo que se espera a que se deje de tocar antes de volver a preparar lo de la tele.
const CALMA_TELE: f64 = 1.2;
/// Lo que dura a la vista un letrero.
const LETRERO: f64 = 1.6;

/// ¿Se ve?
pub(crate) fn es_video(ruta: &Path) -> bool {
    formatos::de(ruta).is_some_and(|f| f.familia == Familia::Video)
}

/// ¿Se oye?
pub(crate) fn es_audio(ruta: &Path) -> bool {
    formatos::de(ruta).is_some_and(|f| f.familia == Familia::Musica)
}

pub(crate) fn es_de(ruta: &Path, extensiones: &[&str]) -> bool {
    ruta.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensiones.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Cómo se ofrece abrir un archivo, si se puede: un vídeo se ve y un audio se escucha.
pub fn invitacion(ruta: &Path) -> Option<&'static str> {
    Clase::de(ruta).map(|clase| match clase {
        Clase::Video => t!("Ver ahora"),
        Clase::Audio => t!("Escuchar"),
    })
}

/// Lo que hace falta para verlo. Al soltarlo, deja de servirse.
#[derive(Debug)]
pub struct Material {
    emision: Emision,
    /// Lo que la va trayendo, si es algo que no está en el disco. Se suelta con ella.
    enlinea: Option<Box<EnLinea>>,
    /// Y su sonido, si su web lo da aparte.
    sonido_en_linea: Option<Emision>,
    subtitulos: Vec<(Emision, Subtitulos)>,
    /// El sonido de otros archivos.
    sonidos: Vec<ajenos::Sonido>,
    vista: Vista,
    /// El disco del que es, si es de uno: se lee entero, y no este archivo suelto.
    disco: Option<Disco>,
    /// Puede ser un Dolby Vision perfil 5, o no se sabe todavía: de lo que llega de una web no se sabe hasta abrirlo.
    dolby: bool,
}

/// En qué punto está.
#[derive(Clone, Debug, PartialEq)]
pub enum Fase {
    /// Pidiendo el archivo o arrancando.
    Abriendo,
    /// macOS está revisando el reproductor, que es nuevo; cuánto lleva, de 0 a 1.
    Revisando(f32),
    /// La app aún está instalando el reproductor; al acabar, sigue sola.
    Instalando,
    /// Se está viendo.
    Abierto,
    /// No se puede ver, y por qué.
    Fallo(String),
}

/// Quién tiene que contestar para que se vea algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quien {
    /// macOS, que revisa el reproductor la primera vez.
    Mac,
    /// El proceso del reproductor.
    Reproductor,
}

/// Lo que se espera a que el reproductor diga que está. Si macOS no lo ha revisado antes, cargarlo pasa de
/// veinte segundos.
const SIN_CONTESTAR: Duration = Duration::from_secs(60);

/// Qué lista está desplegada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lista {
    /// Pistas de sonido.
    Audio,
    /// Subtítulos.
    Subtitulos,
    /// A qué velocidad se ve.
    Velocidad,
}

/// En qué punto está el envío a la tele.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaseTele {
    /// Dejando el archivo como lo admite la tele.
    Preparando,
    /// Listo: falta elegir cuál.
    Eligiendo,
    /// Se ve en ella.
    Viendose,
}

/// El envío a la tele. Al soltarlo, la red de casa deja de tener acceso.
#[derive(Debug)]
pub struct EnTele {
    /// En qué punto está.
    pub fase: FaseTele,
    /// Con las de Apple, el reproductor del sistema y su botón; faltan en las escenas.
    pub sistema: Option<(Selector, Jugador)>,
    /// Con las demás, la elegida.
    pub aparato: Option<Aparato>,
    lista: Option<ParaTele>,
    sonaba: bool,
    mirado: f64,
    ausente_desde: Option<f64>,
    /// Faltan por poner los subtítulos que lleva.
    por_poner: bool,
    /// Llevaba subtítulos que no se han podido enviar.
    pub sin_subtitulos: bool,
    /// Irán cuando el archivo haya bajado entero.
    pub subtitulos_luego: bool,
    /// Sacarlos del archivo tarda demasiado.
    pub subtitulos_lentos: bool,
    /// Ha cambiado algo de lo que se envía.
    rehacer: bool,
    rehacer_desde: Option<f64>,
    /// Lo último que se ha mandado preparar: si llega algo anterior, no vale.
    preparacion: u64,
}

impl EnTele {
    /// Un envío sin nada detrás, para las escenas.
    pub(crate) fn de_muestra(fase: FaseTele) -> Self {
        Self {
            fase,
            sistema: None,
            aparato: None,
            lista: None,
            sonaba: false,
            mirado: 0.0,
            ausente_desde: None,
            por_poner: false,
            sin_subtitulos: false,
            subtitulos_luego: false,
            subtitulos_lentos: false,
            rehacer: false,
            rehacer_desde: None,
            preparacion: 0,
        }
    }
}

/// Lo que se está viendo.
#[derive(Debug)]
pub struct Viendo {
    numero: u64,
    /// Descarga a la que pertenece.
    pub id: String,
    /// Archivo dentro de ella.
    pub indice: usize,
    /// Su ruta, como la da el motor.
    pub(crate) ruta: PathBuf,
    /// Con qué se recuerda la obra.
    pub(crate) obra: String,
    /// Título visible.
    pub titulo: String,
    /// En qué punto está.
    pub fase: Fase,
    /// Es un audio: no hay imagen que esperar.
    pub de_audio: bool,
    /// Es el principio de algo que no se ha bajado: vive en memoria y no se apunta como visto.
    pub(crate) es_un_trozo: bool,
    /// Se estaba viendo cuando se apagó la búsqueda privada: sigue sin apuntarse.
    pub(crate) en_privado: bool,
    /// Es un sonido de un libro: no tapa la ventana, que sus mandos están en la página.
    pub(crate) en_su_pagina: bool,
    material: Option<Material>,
    /// Lo que se sabe de ella si se ve sin haberla descargado.
    pub en_linea: Option<EnVuelo>,
    /// El proceso que lo decodifica.
    pub reproductor: Option<Reproductor>,
    /// La capa de lo que se ve, si es HDR.
    pub luz: LuzDelVideo,
    /// Un fotograma fijo, para las escenas.
    pub muestra: Option<NativeSurface>,
    listo: bool,
    /// Contesta, pero lleva un buen rato abriendo el archivo.
    pub tarda: bool,
    desde: f64,
    /// Cuánto dura, si se sabe.
    pub duracion: Option<f64>,
    tiempo: f64,
    /// Lo que hay en la descarga.
    pub(crate) archivos: Vec<Archivo>,
    /// Lo que va después en ella.
    pub siguiente: Option<Siguiente>,
    /// El episodio de antes.
    pub anterior: Option<Siguiente>,
    /// Segundo por el que se ofrece seguir.
    pub ofrece: Option<f64>,
    apuntado: f64,
    /// Se vuelve a abrir tras un fallo: sigue sin preguntar.
    reanuda: bool,
    /// Segundos que se retrasan los subtítulos.
    pub retraso: f64,
    /// Al soltarlo se deja de mirar si llegan subtítulos.
    vigia: Option<oneshot::Sender<()>>,
    /// Lo que se dice un momento sobre la imagen, y hasta cuándo.
    letrero: Option<(String, Option<f64>)>,
    /// En pausa.
    pub pausa: bool,
    /// Parado porque faltan datos.
    pub esperando: bool,
    /// Desde cuándo va a otro segundo sin que haya llegado su imagen.
    saltando: Option<std::time::Instant>,
    /// Tarda lo bastante para decirlo: si no, parece colgado.
    pub tarda_en_saltar: bool,
    /// Los segundos que su web pide esperar.
    calma: Option<u64>,
    /// Se arrastra la barra sin ningún botón apretado: desde cuándo y por qué segundo iba.
    sin_apretar: Option<(std::time::Instant, f64)>,
    /// El soltar no llegó y ya se ha dado por hecho: lo que diga ese arrastre no cuenta.
    soltada: bool,
    /// Ha llegado al final.
    pub acabado: bool,
    /// Sin sonido.
    pub silencio: bool,
    /// Pistas que trae.
    pub pistas: Vec<Pista>,
    /// Capítulos que trae.
    pub capitulos: Vec<Capitulo>,
    /// Los títulos del disco, o los montajes que trae el archivo, si hay más de uno.
    pub montajes: Vec<Montaje>,
    /// Cuál se ve.
    pub montaje: Option<i64>,
    /// Se ve el menú del disco: las flechas son suyas.
    pub en_el_menu: bool,
    /// Cuál es de la cola, si suena.
    pub(crate) tema: Option<u64>,
    subtitulos_decididos: bool,
    segundos_decididos: bool,
    sonido_decidido: bool,
    /// Los subtítulos y el sonido que había antes de ponerlos o quitarlos de un toque: es a lo que se vuelve.
    subtitulos_de_antes: Option<i64>,
    sonido_de_antes: Option<i64>,
    /// Lo que se repite.
    pub repite: repetir::Repite,
    /// Lo que se puede saltar.
    pub tramos: tramos::Tramos,
    /// Lo que se hará con la copia que se ha pedido.
    captura: Option<captura::Para>,
    /// Se le está contando a su servidor de casa.
    contado: bool,
    /// La imagen ya se ve como se dejó.
    revelada: bool,
    /// Los datos técnicos de ahora mismo, si se están mirando.
    pub medidas: Option<Box<Medidas>>,
    /// A cuántas veces su velocidad se ve.
    velocidad: f64,
    /// El envío a la tele, si se ha pedido.
    pub tele: Option<EnTele>,
    /// El panel de la tele está a la vista.
    pub panel_tele: bool,
    /// Se pidió para la tele: su panel se abre en cuanto se sabe qué trae.
    pub(crate) a_la_tele: bool,
    /// Sigue por donde iba sin preguntar.
    pub(crate) de_corrido: bool,
    /// Lo anterior se veía en esta: esto también, en cuanto se sepa qué trae.
    pub(crate) sigue_en: Option<undaload_engines::tele::Tele>,
    /// La lista de teles, mientras está abierta.
    pub busca: Option<Buscando>,
    /// Con qué palabras se pidió, si fue hablando: entonces no hace falta señalarla.
    pub(crate) pedida: Option<String>,
    /// La tele ha dejado de estar.
    pub corte: Option<Corte>,
    /// Segundo al que se está arrastrando.
    pub arrastre: Option<f64>,
    /// Se le están sacando los subtítulos del sonido.
    pub oido: Option<oido::Oyendo>,
    /// La copia arreglada que se le está haciendo, si no se abre.
    pub arreglo: arreglar::Arreglo,
    /// De dónde se ha saltado, para poder volver.
    saltos: saltos::Saltos,
    /// Se abre por donde se iba en otro Mac de la persona.
    pub de_otro: Option<DeOtro>,
    /// Se ha vuelto a empezar queriendo.
    de_cero: bool,
    /// Lo que se enseña al pasar por la barra de tiempo.
    pub previa: previa::Previa,
    /// Lista desplegada.
    pub lista: Option<Lista>,
    /// Los controles se ven.
    pub controles: bool,
    /// Lo mismo, para la vista. Con la opacidad a cero Rune también los quita del árbol de accesibilidad, y quien
    /// usa VoiceOver no llegaría a ellos; así se apagan sin irse.
    pub(crate) velo: Live<f32>,
    /// Dónde estaba el teclado, o el cursor de VoiceOver, en el último latido; nada hasta el primero.
    foco: Option<Option<String>>,
    /// Se ha movido desde que se abrió: antes está donde lo deje la ventana.
    foco_movido: bool,
    /// Algo se ha movido desde el último latido.
    pub movido: Cell<bool>,
    quieto_desde: f64,
    /// Puntos que ocupa la imagen; los fija la vista.
    pub hueco: Cell<[f32; 2]>,
    pedido: (u32, u32),
    cambia: Option<((u32, u32), f64)>,
    /// Ha cambiado de ventana: hay que volver a mirar su tamaño.
    recolocar: bool,
    /// Ancho entre alto de la imagen, cuando se sabe.
    pub proporcion: Option<f64>,
    /// Puntos que mide la barra de tiempo; los fija la vista.
    pub barra: Cell<f32>,
    /// Se ve a pantalla completa; lo fija la vista.
    pub entera: Cell<bool>,
    pub(crate) ampliada: bool,
    /// Tiempo visto y lo que queda, o lo que dura, escritos.
    pub reloj: [LiveText; 2],
    /// Lo que ocupan los controles desde el borde de abajo de la imagen, en puntos. Lo mide la vista.
    pub(crate) tapa: Cell<f32>,
    /// Lo que se le ha dicho al reproductor que tapan, de 0 a 1; nada si aún no se le ha dicho.
    apartado: Option<f32>,
    /// El segundo es lo que dura.
    pub(crate) dice_lo_que_dura: Cell<bool>,
    /// Segundo que se ve, para quien usa un lector de pantalla.
    pub segundo: Live<f32>,
    /// Parte vista de la barra.
    pub visto: Live<f32>,
    /// Parte ya leída de la barra.
    pub leido: Live<f32>,
    /// Dónde va el tirador.
    pub tirador: Live<[f32; 2]>,
    vela: Desvelo,
    /// Mientras una tele pide a este Mac lo que enseña, la pantalla puede apagarse y él no.
    vela_tele: Desvelo,
    /// Lo que se le ha mandado al reproductor.
    #[cfg(test)]
    ordenes: Option<std::rc::Rc<std::cell::RefCell<Vec<Orden>>>>,
}

impl Viendo {
    /// Va en la cola de la música, con su barra y su pantalla. El audio de una publicación no: se oye como se
    /// ve un vídeo, y es ahí donde están sus controles.
    pub(crate) fn es_musica(&self) -> bool {
        self.de_audio && self.en_linea.is_none() && !self.es_un_trozo
    }

    /// Recién pedido, sin nada abierto todavía.
    pub fn nuevo(numero: u64, id: &str, indice: usize, ruta: &Path) -> Self {
        let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
        Self {
            numero,
            id: id.to_owned(),
            indice,
            ruta: ruta.to_owned(),
            obra: crate::continuar::identificar(ruta).obra(id),
            titulo: crate::obra::de_descarga(id, &nombre, None),
            fase: Fase::Abriendo,
            de_audio: es_audio(ruta),
            es_un_trozo: false,
            en_privado: false,
            en_su_pagina: false,
            material: None,
            en_linea: None,
            reproductor: None,
            luz: LuzDelVideo::default(),
            muestra: None,
            listo: false,
            tarda: false,
            desde: 0.0,
            duracion: None,
            tiempo: 0.0,
            archivos: Vec::new(),
            siguiente: None,
            anterior: None,
            ofrece: None,
            apuntado: 0.0,
            reanuda: false,
            retraso: 0.0,
            vigia: None,
            letrero: None,
            pausa: false,
            esperando: false,
            saltando: None,
            tarda_en_saltar: false,
            calma: None,
            sin_apretar: None,
            soltada: false,
            acabado: false,
            contado: false,
            silencio: false,
            pistas: Vec::new(),
            capitulos: Vec::new(),
            montajes: Vec::new(),
            montaje: None,
            en_el_menu: false,
            tema: None,
            subtitulos_decididos: false,
            segundos_decididos: false,
            sonido_decidido: false,
            subtitulos_de_antes: None,
            sonido_de_antes: None,
            repite: repetir::Repite::No,
            captura: None,
            revelada: false,
            tramos: tramos::Tramos::default(),
            medidas: None,
            velocidad: 1.0,
            tele: None,
            panel_tele: false,
            a_la_tele: false,
            de_corrido: false,
            sigue_en: None,
            busca: None,
            pedida: None,
            corte: None,
            arrastre: None,
            oido: None,
            arreglo: arreglar::Arreglo::No,
            saltos: saltos::Saltos::default(),
            de_otro: None,
            de_cero: false,
            previa: previa::Previa::default(),
            lista: None,
            controles: true,
            velo: Live::new(1.0),
            foco: None,
            foco_movido: false,
            movido: Cell::new(true),
            quieto_desde: 0.0,
            hueco: Cell::new([0.0; 2]),
            pedido: (0, 0),
            cambia: None,
            recolocar: false,
            proporcion: None,
            barra: Cell::new(0.0),
            entera: Cell::new(false),
            ampliada: false,
            reloj: [LiveText::new("0:00"), LiveText::new("")],
            tapa: Cell::new(0.0),
            apartado: None,
            dice_lo_que_dura: Cell::new(false),
            segundo: Live::new(0.0),
            visto: Live::new(0.0),
            leido: Live::new(0.0),
            tirador: Live::new([0.0; 2]),
            vela: Desvelo::default(),
            vela_tele: Desvelo::default(),
            #[cfg(test)]
            ordenes: None,
        }
    }

    /// Lo deja abierto en un segundo dado, sin nada detrás: para las escenas.
    pub(crate) fn mostrar(&mut self, segundo: f64, dura: f64, leido: f32) {
        self.fase = Fase::Abierto;
        self.tiempo = segundo;
        self.duracion = Some(dura);
        self.leido.set(leido);
        self.poner_reloj();
    }

    fn ordenar(&self, orden: Orden) {
        #[cfg(test)]
        if let Some(ordenes) = &self.ordenes {
            ordenes.borrow_mut().push(orden.clone());
        }
        if let Some(r) = &self.reproductor {
            r.ordenar(orden);
        }
    }

    /// Como si su proceso estuviera en marcha: apunta lo que se le manda.
    #[cfg(test)]
    pub(crate) fn de_prueba(&mut self) -> std::rc::Rc<std::cell::RefCell<Vec<Orden>>> {
        self.listo = true;
        self.escuchar_ordenes()
    }

    /// Ya se tiene lo que se va a ver.
    #[cfg(test)]
    pub(crate) fn ha_llegado(&self) -> bool {
        self.material.is_some()
    }

    #[cfg(test)]
    pub(crate) fn numero_de_prueba(&self) -> u64 {
        self.numero
    }

    #[cfg(test)]
    fn escuchar_ordenes(&mut self) -> std::rc::Rc<std::cell::RefCell<Vec<Orden>>> {
        self.ordenes.insert(std::rc::Rc::default()).clone()
    }

    /// Segundo que se enseña: el del arrastre mientras dura.
    pub fn ahora(&self) -> f64 {
        self.arrastre.unwrap_or(self.tiempo)
    }

    /// Segundo por el que va, se esté arrastrando la barra o no.
    pub fn segundo_de_verdad(&self) -> f64 {
        self.tiempo
    }

    /// Pistas de un tipo.
    pub fn de(&self, tipo: Tipo) -> impl Iterator<Item = &Pista> {
        self.pistas.iter().filter(move |p| p.tipo == tipo)
    }

    /// Hay vídeo, no solo sonido o una carátula.
    pub fn enviable(&self) -> bool {
        self.pistas
            .iter()
            .any(|p| p.puesta && p.tipo == Tipo::Imagen)
    }

    /// El disco que se ve, si es uno.
    pub(crate) fn disco(&self) -> Option<&Disco> {
        self.material.as_ref()?.disco.as_ref()
    }

    /// Hay imagen que enseñar, aunque sea una carátula.
    pub fn con_imagen(&self) -> bool {
        self.pistas
            .iter()
            .any(|p| p.puesta && matches!(p.tipo, Tipo::Imagen | Tipo::Caratula))
    }

    /// Apunta dónde empiezan los controles.
    pub(crate) fn medir_controles(&self, arriba: f32) {
        self.tapa.set((self.hueco.get()[1] - arriba).max(0.0));
    }

    /// Con los controles a la vista, los subtítulos se ponen encima; al irse, vuelven a su sitio.
    pub(crate) fn apartar_subtitulos(&mut self, controles: bool, de_golpe: bool) {
        /// Lo que queda entre la letra y los controles.
        const AIRE: f32 = 10.0;
        let (alto, tapa) = (self.hueco.get()[1], self.tapa.get());
        let hay = controles && tapa > 0.0 && alto > 1.0;
        let parte = if hay && self.con_imagen() && !self.en_la_tele() {
            ((tapa + AIRE) / alto).min(1.0)
        } else {
            0.0
        };
        // Un punto arriba o abajo no se ve.
        let igual = self.apartado.is_some_and(|a| (a - parte).abs() < 0.004);
        if self.fase != Fase::Abierto || igual || self.apartado.is_none() && parte == 0.0 {
            return;
        }
        self.apartado = Some(parte);
        self.ordenar(Orden::ApartarSubtitulos { parte, de_golpe });
    }

    /// Pone al día lo que se mueve sin volver a montar la pantalla.
    pub(crate) fn poner_reloj(&self) {
        let ahora = self.ahora();
        self.reloj[0].set(formato::reloj(ahora as u64));
        self.segundo.set(ahora as f32);
        let Some(dura) = self.duracion.filter(|d| *d > 0.0) else {
            return;
        };
        self.reloj[1].set(lo_que_queda(self.dice_lo_que_dura.get(), ahora, dura));
        let parte = (ahora / dura).clamp(0.0, 1.0) as f32;
        self.visto.set(parte);
        self.tirador.set([parte * self.barra.get(), 0.0]);
    }

    /// Al final de la barra, lo que dura o lo que queda.
    pub(crate) fn decir_lo_que_dura(&self, dura: bool) {
        if self.dice_lo_que_dura.replace(dura) != dura {
            self.poner_reloj();
        }
    }

    /// Dice algo un momento sobre la imagen.
    pub(crate) fn decir(&mut self, que: impl Into<String>) {
        self.letrero = Some((que.into(), None));
    }

    /// Lo quita a su hora y, la primera vez que lo ve, se lo cuenta a VoiceOver. Dice si se ha quitado.
    fn latir_letrero(&mut self, ahora: f64, tx: &mut Tx) -> bool {
        let Some((que, hasta)) = &mut self.letrero else {
            return false;
        };
        if hasta.is_none() {
            tx.announce(que.clone(), rune::LiveRegion::Polite);
        }
        let restan = *hasta.get_or_insert(ahora + LETRERO) - ahora;
        if restan > 0.0 {
            tx.wake_after(Duration::from_secs_f64(restan + 0.02));
            return false;
        }
        self.letrero = None;
        true
    }

    /// Lo que se está diciendo.
    pub fn letrero(&self) -> Option<&str> {
        self.letrero.as_ref().map(|(que, _)| que.as_str())
    }

    /// Lo que se envía a la tele ya no es lo que se ha elegido.
    fn rehacer_tele(&mut self) {
        if let Some(t) = &mut self.tele {
            t.rehacer = true;
        }
    }

    /// Se ha llegado a otro control con el teclado o con VoiceOver: cuenta como mover el puntero.
    fn cambia_el_foco(&mut self, tx: &Tx) -> bool {
        let ahora = tx.focused();
        if self.foco.as_ref().is_some_and(|f| f.as_deref() == ahora) {
            return false;
        }
        let antes = self.foco.replace(ahora.map(str::to_owned));
        self.foco_movido |= antes.is_some();
        ahora.is_some()
    }

    /// Se está en uno de los controles con el teclado: no se apagan, que el espacio pulsaría algo que no se ve.
    fn teclado_en_un_control(&self, tx: &Tx) -> bool {
        self.foco_movido && tx.focus_visible() && en_un_control(tx)
    }

    fn hacen_falta_controles(&self) -> bool {
        self.pausa
            || self.de_audio
            || self.fase != Fase::Abierto
            || self.arrastre.is_some()
            || self.lista.is_some()
            || self.tele.is_some()
            || self.panel_tele
            || self.corte.is_some()
            || self.ofrece.is_some()
            // Hasta que llegue la imagen no se van. No los saca: lo que se repite salta solo.
            || self.controles && self.saltando.is_some()
            || self.tarda_en_saltar
    }

    /// Para las escenas: un salto que tarda.
    pub(crate) fn muestra_de_un_salto(&mut self) {
        if let Some(e) = &mut self.en_linea {
            e.hacia = None;
        }
        self.pausa = false;
        self.saltando = std::time::Instant::now().checked_sub(SE_NOTA);
        self.tarda_en_saltar = true;
    }

    /// Va a otro segundo, y lo que se ve aún es lo de antes.
    #[must_use]
    pub fn saltando(&self) -> bool {
        self.saltando.is_some()
    }

    /// Mira si el salto tarda. Dice si hay que volver a pintar.
    fn mirar_el_salto(&mut self, tx: &mut Tx) -> bool {
        let falta = self.saltando.map(|d| SE_NOTA.saturating_sub(d.elapsed()));
        if let Some(falta) = falta {
            // Con lo que pide esperar su web, la cuenta va bajando.
            tx.wake_after(if falta.is_zero() {
                Duration::from_millis(500)
            } else {
                falta + Duration::from_millis(10)
            });
        }
        let tarda = falta.is_some_and(|f| f.is_zero());
        let enlinea = self.material.as_ref().and_then(|m| m.enlinea.as_ref());
        let calma = enlinea.filter(|_| tarda).and_then(|e| e.pide_esperar());
        (std::mem::replace(&mut self.tarda_en_saltar, tarda) != tarda)
            | (std::mem::replace(&mut self.calma, calma) != calma)
    }

    /// Mira si se ha dejado de apretar sin que nadie lo dijera: tras un clic muy corto en la barra, el soltar puede no
    /// llegar, y se quedaba pegada al puntero. Devuelve dónde se soltó.
    fn soltar_lo_perdido(&mut self, apretado: bool) -> Option<f64> {
        let Some(aqui) = self.arrastre.filter(|_| !apretado) else {
            self.sin_apretar = None;
            return None;
        };
        let (desde, donde) = *self
            .sin_apretar
            .get_or_insert_with(|| (std::time::Instant::now(), aqui));
        if desde.elapsed() < SIN_SOLTAR {
            return None;
        }
        self.sin_apretar = None;
        self.soltada = true;
        Some(donde)
    }

    /// Se ve en la tele y no aquí.
    pub fn en_la_tele(&self) -> bool {
        self.tele
            .as_ref()
            .is_some_and(|t| t.fase == FaseTele::Viendose)
    }

    fn jugador(&self) -> Option<&Jugador> {
        let t = self.tele.as_ref()?;
        (t.fase == FaseTele::Viendose).then_some(&t.sistema.as_ref()?.1)
    }
}

/// mpv en su propia ventana. Al soltarlo se cierra y deja de servirse.
#[derive(Debug)]
pub struct Aparte {
    /// Descarga a la que pertenece.
    pub id: String,
    /// De qué se habla si se cierra con un fallo.
    de: Sujeto,
    proceso: Child,
    _material: Material,
}

/// Con lo que sale mpv cuando se le para desde fuera.
const PARADO_DESDE_FUERA: i32 = 4;

impl Aparte {
    /// `None` mientras sigue abierto; al terminar, por qué si ha sido un fallo.
    fn terminado(&mut self) -> Option<Result<(), String>> {
        let fin = match self.proceso.try_wait() {
            Ok(None) => return None,
            Ok(Some(fin)) => fin,
            Err(e) => return Some(Err(undaload_engines::fallos::causa(&e))),
        };
        Some(match fin.code() {
            Some(0 | PARADO_DESDE_FUERA) => Ok(()),
            Some(codigo) => Err(tf!("error {codigo}")),
            None => Err(t!("se ha cortado de golpe").to_owned()),
        })
    }
}

impl Drop for Aparte {
    fn drop(&mut self) {
        let _ = self.proceso.kill();
        let _ = self.proceso.wait();
    }
}

/// ¿Encontró malware el análisis de esta descarga?
pub(crate) fn con_malware(s: &State, id: &str) -> bool {
    matches!(
        s.verificaciones.get(id),
        Some(Verificacion::Hecha(r)) if !(r.aislados.is_empty() && r.sin_aislar.is_empty())
    )
}

/// Los colores de lo que se ve no van a salir bien. Se dice una vez por vídeo.
fn sin_sus_colores(s: &mut State) {
    let Some(v) = &s.viendo else { return };
    let ruta = v.ruta.clone();
    if s.cine.sin_sus_colores.insert(ruta) {
        decir_los_colores(s);
    }
}

pub(crate) fn decir_los_colores(s: &mut State) {
    s.poner_aviso(crate::errores::Aviso {
        texto: t!("Los colores de este vídeo pueden no verse como deberían").to_owned(),
        detalle: String::new(),
        tono: Tono::Ojo,
        hasta: None,
        lleva: None,
    });
}

/// Lo que hay que saber del análisis del archivo que se está viendo, si no ha acabado bien.
pub fn aviso_de_analisis(s: &State, id: &str, ruta: &Path) -> Option<&'static str> {
    if id.starts_with(EN_LINEA) {
        return Some(t!("Se ve sin descargarlo"));
    }
    if id.starts_with(SUYO) {
        return None;
    }
    match s.verificaciones.get(id) {
        _ if s.propias.contains(id) => None,
        Some(_)
            if s.fila_por_id(id)
                .is_some_and(|f| descarga::acceso_de(s, &f, ruta) == Acceso::Libre) =>
        {
            None
        }
        None => Some(t!("Se analizará al terminar de descargarse")),
        Some(Verificacion::Analizando) => Some(t!("Buscando malware")),
        Some(Verificacion::Fallo(_)) => Some(t!("No se pudo analizar")),
        Some(v) if !crate::vista::es_limpia(v) => Some(t!("El análisis no lo da por bueno")),
        Some(_) if crate::opinion::alerta(s, id) => {
            Some(t!("Undine ha visto algo raro en este archivo"))
        }
        Some(_) => None,
    }
}

/// Abre un archivo de la descarga que se está mirando.
pub fn ver(s: &mut State, indice: usize) {
    let Some(id) = s.descarga_abierta.clone() else {
        return;
    };
    let Some(Ok(detalle)) = &s.detalle else {
        return;
    };
    let archivos = detalle.archivos.clone();
    if let Some(a) = archivos.iter().find(|a| a.indice == indice) {
        let ruta = a.ruta.clone();
        abrir(s, &id, indice, &ruta, archivos);
    }
}

/// Lo que se trae de un audio y de un vídeo para probarlos desde su ficha.
const TROZO_DE_AUDIO: usize = 4 << 20;
const TROZO_DE_VIDEO: usize = 12 << 20;

/// Pone el principio de algo que está en su fuente, sin bajarlo entero, sin escribirlo en el disco y sin apuntarlo como
/// visto. Solo cuando lo pide la persona.
pub(crate) fn ver_un_trozo(
    s: &mut State,
    kind: SourceKind,
    pagina: Option<String>,
    url: String,
    titulo: String,
    de_audio: bool,
) {
    let Some(extension) = extension_de_un_trozo(&url, kind, de_audio) else {
        return s.avisar(Tono::Mal(Sujeto::llamado(&titulo)), *NO_HAY_TROZO);
    };
    recoger(s);
    cerrar(s);
    s.aparte = None;
    s.por_abrir = None;
    let numero = s.entorno.numero();
    let ruta = PathBuf::from(format!("trozo.{extension}"));
    let mut viendo = Viendo::nuevo(numero, &format!("trozo:{}", kind.id()), 0, &ruta);
    viendo.titulo = titulo;
    viendo.de_audio = de_audio;
    viendo.es_un_trozo = true;
    s.viendo = Some(viendo);
    s.foco = None;
    // En una app de prueba se queda abriéndose: no se sale a por nada.
    if s.entorno.mudo {
        return;
    }

    let (infra, motores, buzon) = (s.entorno.infra(), s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let tope = if de_audio {
            TROZO_DE_AUDIO
        } else {
            TROZO_DE_VIDEO
        };
        let material = async {
            let bytes = infra
                .trozo_de_ficha(kind, pagina.as_deref(), &url, tope)
                .await?;
            Some(Material {
                emision: motores.emitir_trozo(bytes, extension).await.ok()?,
                enlinea: None,
                sonido_en_linea: None,
                subtitulos: Vec::new(),
                sonidos: Vec::new(),
                vista: Vista::default(),
                disco: None,
                dolby: false,
            })
        };
        let material = material.await.ok_or_else(|| (*NO_HAY_TROZO).to_owned());
        buzon.enviar(Evento::Trozo(numero, material));
    });
}

/// Pone un vídeo o un sonido que va dentro de un libro, ya sacado a `ruta`, y dice con qué número. No se apunta como visto, y
/// la música que hubiera se queda en pausa por donde iba.
pub(crate) fn ver_del_libro(
    s: &mut State,
    ruta: &Path,
    subtitulos: &[PathBuf],
    titulo: String,
    de_audio: bool,
) -> u64 {
    crate::musica::ceder(s);
    recoger(s);
    cerrar(s);
    s.aparte = None;
    s.por_abrir = None;
    let numero = s.entorno.numero();
    let mut viendo = Viendo::nuevo(numero, "trozo:libro", 0, ruta);
    viendo.titulo = titulo;
    viendo.de_audio = de_audio;
    viendo.es_un_trozo = true;
    viendo.en_su_pagina = de_audio;
    s.viendo = Some(viendo);
    if !de_audio {
        s.foco = None;
    }
    // En una app de prueba se queda abriéndose.
    if s.entorno.mudo {
        return numero;
    }
    let rutas: Vec<PathBuf> = std::iter::once(ruta.to_owned())
        .chain(subtitulos.iter().cloned())
        .collect();
    let suyo = |(indice, ruta): (usize, &PathBuf)| Archivo {
        indice,
        ruta: ruta.clone(),
        tamano: 0,
        bajado: 0,
        elegido: true,
        prioritario: false,
        recuperable: None,
    };
    let archivos: Vec<Archivo> = rutas.iter().enumerate().map(suyo).collect();
    let letras = subtitulos_de(ruta, &archivos);
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let material = async {
            let emision = motores.emitir_archivo(&rutas[0]).await?;
            let dolby = quiza_dolby(emision.origen().ruta()).await;
            let mut lista = Vec::new();
            for mut s in letras {
                let Some(ruta) = s.indice.and_then(|i| rutas.get(i)).cloned() else {
                    continue;
                };
                let Ok(e) = motores.emitir_archivo(&ruta).await else {
                    continue;
                };
                s = tokio::task::spawn_blocking(move || {
                    s.mirar_letras(&ruta);
                    s
                })
                .await?;
                lista.push((e, s));
            }
            Ok(Material {
                emision,
                enlinea: None,
                sonido_en_linea: None,
                subtitulos: lista,
                sonidos: Vec::new(),
                vista: Vista::default(),
                disco: None,
                dolby,
            })
        };
        let material = material.await.map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Trozo(numero, material));
    });
    numero
}

/// El sonido de un libro que se está oyendo, si es ese.
pub(crate) fn en_su_pagina(s: &State, numero: u64) -> Option<&Viendo> {
    s.viendo
        .as_ref()
        .filter(|v| v.numero == numero && v.en_su_pagina)
}

/// Se ha cerrado el libro: su sonido se va con él, que fuera no hay con qué pararlo. Dice si había alguno.
pub(crate) fn sin_su_pagina(s: &mut State) -> bool {
    let sobra = !s.visor.hay_alguno() && s.viendo.as_ref().is_some_and(|v| v.en_su_pagina);
    if sobra {
        cerrar(s);
    }
    sobra
}

textos! { const NO_HAY_TROZO: &str = t!("Su fuente no deja ver un trozo suelto. Descárgalo para verlo entero"); }

fn extension_de_un_trozo(url: &str, kind: SourceKind, de_audio: bool) -> Option<&'static str> {
    let url = reqwest::Url::parse(url).ok()?;
    let extension = Path::new(url.path())
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let _ = kind;
    let conocidas: &[&str] = if de_audio {
        &["mp3", "ogg", "flac", "m4a", "wav"]
    } else {
        &["mp4", "webm", "ogv", "m4v", "mov"]
    };
    match extension.as_deref() {
        Some("oga") if de_audio => Some("ogg"),
        Some(suya) if conocidas.contains(&suya) => conocidas.iter().find(|e| **e == suya).copied(),
        _ => None,
    }
}

/// Llegó, o no se puede. Si no, la ficha sigue como estaba y se dice.
pub(crate) fn recibir_un_trozo(s: &mut State, numero: u64, material: Result<Material, String>) {
    let suyo = |v: &Viendo| v.numero == numero && v.es_un_trozo;
    if !s.viendo.as_ref().is_some_and(suyo) {
        return;
    }
    match material {
        Ok(material) => recibir_material(s, numero, Ok(material)),
        Err(motivo) => {
            let de = Sujeto::puesto(s);
            cerrar(s);
            s.avisar(Tono::Mal(de), motivo);
        }
    }
}

fn abrir(s: &mut State, id: &str, indice: usize, ruta: &Path, archivos: Vec<Archivo>) {
    let reanuda = s
        .viendo
        .as_ref()
        .filter(|v| matches!(v.fase, Fase::Fallo(_)) && v.id == id && v.indice == indice)
        // Si no llegó a abrirse, por dónde iba sigue estando solo en la base.
        .filter(|v| v.material.is_some())
        .map(|v| v.desde);
    if let Some(v) = &s.viendo
        && s.flotante.is_some()
        && (v.id.as_str(), v.indice) == (id, indice)
    {
        // Ya se está viendo, fuera: solo hay que traerlo.
        volver(s);
        return;
    }
    let sin_garantias = s.fila_por_id(id).filter(|f| {
        // Uno de una carpeta grande puede estar limpio aunque la carpeta no se diera por buena entera.
        acceso(s, f) == Acceso::ConCuidado
            && descarga::acceso_de(s, f, ruta) != Acceso::Libre
            && !s.a_sabiendas.contains(id)
    });
    if let Some(f) = sin_garantias {
        s.por_abrir = None;
        let luego = Luego::Ver {
            indice,
            ruta: ruta.to_owned(),
            archivos,
            en_tele: false,
        };
        crate::entregar::sin_garantias(s, f.id, f.nombre, luego);
        return;
    }
    let de_audio = es_audio(ruta);
    if !de_audio {
        crate::musica::ceder(s);
    }
    if !s.entorno.mudo {
        // Preguntados al abrir la app, ya están.
        s.cine.idiomas = Mios::de(undaload_sistema::idiomas::preferidos());
        // Se mira cada vez: se puede cambiar en Ajustes del Sistema con la app abierta.
        s.cine.del_mac = aspecto::DelMac::de(undaload_sistema::accesibilidad::pedido());
    }
    recoger(s);
    cerrar(s);
    s.aparte = None;
    s.por_abrir = None;
    if con_malware(s, id) {
        s.avisar(
            Tono::Mal(Sujeto::descarga(id)),
            t!("El análisis apartó algo sospechoso en esta descarga: no se puede ver"),
        );
        return;
    }
    let numero = s.entorno.numero();
    let mut viendo = Viendo::nuevo(numero, id, indice, ruta);
    viendo.titulo = s.titulo_de_archivo(id, ruta, &archivos);
    viendo.reanuda = reanuda.is_some();
    viendo.desde = reanuda.unwrap_or_default();
    viendo.siguiente = detras::toca(s, id, indice, ruta, &archivos);
    viendo.anterior = seguir::anterior(s, id, indice, ruta, &archivos);
    let recordada = s.por_donde_iba.get(&(id.to_owned(), indice)).copied();
    viendo.de_otro = mios::de_otro(s, id, ruta).filter(|_| reanuda.is_none());
    viendo.de_cero = crate::continuar::esta_acabada(s, id, ruta);
    // Otra copia de lo mismo, o un episodio nuevo de una serie con los subtítulos ya ajustados.
    let retraso = s
        .como_se_ve
        .get(&viendo.obra)
        .and_then(|c| c.retraso)
        .unwrap_or_default();
    let de_la_obra = Vista {
        retraso,
        ..crate::continuar::por_donde(s, id, ruta).unwrap_or_default()
    };
    // Lo del otro Mac es más nuevo que lo que se recuerda de este archivo.
    let recordada = match &viendo.de_otro {
        Some(otro) => Some(Vista {
            segundo: otro.segundo,
            retraso: recordada.map_or(retraso, |r| r.retraso),
        }),
        None => recordada,
    };
    let subtitulos = subtitulos_de(ruta, &archivos);
    let hechos = elegir::rutas_de_hechos(&archivos);
    if de_audio {
        encadenar::al_abrir(s, &mut viendo, &archivos);
    }
    // De un disco a medio bajar se ve lo que haya como un vídeo suelto.
    let entero = archivos
        .iter()
        .filter(|a| a.elegido && a.ruta.parent() == ruta.parent())
        .all(|a| a.bajado >= a.tamano);
    viendo.archivos = archivos;
    s.viendo = Some(viendo);
    // El foco es del reproductor, no de un campo que ha quedado debajo.
    s.foco = None;
    let motores = s.entorno.motores();
    let (buzon, id) = (s.entorno.buzon(), id.to_owned());
    s.entorno.lanzar(async move {
        // Lo que ha hecho la app con la descarga está en el disco y su motor no lo conoce.
        let emitir = async |indice: usize| match hechos.get(&indice) {
            Some(ruta) => motores.emitir_hecho(&id, ruta).await,
            None => motores.emitir(&id, indice).await,
        };
        let material = async {
            let emision = emitir(indice).await?;
            let suya = emision.origen().ruta();
            let disco = match suya.filter(|_| entero) {
                Some(ruta) => tokio::task::spawn_blocking(move || disco::mirar(&ruta)).await??,
                None => None,
            };
            let mut lista = Vec::new();
            for mut s in subtitulos {
                // Sin unos subtítulos el vídeo se ve igual.
                if let Some(i) = s.indice
                    && let Ok(e) = emitir(i).await
                {
                    if let Some(ruta) = e.origen().ruta() {
                        s = tokio::task::spawn_blocking(move || {
                            s.mirar_letras(&ruta);
                            s
                        })
                        .await?;
                    }
                    lista.push((e, s));
                }
            }
            let dolby = quiza_dolby(emision.origen().ruta()).await;
            // Sin saber por dónde iba, empieza de cero.
            let guardada = || motores.store().vista(&id, indice).ok().flatten();
            Ok(Material {
                emision,
                enlinea: None,
                sonido_en_linea: None,
                subtitulos: lista,
                sonidos: Vec::new(),
                vista: recordada.or_else(guardada).unwrap_or(de_la_obra),
                disco,
                dolby,
            })
        }
        .await
        .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Material(numero, material));
    });
}

async fn quiza_dolby(ruta: Option<PathBuf>) -> bool {
    let Some(ruta) = ruta else {
        return true;
    };
    let mirar = move || undaload_reproductor::cajas::puede_ser_perfil_5(&ruta);
    tokio::task::spawn_blocking(mirar).await.unwrap_or(true)
}

/// Como [`abrir`], en su propia ventana: lo que se esté viendo sigue. Dice si se ha abierto.
fn abrir_en_otra(
    s: &mut State,
    id: &str,
    indice: usize,
    ruta: &Path,
    archivos: Vec<Archivo>,
) -> bool {
    if !otras::cabe(s) {
        return false;
    }
    let (antes, flotante) = (s.viendo.take(), s.flotante.take());
    abrir(s, id, indice, ruta, archivos);
    let nuevo = s.viendo.take();
    (s.viendo, s.flotante) = (antes, flotante);
    let Some(nuevo) = nuevo else { return false };
    otras::guardar(s, nuevo);
    true
}

/// Lo que el análisis no da por bueno, visto porque la persona insiste. Vale hasta que se vuelva a
/// analizar.
pub(crate) fn ver_a_sabiendas(s: &mut State, id: String, luego: Luego) {
    let Luego::Ver {
        indice,
        ruta,
        archivos,
        en_tele,
    } = luego
    else {
        return;
    };
    s.a_sabiendas.insert(id.clone());
    abrir(s, &id, indice, &ruta, archivos);
    if let Some(v) = s.viendo.as_mut().filter(|v| v.id == id) {
        v.a_la_tele = en_tele;
        v.pedida = s.tele_dicha.take().filter(|_| en_tele);
    }
}

/// Como [`abrir`], donde se estuviera viendo lo anterior: a pantalla completa o en la ventana
/// pequeña.
fn abrir_en_su_sitio(s: &mut State, id: &str, indice: usize, ruta: &Path, archivos: Vec<Archivo>) {
    let antes = s.viendo.as_ref().map(|v| (v.ampliada, v.hueco.get()));
    let flotante = s.flotante.take();
    let recogida = s.cine.recogida;
    let tele = s.viendo.as_ref().filter(|v| v.en_la_tele());
    let tele = tele.and_then(|v| Some(v.aparato()?.tele.clone()));
    abrir(s, id, indice, ruta, archivos);
    if let (Some(v), Some(tele)) = (&mut s.viendo, tele) {
        v.a_la_tele = true;
        v.sigue_en = Some(tele);
    }
    s.flotante = flotante;
    // El episodio siguiente empieza en la tele sin ponerse delante de lo que se esté haciendo aquí.
    s.cine.recogida = recogida && s.viendo.is_some();
    if let (Some(v), Some((ampliada, hueco))) = (&mut s.viendo, antes) {
        v.ampliada = ampliada;
        // El hueco es el mismo, y la vista solo lo cuenta cuando cambia.
        v.hueco.set(hueco);
    }
}

/// Vuelve a abrir lo mismo por donde iba.
pub fn reintentar(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    if v.en_linea.is_some() {
        enlinea::reintentar(s);
        return;
    }
    let (id, indice) = (v.id.clone(), v.indice);
    let archivos = std::mem::take(&mut v.archivos);
    let Some(ruta) = archivos
        .iter()
        .find(|a| a.indice == indice)
        .map(|a| a.ruta.clone())
    else {
        return;
    };
    abrir_en_su_sitio(s, &id, indice, &ruta, archivos);
}

fn falta_su_retrato(s: &State) -> bool {
    s.viendo.as_ref().is_some_and(|v| {
        v.en_linea.is_some()
            && s.caratulas
                .de(&crate::caratulas::clave(&v.obra, None))
                .is_none()
    })
}

/// Guarda lo que se está viendo como imagen de su obra en «Continuar viendo».
fn retratar(s: &State, esperar: bool) {
    let Some(v) = s
        .viendo
        .as_ref()
        .filter(|v| v.fase == Fase::Abierto && v.con_imagen() && !v.acabado && !v.en_la_tele())
    else {
        return;
    };
    if v.tiempo < crate::continuar::MINIMO || v.sin_rastro(s) {
        return;
    }
    if let Some(cuadro) = v.reproductor.as_ref().and_then(Reproductor::cuadro) {
        let parte = crate::continuar::identificar(&v.ruta).parte;
        let clave = crate::caratulas::clave(&v.obra, parte);
        crate::caratulas::guardar_fotograma(s, clave, cuadro, v.proporcion, esperar);
    }
}

/// Deja de ver. Suelta el proceso, el servidor y la memoria gráfica.
pub fn cerrar(s: &mut State) {
    s.cine.recoger();
    crate::musica::al_cerrar(s);
    apuntar(s, false);
    servidor::acaba(s);
    retratar(s, false);
    s.viendo = None;
    s.cine.recogida = false;
}

/// Cierra un vídeo que esté parado, para dejar libre lo que ocupa en la gráfica, y dice cuál era. Se queda apuntado
/// por dónde iba; si no se puede apuntar, no se cierra.
pub(crate) fn cerrar_el_parado(s: &mut State) -> Option<String> {
    let v = s.viendo.as_ref().filter(|v| {
        (v.pausa || v.acabado)
            && v.con_imagen()
            && !v.es_musica()
            && !v.en_la_tele()
            && !v.sin_rastro(s)
    })?;
    let titulo = v.titulo.clone();
    cerrar(s);
    Some(titulo)
}

/// Se quiere ver otra cosa: lo que se veía se cierra, y la música sigue abajo. En su ventana aparte no estorba: para eso
/// se ha sacado. Lo que va por la tele se sigue viendo allí, y aquí queda su barra.
pub fn apartar(s: &mut State) {
    let Some(v) = en_la_ventana(s) else { return };
    let por_la_tele = v
        .tele
        .as_ref()
        .is_some_and(|t| t.fase != FaseTele::Eligiendo);
    if v.es_musica() {
        crate::musica::reducir(s);
    } else if por_la_tele {
        s.cine.recoger();
        s.cine.recogida = true;
    } else {
        cerrar(s);
    }
}

/// Vuelve a ocupar la ventana lo que se había recogido para ver otra cosa.
pub fn volver_a_ella(s: &mut State) {
    s.cine.recogida = false;
}

/// Como [`cerrar`], y devuelve la ventana a su tamaño si se amplió para verlo. La música no se cierra: se
/// queda abajo.
pub fn salir(s: &mut State, tx: &mut Tx) {
    if s.viendo
        .as_ref()
        .is_some_and(|v| v.ampliada && v.entera.get())
    {
        tx.set_full_screen(false);
    }
    if s.viendo.as_ref().is_some_and(|v| v.es_musica()) {
        crate::musica::reducir(s);
    } else {
        cerrar(s);
        s.cine.sin_apuntar = false;
    }
}

/// Lo que se abra desde ahora y hasta salir del reproductor no deja rastro: ni que se ha visto, ni por dónde se iba, ni
/// su fotograma. Vale también para lo que siga detrás.
pub fn sin_apuntar(s: &mut State) {
    s.cine.sin_apuntar = true;
    s.avisar_de(
        Tono::Bien,
        t!("No quedará apuntado"),
        t!("Ni que lo has visto ni por dónde ibas, hasta que cierres el reproductor"),
    );
}

/// Una descarga se quita o resulta tener malware: si se estaba viendo, se deja de ver.
pub fn soltar(s: &mut State, id: &str) {
    crate::visor::soltar(s, id);
    if s.viendo.as_ref().is_some_and(|v| v.id == id) {
        s.viendo = None;
    }
    if s.aparte.as_ref().is_some_and(|a| a.id == id) {
        s.aparte = None;
    }
    encadenar::purgar(s, id);
    detras::purgar(s, id);
    otras::soltar(s, id);
    s.por_abrir.take_if(|p| p.id == id);
    s.por_donde_iba.retain(|(de, _), _| de != id);
}

/// El número de lo que se está abriendo, para contestarle en las pruebas.
#[cfg(test)]
pub(crate) fn numero(s: &State) -> Option<u64> {
    s.viendo.as_ref().map(|v| v.numero)
}

#[cfg(test)]
pub(crate) use encadenar::al_borde_de_rendirse;

/// Llegó lo que se iba a ver, o por qué no.
pub fn recibir_material(s: &mut State, numero: u64, material: Result<Material, String>) {
    if let Some(clave) = otras::de_quien(s, numero) {
        otras::con(s, &clave, |s| recibir_material(s, numero, material));
        return;
    }
    // Si entre tanto se cerró o se abrió otro, al soltarlo aquí deja de servirse.
    let suena = |v: &Viendo| v.numero == numero && v.es_musica();
    let de_audio = match &material {
        Ok(m) if s.viendo.as_ref().is_some_and(suena) => {
            let vista = m.vista;
            Some(encadenar::por_donde(s, &vista))
        }
        _ => None,
    };
    let Some(v) = s.viendo.as_mut().filter(|v| v.numero == numero) else {
        return;
    };
    match material {
        Ok(m) => {
            let (vista, de_un_disco) = (m.vista, m.disco.is_some());
            // Lo primero: por dónde se puede ir lo dice lo que ha llegado.
            v.material = Some(m);
            if v.en_linea.is_some() {
                v.de_corrido |= s.flotante.is_some();
                v.retomar_en_linea(vista.segundo);
            } else if v.es_musica() {
                // Sin preguntar: una canción empieza por el principio, y un libro, donde se dejó.
                let (desde, pausa) = de_audio.unwrap_or_default();
                if !v.reanuda {
                    v.desde = desde;
                }
                v.retomar(vista, false);
                v.pausa = pausa;
            } else {
                v.retomar(vista, !v.reanuda);
            }
            if v.en_linea.is_none() && !v.es_musica() && (s.flotante.is_some() || v.de_corrido) {
                // En pequeño, o si ya se ha dicho, no se pregunta: sigue por donde se dejó.
                v.ofrece = None;
                v.pausa = false;
            }
            if de_un_disco {
                // Sus demás archivos son trozos de lo mismo, y no lo que viene después.
                v.siguiente
                    .take_if(|x| x.en_otra.is_none() && x.de_la_cola.is_none());
            }
            preparar(s);
        }
        Err(motivo) => {
            if let Some(e) = &v.en_linea
                && undaload_engines::video::ya_no_esta(&motivo)
            {
                s.retirados.insert(e.publicacion.pagina.clone());
            }
            if let Some(e) = &mut v.en_linea
                && let Some((kind, pagina)) = e.de_ficha.take()
            {
                undaload_sistema::diario::anotar("ver sin descargar", &motivo);
                let p = e.publicacion.clone();
                ver_un_trozo(s, kind, pagina, p.pagina, p.titulo, false);
                return;
            }
            let de_la_cola = v.es_musica() && s.musica.cola.actual().is_some();
            v.fase = Fase::Fallo(motivo.clone());
            // En la barra no hay dónde contarlo: se avisa y sigue la siguiente.
            if de_la_cola {
                encadenar::saltarla(s, &motivo);
            }
        }
    }
}

/// Un componente ha cambiado: si se estaba esperando al reproductor, sigue.
pub fn al_instalar(s: &mut State, componente: Componente, estado: &EstadoComponente) {
    if componente != Componente::Reproductor {
        return;
    }
    let Some(v) = s.viendo.as_mut().filter(|v| v.fase == Fase::Instalando) else {
        return;
    };
    match estado {
        EstadoComponente::Listo => preparar(s),
        EstadoComponente::NoCompatible { motivo } => {
            v.fase = Fase::Fallo(motivo.clone());
        }
        EstadoComponente::Fallo { motivo, .. } => {
            undaload_sistema::diario::anotar("reproductor", motivo);
            v.fase = Fase::Fallo(t!("No se pudo preparar el reproductor").to_owned());
        }
        _ => {}
    }
}

pub(crate) fn lanzador(s: &State) -> Option<Lanzador> {
    let biblioteca = s.entorno.componentes()?.biblioteca_mpv()?;
    let programa = undaload_engines::quien_reproduce::programa();
    if programa.is_none() {
        // La app no la carga en su lugar: se ve en la ventana de mpv.
        undaload_sistema::diario::anotar("reproductor", "falta el programa que lo lleva");
    }
    Some(Lanzador {
        programa: programa?,
        biblioteca,
        mudo: s.entorno.mudo,
        muestra: false,
    })
}

/// Con qué se saca un fotograma suelto, si en este Mac se puede y el reproductor ya está revisado.
pub(crate) fn lanzador_de_muestra(s: &State) -> Option<Lanzador> {
    let listo = matches!(
        s.componentes.get(&Componente::Reproductor),
        Some(EstadoComponente::Listo)
    );
    let puede = s.entorno.componentes()?.se_puede_incrustar();
    lanzador(s).filter(|_| listo && puede).map(|l| Lanzador {
        muestra: true,
        mudo: true,
        ..l
    })
}

/// Arranca en cuanto el reproductor esté hecho y macOS lo haya revisado. Casi siempre lo está ya; si no,
/// se espera a lo que esté en marcha, o se acaba lo que dejó a medias un cierre, y se dice cuánto lleva.
fn preparar(s: &mut State) {
    let gestor = s
        .entorno
        .componentes()
        .filter(|g| g.se_puede_incrustar())
        .cloned();
    let (Some(gestor), Some(v)) = (gestor, &mut s.viendo) else {
        arrancar(s);
        return;
    };
    v.fase = Fase::Abriendo;
    let (numero, buzon) = (v.numero, s.entorno.buzon());
    s.entorno.lanzar(async move {
        let avance = |cuanto| buzon.enviar(Evento::Revision(numero, Some(cuanto)));
        if let Err(e) = gestor.preparar_incrustado(&avance).await {
            if e.is::<undaload_engines::SinRespuesta>() {
                buzon.enviar(Evento::NoContesta(numero, Quien::Mac));
                return;
            }
            // Si no se puede, al arrancar se abre mpv en su ventana.
            undaload_sistema::diario::anotar("reproductor", e);
        }
        buzon.enviar(Evento::Revision(numero, None));
    });
}

/// Cuánto lleva la revisión del reproductor; sin nada, ha terminado.
pub fn recibir_revision(s: &mut State, numero: u64, avance: Option<f32>) {
    if let Some(clave) = otras::de_quien(s, numero) {
        otras::con(s, &clave, |s| recibir_revision(s, numero, avance));
        return;
    }
    let Some(v) = s.viendo.as_mut().filter(|v| v.numero == numero) else {
        return;
    };
    match avance {
        Some(cuanto) => v.fase = Fase::Revisando(cuanto),
        None => {
            v.fase = Fase::Abriendo;
            arrancar(s);
        }
    }
}

fn arrancar(s: &mut State) {
    let lanzador = lanzador(s);
    let instalado = s.entorno.componentes().and_then(|c| c.ruta_mpv());
    let (buzon, despertador) = (s.entorno.buzon(), despertador_de_la_imagen(s));
    let Some(v) = &mut s.viendo else { return };
    let Some(puerto) = v.material.as_ref().map(|m| m.emision.puerto()) else {
        return;
    };
    let Some(lanzador) = lanzador else {
        if instalado.is_none() {
            v.fase = Fase::Instalando;
        } else {
            abrir_aparte(s);
        }
        return;
    };
    let numero = v.numero;
    let contar = move |suceso| buzon.enviar(Evento::Reproductor(numero, suceso));
    let disco = v.disco().map(|d| d.lee.clone());
    // Ni lo que solo se oye ni un disco lo son.
    let dolby = !v.de_audio && disco.is_none() && v.material.as_ref().is_some_and(|m| m.dolby);
    let que = (disco.as_deref(), dolby);
    match Reproductor::para_ver(&lanzador, puerto, que, contar, despertador) {
        Ok(r) => {
            v.fase = Fase::Abriendo;
            v.reproductor = Some(r);
            vigilar_que_conteste(s, numero, SIN_CONTESTAR);
        }
        Err(e) => {
            undaload_sistema::diario::anotar("reproductor", e);
            abrir_aparte(s);
        }
    }
}

/// Un proceso puede arrancar y quedarse mudo: sin esto se vería «Abriendo» para siempre.
fn vigilar_que_conteste(s: &State, numero: u64, plazo: Duration) {
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        tokio::time::sleep(plazo).await;
        buzon.enviar(Evento::NoContesta(numero, Quien::Reproductor));
    });
}

/// Ha pasado el plazo. Si sigue sin contestar se deja de esperar, y se puede repetir o ver aparte; si contesta
/// y es el archivo el que tarda, se dice a qué se espera.
pub(crate) fn no_contesta(s: &mut State, numero: u64, quien: Quien) {
    if let Some(clave) = otras::de_quien(s, numero) {
        otras::con(s, &clave, |s| no_contesta(s, numero, quien));
        return;
    }
    let Some(v) = s.viendo.as_mut().filter(|v| v.numero == numero) else {
        return;
    };
    if !matches!(v.fase, Fase::Abriendo | Fase::Revisando(_)) {
        return;
    }
    if v.listo {
        v.tarda = true;
        return;
    }
    // Al soltarlo se acaba su proceso.
    v.reproductor = None;
    v.fase = Fase::Fallo(
        match quien {
            Quien::Mac => {
                t!("macOS no termina de revisar el reproductor, que es nuevo. Prueba dentro de un rato")
            }
            Quien::Reproductor => t!("El reproductor no contesta. Prueba otra vez"),
        }
        .to_owned(),
    );
    if quien == Quien::Reproductor {
        undaload_sistema::diario::anotar("reproductor", "no contesta después de arrancar");
    }
}

impl Viendo {
    /// Con qué número se le habla a su proceso.
    pub(crate) fn numero(&self) -> u64 {
        self.numero
    }
}

/// ¿Se puede ver en su propia ventana lo que aquí no ha llegado a abrirse?
pub fn se_puede_aparte(v: &Viendo) -> bool {
    matches!(v.fase, Fase::Fallo(_)) && !v.listo && v.material.is_some()
}

/// Lo que se dice mientras se abre y ya lleva un rato.
pub fn por_que_tarda(s: &State, v: &Viendo) -> String {
    if s.fila_por_id(&v.id).is_some_and(|f| !f.terminada()) {
        a_que_se_espera(s, v)
    } else {
        t!("Está tardando más de lo normal. Puedes cerrarlo y probar otra vez").to_owned()
    }
}

/// Lo que se dice mientras falta un trozo: de cuánta gente llega y a qué velocidad.
pub fn a_que_se_espera(s: &State, v: &Viendo) -> String {
    if let Some(calma) = v.calma.filter(|c| *c > 0) {
        return tf!("Su web pide esperar {calma} s");
    }
    if v.en_linea.is_some() || !v.esperando {
        return t!("Llegando").to_owned();
    }
    if let Some(servidor) = crate::servidores::nombre_de(s, &v.ruta) {
        return tf!("Esperando a «{servidor}». Si se ha apagado, sigue al encenderse");
    }
    let mut dicho = t!("Esperando a que se descargue esta parte").to_owned();
    let Some(f) = s.fila_por_id(&v.id).filter(|f| !f.terminada()) else {
        return dicho;
    };
    match f.pares {
        Some(1) => dicho.push_str(t!(" · 1 persona")),
        Some(n) if n > 0 => dicho.push_str(&tf!(" · {} personas", formato::cantidad(n.into()))),
        Some(_) => dicho.push_str(t!(" · nadie la tiene ahora")),
        None => {}
    }
    if let Some(v) = f.velocidad.filter(|v| *v > 0) {
        dicho.push_str(&format!(" · {}", formato::velocidad(v)));
    }
    dicho
}

textos! { /// Por qué no se envía a la tele cuando el vídeo no se puede ver dentro de la app.
pub(crate) const SIN_TELE: &str = t!("En este Mac los vídeos se abren en una ventana aparte, y desde \
                                   ahí no se pueden enviar a la tele"); }

/// Si se puede enviar algo a la tele: solo desde el reproductor de dentro. Mientras no esté instalado se
/// da por hecho, porque el que instala la app sí puede.
pub(crate) fn hay_tele(s: &State) -> bool {
    let listo = s.componentes.get(&Componente::Reproductor) == Some(&EstadoComponente::Listo);
    !listo
        || s.entorno
            .componentes()
            .is_none_or(|c| c.se_puede_incrustar())
}

/// El camino de siempre: mpv en su ventana.
pub(crate) fn abrir_aparte(s: &mut State) {
    let de = Sujeto::puesto(s);
    let Some(mut v) = s.viendo.take() else { return };
    let Some(material) = v.material.take() else {
        return;
    };
    // Allí no manda la app: abrirlo sin más sería no hacer lo que se ha pedido y callárselo.
    if v.a_la_tele {
        s.avisar(Tono::Mal(de), *SIN_TELE);
        return;
    }
    let mpv = s.entorno.componentes().and_then(|c| c.ruta_mpv());
    let puerto = material.emision.puerto();
    // Los que no se sirvan en el mismo puerto no los podría leer: está encerrado.
    let subtitulos: Vec<&str> = material
        .subtitulos
        .iter()
        .filter(|(e, _)| e.puerto() == puerto)
        .map(|(e, _)| e.url())
        .collect();
    let desde = v.desde;
    let url = material.emision.url();
    match crate::sistema::reproducir(url, puerto, desde, &subtitulos, mpv.as_deref()) {
        Ok(proceso) => {
            s.aparte = Some(Aparte {
                id: v.id,
                de,
                proceso,
                _material: material,
            });
        }
        Err(motivo) => s.avisar(Tono::Mal(de), motivo),
    }
}

/// Lo que cuenta el proceso del reproductor.
pub fn recibir_suceso(s: &mut State, numero: u64, suceso: Suceso) {
    if let Some(clave) = otras::de_quien(s, numero) {
        otras::con(s, &clave, |s| recibir_suceso(s, numero, suceso));
        return;
    }
    if s.viendo
        .as_ref()
        .is_some_and(|v| v.numero == numero && v.es_un_trozo)
        && matches!(&suceso, Suceso::Fallo(_) | Suceso::Muerto)
    {
        // Hay vídeos que llevan al final lo que hace falta para empezar.
        let de = Sujeto::puesto(s);
        cerrar(s);
        return s.avisar(Tono::Mal(de), *NO_HAY_TROZO);
    }
    if encadenar::recibir_del_relevo(s, numero, &suceso) {
        return;
    }
    let suena = s
        .viendo
        .as_ref()
        .is_some_and(|v| v.numero == numero && v.es_musica());
    if suena && recibir_de_la_musica(s, &suceso) {
        return;
    }
    let volumen = f64::from(volumen(s));
    let (aspecto, salida) = (aspecto::al_empezar(s), salidas::al_empezar(s));
    let (voces, sin_tocar) = (s.preferencias.cine.voces, s.preferencias.cine.sin_tocar);
    let (desfase, como) = (desfase(s), de_la_obra(s));
    // La de una canción no es la del libro de antes, aunque sean de la misma descarga.
    let de_la_musica = suena.then(|| crate::musica::velocidad(s));
    let Some(v) = s.viendo.as_mut().filter(|v| v.numero == numero) else {
        return;
    };
    match suceso {
        Suceso::Listo => {
            v.listo = true;
            v.ordenar(Orden::Desfase(desfase));
            if let Some(salida) = salida {
                v.ordenar(salida);
            }
            if sin_tocar {
                v.ordenar(Orden::SinTocar(true));
            }
            v.velocidad = de_la_musica.or(como.velocidad).unwrap_or(1.0);
            v.ordenar(Orden::Velocidad(v.velocidad));
            v.antes_de_abrir();
            if let Some(m) = &v.material {
                let pausa = v.ofrece.is_some()
                    || v.espera_a_que_llegue().is_some()
                    || v.es_musica() && v.pausa;
                v.ordenar(match &m.disco {
                    Some(d) => Orden::AbrirDisco {
                        ruta: d.ruta.clone(),
                        bluray: d.clase == disco::Clase::BluRay,
                        desde: v.desde,
                        volumen,
                        pausa,
                    },
                    None => Orden::Abrir {
                        url: m.emision.url().to_owned(),
                        desde: v.desde,
                        volumen,
                        pausa,
                        lista: m.enlinea.as_ref().is_some_and(|e| e.es_lista()),
                        de_audio: v.de_audio,
                    },
                });
                v.ordenar(Orden::Retraso(v.retraso));
                for orden in aspecto {
                    v.ordenar(orden);
                }
            }
        }
        Suceso::Abierto(_) => {
            v.fase = Fase::Abierto;
            v.apartado = None;
            if let Some(m) = &mut v.material {
                m.emision.empezada();
            }
            for (e, sub) in v.material.iter().flat_map(|m| &m.subtitulos) {
                v.anadir_subtitulos(e.url(), sub, false);
            }
            v.poner_reloj();
            servidor::empieza(s);
            vigilar(s);
            ajenos::al_abrir(s);
            if suena {
                encadenar::al_arrancar(s);
            }
            detras::al_abrir(s);
        }
        Suceso::Tiempo(_) if v.en_la_tele() => {}
        Suceso::Tiempo(t) => {
            v.tiempo = t;
            v.poner_reloj();
            if v.toca_apuntar() {
                apuntar(s, false);
                // De lo que no está en el disco no se puede sacar uno después: si se cierra en un fundido en
                // negro, vale el que hubiera.
                if falta_su_retrato(s) {
                    retratar(s, false);
                }
            }
            crate::momentos::al_ver(s);
            detras::al_tiempo(s);
            if suena {
                encadenar::al_tiempo(s);
            }
        }
        // De lo que aún llega solo sabe lo que había al abrirlo.
        Suceso::Duracion(_) if v.va_llegando() => {}
        Suceso::Duracion(d) => {
            v.duracion = Some(d);
            v.poner_reloj();
            seguir::al_saber_lo_que_dura(s, d);
        }
        Suceso::Leido(hasta) => {
            if let Some(dura) = v.duracion.filter(|d| *d > 0.0) {
                v.leido.set((hasta / dura).clamp(0.0, 1.0) as f32);
            }
        }
        // Mientras se envía a la tele, aquí está en pausa y no es lo que cuenta.
        Suceso::Pausa(p) if v.tele.is_none() => v.pausa = p,
        Suceso::Pausa(_) => {}
        Suceso::Esperando(e) => v.esperando = e,
        // Varios seguidos son uno: cuenta desde el primero.
        Suceso::Saltando(s) => {
            v.saltando = s.then(|| v.saltando.unwrap_or_else(std::time::Instant::now));
        }
        // Su servidor se ha apagado a la mitad: al reproductor se le acaba el archivo, pero no se ha visto.
        // Lo que se emite no se acaba: si acaba, es que se ha cortado.
        Suceso::Final(true) if v.se_emite() => {
            v.fase = Fase::Fallo(t!("La emisión se ha cortado").to_owned());
        }
        Suceso::Final(true) if servidor::se_ha_cortado(v) || v.su_web_se_ha_cortado() => {
            v.desde = v.tiempo;
            v.fase = Fase::Fallo(t!("Su servidor ha dejado de contestar").to_owned());
        }
        Suceso::Final(f) => {
            if std::mem::replace(&mut v.acabado, f) != f {
                detras::al_acabar(s, f);
            }
        }
        Suceso::Medidas(medidas) => medidas::recibir(v, medidas),
        Suceso::Captura(numero) => captura::recibir(s, numero),
        Suceso::SinHacer(que) => {
            v.decir_si_eran_subtitulos(&que);
            undaload_sistema::diario::anotar("reproductor", que);
        }
        // Si el archivo no trae, valen los de su hoja CUE o los de su canal, que pueden haber llegado antes.
        Suceso::Capitulos(hay) if hay.is_empty() && (v.es_musica() || v.en_linea.is_some()) => {}
        Suceso::Capitulos(capitulos) => v.capitulos = capitulos,
        Suceso::Montajes(montajes) => v.montajes = montajes,
        Suceso::Montaje(cual) => v.montaje = Some(cual),
        Suceso::EnElMenu(en) => v.en_el_menu = en,
        // Solo va algo detrás en la música.
        Suceso::NoAbre { .. } => {}
        Suceso::Proporcion(p) if p.is_finite() && p > 0.0 => {
            v.proporcion = Some(p);
            v.revelar_lo_de_siempre(&como);
        }
        Suceso::Proporcion(_) => {}
        Suceso::Silencio(q) => v.silencio = q,
        Suceso::Pistas(pistas) => {
            let sonaba = v.de(Tipo::Audio).find(|p| p.puesta).map(|p| p.id);
            v.poner_pistas(pistas);
            // Cada pista tiene sus canales, y las voces no están en el mismo sitio.
            let suena = v.de(Tipo::Audio).find(|p| p.puesta).map(|p| p.id);
            if suena != sonaba && !v.de_audio && voces != Voces::default() {
                v.ordenar(Orden::Voces(voces));
            }
            v.poner_lo_de_siempre(&como);
            if !v.sonido_decidido
                && como.sonido.is_none()
                && s.cine.del_mac.descrito
                && !v.descrito()
                && let Some(id) = idiomas::otro_sonido(v, true, &s.cine.idiomas)
                && idiomas::en_el_que_suena(v, id)
            {
                v.sonido_decidido = true;
                v.ordenar(Orden::Audio(id));
                v.rehacer_tele();
            }
            let faltan = subtitulos_que_faltan(&v.pistas).or_else(|| {
                let sin_ellos = s.cine.del_mac.siempre && !v.con_enteros();
                sin_ellos
                    .then(|| idiomas::los_enteros(v, &s.cine.idiomas))
                    .flatten()
            });
            if !v.subtitulos_decididos
                && como.subtitulos.is_none()
                && let Some(id) = faltan
            {
                v.subtitulos_decididos = true;
                v.ordenar(Orden::Subtitulos(Some(id)));
                // Pudo pedirse ya para la tele: los sueltos llegan después de abrirlo.
                v.rehacer_tele();
            }
            if v.a_la_tele && !v.pistas.is_empty() {
                v.a_la_tele = false;
                let sigue_en = v.sigue_en.take();
                if let Some(tele) = sigue_en.filter(|_| v.para_la_tele()) {
                    elegir_tele(s, tele);
                } else if v.para_la_tele() {
                    abrir_panel_tele(s);
                } else {
                    tele::nada_que_enviar(s);
                }
            }
        }
        // Se queda con el que pidió la persona, que ya está guardado.
        Suceso::Volumen(_) | Suceso::Superficies(_) | Suceso::Cuadro(_) => {}
        Suceso::Brillo(pico) => {
            if let Some(r) = &v.reproductor {
                v.luz.brilla(r, pico);
            }
        }
        Suceso::SinSusColores => sin_sus_colores(s),
        Suceso::EnSuLuz(_) | Suceso::Pantalla => {
            if let Some(r) = &v.reproductor {
                v.luz.cuadrar(r);
            }
            // En qué pantalla cae se sabe cuando su hueco ya está puesto.
            v.recolocar = true;
        }
        // Ni en su ventana: daría igual dónde.
        Suceso::Llenaba => fallar(
            s,
            t!("El vídeo estaba llenando el disco y se ha cerrado. Uno normal no lo hace: puede estar manipulado")
                .to_owned(),
        ),
        // Si ni siquiera ha arrancado, el problema es incrustarlo: se abre en su ventana.
        Suceso::Fallo(_) | Suceso::Muerto if !v.listo => {
            // Si se ha dejado de esperarlo, su final no abre nada por su cuenta.
            if !matches!(v.fase, Fase::Fallo(_)) {
                abrir_aparte(s);
            }
        }
        Suceso::Fallo(motivo) => fallar(s, explicar(&motivo)),
        Suceso::Muerto => {
            if !matches!(v.fase, Fase::Fallo(_)) {
                crate::piezas::se_ha_caido(s, undaload_engines::piezas::Pieza::Mpv);
                fallar(
                    s,
                    t!("El reproductor se ha cerrado por un error").to_owned(),
                );
            }
        }
    }
}

/// Lo que en la música es de otra manera: hay algo detrás. Dice si ya está hecho.
fn recibir_de_la_musica(s: &mut State, suceso: &Suceso) -> bool {
    match suceso {
        Suceso::Listo => {
            if let Some(v) = &s.viendo {
                encadenar::al_estar_listo(s, |o| v.ordenar(o));
            }
            false
        }
        Suceso::Abierto(url) => encadenar::al_empezar(s, url),
        Suceso::NoAbre { url, motivo } => {
            encadenar::no_abre(s, url, motivo);
            true
        }
        Suceso::Final(true) => {
            if let Some(v) = &mut s.viendo {
                v.acabado = true;
            }
            encadenar::al_acabar(s);
            true
        }
        // Al llegar al final se pausa solo, y eso no lo ha pedido nadie.
        Suceso::Pausa(true) => s.viendo.as_ref().is_some_and(|v| !v.pausa),
        Suceso::Fallo(motivo) if s.musica.cola.quedan() > 0 => {
            let listo = s.viendo.as_ref().is_some_and(|v| v.listo);
            if listo {
                encadenar::saltarla(s, &explicar(motivo));
            }
            listo
        }
        _ => false,
    }
}

textos! { const NO_A_LA_TELE: &str =
t!("No se puede enviar a la tele ahora mismo. Prueba otra vez en un momento"); }

/// Se acabó, pero al reintentar sigue por donde iba.
fn fallar(s: &mut State, motivo: String) {
    apuntar(s, false);
    if let Some(v) = &mut s.viendo {
        v.desde = v.tiempo;
        v.fase = Fase::Fallo(motivo);
        v.reproductor = None;
    }
}

textos! {
    const DANADO: &str = t!("No se puede leer: el archivo está dañado o le falta el principio");
    const NO_ES_UN_VIDEO: &str = t!("El archivo no es un vídeo ni un audio que se pueda leer");
    const SIN_NADA_QUE_VER: &str = t!("El archivo no trae imagen ni sonido que se puedan leer");
    const NO_PUEDE: &str = t!("El reproductor no puede con este vídeo tal como está");
}

/// Con qué buscar otra copia de lo que se quería ver, si esta ha llegado entera y no hay quien la lea: abrirla otra vez
/// daría lo mismo.
pub(crate) fn hace_falta_otra(v: &Viendo, motivo: &str) -> Option<String> {
    let entera = v
        .archivos
        .iter()
        .find(|a| a.indice == v.indice)
        .is_none_or(|a| a.bajado >= a.tamano);
    let no_se_lee = [*DANADO, *NO_ES_UN_VIDEO, *SIN_NADA_QUE_VER].contains(&motivo)
        || matches!(v.arreglo, arreglar::Arreglo::Imposible);
    if v.en_linea.is_some() || !entera || !no_se_lee {
        return None;
    }
    let nombre = v.ruta.file_name()?.to_string_lossy();
    Some(crate::obra::consulta(&nombre, None).unwrap_or_else(|| v.titulo.clone()))
}

fn explicar(motivo: &str) -> String {
    match motivo {
        "loading failed" => *DANADO,
        "unrecognized file format" => *NO_ES_UN_VIDEO,
        "no audio or video data played" => *SIN_NADA_QUE_VER,
        "audio output initialization failed" => {
            t!("No hay por dónde sacar el sonido. Elige una salida en Ajustes del Sistema › Sonido")
        }
        "video output initialization failed" | "no llega la imagen" => {
            t!("La imagen no ha llegado a la pantalla. Prueba otra vez")
        }
        // El resto lo dice mpv, en inglés y para quien programa.
        otro => {
            undaload_sistema::diario::anotar("reproductor", otro);
            *NO_PUEDE
        }
    }
    .to_owned()
}

/// Con el sonido en otro idioma y sin subtítulos puestos, los que hay en español.
fn subtitulos_que_faltan(pistas: &[Pista]) -> Option<i64> {
    let en_espanol = |p: &Pista| p.idioma.as_deref().is_some_and(|i| idioma(i) == Some("es"));
    let suena = pistas.iter().find(|p| p.tipo == Tipo::Audio && p.puesta)?;
    let subtitulos = || pistas.iter().filter(|p| p.tipo == Tipo::Subtitulos);
    if suena.idioma.is_none() || en_espanol(suena) || subtitulos().any(|p| p.puesta) {
        return None;
    }
    subtitulos()
        .find(|p| en_espanol(p) && !idiomas::son_forzados(p))
        .map(|p| p.id)
}

/// Late con cada fotograma mientras hay algo abierto: esconde los controles, avisa del tamaño y
/// no deja que se apague la pantalla. Devuelve si hay que volver a montar la vista.
pub fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    let fin = s.aparte.as_mut().and_then(Aparte::terminado);
    let cerrado = fin.is_some();
    if let Some(fin) = fin {
        let suyo = s.aparte.take().map_or(Sujeto::LaApp, |a| a.de.clone());
        if let Err(causa) = fin {
            s.avisar(Tono::Mal(suyo), crate::sistema::se_cerro_mal(&causa));
        }
    }
    tecnica::latir(s);
    crate::biblioteca::junto::latir(s);
    otras::abrir_las_que_faltan(s, tx);
    let tapado = s.dialogo.is_some();
    let sin_acabar = !encadenar::acabada_en_la_tele(s);
    let mut cambio = mirar_tele(s, ahora, tx) || cerrado;
    if sin_acabar && encadenar::acabada_en_la_tele(s) {
        encadenar::al_acabar(s);
        cambio = true;
    }
    centro::contar(s, ahora);
    cuadrar(s);
    vigilar_salida(s);
    let fuera = s.flotante.is_some();
    let Some(v) = &mut s.viendo else {
        return cambio;
    };
    let viendose = v.fase == Fase::Abierto && !v.pausa && !v.acabado;
    v.vela
        .ajustar_pantalla(viendose && !v.de_audio && !v.en_la_tele());
    v.vela_tele
        .ajustar(v.aparato().is_some() && (viendose || !v.en_la_tele()));

    // Fuera lo mide su ventana, que puede estar en otra pantalla.
    if !fuera {
        ajustar_tamano(v, ahora, tx);
    }

    cambio |= previa::latir(v, ahora, tx);
    cambio |= detras::latir(s, tx);
    cambio |= captura::latir(s, tx);
    cambio |= tramos::latir(s);
    cambio |= mando::latir(s, ahora, tx);
    cambio |= enlinea::latir(s, tx);
    // En una app de prueba no hay ratón que mirar.
    if !s.entorno.mudo
        && let Some(v) = &mut s.viendo
        && v.arrastre.is_some()
    {
        tx.wake_after(SIN_SOLTAR / 2);
        if let Some(donde) = v.soltar_lo_perdido(undaload_reproductor::boton_pulsado()) {
            arrastrar(s, donde, true);
            cambio = true;
        }
    }
    let Some(v) = &mut s.viendo else {
        return cambio;
    };

    cambio |= v.latir_letrero(ahora, tx);
    cambio |= v.mirar_el_salto(tx);

    if fuera {
        return cambio;
    }
    if v.movido.take() | v.cambia_el_foco(tx) {
        v.quieto_desde = ahora;
    }
    let restan = SIN_TOCAR - (ahora - v.quieto_desde);
    let visibles =
        tapado || v.hacen_falta_controles() || restan > 0.0 || v.teclado_en_un_control(tx);
    if visibles && restan > 0.0 {
        tx.wake_after(Duration::from_secs_f64(restan + 0.05));
    }
    v.apartar_subtitulos(visibles, s.oceano.quieto.get());
    if std::mem::replace(&mut v.controles, visibles) == visibles {
        return cambio;
    }
    if !visibles {
        undaload_reproductor::esconder_puntero();
    }
    true
}

/// Pide la imagen del tamaño al que se enseña, cuando deja de cambiar. `tx` es de la ventana en la
/// que está.
fn ajustar_tamano(v: &mut Viendo, ahora: f64, tx: &mut Tx) {
    match &v.reproductor {
        Some(r) => v.luz.cuadrar(r),
        None => v.luz = LuzDelVideo::default(),
    }
    if std::mem::take(&mut v.recolocar) {
        // Su hueco nuevo se sabrá tras pintarla, y en pausa nada más vuelve a despertar.
        crate::reloj::Reloj::Tamano.en(tx, Duration::from_secs_f64(ASENTADA));
    }
    let [ancho, alto] = v.hueco.get();
    let escala = tx.scale();
    let quiere = (
        (ancho * escala).round() as u32,
        (alto * escala).round() as u32,
    );
    if v.reproductor.is_none() || !v.listo || quiere.0 <= 1 || quiere.1 <= 1 || quiere == v.pedido {
        return;
    }
    let desde = match v.cambia {
        Some((q, desde)) if q == quiere => desde,
        // El primero no espera: aún no se ve nada.
        None if v.pedido == (0, 0) => ahora - ASENTADA,
        _ => ahora,
    };
    v.cambia = Some((quiere, desde));
    if ahora - desde >= ASENTADA {
        v.pedido = quiere;
        v.cambia = None;
        v.ordenar(Orden::Tamano {
            ancho: quiere.0,
            alto: quiere.1,
        });
    } else {
        crate::reloj::Reloj::Tamano.en(tx, Duration::from_secs_f64(ASENTADA));
    }
}

/// Pausa o sigue; al final, vuelve a empezar.
pub fn alternar_pausa(s: &mut State) {
    s.cine.tocado();
    let Some(v) = &mut s.viendo else { return };
    if v.ofrece.is_some() {
        seguir(s);
        return;
    }
    // Darle a seguir es no querer esperar.
    if v.espera_a_que_llegue().is_some() {
        no_esperar(s);
        return;
    }
    if v.acabado {
        desde_el_principio(s);
        return;
    }
    if v.es_musica() && v.pausa {
        crate::musica::al_seguir(s);
    }
    let Some(v) = &mut s.viendo else { return };
    v.pausa = !v.pausa;
    v.corte = None;
    if !v.sonar_fuera(!v.pausa) {
        v.ordenar(Orden::Pausa(v.pausa));
    }
    if v.es_musica() {
        encadenar::al_pausar(s);
        crate::musica::al_pausar(s);
    }
    if s.viendo.as_ref().is_some_and(|v| v.pausa) {
        apuntar(s, false);
        retratar(s, false);
    }
}

/// Va a un segundo, y recuerda dónde se estaba.
pub fn ir_a(s: &mut State, segundo: f64, exacto: bool) {
    if let Some(v) = &mut s.viendo
        && !v.aun_no_llega(segundo.clamp(0.0, v.duracion.unwrap_or(f64::MAX)))
    {
        let desde = v.tiempo;
        v.saltos.apuntar(desde);
    }
    llevar(s, segundo, exacto);
}

fn llevar(s: &mut State, segundo: f64, exacto: bool) {
    let Some(v) = &mut s.viendo else { return };
    let segundo = segundo.clamp(0.0, v.duracion.unwrap_or(f64::MAX));
    if v.aun_no_llega(segundo) {
        return;
    }
    detras::quedarse(s);
    let Some(v) = &mut s.viendo else { return };
    v.tiempo = segundo;
    // Ya se ha elegido por dónde seguir.
    v.ofrece = None;
    v.poner_reloj();
    if v.en_la_tele() {
        v.acabado = false;
        ir_en_la_tele(s, segundo);
    } else {
        v.ordenar(Orden::Ir { segundo, exacto });
    }
}

/// Adelanta o retrocede.
pub fn saltar(s: &mut State, segundos: f64) {
    if let Some(v) = &s.viendo {
        let destino = v.tiempo + segundos;
        ir_a(s, destino, true);
    }
}

/// Lo que cuenta la barra mientras se aprieta: ¿vale todavía? Si el soltar se perdió, no hasta que se apriete otra vez.
pub(crate) fn sigue_apretada(s: &mut State, empieza: bool) -> bool {
    s.viendo.as_mut().is_none_or(|v| {
        v.soltada &= !empieza;
        !v.soltada
    })
}

/// La barra se arrastra: la imagen sigue al puntero y al soltar se afina.
pub fn arrastrar(s: &mut State, segundo: f64, suelta: bool) {
    let Some(v) = &mut s.viendo else { return };
    // Mientras se arrastra, el reproductor ya cuenta por dónde pasa.
    if v.arrastre.is_none() {
        let desde = v.tiempo;
        v.saltos.apuntar(desde);
    }
    if suelta {
        v.arrastre = None;
        llevar(s, segundo, true);
    } else {
        v.arrastre = Some(segundo);
        v.poner_reloj();
        // En la tele cada salto tarda: solo cuenta donde se suelta.
        let sigue =
            !v.en_la_tele() && (v.en_linea.as_mut()).is_none_or(|e| e.sigue_al_puntero(segundo));
        if sigue {
            v.ordenar(Orden::Ir {
                segundo,
                exacto: false,
            });
        }
    }
}

/// Cambia el volumen, de 0 a [`VOLUMEN_MAXIMO`], y lo recuerda si `fijo`. Lo que pasa de 100 es de esa
/// obra y de ninguna más: lo siguiente que se abra no puede dar un susto.
pub fn poner_volumen(s: &mut State, volumen: f64, fijo: bool) {
    if tele::volumen_fuera(s, volumen.clamp(0.0, 100.0) as f32) {
        return;
    }
    let volumen = volumen.clamp(0.0, VOLUMEN_MAXIMO);
    s.preferencias.volumen = volumen.min(100.0) as f32;
    // Mientras se arrastra solo se oye: se guarda al soltarlo.
    if let Some(v) = &s.viendo {
        let suyo = (!v.es_musica() || volumen > 100.0).then_some(volumen as f32);
        if suyo.is_some() || s.como_se_ve.contains_key(&v.obra) {
            s.como_se_ve.entry(v.obra.clone()).or_default().volumen = suyo;
        }
    }
    if let Some(v) = &mut s.viendo {
        v.ordenar(Orden::Volumen(volumen));
        if volumen > 100.0 {
            v.decir(tf!("Volumen: {volumen:.0} %"));
        }
        if v.silencio {
            v.silencio = false;
            v.ordenar(Orden::Silencio(false));
        }
    }
    if fijo {
        preferir(s, |_| {});
        como::guardar(s);
    }
}

/// Quita o devuelve el sonido.
pub fn alternar_silencio(s: &mut State) {
    if tele::silencio_fuera(s) {
        return;
    }
    if let Some(v) = &mut s.viendo {
        v.silencio = !v.silencio;
        v.ordenar(Orden::Silencio(v.silencio));
        v.decir(if v.silencio {
            t!("Sin sonido")
        } else {
            t!("Con sonido")
        });
    }
}

/// Elige una pista; `None` quita los subtítulos.
pub fn elegir_pista(s: &mut State, tipo: Tipo, id: Option<i64>) {
    let dicho = s
        .viendo
        .as_ref()
        .map(|v| lo_elegido(v, tipo, id, &s.cine.idiomas));
    let Some(v) = &mut s.viendo else { return };
    v.lista = None;
    v.decir(dicho.unwrap_or_default());
    let suya = id.and_then(|id| senas(&v.pistas, tipo, id));
    match (tipo, id) {
        (Tipo::Subtitulos, id) => {
            v.subtitulos_decididos = true;
            v.ordenar(Orden::Subtitulos(id));
        }
        (Tipo::Audio, Some(id)) => {
            v.sonido_decidido = true;
            v.ordenar(Orden::Audio(id));
        }
        _ => {}
    }
    v.rehacer_tele();
    recordar(s, |c| match (tipo, suya) {
        (Tipo::Subtitulos, Some(suya)) => c.subtitulos = Some(Subtitulado::Con(suya)),
        (Tipo::Subtitulos, None) if id.is_none() => c.subtitulos = Some(Subtitulado::Ninguno),
        (Tipo::Audio, Some(suya)) => c.sonido = Some(suya),
        _ => {}
    });
}

impl Viendo {
    /// Se ven los subtítulos. Los forzados, que salen solos, no cuentan, si no son los únicos que trae.
    pub fn con_enteros(&self) -> bool {
        let hay = self.de(Tipo::Subtitulos).any(idiomas::son_enteros);
        let mut suyos = self.de(Tipo::Subtitulos);
        suyos.any(|p| p.puesta && (!hay || idiomas::son_enteros(p)))
    }

    /// Suena uno que cuenta lo que se ve.
    pub fn descrito(&self) -> bool {
        self.pistas.iter().any(|p| p.puesta && idiomas::describe(p))
    }

    /// Trae uno que cuenta lo que se ve y otro que no: se puede pasar de uno a otro.
    pub fn se_puede_describir(&self) -> bool {
        let hay = |si: bool| {
            let mut suyos = self.de(Tipo::Audio);
            suyos.any(|p| idiomas::describe(p) == si)
        };
        hay(true) && hay(false)
    }
}

/// Pone o quita los subtítulos, de un toque. Vuelven los que había; si solo estaban los forzados, al quitarlos quedan
/// esos, que son los que hacen falta para entenderlo.
pub fn alternar_subtitulos(s: &mut State) {
    let Some(v) = &s.viendo else { return };
    if v.de(Tipo::Subtitulos).next().is_none() {
        if traer::hace_falta(v) && !s.cine.en_otra {
            traer::abrir(s);
        }
        return;
    }
    let puesta = v.de(Tipo::Subtitulos).find(|p| p.puesta).map(|p| p.id);
    let antes = v
        .subtitulos_de_antes
        .filter(|id| v.de(Tipo::Subtitulos).any(|p| p.id == *id));
    let entera = |id: &i64| {
        let mut suyas = v.de(Tipo::Subtitulos);
        suyas.any(|p| p.id == *id && idiomas::son_enteros(p))
    };
    let nueva = if v.con_enteros() {
        antes.filter(|id| !entera(id))
    } else {
        antes
            .filter(entera)
            .or_else(|| idiomas::los_enteros(v, &s.cine.idiomas))
    };
    elegir_pista(s, Tipo::Subtitulos, nueva);
    if let Some(v) = &mut s.viendo {
        v.subtitulos_de_antes = puesta;
    }
}

/// Pone o quita la audiodescripción, de un toque.
pub fn alternar_descripcion(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    if !v.se_puede_describir() {
        v.decir(t!("Este vídeo no trae audiodescripción"));
        return;
    }
    let poner = !v.descrito();
    let puesto = v.de(Tipo::Audio).find(|p| p.puesta).map(|p| p.id);
    let antes = v.sonido_de_antes.filter(|id| {
        let mut suyos = v.de(Tipo::Audio);
        suyos.any(|p| p.id == *id && idiomas::describe(p) == poner)
    });
    let nuevo = antes.or_else(|| idiomas::otro_sonido(v, poner, &s.cine.idiomas));
    let Some(nuevo) = nuevo else { return };
    elegir_pista(s, Tipo::Audio, Some(nuevo));
    if let Some(v) = &mut s.viendo {
        v.sonido_de_antes = puesto;
        v.decir(if poner {
            t!("Con audiodescripción")
        } else {
            t!("Sin audiodescripción")
        });
    }
}

/// «Subtítulos: Español», «Sonido: Inglés · 5.1», «Sin subtítulos».
fn lo_elegido(v: &Viendo, tipo: Tipo, id: Option<i64>, mios: &Mios) -> String {
    let suya = nombradas(v, tipo, mios)
        .into_iter()
        .find(|(p, _)| Some(p.id) == id);
    match (tipo, suya) {
        (Tipo::Audio, Some((_, nombre))) => tf!("Sonido: {nombre}"),
        (_, Some((_, nombre))) => tf!("Subtítulos: {nombre}"),
        (_, None) => t!("Sin subtítulos").to_owned(),
    }
}

/// Pasa a la siguiente pista de ese tipo, en el orden de su lista; en los subtítulos, tras la última van ningunos.
fn siguiente_pista(s: &mut State, tipo: Tipo) {
    let Some(v) = &mut s.viendo else { return };
    let todas = nombradas(v, tipo, &s.cine.idiomas);
    let ids: Vec<i64> = todas.iter().map(|(p, _)| p.id).collect();
    let actual = todas.iter().position(|(p, _)| p.puesta);
    if tipo == Tipo::Audio && ids.len() < 2 {
        v.decir(t!("No trae otro sonido"));
        return;
    }
    let siguiente = match actual {
        None => ids.first(),
        Some(i) => ids.get(i + 1),
    };
    let siguiente = match tipo {
        Tipo::Audio => siguiente.or(ids.first()),
        _ => siguiente,
    };
    elegir_pista(s, tipo, siguiente.copied());
}

/// Entra o sale de pantalla completa.
pub fn alternar_pantalla(s: &mut State, tx: &mut Tx) {
    if let Some(v) = &mut s.viendo {
        let entrar = !v.entera.get();
        v.ampliada = entrar;
        tx.set_full_screen(entrar);
    }
}

/// Lo del final de la barra: lo que queda o lo que dura.
pub(crate) fn lo_que_queda(dice_lo_que_dura: bool, ahora: f64, dura: f64) -> String {
    if dice_lo_que_dura {
        formato::reloj(dura as u64)
    } else {
        format!("−{}", formato::reloj((dura - ahora).max(0.0) as u64))
    }
}

/// Pulsarlo pasa de lo que queda a lo que dura, y se recuerda.
pub(crate) fn cambiar_el_reloj(s: &mut State) {
    let dura = !s.preferencias.dice_lo_que_dura;
    crate::runtime::preferir(s, |p| p.dice_lo_que_dura = dura);
    let aparte = s.cine.otras.iter().filter_map(|o| o.viendo());
    for v in s.viendo.iter().chain(aparte) {
        v.decir_lo_que_dura(dura);
    }
}

/// Escape: cierra la lista abierta, sale de pantalla completa o deja de ver, en ese orden.
pub fn escapar(s: &mut State, tx: &mut Tx) {
    if crate::musica::escapar(s) {
        return;
    }
    let Some(v) = &mut s.viendo else { return };
    if v.lista.take().is_some() {
        return;
    }
    if s.cine.delante() {
        aspecto::cerrar(s);
        s.cine.recoger();
        return;
    }
    let Some(v) = &mut s.viendo else { return };
    if v.panel_tele {
        cerrar_panel_tele(s);
        return;
    }
    if v.entera.get() {
        v.ampliada = false;
        tx.set_full_screen(false);
    } else if v.es_musica() {
        crate::musica::reducir(s);
    } else {
        cerrar(s);
    }
}

/// Atajos mientras se ve algo. Con un diálogo delante no actúan.
pub fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::teclas::apagada(s, ev, tx) {
        return false;
    }
    // Con el vídeo fuera, aquí se escribe: sus teclas son de su ventana.
    let Some(v) = en_la_ventana(s) else {
        return false;
    };
    // Una lista o un panel abiertos se manejan con sus propias teclas.
    let ocupado = s.dialogo.is_some()
        || v.lista.is_some()
        || v.panel_tele
        || s.cine.delante()
        || v.es_musica() && (crate::musica::delante(s) || crate::musica::flechas_suyas(ev, tx));
    if ocupado || mandos::de_otros(s, ev) {
        return false;
    }
    v.movido.set(true);
    if v.es_musica() && crate::musica::tecla(s, ev, tx) {
        return true;
    }
    tecla_comun(s, ev, tx)
}

/// Las que valen en cualquiera de las dos ventanas.
fn tecla_comun(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::teclas::apagada(s, ev, tx) {
        return false;
    }
    // Con el teclado en uno de sus botones, el espacio lo pulsa. Si se llegó a él con el ratón, o el foco está
    // en lo que queda detrás, pausa.
    if ev.key == Key::Text(" ".into()) && tx.focus_visible() && en_un_control(tx) {
        return false;
    }
    mandos::tecla(s, ev, tx)
}

/// El teclado está en uno de los controles de un vídeo.
fn en_un_control(tx: &Tx) -> bool {
    ["reproductor", "flotante", "otra-ventana"]
        .iter()
        .any(|capa| tx.focus_within(capa) && tx.focused() != Some(*capa))
}

/// Va a la lista de macOS, que es quien enseña las de Apple, y deja el archivo listo para ellas.
pub fn elegir_de_apple(s: &mut State) {
    if s.viendo.as_ref().is_some_and(|v| v.aparato().is_some()) {
        volver_de_la_tele(s);
    }
    let Some(v) = &mut s.viendo else { return };
    v.busca = None;
    v.pedida = None;
    v.panel_tele = true;
    if v.tele.is_some() {
        return;
    }
    let sistema = Jugador::nuevo().and_then(|j| Ok((Selector::nuevo(&j)?, j)));
    match sistema {
        Ok(sistema) => {
            v.tele = Some(EnTele {
                sistema: Some(sistema),
                sonaba: !v.pausa,
                ..EnTele::de_muestra(FaseTele::Preparando)
            });
            v.ordenar(Orden::Pausa(true));
            v.ofrece = None;
            preparar_tele(s);
        }
        Err(motivo) => {
            v.panel_tele = false;
            undaload_sistema::diario::anotar("tele", motivo);
            s.avisar(Tono::Mal(Sujeto::puesto(s)), *NO_A_LA_TELE);
        }
    }
}

/// Cierra el panel. Si aún no se había elegido tele, se deja de ofrecer y se sigue aquí.
pub fn cerrar_panel_tele(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    v.panel_tele = false;
    v.busca = None;
    v.pedida = None;
    if let Some(l) = v.tele.as_ref().and_then(|t| t.lista.as_ref()) {
        l.eligiendo(false);
    }
    if !v.en_la_tele() {
        volver_de_la_tele(s);
    }
}

/// Deja de enviarlo y sigue aquí por donde iba.
pub fn volver_de_la_tele(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    v.panel_tele = false;
    v.busca = None;
    let Some(t) = v.tele.take() else { return };
    let seguir = if t.fase == FaseTele::Viendose {
        v.ordenar(Orden::Ir {
            segundo: v.tiempo,
            exacto: true,
        });
        !v.pausa
    } else {
        t.sonaba
    };
    v.pausa = !seguir;
    v.ordenar(Orden::Pausa(!seguir));
}

/// Pide el archivo como lo quiere la tele, desde el segundo que se está viendo.
fn preparar_tele(s: &mut State) {
    let componentes = s.entorno.componentes().cloned();
    let (buzon, avisos) = (s.entorno.buzon(), s.entorno.buzon());
    let preparacion = s.entorno.numero();
    let Some(v) = &mut s.viendo else { return };
    let (Some(material), Some(t)) = (&v.material, &mut v.tele) else {
        return;
    };
    let anterior = t.lista.take();
    if let Some(a) = &mut t.aparato {
        // Lo sigue pidiendo hasta que coge lo nuevo: cortárselo parecería que se ha parado sola.
        a.mandar(|m| m.sonar(false));
        a.anterior = anterior.or(a.anterior.take());
    }
    let flujo = |p: &Pista| {
        Some(Flujo {
            numero: p.flujo?,
            codec: p.codec.clone()?,
            perfil: p.perfil.clone(),
            // Se mira en el archivo al prepararlo.
            luz: None,
        })
    };
    let puesta = |tipo| v.pistas.iter().find(|p| p.tipo == tipo && p.puesta);
    // El sonido de otro archivo no va en el que se le da a la tele: allí suena el suyo.
    // El de una web que lo da aparte sí es suyo.
    let suyo = material.sonido_en_linea.as_ref().map(Emision::url);
    let es_suyo = |p: &&Pista| p.origen.is_none() || p.origen.as_deref() == suyo;
    let de_dentro = |p: &&Pista| p.tipo == Tipo::Audio && es_suyo(p);
    let suena = puesta(Tipo::Audio)
        .filter(es_suyo)
        .or_else(|| v.pistas.iter().find(de_dentro));
    let leidos = puesta(Tipo::Subtitulos);
    let subtitulos = leidos.and_then(|p| match &p.origen {
        Some(url) => {
            let (emision, _) = material.subtitulos.iter().find(|(e, _)| e.url() == url)?;
            Some(para_tele::Subtitulos::Suelto(emision.origen()))
        }
        None => flujo(p).map(para_tele::Subtitulos::Dentro),
    });
    t.sin_subtitulos = false;
    t.subtitulos_luego = false;
    t.subtitulos_lentos = false;
    t.rehacer = false;
    t.rehacer_desde = None;
    t.preparacion = preparacion;
    let imagen = puesta(Tipo::Imagen).and_then(flujo);
    // Con las de Apple, macOS no dice cuándo empieza a oírse fuera lo que solo suena.
    if imagen.is_none() && (t.aparato.is_none() || suena.is_none()) {
        volver_de_la_tele(s);
        return;
    }
    let mut encargo = Encargo {
        imagen,
        sonido: suena.and_then(flujo),
        sonido_aparte: suena.and_then(|p| p.origen.clone()),
        sonido_primero: suena.is_none_or(|p| p.id == 1),
        subtitulos,
        idioma: leidos.and_then(|p| idioma(p.idioma.as_deref()?)),
        retraso: v.retraso,
        desde: v.tiempo,
        duracion: v.duracion,
        para: t.aparato.as_ref().map_or_else(Para::default, |a| Para {
            admite: a.admite.clone().unwrap_or_default(),
            quien: a.tele.quien(),
            nivel: a.nivel,
            pintar: a.pintar,
            sacados: a.sacados.clone(),
        }),
    };
    let por_preguntar = t.aparato.as_ref().filter(|a| a.admite.is_none());
    let por_preguntar = por_preguntar.map(|a| a.tele.clone());
    let (numero, origen) = (v.numero, material.emision.origen());
    s.entorno.lanzar(async move {
        let avisar = move |c, e| avisos.enviar(Evento::Componente(c, e));
        if let Some(tele) = por_preguntar {
            encargo.para.admite = tele.que_admite().await;
        }
        let lista = para_tele::preparar(&origen, &encargo, componentes.as_ref(), &avisar)
            .await
            .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Tele(numero, preparacion, lista));
    });
}

/// Ya se puede enviar, o no.
pub fn recibir_tele(s: &mut State, numero: u64, preparacion: u64, lista: Result<ParaTele, String>) {
    let mudo = s.entorno.mudo;
    // Un Chromecast enseña lo que tiene puesto en los móviles de toda la casa.
    let discreto = s.viendo.as_ref().is_some_and(|v| tele::discreto(s, v));
    let Some(v) = s.viendo.as_mut().filter(|v| v.numero == numero) else {
        return;
    };
    // Si se canceló o ya se ha pedido otra, al soltar la lista aquí se cierra todo.
    let Some(t) = v.tele.as_mut().filter(|t| t.preparacion == preparacion) else {
        return;
    };
    let de_subtitulos = |p: &Pista| p.tipo == Tipo::Subtitulos && p.puesta;
    let puesta = lista.and_then(|l| {
        if let Some(a) = &mut t.aparato {
            let sonar = if t.fase == FaseTele::Viendose {
                !v.pausa
            } else {
                t.sonaba
            };
            a.subtitulos = l.subtitulos();
            let titulo = if discreto { t!("Undaload") } else { &v.titulo };
            let puesta = l.puesta(preparacion, titulo, v.tiempo, v.duracion, sonar);
            a.mandar(|m| m.poner(puesta));
            return Ok(l);
        }
        let (_, jugador) = t.sistema.as_ref().ok_or(t!("sin AirPlay"))?;
        jugador.poner(l.url())?;
        jugador.ir_a(v.tiempo - l.empieza());
        l.eligiendo(t.fase != FaseTele::Viendose);
        // macOS solo pasa a la tele lo que está en marcha: hasta que se elija, corre sin sonido.
        jugador.callar(mudo || t.fase != FaseTele::Viendose);
        jugador.sonar(true);
        Ok(l)
    });
    match puesta {
        Ok(l) => {
            let van = l.subtitulos();
            t.por_poner = van.van();
            t.subtitulos_luego = van == para_tele::ConSubtitulos::AunNo;
            t.subtitulos_lentos = van == para_tele::ConSubtitulos::Lentos;
            t.sin_subtitulos = !van.van() && v.pistas.iter().any(de_subtitulos);
            t.lista = Some(l);
            t.ausente_desde = None;
            if t.fase == FaseTele::Preparando && t.aparato.is_none() {
                t.fase = FaseTele::Eligiendo;
            }
        }
        Err(motivo) => {
            volver_de_la_tele(s);
            undaload_sistema::diario::anotar("tele", motivo);
            s.avisar(Tono::Mal(Sujeto::puesto(s)), *NO_A_LA_TELE);
        }
    }
}

fn ir_en_la_tele(s: &mut State, segundo: f64) {
    let Some(v) = &s.viendo else { return };
    let lista = v.tele.as_ref().and_then(|t| t.lista.as_ref());
    if let (Some(a), Some(l)) = (v.aparato(), lista)
        && l.llega_a(segundo)
    {
        a.mandar(|m| m.ir_a(segundo - l.empieza()));
        return;
    }
    match (v.jugador(), lista) {
        (Some(jugador), Some(l)) if l.llega_a(segundo) => jugador.ir_a(segundo - l.empieza()),
        // Aún no está convertido hasta ahí: se empieza de nuevo desde ese segundo.
        _ => preparar_tele(s),
    }
}

/// Sigue lo que pasa en la tele. Devuelve si hay que volver a montar la vista.
fn mirar_tele(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    let mudo = s.entorno.mudo;
    let Some(v) = &mut s.viendo else { return false };
    let Some(t) = &mut v.tele else { return false };
    if std::mem::take(&mut t.rehacer) {
        t.rehacer_desde = Some(ahora);
    }
    if let Some(desde) = t.rehacer_desde {
        if ahora - desde >= CALMA_TELE {
            preparar_tele(s);
            return true;
        }
        crate::reloj::Reloj::TeleEnCalma.en(tx, Duration::from_secs_f64(CALMA_TELE));
    }
    if t.aparato.is_some() {
        return tele::mirar_aparato(s, ahora, tx);
    }
    let (Some((_, jugador)), Some(lista)) = (&t.sistema, &t.lista) else {
        return false;
    };
    crate::reloj::Reloj::MirarLaTele.en(tx, Duration::from_secs_f64(MIRADA_TELE));
    if ahora - t.mirado < MIRADA_TELE * 0.8 {
        return false;
    }
    t.mirado = ahora;
    let fallo = lista
        .fallo()
        .map(|m| tf!("No se puede seguir en la tele: {m}"));
    let rechazo = || Some(tf!("La tele no lo admite: {}", jugador.fallo()?));
    if let Some(motivo) = fallo.or_else(rechazo) {
        volver_de_la_tele(s);
        s.avisar(Tono::Mal(Sujeto::puesto(s)), motivo);
        return true;
    }
    if t.por_poner && jugador.poner_subtitulos().is_some() {
        t.por_poner = false;
    }
    let fuera = jugador.fuera();
    if t.fase != FaseTele::Viendose {
        if !fuera {
            return false;
        }
        t.fase = FaseTele::Viendose;
        lista.eligiendo(false);
        jugador.ir_a(v.tiempo - lista.empieza());
        jugador.callar(mudo);
        v.pausa = false;
        v.panel_tele = false;
        return true;
    }
    if !fuera {
        let desde = *t.ausente_desde.get_or_insert(ahora);
        if ahora - desde > GRACIA_TELE {
            // Se ha elegido este Mac o la tele se ha apagado.
            volver_de_la_tele(s);
            return true;
        }
        return false;
    }
    t.ausente_desde = None;
    let pausa = !jugador.en_marcha();
    let tiempo = lista.empieza() + jugador.tiempo();
    if v.arrastre.is_none() {
        v.tiempo = tiempo;
        v.poner_reloj();
    }
    // Parada en el último segundo es que ha terminado.
    let acabado = pausa && v.duracion.is_some_and(|d| v.tiempo >= d - 1.0);
    let cambio = std::mem::replace(&mut v.acabado, acabado) != acabado;
    if v.toca_apuntar() {
        apuntar(s, false);
    }
    let Some(v) = &mut s.viendo else { return true };
    // También se puede pausar con el mando de la tele.
    std::mem::replace(&mut v.pausa, pausa) != pausa || cambio
}

/// Código de dos letras de un idioma escrito de cualquiera de las formas habituales.
pub fn idioma(texto: &str) -> Option<&'static str> {
    const IDIOMAS: [(&str, &[&str]); 16] = [
        (
            "es",
            &[
                "es",
                "spa",
                "esp",
                "spanish",
                "espanol",
                "español",
                "castellano",
                "cast",
                "latino",
                "lat",
            ],
        ),
        ("en", &["en", "eng", "english", "ingles"]),
        ("fr", &["fr", "fre", "fra", "french", "frances", "francais"]),
        ("it", &["it", "ita", "italian", "italiano"]),
        ("de", &["de", "ger", "deu", "german", "aleman", "deutsch"]),
        ("pt", &["pt", "por", "portuguese", "portugues", "br", "pob"]),
        ("ca", &["ca", "cat", "catalan", "catala"]),
        ("gl", &["gl", "glg", "galician", "gallego", "galego"]),
        ("eu", &["eu", "eus", "baq", "basque", "euskera"]),
        ("ja", &["ja", "jpn", "jp", "japanese", "japones"]),
        ("ko", &["ko", "kor", "korean", "coreano"]),
        ("zh", &["zh", "chi", "zho", "chinese", "chino"]),
        ("ru", &["ru", "rus", "russian", "ruso"]),
        ("nl", &["nl", "dut", "nld", "dutch", "neerlandes"]),
        ("ar", &["ar", "ara", "arabic", "arabe"]),
        ("pl", &["pl", "pol", "polish", "polaco"]),
    ];
    let texto = formato::llano(texto);
    // «es-419» y «pt-BR» son variantes: cuenta la primera parte.
    let raiz = texto.split(['-', '_']).next()?;
    IDIOMAS
        .iter()
        .find(|(_, formas)| formas.contains(&raiz))
        .map(|(codigo, _)| *codigo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_engines::verificacion::Resumen;

    #[test]
    fn un_trozo_se_da_con_la_extension_que_dice_ser() {
        use SourceKind as F;
        for (url, kind, de_audio, espera) in [
            (
                "https://upload.wikimedia.org/a.oga",
                F::WikimediaCommons,
                true,
                Some("ogg"),
            ),
            (
                "https://archive.org/v.MP4",
                F::InternetArchive,
                false,
                Some("mp4"),
            ),
            ("https://archive.org/v.mp4", F::InternetArchive, true, None),
            ("https://archive.org/v.exe", F::InternetArchive, false, None),
        ] {
            assert_eq!(extension_de_un_trozo(url, kind, de_audio), espera, "{url}");
        }
    }

    fn archivo(indice: usize, ruta: &str) -> Archivo {
        Archivo {
            indice,
            ruta: ruta.into(),
            tamano: 10,
            bajado: 0,
            elegido: true,
            prioritario: false,
            recuperable: None,
        }
    }

    fn pista(id: i64, tipo: Tipo, idioma: Option<&str>, titulo: &str, puesta: bool) -> Pista {
        Pista {
            id,
            tipo,
            titulo: (!titulo.is_empty()).then(|| titulo.to_owned()),
            idioma: idioma.map(str::to_owned),
            codec: None,
            perfil: None,
            flujo: None,
            canales: None,
            origen: None,
            puesta,
            segunda: false,
            forzada: false,
            para_sordos: false,
            para_ciegos: false,
            medida: None,
        }
    }

    fn viendo() -> State {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(600.0, 3_600.0, 0.5);
        s.viendo = Some(v);
        s
    }

    /// En la app instalada la imagen de antes se quedaba quieta y los mandos se iban: parecía colgada.
    #[test]
    fn un_salto_que_tarda_se_dice_y_no_se_lleva_los_mandos() {
        let mut s = viendo();
        recibir_suceso(&mut s, 7, Suceso::Listo);
        let v = s.viendo.as_mut().expect("abierto");
        (v.fase, v.pausa, v.ofrece, v.controles) = (Fase::Abierto, false, None, true);
        assert!(!v.hacen_falta_controles());
        recibir_suceso(&mut s, 7, Suceso::Saltando(true));
        let v = s.viendo.as_mut().expect("abierto");
        assert!(v.hacen_falta_controles(), "no se van a medio salto");
        assert!(!v.mirar_el_salto(&mut Tx::default()) && !v.tarda_en_saltar);
        v.saltando = std::time::Instant::now().checked_sub(SE_NOTA);
        // Otro encima no vuelve a contar desde cero.
        recibir_suceso(&mut s, 7, Suceso::Saltando(true));
        let v = s.viendo.as_mut().expect("abierto");
        assert!(v.mirar_el_salto(&mut Tx::default()) && v.tarda_en_saltar);
        assert_eq!(
            a_que_se_espera(&State::default(), &Viendo::nuevo(1, "b", 0, Path::new("b"))),
            "Llegando"
        );
        recibir_suceso(&mut s, 7, Suceso::Saltando(false));
        let v = s.viendo.as_mut().expect("abierto");
        assert!(v.mirar_el_salto(&mut Tx::default()) && !v.tarda_en_saltar);
        assert!(!v.hacen_falta_controles());
        // Lo que se repite salta solo: no saca los mandos.
        v.controles = false;
        recibir_suceso(&mut s, 7, Suceso::Saltando(true));
        assert!(!s.viendo.as_ref().expect("abierto").hacen_falta_controles());
    }

    /// Tras un clic muy corto, la barra se quedó pegada al puntero.
    #[test]
    fn si_se_pierde_el_soltar_la_barra_se_suelta_donde_estaba() {
        let mut s = viendo();
        assert!(sigue_apretada(&mut s, true));
        arrastrar(&mut s, 316.0, false);
        let v = s.viendo.as_mut().expect("abierto");
        assert_eq!(v.soltar_lo_perdido(true), None);
        assert_eq!(v.soltar_lo_perdido(false), None, "puede estar llegando");
        v.sin_apretar = std::time::Instant::now()
            .checked_sub(SIN_SOLTAR)
            .map(|d| (d, 316.0));
        v.arrastre = Some(330.0);
        assert_eq!(v.soltar_lo_perdido(false), Some(316.0), "no donde va ahora");
        arrastrar(&mut s, 316.0, true);
        assert!(
            !sigue_apretada(&mut s, false),
            "lo que siga moviendo no cuenta"
        );
        assert!(
            sigue_apretada(&mut s, true),
            "hasta que se apriete otra vez"
        );
        let v = s.viendo.as_ref().expect("abierto");
        assert_eq!((v.arrastre, v.tiempo), (None, 316.0));
    }

    /// Con su servidor apagado, al reproductor se le acaba el archivo a la mitad: ni está visto ni toca el siguiente.
    #[test]
    fn que_se_apague_el_servidor_no_es_haberlo_visto() {
        for (tiempo, visto) in [(600.0, false), (3_590.0, true)] {
            let mut s = viendo();
            let v = s.viendo.as_mut().expect("abierto");
            v.ruta = "/.undaload-servidores/x/Películas/M (1931)/M (1931).mkv".into();
            v.tiempo = tiempo;
            recibir_suceso(&mut s, 7, Suceso::Final(true));
            let v = s.viendo.as_ref().expect("abierto");
            assert_eq!(v.acabado, visto, "{tiempo}");
            assert_eq!(matches!(v.fase, Fase::Fallo(_)), !visto);
            assert!(
                visto || v.desde == tiempo,
                "al volver a intentarlo, por donde iba"
            );
        }
    }

    /// Un reproductor vivo y mudo, o un macOS que no acaba de revisarlo, dejaban «Abriendo» para siempre.
    /// Sonaba sin nada a la vista: la barra se había cerrado con la canción de antes.
    #[test]
    fn lo_que_se_pone_a_sonar_ensena_su_barra_aunque_se_hubiera_cerrado() {
        let mut s = State::default();
        let archivos = || {
            vec![Archivo {
                indice: 0,
                ruta: PathBuf::from("/bajado/canon.mp3"),
                tamano: 10,
                bajado: 10,
                elegido: true,
                prioritario: false,
                recuperable: None,
            }]
        };
        for vez in 0..2 {
            let archivos = archivos();
            abrir(&mut s, "aa", 0, &archivos[0].ruta.clone(), archivos);
            assert!(s.musica.hay() && crate::musica::abierta(&s), "vez {vez}");
            crate::musica::cerrar(&mut s);
            assert!(!s.musica.hay() && s.viendo.is_none());
        }
    }

    #[test]
    fn si_nadie_contesta_se_deja_de_esperar_y_hay_salida() {
        let abriendo = || {
            let mut s = viendo();
            s.viendo.as_mut().unwrap().fase = Fase::Abriendo;
            s
        };
        for (quien, dice) in [(Quien::Reproductor, "no contesta"), (Quien::Mac, "macOS")] {
            let mut s = abriendo();
            no_contesta(&mut s, 8, quien);
            assert_eq!(
                s.viendo.as_ref().unwrap().fase,
                Fase::Abriendo,
                "es de otro"
            );
            no_contesta(&mut s, 7, quien);
            // El proceso que se ha soltado cuenta que ha muerto: no abre otra ventana solo.
            recibir_suceso(&mut s, 7, Suceso::Muerto);
            let v = s.viendo.as_ref().expect("sigue ahí, con sus botones");
            assert!(
                matches!(&v.fase, Fase::Fallo(m) if m.contains(dice)),
                "{:?}",
                v.fase
            );
            assert!(v.reproductor.is_none());
        }
        // Contesta y es el archivo el que tarda: se espera, y se dice.
        let mut s = abriendo();
        s.viendo.as_mut().unwrap().listo = true;
        no_contesta(&mut s, 7, Quien::Reproductor);
        let v = s.viendo.as_ref().unwrap();
        assert!(v.tarda && v.fase == Fase::Abriendo);
        // Ya se ve: el plazo no cambia nada.
        let mut s = viendo();
        s.viendo.as_mut().unwrap().fase = Fase::Abierto;
        no_contesta(&mut s, 7, Quien::Reproductor);
        assert_eq!(s.viendo.as_ref().unwrap().fase, Fase::Abierto);

        vigilar_que_conteste(&s, 7, Duration::from_millis(10));
        let limite = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(e) = s.entorno.siguiente_evento() {
                assert!(matches!(e, Evento::NoContesta(7, Quien::Reproductor)));
                break;
            }
            assert!(std::time::Instant::now() < limite, "no avisa");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Un vídeo del disco visto en privado se apuntaba como cualquier otro.
    #[test]
    fn en_privado_no_se_apunta_ni_lo_de_este_mac() {
        let mut s = viendo();
        let ir_a = |s: &mut State, segundo: f64| {
            let v = s.viendo.as_mut().unwrap();
            (v.fase, v.duracion, v.tiempo) = (Fase::Abierto, Some(6_000.0), segundo);
            seguir::apuntar(s, false);
        };
        let por_donde = |s: &State| {
            let v = s.viendo.as_ref().unwrap();
            let de_la_obra = crate::continuar::por_donde(s, &v.id, &v.ruta).map(|v| v.segundo);
            let suyo = s.por_donde_iba.get(&(v.id.clone(), v.indice));
            (suyo.map(|v| v.segundo), de_la_obra)
        };
        ir_a(&mut s, 600.0);
        let antes = por_donde(&s);
        assert_eq!(antes.0, Some(600.0));
        al_encender_privada(&mut s);
        s.preferencias.privada = true;
        ir_a(&mut s, 1_200.0);
        assert_eq!(por_donde(&s), antes, "sigue donde se dejó antes");
        // Ni al apagarla: lo que se empezó a ver así, así acaba.
        al_apagar_privada(&mut s);
        s.preferencias.privada = false;
        ir_a(&mut s, 1_800.0);
        assert_eq!(por_donde(&s), antes);
        assert!(s.viendo.as_ref().unwrap().sin_rastro(&s));
    }

    /// Entrar en privado, abrir, salir y cerrar. Lo que entra solo detrás es lo mismo; lo que se elige, ya no.
    #[test]
    fn un_video_abierto_en_privado_no_se_apunta_ni_al_salir_ni_al_cerrar() {
        for (solo, se_apunta) in [(None, false), (Some(true), false), (Some(false), true)] {
            let mut s = viendo();
            s.preferencias.privada = true;
            al_apagar_privada(&mut s);
            s.preferencias.privada = false;
            if let Some(solo) = solo {
                let dos = detras::de_archivo(&s, None, Path::new("/v/Dos.mkv"));
                detras::a_continuacion(&mut s, vec![dos]);
                seguir::pasar_al_siguiente(&mut s, solo);
                let p = s.por_abrir.take().expect("se pide el siguiente");
                assert_eq!(p.en_privado, solo, "lo que entra solo sigue siendo privado");
                let mut v = Viendo::nuevo(8, &p.id, 0, Path::new("/v/Dos.mkv"));
                v.en_privado = p.en_privado;
                s.viendo = Some(v);
            }
            let v = s.viendo.as_mut().unwrap();
            (v.fase, v.duracion, v.tiempo) = (Fase::Abierto, Some(6_000.0), 900.0);
            let (de, ruta) = ((v.id.clone(), v.indice), v.ruta.clone());
            cerrar(&mut s);
            assert_eq!(s.por_donde_iba.contains_key(&de), se_apunta, "{solo:?}");
            let sigue = crate::continuar::por_donde(&s, &de.0, &ruta);
            assert_eq!(sigue.is_some(), se_apunta, "{solo:?}");
        }
    }

    #[test]
    fn lo_de_los_colores_se_dice_una_vez_por_video() {
        let mut s = viendo();
        let numero = s.viendo.as_ref().unwrap().numero;
        recibir_suceso(&mut s, numero, Suceso::SinSusColores);
        let dicho = s.aviso.take().expect("se dice");
        assert!(dicho.texto.contains("Los colores") && dicho.lleva.is_none());
        assert_eq!(s.errores_por_leer(), 0, "no ha fallado nada");
        recibir_suceso(&mut s, numero, Suceso::SinSusColores);
        assert!(s.aviso.is_none(), "al volver a abrirlo ya se sabe");
        s.viendo.as_mut().unwrap().ruta = PathBuf::from("/otra/pelicula.mkv");
        recibir_suceso(&mut s, numero, Suceso::SinSusColores);
        assert!(s.aviso.is_some(), "de otro, sí");
    }

    #[test]
    fn lo_que_se_pide_para_la_tele_abre_su_lista_tambien_si_solo_suena() {
        let mut s = viendo();
        s.viendo.as_mut().unwrap().a_la_tele = true;
        let numero = s.viendo.as_ref().unwrap().numero;
        // Sin saber aún qué trae, se espera.
        recibir_suceso(&mut s, numero, Suceso::Pistas(Vec::new()));
        assert!(s.viendo.as_ref().unwrap().a_la_tele && s.aviso.is_none());
        let audio = vec![pista(1, Tipo::Audio, None, "", true)];
        recibir_suceso(&mut s, numero, Suceso::Pistas(audio));
        let v = s.viendo.as_ref().unwrap();
        assert!(!v.a_la_tele && v.panel_tele && v.tele.is_none());
        // La primera vez se cuenta para qué es el permiso antes de preguntar a la red.
        assert!(v.busca.as_ref().is_some_and(|b| b.por_explicar));
        assert!(s.aviso.is_none());
        let mut s = viendo();
        s.viendo.as_mut().unwrap().a_la_tele = true;
        let caratula = vec![pista(1, Tipo::Caratula, None, "", true)];
        recibir_suceso(&mut s, numero, Suceso::Pistas(caratula));
        assert!(!s.viendo.as_ref().unwrap().panel_tele && s.aviso.is_some());
    }

    /// Abre un episodio en su propia descarga y devuelve lo que se le ordena al reproductor.
    fn episodio(
        s: &mut State,
        numero: u64,
        ruta: &str,
    ) -> std::rc::Rc<std::cell::RefCell<Vec<Orden>>> {
        let mut v = Viendo::nuevo(numero, &format!("d{numero}"), 0, Path::new(ruta));
        v.mostrar(600.0, 3_600.0, 0.5);
        let ordenes = v.escuchar_ordenes();
        s.viendo = Some(v);
        recibir_suceso(s, numero, Suceso::Listo);
        ordenes
    }

    #[test]
    fn lo_elegido_en_un_episodio_vale_para_el_siguiente_aunque_venga_en_otra_descarga() {
        let mut s = State::default();
        episodio(&mut s, 1, "Silo.S01E01.mkv");
        let del_uno = vec![
            pista(1, Tipo::Audio, Some("eng"), "", true),
            pista(2, Tipo::Audio, Some("spa"), "", false),
            pista(1, Tipo::Subtitulos, Some("eng"), "SDH", false),
            pista(2, Tipo::Subtitulos, Some("fre"), "", false),
        ];
        recibir_suceso(&mut s, 1, Suceso::Pistas(del_uno.clone()));
        elegir_pista(&mut s, Tipo::Audio, Some(2));
        elegir_pista(&mut s, Tipo::Subtitulos, Some(2));
        recibir_suceso(
            &mut s,
            1,
            Suceso::Pistas(
                del_uno
                    .into_iter()
                    .map(|p| Pista {
                        puesta: p.id == 2,
                        ..p
                    })
                    .collect(),
            ),
        );
        mover_subtitulos(&mut s, 1.5);
        cambiar_tamano(&mut s, 20.0);
        poner_velocidad(&mut s, 1.25);
        poner_volumen(&mut s, 35.0, true);

        // Otra descarga, con las pistas en otro orden.
        let ordenes = episodio(&mut s, 2, "Silo.S01E02.720p.mkv");
        let del_dos = vec![
            pista(1, Tipo::Audio, Some("es"), "", false),
            pista(2, Tipo::Audio, Some("en"), "", true),
            pista(1, Tipo::Subtitulos, Some("fr"), "", false),
        ];
        recibir_suceso(&mut s, 2, Suceso::Pistas(del_dos));
        let ordenes = ordenes.borrow();
        assert!(ordenes.contains(&Orden::Velocidad(1.25)), "{ordenes:?}");
        assert!(ordenes.contains(&Orden::Audio(1)), "{ordenes:?}");
        assert!(ordenes.contains(&Orden::Subtitulos(Some(1))), "{ordenes:?}");
        assert_eq!((volumen(&s), tamano(&s)), (35.0, 120.0));
        assert_eq!(s.como_se_ve["serie:silo"].retraso, Some(1.5));

        // Otra obra no hereda ni la velocidad ni las pistas.
        let ordenes = episodio(&mut s, 3, "Metropolis (1927).mkv");
        let suyas = vec![
            pista(1, Tipo::Audio, Some("ger"), "", true),
            pista(2, Tipo::Audio, Some("spa"), "", false),
        ];
        recibir_suceso(&mut s, 3, Suceso::Pistas(suyas));
        let ordenes = ordenes.borrow();
        assert!(ordenes.contains(&Orden::Velocidad(1.0)));
        assert!(!ordenes.iter().any(|o| matches!(o, Orden::Audio(_))));
    }

    #[test]
    fn haber_quitado_los_subtitulos_tambien_se_recuerda() {
        let mut s = State::default();
        let con = |puesta| {
            vec![
                pista(1, Tipo::Audio, Some("eng"), "", true),
                pista(1, Tipo::Subtitulos, Some("spa"), "", puesta),
            ]
        };
        let ordenes = episodio(&mut s, 1, "Silo.S01E01.mkv");
        recibir_suceso(&mut s, 1, Suceso::Pistas(con(false)));
        assert!(
            ordenes.borrow().contains(&Orden::Subtitulos(Some(1))),
            "sin haber elegido, los que hay en español"
        );
        elegir_pista(&mut s, Tipo::Subtitulos, None);
        let ordenes = episodio(&mut s, 2, "Silo.S01E02.mkv");
        recibir_suceso(&mut s, 2, Suceso::Pistas(con(true)));
        let puestos: Vec<_> = ordenes
            .borrow()
            .iter()
            .filter(|o| matches!(o, Orden::Subtitulos(_)))
            .cloned()
            .collect();
        assert_eq!(puestos, [Orden::Subtitulos(None)]);
    }

    #[test]
    fn lo_recordado_sobrevive_a_cerrar_la_app() {
        let mut s = State::default();
        episodio(&mut s, 1, "Silo.S01E01.mkv");
        poner_velocidad(&mut s, 1.5);
        let motores = s.entorno.motores();
        let tope = std::time::Instant::now() + Duration::from_secs(10);
        while motores.store().como_se_ven().expect("leer").is_empty() {
            assert!(std::time::Instant::now() < tope, "no se guarda");
            std::thread::sleep(Duration::from_millis(5));
        }
        s.como_se_ve.clear();
        leer_como_se_ven(&mut s);
        episodio(&mut s, 2, "Silo.S01E02.mkv");
        assert_eq!(velocidad(&s), 1.5);
    }

    #[test]
    fn se_ofrece_ver_los_videos_y_escuchar_los_audios() {
        assert_eq!(invitacion(Path::new("a/B.MKV")), Some("Ver ahora"));
        assert_eq!(invitacion(Path::new("tema.flac")), Some("Escuchar"));
        assert_eq!(invitacion(Path::new("libro.epub")), None);
        assert_eq!(invitacion(Path::new("mkv")), None);
    }

    #[test]
    fn cada_episodio_lleva_sus_subtitulos_y_primero_los_espanoles() {
        let archivos = [
            archivo(0, "Serie/Capítulo.1.mkv"),
            archivo(1, "Serie/Capítulo.2.mkv"),
            archivo(2, "Serie/Capítulo.1.en.srt"),
            archivo(3, "Serie/Capítulo.1.Español.ass"),
            archivo(4, "Serie/Subs/Capítulo.2/3_Spanish.srt"),
            archivo(5, "Serie/Capítulo.1.Comentario del director.srt"),
            Archivo {
                elegido: false,
                ..archivo(6, "Serie/Capítulo.1.fr.srt")
            },
        ];
        let del_uno = subtitulos_de(&archivos[0].ruta, &archivos);
        let resumen: Vec<_> = del_uno
            .iter()
            .map(|s| (s.indice, s.idioma, s.titulo.as_str()))
            .collect();
        assert_eq!(
            resumen,
            [
                (Some(3), Some("es"), ""),
                (Some(2), Some("en"), ""),
                (Some(5), None, "Comentario del director")
            ]
        );
        let del_dos = subtitulos_de(&archivos[1].ruta, &archivos);
        assert_eq!((del_dos.len(), del_dos[0].indice), (1, Some(4)));
        // Con un solo vídeo son suyos aunque se llamen de otra forma.
        let pelicula = [archivo(0, "Peli.mp4"), archivo(1, "Subs/spa.srt")];
        assert_eq!(
            subtitulos_de(&pelicula[0].ruta, &pelicula)[0].idioma,
            Some("es")
        );
    }

    #[test]
    fn con_el_sonido_en_otro_idioma_se_ponen_los_subtitulos_espanoles() {
        let ingles = pista(1, Tipo::Audio, Some("eng"), "", true);
        let forzados = pista(1, Tipo::Subtitulos, Some("spa"), "Forzados", false);
        let completos = pista(2, Tipo::Subtitulos, Some("es-ES"), "", false);
        let lista = [ingles.clone(), forzados.clone(), completos.clone()];
        assert_eq!(subtitulos_que_faltan(&lista), Some(2));
        assert_eq!(subtitulos_que_faltan(&[ingles, forzados]), None);
        let espanol = pista(1, Tipo::Audio, Some("spa"), "", true);
        assert_eq!(subtitulos_que_faltan(&[espanol, completos.clone()]), None);
        let sin_decir = pista(1, Tipo::Audio, None, "", true);
        assert_eq!(subtitulos_que_faltan(&[sin_decir, completos]), None);
    }

    #[test]
    fn con_malware_no_se_abre_y_lo_abierto_se_cierra() {
        let malo = Verificacion::Hecha(Resumen {
            aislados: vec!["a.mkv".into()],
            ..Resumen::default()
        });
        let mut s = viendo();
        // El veredicto llega mientras se ve.
        crate::runtime::aplicar(&mut s, Evento::Verificacion("aa".into(), malo));
        assert!(s.viendo.is_none());
        abrir(&mut s, "aa", 0, Path::new("a.mkv"), vec![]);
        assert!(s.viendo.is_none());
        assert_eq!(s.aviso.as_ref().map(|a| a.tono.malo()), Some(true));
    }

    #[test]
    fn quitar_la_descarga_deja_de_enseñarla_y_quitar_otra_no() {
        let mut s = viendo();
        crate::runtime::ordenar(&mut s, crate::runtime::Orden::Quitar, "bb");
        assert!(s.viendo.is_some());
        crate::runtime::ordenar(&mut s, crate::runtime::Orden::Pausar, "aa");
        assert!(s.viendo.is_some(), "en pausa se sigue viendo lo que haya");
        crate::runtime::ordenar(&mut s, crate::runtime::Orden::Papelera, "aa");
        assert!(s.viendo.is_none());
    }

    #[test]
    fn al_volver_sigue_por_donde_iba_salvo_al_final() {
        let mut s = viendo();
        cerrar(&mut s);
        assert_eq!(s.por_donde_iba[&("aa".to_owned(), 0)].segundo, 600.0);
        let mut s = viendo();
        if let Some(v) = &mut s.viendo {
            v.tiempo = 3_590.0;
        }
        cerrar(&mut s);
        assert_eq!(s.por_donde_iba[&("aa".to_owned(), 0)].segundo, 0.0);
    }

    #[test]
    fn lo_que_llega_de_un_reproductor_anterior_no_cuenta() {
        let mut s = viendo();
        recibir_suceso(&mut s, 6, Suceso::Tiempo(5.0));
        recibir_suceso(&mut s, 6, Suceso::Muerto);
        assert_eq!(s.viendo.as_ref().map(Viendo::ahora), Some(600.0));
        recibir_suceso(&mut s, 7, Suceso::Tiempo(5.0));
        assert_eq!(s.viendo.as_ref().map(Viendo::ahora), Some(5.0));
    }

    #[test]
    fn si_se_cae_lo_dice_y_recuerda_el_segundo() {
        let mut s = viendo();
        recibir_suceso(&mut s, 7, Suceso::Listo);
        recibir_suceso(&mut s, 7, Suceso::Muerto);
        assert!(matches!(
            s.viendo.as_ref().map(|v| &v.fase),
            Some(Fase::Fallo(_))
        ));
        assert_eq!(s.por_donde_iba[&("aa".to_owned(), 0)].segundo, 600.0);
    }

    #[test]
    fn si_llenaba_el_disco_lo_dice_y_no_se_abre_en_otra_ventana() {
        for listo in [false, true] {
            let mut s = viendo();
            s.viendo.as_mut().unwrap().listo = listo;
            recibir_suceso(&mut s, 7, Suceso::Llenaba);
            recibir_suceso(&mut s, 7, Suceso::Muerto);
            let v = s.viendo.as_ref().expect("sigue ahí, con sus botones");
            assert!(matches!(&v.fase, Fase::Fallo(m) if m.contains("llenando el disco")));
            assert!(v.reproductor.is_none() && s.aparte.is_none());
            assert_eq!(s.por_donde_iba[&("aa".to_owned(), 0)].segundo, 600.0);
        }
    }

    #[test]
    fn si_no_se_puede_incrustar_se_abre_en_su_ventana_y_se_cierra_con_la_descarga() {
        use undaload_engines::store::Descarga;
        use undaload_engines::{EngineKind, EstadoDescarga};
        let base = std::env::temp_dir().join(format!("undaload-aparte-{}", std::process::id()));
        let datos = base.join("datos");
        // Un mpv que no trae sus bibliotecas al lado no se puede incrustar. Hace de él un programa
        // que sigue abierto reciba lo que reciba.
        std::fs::create_dir_all(datos.join("reproductor")).expect("carpeta");
        std::os::unix::fs::symlink("/usr/bin/yes", datos.join("reproductor/mpv")).expect("mpv");
        let video = base.join("a.mkv");
        std::fs::write(&video, "vídeo").expect("vídeo");
        let mut s = State {
            entorno: crate::runtime::Entorno::en(&datos, &base.join("bajadas")).expect("entorno"),
            ..State::default()
        };
        let descarga = Descarga {
            infohash: "aa".into(),
            nombre: "a".into(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(video.display().to_string()),
        };
        s.entorno.motores().store().alta(&descarga).expect("alta");
        abrir(&mut s, "aa", 0, &video, vec![]);
        let limite = std::time::Instant::now() + Duration::from_secs(10);
        while s.aparte.is_none() {
            assert!(std::time::Instant::now() < limite, "no se abre");
            std::thread::sleep(Duration::from_millis(10));
            crate::runtime::poll(&mut s, 0.0, &mut Tx::default());
        }
        assert!(s.viendo.is_none(), "aquí no queda nada a medias");
        let mut aparte = s.aparte.take().expect("abierto");
        assert!(aparte.terminado().is_none());
        let numero = aparte.proceso.id().to_string();
        s.aparte = Some(aparte);
        soltar(&mut s, "aa");
        let vive = std::process::Command::new("/bin/kill")
            .args(["-0", &numero])
            .stderr(std::process::Stdio::null())
            .status()
            .expect("kill");
        assert!(!vive.success(), "al quitar la descarga se cierra");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn un_mpv_aparte_no_puede_escribir_y_si_no_se_abre_se_dice() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("undaload-encerrado-{}", std::process::id()));
        let datos = base.join("datos");
        let mpv = datos.join("reproductor/mpv");
        std::fs::create_dir_all(datos.join("reproductor")).expect("carpeta");
        let fuera = base.join("fuera");
        let guion = format!("#!/bin/sh\necho hola > '{}'\nexit 1\n", fuera.display());
        std::fs::write(&mpv, guion).expect("mpv");
        std::fs::set_permissions(&mpv, std::fs::Permissions::from_mode(0o755)).expect("permiso");
        let video = base.join("a.mkv");
        std::fs::write(&video, "vídeo").expect("vídeo");
        let mut s = State {
            entorno: crate::runtime::Entorno::en(&datos, &base.join("bajadas")).expect("entorno"),
            ..State::default()
        };
        let descarga = undaload_engines::store::Descarga {
            infohash: "aa".into(),
            nombre: "a".into(),
            motor: undaload_engines::EngineKind::Directa,
            estado: undaload_engines::EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(video.display().to_string()),
        };
        s.entorno.motores().store().alta(&descarga).expect("alta");
        abrir(&mut s, "aa", 0, &video, vec![]);
        let limite = std::time::Instant::now() + Duration::from_secs(10);
        let dicho = |s: &State| {
            s.aviso
                .as_ref()
                .is_some_and(|a| a.texto.contains("Mostrar en el Finder"))
        };
        while !dicho(&s) {
            assert!(std::time::Instant::now() < limite, "no se dice nada");
            std::thread::sleep(Duration::from_millis(10));
            crate::runtime::poll(&mut s, 0.0, &mut Tx::default());
        }
        assert!(!fuera.exists(), "ha escrito fuera de la caja");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn el_teclado_maneja_el_reproductor_y_los_controles_se_apartan() {
        use rune::{App, Env, Mods};
        let app = App::new(crate::app_spec_aislada()).on_key_capture(tecla);
        let mut rt = app.headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| {
            s.foco = None;
            s.viendo = viendo().viendo;
        });
        // Cada tecla se atiende en el fotograma siguiente.
        let pulsar = |rt: &mut rune::Runtime<State>, tecla: Key| {
            rt.key(rune::KeyEvent {
                key: tecla,
                mods: Mods::default(),
            });
            rt.frame(0.02);
        };
        let espacio = || Key::Text(" ".into());
        rt.frame(0.0);
        rt.frame(0.02);
        assert!(rt.find("controles").is_some());
        pulsar(&mut rt, espacio());
        assert_eq!(rt.state.viendo.as_ref().map(|v| v.pausa), Some(true));
        pulsar(&mut rt, Key::Right);
        assert_eq!(rt.state.viendo.as_ref().map(Viendo::ahora), Some(610.0));
        pulsar(&mut rt, Key::Down);
        assert!((rt.state.preferencias.volumen - 75.0).abs() < 0.01);
        // En pausa se quedan; en marcha se van solos y vuelven al mover el puntero.
        let visibles = |rt: &rune::Runtime<State>| rt.state.viendo.as_ref().map(|v| v.controles);
        rt.frame(4.0);
        assert_eq!(visibles(&rt), Some(true));
        pulsar(&mut rt, espacio());
        rt.frame(4.0);
        assert_eq!(visibles(&rt), Some(false));
        rt.pointer_move(500.0, 300.0);
        rt.frame(0.02);
        assert_eq!(visibles(&rt), Some(true));
        pulsar(&mut rt, Key::Escape);
        assert!(rt.state.viendo.is_none(), "Escape deja de ver");
    }

    /// Un vídeo con dos sonidos, cuatro subtítulos y dos capítulos, y las órdenes que recibe.
    fn completo() -> (State, std::rc::Rc<std::cell::RefCell<Vec<Orden>>>) {
        let mut s = viendo();
        let v = s.viendo.as_mut().expect("abierto");
        v.pistas = vec![
            pista(1, Tipo::Imagen, None, "", true),
            pista(1, Tipo::Audio, Some("eng"), "Stereo", true),
            pista(2, Tipo::Audio, Some("spa"), "", false),
            pista(1, Tipo::Subtitulos, Some("en"), "full", false),
            pista(2, Tipo::Subtitulos, Some("es"), "full", true),
            pista(3, Tipo::Subtitulos, Some("fr"), "full", false),
            pista(4, Tipo::Subtitulos, Some("sv"), "full", false),
        ];
        v.capitulos = [("Chapter 1", 0.0), ("El pueblo", 700.0)]
            .map(|(titulo, desde)| Capitulo {
                titulo: Some(titulo.into()),
                desde,
            })
            .to_vec();
        let ordenes = v.de_prueba();
        (s, ordenes)
    }

    fn con_ventana(suyo: State) -> rune::Runtime<State> {
        use rune::{App, Env};
        let app = App::new(crate::app_spec_aislada()).on_key_capture(tecla);
        let mut rt = app.headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| {
            s.foco = None;
            s.viendo = suyo.viendo;
        });
        rt.frame(0.0);
        rt.frame(0.02);
        rt
    }

    fn pulsar(rt: &mut rune::Runtime<State>, tecla: Key, shift: bool) {
        rt.key(rune::KeyEvent {
            key: tecla,
            mods: rune::Mods {
                shift,
                ..rune::Mods::default()
            },
        });
        rt.frame(0.02);
    }

    /// Estaba el español, se pulsó S y puso el francés sin que se viera nada.
    #[test]
    fn toda_tecla_que_cambia_algo_dice_que_ha_puesto() {
        let (s, ordenes) = completo();
        let mut rt = con_ventana(s);
        let letra = |t: &str| Key::Text(t.into());
        for (tecla, shift, dice) in [
            // Los de la persona van delante: tras el español va el inglés, que es el primero del archivo.
            (letra("s"), false, "Subtítulos: Inglés"),
            (letra("a"), false, "Sonido: Español"),
            (letra("."), false, "Velocidad: 1,25×"),
            (letra(","), false, "Velocidad: 1×"),
            (Key::Down, false, "Volumen: 75 %"),
            (Key::Up, false, "Volumen: 80 %"),
            (letra("m"), false, "Sin sonido"),
            (letra("m"), false, "Con sonido"),
            (letra("x"), false, "Subtítulos: salen 0,1 s después"),
            (letra("+"), false, "Tamaño de los subtítulos: 110 %"),
            (letra("-"), false, "Tamaño de los subtítulos: 100 %"),
            (Key::Up, true, "Altura de los subtítulos: 5 %"),
            (Key::Down, true, "Altura de los subtítulos: 0 %"),
            (letra("h"), false, "Sonido: +0,05 s"),
            (letra("]"), false, "El pueblo"),
            (Key::Right, false, "11:50 de 1:00:00"),
            (letra("s"), true, "También, arriba: Inglés"),
        ] {
            pulsar(&mut rt, tecla.clone(), shift);
            let v = rt.state.viendo.as_ref().expect("abierto");
            assert_eq!(v.letrero(), Some(dice), "{tecla:?}");
            for _ in 0..6 {
                rt.frame(0.05);
            }
            // Se ve sobre la imagen y VoiceOver lo lee.
            let visto = rt.elements().iter().any(|e| {
                e.path.contains("letrero") && e.text.as_deref() == Some(dice) && e.opacity > 0.9
            });
            assert!(visto, "no se ve «{dice}»");
            let leido = rt.take_announcements();
            assert_eq!(
                leido.iter().filter(|(que, _)| que == dice).count(),
                1,
                "VoiceOver lee {leido:?}"
            );
        }
        assert!(ordenes.borrow().contains(&Orden::Subtitulos(Some(1))));
        // Tras el último, ninguno, y también se dice.
        rt.update(|s, _| {
            for p in &mut s.viendo.as_mut().expect("abierto").pistas {
                p.puesta = p.tipo != Tipo::Subtitulos || p.id == 4;
            }
        });
        pulsar(&mut rt, letra("s"), false);
        let v = rt.state.viendo.as_ref().expect("abierto");
        assert_eq!(v.letrero(), Some("Sin subtítulos"));
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Subtitulos(None)));
    }

    /// Los subtítulos y la audiodescripción, de un toque, como el sonido: es lo que pide la norma europea (EN 301 549, 7.3).
    #[test]
    fn subtitulos_y_audiodescripcion_se_ponen_y_se_quitan_de_un_toque() {
        let (mut s, ordenes) = completo();
        let v = s.viendo.as_mut().expect("abierto");
        let mut descrito = pista(3, Tipo::Audio, Some("es"), "", false);
        descrito.para_ciegos = true;
        v.pistas = vec![
            pista(1, Tipo::Audio, Some("en"), "", true),
            pista(2, Tipo::Audio, Some("es"), "", false),
            descrito,
            pista(1, Tipo::Subtitulos, Some("es"), "Forzados", true),
            pista(2, Tipo::Subtitulos, Some("en"), "", false),
            pista(3, Tipo::Subtitulos, Some("es"), "", false),
        ];
        s.cine.idiomas = Mios::de(&["es-ES".to_owned()]);
        let poner = |s: &mut State| {
            let ultima = ordenes.borrow().last().cloned();
            let (tipo, id) = match ultima {
                Some(Orden::Subtitulos(id)) => (Tipo::Subtitulos, id),
                Some(Orden::Audio(id)) => (Tipo::Audio, Some(id)),
                otra => panic!("{otra:?}"),
            };
            for p in &mut s.viendo.as_mut().expect("abierto").pistas {
                if p.tipo == tipo {
                    p.puesta = Some(p.id) == id;
                }
            }
            id
        };
        // Salían solos los forzados: al encenderlos, los enteros; al quitarlos, otra vez aquellos.
        assert!(!s.viendo.as_ref().is_some_and(Viendo::con_enteros));
        alternar_subtitulos(&mut s);
        assert_eq!(poner(&mut s), Some(3));
        assert!(s.viendo.as_ref().is_some_and(Viendo::con_enteros));
        alternar_subtitulos(&mut s);
        assert_eq!(poner(&mut s), Some(1));
        // Si se habían elegido otros, vuelven esos.
        elegir_pista(&mut s, Tipo::Subtitulos, Some(2));
        poner(&mut s);
        alternar_subtitulos(&mut s);
        poner(&mut s);
        alternar_subtitulos(&mut s);
        assert_eq!(poner(&mut s), Some(2));

        // Sonaba en inglés, que no la trae: la que hay. Y de vuelta, el de antes.
        alternar_descripcion(&mut s);
        assert_eq!(poner(&mut s), Some(3));
        assert!(s.viendo.as_ref().is_some_and(Viendo::descrito));
        alternar_descripcion(&mut s);
        assert_eq!(poner(&mut s), Some(1));
        // Sin ella no se promete.
        s.viendo.as_mut().expect("abierto").pistas.remove(2);
        assert!(!s.viendo.as_ref().is_some_and(Viendo::se_puede_describir));
        let cuantas = ordenes.borrow().len();
        alternar_descripcion(&mut s);
        assert_eq!(ordenes.borrow().len(), cuantas);
    }

    /// Lo pedido en Accesibilidad de macOS se cumple sin tocar nada.
    #[test]
    fn se_abre_como_se_haya_pedido_en_accesibilidad() {
        let pistas = || {
            let mut descrito = pista(2, Tipo::Audio, Some("es"), "", false);
            descrito.para_ciegos = true;
            vec![
                pista(1, Tipo::Audio, Some("es"), "", true),
                descrito,
                pista(1, Tipo::Subtitulos, Some("es"), "", false),
            ]
        };
        let puestas = |pedido: undaload_sistema::accesibilidad::Pedido| {
            let (mut s, ordenes) = completo();
            s.cine.del_mac = aspecto::DelMac::de(pedido);
            let v = s.viendo.as_mut().expect("abierto");
            v.pistas.clear();
            let id = v.numero;
            ordenes.borrow_mut().clear();
            recibir_suceso(&mut s, id, Suceso::Pistas(pistas()));
            let dadas = ordenes.borrow().clone();
            (
                dadas.contains(&Orden::Audio(2)),
                dadas.contains(&Orden::Subtitulos(Some(1))),
            )
        };
        use undaload_sistema::accesibilidad::Pedido;
        assert_eq!(puestas(Pedido::default()), (false, false));
        let todo = Pedido {
            siempre_subtitulos: true,
            descrito: true,
            ..Pedido::default()
        };
        assert_eq!(puestas(todo), (true, true));
        // En otro idioma no se cambia solo: se quiere oír lo que se ve, pero en el suyo.
        let (mut s, _) = completo();
        let v = s.viendo.as_mut().expect("abierto");
        v.pistas = pistas();
        v.pistas[1].idioma = Some("en".to_owned());
        assert!(!idiomas::en_el_que_suena(v, 2));
        assert_eq!(idiomas::otro_sonido(v, true, &Mios::default()), Some(2));
    }

    /// Sin mover antes el ratón, con VoiceOver o con el tabulador se llega a todo, y nadie pulsa lo que no ve.
    #[test]
    fn los_controles_escondidos_siguen_para_quien_no_los_ve() {
        let (s, _) = completo();
        let mut rt = con_ventana(s);
        for _ in 0..30 {
            rt.frame(0.2);
        }
        let visibles = |rt: &rune::Runtime<State>| rt.state.viendo.as_ref().map(|v| v.controles);
        assert_eq!(visibles(&rt), Some(false));
        let arbol = rt.a11y_json();
        for boton in [
            "Dejar de ver (Esc)",
            "Pausar (espacio)",
            "Subtítulos (S)",
            "Sonido (A)",
            "Pantalla completa (F)",
        ] {
            assert!(arbol.contains(boton), "«{boton}» no está en el árbol");
        }
        let donde = |rt: &rune::Runtime<State>, clave: &str| {
            let todos = rt.elements();
            let suyo = todos.iter().find(|e| e.key.as_deref() == Some(clave));
            let e = suyo.expect("está");
            let [x, y, ancho, alto] = e.rect;
            (x + ancho / 2.0, y + alto / 2.0, e.opacity)
        };
        let (x, y, opacidad) = donde(&rt, "silencio");
        assert!(opacidad < 0.02, "no se ve: {opacidad}");
        // Con el ratón, ahí no hay botón: es la imagen.
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.02);
        let v = rt.state.viendo.as_ref().expect("abierto");
        assert!(!v.silencio && v.pausa, "ha pulsado un botón invisible");
        pulsar(&mut rt, Key::Text(" ".into()), false);
        for _ in 0..30 {
            rt.frame(0.2);
        }
        assert_eq!(visibles(&rt), Some(false));
        // Al llegar con el teclado, se enseñan.
        pulsar(&mut rt, Key::Tab, false);
        for _ in 0..10 {
            rt.frame(0.05);
        }
        assert_eq!(visibles(&rt), Some(true));
        assert!(donde(&rt, "silencio").2 > 0.95);
        // Y ahí se quedan mientras el teclado esté en uno: el espacio lo pulsaría sin verlo.
        for _ in 0..30 {
            rt.frame(0.2);
        }
        assert_eq!(visibles(&rt), Some(true));
    }

    /// Abierto con el teclado, el foco lo pone la ventana: no por eso se quedan los controles para siempre.
    #[test]
    fn abierto_con_el_teclado_los_controles_tambien_se_van() {
        let (s, _) = completo();
        let mut rt = con_ventana(State::default());
        pulsar(&mut rt, Key::Tab, false);
        pulsar(&mut rt, Key::Tab, false);
        rt.update(|x, _| x.viendo = s.viendo);
        for _ in 0..40 {
            rt.frame(0.2);
        }
        let v = rt.state.viendo.as_ref().expect("abierto");
        assert!(!v.controles);
    }

    #[test]
    fn mientras_macos_revisa_el_reproductor_se_dice_que_solo_pasa_una_vez() {
        use rune::{App, Env};
        let mut rt =
            App::new(crate::app_spec_aislada()).headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| {
            s.foco = None;
            s.viendo = viendo().viendo;
            let v = s.viendo.as_mut().expect("abierto");
            v.fase = Fase::Abriendo;
            let numero = v.numero;
            // La de otro vídeo, que ya se cerró, no cuenta.
            recibir_revision(s, numero + 1, Some(0.9));
            assert_eq!(s.viendo.as_ref().map(|v| &v.fase), Some(&Fase::Abriendo));
            recibir_revision(s, numero, Some(0.4));
            assert_eq!(
                s.viendo.as_ref().map(|v| &v.fase),
                Some(&Fase::Revisando(0.4))
            );
        });
        rt.frame(0.1);
        rt.frame(0.1);
        let elementos = rt.elements();
        for dice in [
            "Preparando el vídeo por primera vez",
            "Solo pasa una vez. Empezará solo.",
        ] {
            assert!(
                elementos.iter().any(|e| e.text.as_deref() == Some(dice)),
                "{dice}"
            );
        }
        // Al acabar arranca; aquí no hay reproductor, así que espera a que se instale.
        rt.update(|s, _| {
            let numero = s.viendo.as_ref().expect("abierto").numero;
            recibir_revision(s, numero, None);
            let fase = s.viendo.as_ref().map(|v| v.fase.clone());
            assert!(!matches!(fase, Some(Fase::Revisando(_))), "{fase:?}");
        });
    }

    #[test]
    fn el_titulo_entra_cuando_el_fondo_ya_ha_tapado_la_app() {
        use rune::{App, Env};
        let mut rt =
            App::new(crate::app_spec_aislada()).headless_runtime((1120.0, 740.0), Env::default());
        for _ in 0..3 {
            rt.frame(0.1);
        }
        rt.update(|s, tx| {
            // Como al pulsar «Ver».
            tx.animated();
            s.foco = None;
            s.viendo = viendo().viendo;
        });
        let mut se_ha_visto_a_medias = false;
        for _ in 0..40 {
            rt.frame(1.0 / 120.0);
            let elementos = rt.elements();
            let opacidad = |clave: &str| {
                let e = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
                e.map_or(0.0, |e| e.opacity)
            };
            let (fondo, titulo) = (opacidad("reproductor"), opacidad("cabecera-reproductor"));
            se_ha_visto_a_medias |= fondo > 0.05 && fondo < 0.95;
            assert!(
                titulo < 0.03 || fondo > 0.97,
                "fondo {fondo}, título {titulo}"
            );
        }
        assert!(se_ha_visto_a_medias, "el fondo sigue fundiéndose");
        let elementos = rt.elements();
        let titulo = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("cabecera-reproductor"));
        assert!(titulo.is_some_and(|e| e.opacity > 0.97));
    }

    #[test]
    fn se_ofrece_seguir_por_donde_se_dejo_y_se_decide_una_vez() {
        let vista = |segundo| Vista {
            segundo,
            retraso: 0.4,
        };
        let nuevo = |segundo, preguntar| {
            let mut s = viendo();
            if let Some(v) = &mut s.viendo {
                v.retomar(vista(segundo), preguntar);
            }
            s
        };
        let mira = |s: &State| {
            let v = s.viendo.as_ref().expect("abierto");
            (v.ofrece, v.ahora(), v.pausa, v.retraso)
        };
        let mut s = nuevo(2_536.0, true);
        assert_eq!(mira(&s), (Some(2_536.0), 2_536.0, true, 0.4));
        // El espacio también es seguir.
        alternar_pausa(&mut s);
        assert_eq!(mira(&s), (None, 2_536.0, false, 0.4));
        let mut s = nuevo(2_536.0, true);
        desde_el_principio(&mut s);
        assert_eq!(mira(&s), (None, 0.0, false, 0.4));
        // Por unos segundos no se pregunta.
        assert_eq!(mira(&nuevo(12.0, true)).0, None);
        // Tras un fallo se sigue sin preguntar por donde iba, no por lo guardado.
        assert_eq!(mira(&nuevo(2_536.0, false)), (None, 0.0, false, 0.4));
    }

    #[test]
    fn sin_saber_cuanto_dura_no_se_olvida_el_segundo_y_una_cancion_no_se_sigue() {
        let mut s = viendo();
        let v = s.viendo.as_mut().expect("abierto");
        v.duracion = None;
        assert_eq!(v.recuerdo(), 600.0);
        v.de_audio = true;
        v.duracion = Some(700.0);
        assert_eq!(v.recuerdo(), 600.0, "un audiolibro");
        v.duracion = Some(400.0);
        v.tiempo = 120.0;
        assert_eq!(v.recuerdo(), 0.0, "una canción");
    }

    #[test]
    fn lo_visto_llega_a_la_base_cada_rato_y_al_salir() {
        let base = std::env::temp_dir().join(format!("undaload-seguir-{}", std::process::id()));
        let mut s = viendo();
        s.entorno = crate::runtime::Entorno::en(&base, &base.join("bajadas")).expect("entorno");
        recibir_suceso(&mut s, 7, Suceso::Tiempo(640.0));
        let guardada = |s: &State| s.entorno.motores().store().vista("aa", 0).expect("leer");
        let limite = std::time::Instant::now() + Duration::from_secs(5);
        while guardada(&s).map(|v| v.segundo) != Some(640.0) {
            assert!(std::time::Instant::now() < limite, "no se apunta");
            std::thread::sleep(Duration::from_millis(5));
        }
        recibir_suceso(&mut s, 7, Suceso::Tiempo(645.0));
        al_salir(&mut s, &mut Tx::default());
        assert_eq!(guardada(&s).map(|v| v.segundo), Some(645.0));
        drop(s);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn al_acabar_se_pasa_al_siguiente_episodio() {
        let archivos = vec![
            archivo(0, "Serie/Serie.S01E01.mkv"),
            archivo(1, "Serie/Serie.S01E02.mkv"),
        ];
        let mut s = State::default();
        abrir(&mut s, "aa", 0, &archivos[0].ruta.clone(), archivos);
        let abierto = |s: &State| s.viendo.as_ref().map(|v| (v.id.clone(), v.indice));
        assert_eq!(abierto(&s), Some(("aa".to_owned(), 0)));
        ver_siguiente(&mut s);
        assert_eq!(abierto(&s), Some(("aa".to_owned(), 1)));
        ver_siguiente(&mut s);
        assert_eq!(abierto(&s), Some(("aa".to_owned(), 1)), "no hay más");
    }

    #[test]
    fn los_subtitulos_se_mueven_y_se_agrandan_sin_cerrar_su_lista() {
        use rune::{App, Env, Mods};
        let app = App::new(crate::app_spec_aislada()).on_key_capture(tecla);
        let mut rt = app.headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| {
            s.foco = None;
            s.viendo = viendo().viendo;
        });
        let pulsar = |rt: &mut rune::Runtime<State>, letra: &str, shift: bool| {
            rt.key(KeyEvent {
                key: Key::Text(letra.into()),
                mods: Mods {
                    shift,
                    ..Mods::default()
                },
            });
            rt.frame(0.02);
        };
        let retraso = |rt: &rune::Runtime<State>| rt.state.viendo.as_ref().map(|v| v.retraso);
        rt.frame(0.02);
        pulsar(&mut rt, "x", false);
        assert_eq!(retraso(&rt), Some(0.0), "sin subtítulos no hay qué mover");
        rt.update(|s, _| {
            if let Some(v) = &mut s.viendo {
                v.pistas = vec![pista(1, Tipo::Subtitulos, Some("es"), "", true)];
            }
        });
        for _ in 0..3 {
            pulsar(&mut rt, "x", false);
        }
        pulsar(&mut rt, "Z", true);
        assert_eq!(retraso(&rt), Some(-0.7));
        let dicho = |rt: &rune::Runtime<State>| {
            let v = rt.state.viendo.as_ref().expect("abierto");
            v.letrero().map(str::to_owned)
        };
        assert_eq!(dicho(&rt).as_deref(), Some("Subtítulos: salen 0,7 s antes"));
        rt.frame(2.0);
        rt.frame(0.02);
        assert_eq!(dicho(&rt), None, "se quita solo");

        rt.update(|s, _| {
            if let Some(v) = &mut s.viendo {
                v.lista = Some(Lista::Subtitulos);
            }
        });
        for _ in 0..30 {
            rt.frame(0.03);
        }
        for clave in ["Salen-mas", "Tamaño-mas"] {
            rt.click(clave);
            rt.frame(0.02);
        }
        assert_eq!(retraso(&rt), Some(-0.6));
        assert!((rt.state.preferencias.tamano_subtitulos - 110.0).abs() < 0.01);
        assert_eq!(
            rt.state.viendo.as_ref().and_then(|v| v.lista),
            Some(Lista::Subtitulos)
        );
    }

    #[test]
    fn en_la_tele_volver_a_empezar_no_pone_en_marcha_lo_de_aqui() {
        let mut s = viendo();
        let v = s.viendo.as_mut().expect("abierto");
        v.tele = Some(EnTele::de_muestra(FaseTele::Viendose));
        v.acabado = true;
        v.pausa = true;
        // Sin aparato delante, lo que se puede ver es que aquí no se da ninguna orden de seguir.
        let ordenes = v.escuchar_ordenes();
        alternar_pausa(&mut s);
        let v = s.viendo.as_ref().expect("abierto");
        assert_eq!((v.pausa, v.acabado, v.ahora()), (false, false, 0.0));
        assert_eq!(ordenes.borrow().as_slice(), []);
        // Aquí sí.
        let mut s = viendo();
        let v = s.viendo.as_mut().expect("abierto");
        v.acabado = true;
        let ordenes = v.escuchar_ordenes();
        alternar_pausa(&mut s);
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Pausa(false)));
    }

    #[test]
    fn los_subtitulos_que_se_ponen_solos_tambien_van_a_la_tele() {
        let mut s = viendo();
        if let Some(v) = &mut s.viendo {
            v.tele = Some(EnTele::de_muestra(FaseTele::Preparando));
        }
        let pistas = vec![
            pista(1, Tipo::Audio, Some("eng"), "", true),
            pista(1, Tipo::Subtitulos, Some("es"), "", false),
        ];
        recibir_suceso(&mut s, 7, Suceso::Pistas(pistas));
        let tele = s.viendo.as_ref().and_then(|v| v.tele.as_ref());
        assert!(
            tele.is_some_and(|t| t.rehacer),
            "se prepara otra vez con ellos"
        );
    }

    #[test]
    fn una_preparacion_anterior_para_la_tele_no_cuenta() {
        let mut s = viendo();
        let v = s.viendo.as_mut().expect("abierto");
        v.tele = Some(EnTele {
            preparacion: 5,
            ..EnTele::de_muestra(FaseTele::Preparando)
        });
        recibir_tele(&mut s, 7, 4, Err("tarde".into()));
        assert!(s.aviso.is_none() && s.viendo.as_ref().is_some_and(|v| v.tele.is_some()));
        recibir_tele(&mut s, 7, 5, Err("esta sí".into()));
        assert!(s.viendo.as_ref().is_some_and(|v| v.tele.is_none()));
    }

    #[test]
    fn al_reintentar_no_se_pierde_por_donde_iba() {
        // Falla a mitad: sigue por el segundo del fallo, y queda apuntado.
        let mut s = viendo();
        recibir_suceso(&mut s, 7, Suceso::Listo);
        recibir_suceso(&mut s, 7, Suceso::Tiempo(700.0));
        recibir_suceso(&mut s, 7, Suceso::Fallo("se rompió".into()));
        assert_eq!(s.viendo.as_ref().map(|v| v.desde), Some(700.0));
        assert_eq!(s.por_donde_iba[&("aa".to_owned(), 0)].segundo, 700.0);
        // Ni siquiera llegó a abrirse: se vuelve a mirar lo guardado y se pregunta.
        let mut s = viendo();
        if let Some(v) = &mut s.viendo {
            v.archivos = vec![archivo(0, "Sintel.mkv")];
        }
        recibir_material(&mut s, 7, Err("el disco no está".into()));
        reintentar(&mut s);
        let v = s.viendo.as_ref().expect("abierto");
        assert!(v.fase == Fase::Abriendo && !v.reanuda);
    }
}
