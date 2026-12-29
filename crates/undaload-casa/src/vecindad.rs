//! Quién hay en casa y qué se mandan. Es lo único que ve la app: una [`Foto`] que cambia y unas pocas órdenes.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, Semaphore, mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;
use undaload_engines::store::Store;

use crate::anuncio::{Oido, PUERTO, Voz};
use crate::cliente::{Sitio, saludar};
use crate::mensajes::Presentacion;
use crate::nombres::limpio;
use crate::portero::Portero;
use crate::recepcion::Sesion;
use crate::{Fallo, Huella, Identidad, Red, tls};

/// Aparatos que se recuerdan a la vez. En una casa no hay tantos; en una red hostil se pueden inventar.
const MAX_APARATOS: usize = 64;
/// De esos, los que no cifran. Quiénes son no se puede comprobar, así que uno solo podría decir que es sesenta y cuatro.
const MAX_SIN_CIFRAR: usize = 16;
/// Traslados acabados que se siguen viendo.
const MAX_ACABADOS: usize = 30;
const MAX_NOMBRE: usize = 40;
/// Cada cuánto se vuelve a preguntar quién hay mientras alguien lo está mirando.
const RONDA: Duration = Duration::from_secs(8);
/// Rondas sin contestar antes de darlo por ido.
const FALTAS: u8 = 2;
/// Cuándo se mira en qué redes se está después de encender o de cambiar de red: la dirección nueva puede tardar.
pub(crate) const VUELTAS: [Duration; 3] = [
    Duration::ZERO,
    Duration::from_secs(3),
    Duration::from_secs(9),
];
const RITMO_DE_FOTOS: Duration = Duration::from_millis(200);

/// Qué clase de aparato es, para reconocerlo de un vistazo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clase {
    /// Un teléfono o una tableta.
    Movil,
    /// Un ordenador; también lo que no dice qué es.
    #[default]
    Ordenador,
    /// Un navegador.
    Navegador,
    /// Un servidor o un programa sin ventana.
    Servidor,
}

impl Clase {
    fn de(dicho: Option<&str>) -> Self {
        match dicho {
            Some("mobile") => Self::Movil,
            Some("web") => Self::Navegador,
            Some("headless" | "server") => Self::Servidor,
            _ => Self::Ordenador,
        }
    }
}

/// Un aparato del que la persona se fía: lo suyo entra sin preguntar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conocido {
    /// Su huella, como la escribe [`Huella`].
    pub huella: String,
    /// Cómo se llamaba la última vez.
    pub nombre: String,
    /// Qué es.
    #[serde(default)]
    pub clase: Clase,
    /// Lleva Undaload.
    #[serde(default)]
    pub undaload: bool,
    /// Se compararon los números en las dos pantallas.
    #[serde(default)]
    pub comprobado: bool,
    /// Dónde estaba, para llamarle sin esperar a que hable.
    #[serde(default)]
    pub donde: Option<(Ipv4Addr, u16)>,
    /// Es de la persona, y no solo de fiar: se cuentan por dónde va cada cosa.
    #[serde(default)]
    pub mio: bool,
}

/// Un aparato de casa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aparato {
    /// Lo que lo distingue de cualquier otro.
    pub huella: Huella,
    /// Como se llama a sí mismo.
    pub nombre: String,
    /// Marca o sistema, si lo dice.
    pub modelo: String,
    /// Qué es.
    pub clase: Clase,
    /// Lleva Undaload.
    pub undaload: bool,
    /// Lo suyo entra sin preguntar.
    pub de_confianza: bool,
    /// Contesta ahora.
    pub presente: bool,
    /// Falso si tiene el cifrado apagado: entonces no se le manda nada.
    pub cifrado: bool,
}

/// Alguien pide permiso para mandar algo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peticion {
    /// Para contestarle.
    pub id: u64,
    /// De quién.
    pub de: Aparato,
    /// Ha entrado con un enlace en un navegador: no hay de quién fiarse para otra vez.
    pub de_paso: bool,
    /// Cuántos archivos.
    pub archivos: usize,
    /// Lo que ocupan.
    pub bytes: u64,
    /// Cómo se llaman los primeros.
    pub muestra: Vec<String>,
    /// Si no son archivos sino un mensaje, lo que dice.
    pub texto: Option<String>,
}

/// Qué se le contesta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Respuesta {
    /// Esta vez.
    Si,
    /// Esta y las siguientes.
    Siempre,
    /// No.
    No,
}

/// Hacia dónde va.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sentido {
    /// Llega a este Mac.
    Entra,
    /// Sale de él.
    Sale,
}

/// Cómo va un traslado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marcha {
    /// El otro aún no ha dicho que sí.
    Esperando,
    /// Está pasando.
    EnMarcha,
    /// Ha llegado todo.
    Hecho,
    /// No ha llegado todo.
    Fallo(Fallo),
}

/// Algo que va o viene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traslado {
    /// Para pararlo o quitarlo de la vista.
    pub id: u64,
    /// Entra o sale.
    pub sentido: Sentido,
    /// Con quién.
    pub con: Aparato,
    /// Qué es: el nombre del archivo o de la carpeta, o cuántos son.
    pub titulo: String,
    /// Cuántos son.
    pub archivos: usize,
    /// Cuántos han pasado enteros.
    pub hechos: usize,
    /// Bytes que han pasado.
    pub bytes: u64,
    /// Bytes que son.
    pub total: u64,
    /// Bytes por segundo.
    pub velocidad: u64,
    /// Cómo va.
    pub marcha: Marcha,
    /// Dónde ha quedado lo que ha llegado.
    pub ruta: Option<PathBuf>,
}

/// Dos Undaload que se están conociendo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pareja {
    /// Con quién.
    pub con: Aparato,
    /// Por dónde va.
    pub paso: Paso,
}

/// Por dónde va una pareja. Uno enseña un número y el otro lo escribe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Aquí está el número, y falta que lo escriban en el otro. `quedan` son las veces que se puede.
    Ensena { numero: Numero, quedan: u8 },
    /// Lo han escrito bien: falta que la persona de aquí lo confirme.
    Confirma,
    /// Confirmado. Falta decírselo al otro.
    Cierra,
    /// Hay que escribir aquí el que sale en el otro.
    Escribe { quedan: u8 },
    /// Escrito. Falta saber si era ese.
    Comprueba,
    /// Era ese: falta que lo confirmen en el otro.
    Falta,
}

/// El que se enseña para emparejarse. No se escribe en ningún registro.
#[derive(Clone, PartialEq, Eq)]
pub struct Numero(String);

impl Numero {
    pub(crate) fn nuevo() -> Self {
        Self(format!("{:06}", rand::random_range(0..1_000_000_u32)))
    }

    /// Las seis cifras juntas.
    #[must_use]
    pub fn cifras(&self) -> &str {
        &self.0
    }

    /// De tres en tres, que se lee y se dicta mejor.
    #[must_use]
    pub fn leido(&self) -> String {
        let (antes, despues) = self.0.split_at(3);
        format!("{antes} {despues}")
    }

    /// Uno puesto a mano, para enseñar cómo queda.
    #[must_use]
    pub fn de_muestra(cifras: [u8; 6]) -> Self {
        Self(cifras.iter().map(|c| char::from(b'0' + c % 10)).collect())
    }
}

impl std::fmt::Debug for Numero {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Numero(…)")
    }
}

/// Cómo ha acabado una pareja en el lado que escribía.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Como {
    /// Se fían los dos.
    Hecha,
    /// Se ha escrito mal demasiadas veces: ese número ya no vale.
    Agotada,
    /// Se ha pasado el tiempo.
    Caducada,
    /// El otro lo ha dejado o se ha ido.
    Dejada,
}

/// La última pareja en la que se ha escrito aquí.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acabada {
    /// Cuál de todas.
    pub cual: u64,
    /// Con quién.
    pub con: Aparato,
    /// En qué ha quedado.
    pub como: Como,
}

/// Si se está y desde dónde.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Estado {
    /// No se escucha a nadie.
    #[default]
    Apagada,
    /// Encendida, pero este Mac no está en ninguna red de casa.
    SinRed,
    /// Los demás ven este Mac en estas direcciones.
    Encendida(Vec<(Ipv4Addr, u16)>),
    /// No se ha podido.
    Fallo(String),
}

/// Todo lo que hay que saber para enseñarlo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Foto {
    /// Si se está.
    pub estado: Estado,
    /// Se está preguntando quién hay y aún puede contestar alguien.
    pub buscando: bool,
    /// Los que hay y los de confianza que ahora no están.
    pub aparatos: Vec<Aparato>,
    /// Lo que espera un sí.
    pub peticiones: Vec<Peticion>,
    /// Lo que va y viene, lo último primero.
    pub traslados: Vec<Traslado>,
    /// Con quién se está emparejando.
    pub pareja: Option<Pareja>,
    /// Cómo ha acabado la última que se ha escrito aquí.
    pub acabada: Option<Acabada>,
    /// Quien ha querido emparejarse con un Undaload que no sabe hacerlo como ahora, y qué vez es.
    pub anterior: Option<(u64, String)>,
}

/// Ha llegado algo: hay que analizarlo antes de que nadie lo abra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Llegado {
    /// El mismo que en la foto.
    pub traslado: u64,
    /// Imposible de repetir, también al reabrir la app.
    pub sesion: String,
    /// Cómo se llama.
    pub nombre: String,
    /// Un archivo, o una carpeta donde no hay nada más.
    pub ruta: PathBuf,
    /// Lo que ocupa.
    pub bytes: u64,
    /// De quién.
    pub de: String,
}

/// Lo que hace falta para estar en casa.
pub struct Opciones {
    /// Con qué se presenta.
    pub identidad: Identidad,
    /// Cómo lo llaman los demás.
    pub alias: String,
    /// Dónde se deja lo que llega. Se pregunta cada vez: la persona puede cambiarla.
    pub llegada: Box<dyn Fn() -> PathBuf + Send + Sync>,
    /// De quién se fía.
    pub conocidos: Vec<Conocido>,
    /// Se llama cuando cambia lo anterior, para guardarlo.
    pub guardar: Box<dyn Fn(Vec<Conocido>) + Send + Sync>,
    /// El puerto que se intenta primero; `None`, el de LocalSend.
    pub puerto: Option<u16>,
    /// Lo que se cuenta a los otros Mac de la persona. Sin ello no se cuenta nada a nadie.
    pub suyo: Option<LoSuyo>,
}

/// Por dónde va cada cosa, para los otros Mac de la persona.
pub struct LoSuyo {
    /// Dónde está apuntado.
    pub base: Store,
    /// Se llama cuando cambia lo que han contado los otros.
    pub ha_cambiado: Box<dyn Fn() + Send + Sync>,
}

/// La gente de casa. Clonarla es barato: es la misma.
#[derive(Clone)]
pub struct Vecindad(pub(crate) Arc<Yo>);

pub(crate) struct Yo {
    pub identidad: Identidad,
    alias: Mutex<String>,
    pub llegada: Box<dyn Fn() -> PathBuf + Send + Sync>,
    guardar: Box<dyn Fn(Vec<Conocido>) + Send + Sync>,
    puerto: Option<u16>,
    pub(crate) suyo: Option<LoSuyo>,
    /// Hay algo que contar a los que son de la persona.
    pub(crate) por_contar: Notify,
    pub(crate) iguales: crate::iguales::Llevadas,
    dentro: Mutex<Dentro>,
    foto: watch::Sender<Foto>,
    pub llegados: mpsc::UnboundedSender<Llegado>,
    portero: Arc<Portero>,
    siguiente: AtomicU64,
    /// La última vez que se pidió encender o apagar: lo que llegue de una anterior ya no vale.
    vez: AtomicU64,
    /// Alguien está mirando la lista.
    mirando: watch::Sender<bool>,
    /// Hay algo pasando y se cuenta cómo va.
    contando: AtomicBool,
    /// Llamadas a la vez para saber quién es alguien.
    llamadas: Arc<Semaphore>,
}

#[derive(Default)]
pub(crate) struct Dentro {
    estado: Estado,
    /// En las que se escucha.
    pub redes: Vec<Red>,
    corte: CancellationToken,
    buscando: bool,
    voces: Vec<Voz>,
    aparatos: HashMap<Huella, Visto>,
    pub conocidos: HashMap<Huella, Conocido>,
    pub peticiones: Vec<Pendiente>,
    pub traslados: Vec<EnCurso>,
    pub sesiones: HashMap<String, Arc<Sesion>>,
    pub pareja: Option<crate::pareja::EnCurso>,
    pub acabada: Option<Acabada>,
    pub cerrada: Option<crate::pareja::Cerrada>,
    anterior: Option<(Instant, u64, String)>,
    /// Los que insisten después de un no.
    pub noes: HashMap<Huella, (u8, Instant)>,
}

struct Visto {
    aparato: Aparato,
    sitio: Option<Sitio>,
    faltas: u8,
}

pub(crate) struct Pendiente {
    pub peticion: Peticion,
    pub contesta: oneshot::Sender<Respuesta>,
}

/// Lo que ha pasado de un traslado. Lo escriben los que lo mueven y lo lee quien hace la foto.
#[derive(Debug, Default)]
pub(crate) struct Avance {
    pub bytes: AtomicU64,
    pub hechos: AtomicUsize,
}

pub(crate) struct EnCurso {
    pub ficha: Traslado,
    pub avance: Arc<Avance>,
    pub corte: CancellationToken,
    /// Lo que lleva la cuenta de la velocidad: cuándo y cuánto iba.
    antes: (Instant, u64),
    /// Con qué nombre lo conoce el otro lado, para cuando lo pare él.
    pub sesion: Option<String>,
}

impl Vecindad {
    /// Preparada, pero sin escuchar a nadie todavía. Lo que llegue sale por el segundo valor.
    #[must_use]
    pub fn nueva(o: Opciones) -> (Self, mpsc::UnboundedReceiver<Llegado>) {
        let (llegados, salen) = mpsc::unbounded_channel();
        let conocidos = o
            .conocidos
            .into_iter()
            .filter_map(|c| Some((Huella::leer(&c.huella)?, c)))
            .collect();
        let yo = Yo {
            identidad: o.identidad,
            alias: Mutex::new(limpio(&o.alias, MAX_NOMBRE)),
            llegada: o.llegada,
            guardar: o.guardar,
            puerto: o.puerto,
            suyo: o.suyo,
            por_contar: Notify::new(),
            iguales: crate::iguales::Llevadas::default(),
            dentro: Mutex::new(Dentro {
                conocidos,
                ..Dentro::default()
            }),
            foto: watch::Sender::new(Foto::default()),
            llegados,
            portero: Arc::default(),
            siguiente: AtomicU64::new(1),
            vez: AtomicU64::new(0),
            mirando: watch::Sender::new(false),
            contando: AtomicBool::new(false),
            llamadas: Arc::new(Semaphore::new(16)),
        };
        yo.publicar();
        (Self(Arc::new(yo)), salen)
    }

    /// Para enterarse de los cambios.
    #[must_use]
    pub fn mirar(&self) -> watch::Receiver<Foto> {
        self.0.foto.subscribe()
    }

    /// La huella con la que se presenta este Mac.
    #[must_use]
    pub fn huella(&self) -> Huella {
        self.0.identidad.huella()
    }

    /// Cómo lo llaman los demás desde ahora.
    pub fn llamarse(&self, alias: &str) {
        *cogido(&self.0.alias) = limpio(alias, MAX_NOMBRE);
        let suya = self.0.clone();
        tokio::spawn(async move { suya.anunciar().await });
    }

    /// Empieza a escuchar en las redes de casa, en cuanto se sepa cuáles son. Si ya lo hacía, vuelve a mirar en
    /// cuáles está: hay que llamarla también cuando cambia la red. Lo que esté yendo o viniendo no se corta si
    /// se sigue en las mismas.
    ///
    /// Hay que llamarla dentro del motor de tareas.
    pub fn encender(&self) {
        let vez = self.0.vez.fetch_add(1, Ordering::AcqRel) + 1;
        let suya = self.clone();
        tokio::spawn(async move {
            for espera in VUELTAS {
                tokio::time::sleep(espera).await;
                let redes = undaload_engines::tele::redes().await;
                // Mientras se miraba se ha apagado, o lo ha pedido otro después.
                if suya.0.vez.load(Ordering::Acquire) != vez {
                    return;
                }
                if !suya.sigue_igual(&redes) {
                    suya.encender_en(redes);
                } else if espera.is_zero() {
                    suya.0.anunciar().await;
                }
            }
        });
    }

    /// ¿Se escucha ya en esas mismas redes?
    fn sigue_igual(&self, redes: &[Red]) -> bool {
        let d = self.0.dentro();
        match &d.estado {
            Estado::Encendida(antes) => {
                antes.len() == redes.len()
                    && redes
                        .iter()
                        .all(|r| antes.iter().any(|(ip, _)| *ip == r.ip()))
            }
            Estado::SinRed => redes.is_empty(),
            Estado::Apagada | Estado::Fallo(_) => false,
        }
    }

    /// Lo mismo, diciendo en qué redes.
    pub fn encender_en(&self, redes: Vec<Red>) {
        let corte = CancellationToken::new();
        {
            let mut d = self.0.dentro();
            std::mem::replace(&mut d.corte, corte.clone()).cancel();
            d.voces.clear();
        }
        crate::recepcion::tirar_restos(&(self.0.llegada)());
        let mut direcciones = Vec::new();
        let mut fallo = None;
        for red in &redes {
            match self.escuchar_en(red, &corte) {
                Ok(puerto) => direcciones.push((red.ip(), puerto)),
                Err(e) => fallo = Some(e.to_string()),
            }
        }
        let mut d = self.0.dentro();
        d.estado = match (redes.is_empty(), direcciones.is_empty(), fallo) {
            (true, ..) => Estado::SinRed,
            (_, true, Some(motivo)) => Estado::Fallo(motivo),
            _ => Estado::Encendida(direcciones),
        };
        d.redes = redes;
        // Los de otra red ya no están; si siguen aquí, contestarán.
        d.aparatos.clear();
        drop(d);
        self.0.publicar();
        let suya = self.0.clone();
        tokio::spawn(async move { suya.anunciar().await });
        let (suya, hasta) = (self.0.clone(), corte.clone());
        tokio::spawn(async move {
            tokio::select! {
                () = hasta.cancelled() => {}
                () = suya.contar_a_los_mios() => {}
            }
        });
        self.0.por_contar.notify_one();
        self.0.poner_en_marcha_las_iguales(&corte);
        let suya = self.0.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = corte.cancelled() => {}
                () = suya.rondar() => {}
            }
        });
    }

    fn escuchar_en(&self, red: &Red, corte: &CancellationToken) -> Result<u16, Fallo> {
        let preferido = self.0.puerto.unwrap_or(PUERTO);
        // Puede tenerlo cogido la app de LocalSend: con el siguiente se entienden igual, porque se anuncia.
        let oyente = (preferido..=preferido.saturating_add(9))
            .chain([0])
            .find_map(|p| red.escuchar(p).ok())
            .ok_or_else(|| Fallo::Otro("no se pudo escuchar en la red de casa".to_owned()))?;
        let puerto = oyente.local_addr()?.port();
        let acepta = tls::para_aparatos(&self.0.identidad)?;
        let suya = self.0.clone();
        tokio::spawn(crate::escucha::atender(
            oyente,
            red.clone(),
            Some(acepta),
            self.0.portero.clone(),
            corte.clone(),
            move |peticion, quien| crate::servidor::atender(suya.clone(), peticion, quien),
        ));
        // Sin grupo se puede seguir recibiendo, y llamar a quien se conozca o a una dirección a mano.
        if let Ok(voz) = Voz::en(red) {
            self.0.dentro().voces.push(voz.clone());
            let (suya, corte) = (self.0.clone(), corte.clone());
            tokio::spawn(async move {
                tokio::select! {
                    () = corte.cancelled() => {}
                    () = suya.oir(voz) => {}
                }
            });
        }
        Ok(puerto)
    }

    /// Deja de escuchar y corta lo que haya en marcha.
    pub fn apagar(&self) {
        self.0.vez.fetch_add(1, Ordering::AcqRel);
        let (sesiones, cortes) = {
            let mut d = self.0.dentro();
            std::mem::take(&mut d.corte).cancel();
            d.voces.clear();
            d.aparatos.clear();
            d.peticiones.clear();
            d.pareja = None;
            d.estado = Estado::Apagada;
            d.redes.clear();
            let cortes: Vec<_> = d.traslados.iter().map(|t| t.corte.clone()).collect();
            (d.sesiones.values().cloned().collect::<Vec<_>>(), cortes)
        };
        for sesion in sesiones {
            sesion.cerrar(&self.0, Some(Fallo::Parado));
        }
        cortes.iter().for_each(CancellationToken::cancel);
        self.0.publicar();
    }

    /// Alguien está mirando la lista, o ya no. Solo mientras se mira se pregunta una y otra vez.
    pub fn mirando(&self, si: bool) {
        let cambia = self.0.mirando.send_if_modified(|antes| {
            let cambia = *antes != si;
            *antes = si;
            cambia
        });
        if cambia && si {
            self.revisar_iguales();
        }
    }

    /// Llama a una dirección escrita a mano, por si la red no deja que se encuentren solos.
    ///
    /// # Errors
    /// Si no es de casa o no contesta.
    pub async fn llamar(&self, direccion: &str) -> Result<Huella, Fallo> {
        let (ip, puerto) = match direccion.trim().rsplit_once(':') {
            Some((ip, puerto)) => (ip, puerto.parse().ok()),
            None => (direccion.trim(), Some(PUERTO)),
        };
        let (Ok(ip), Some(puerto)) = (ip.parse::<Ipv4Addr>(), puerto) else {
            return Err(Fallo::Otro(
                "eso no es una dirección, como 192.168.1.20".to_owned(),
            ));
        };
        // Solo por donde también se escucha: fuera de ahí no se podría contestar.
        let red = self
            .0
            .red_de(ip)
            .ok_or_else(|| Fallo::Otro("esa dirección no es de la red de casa".to_owned()))?;
        self.0.conocer(Sitio { red, ip, puerto }, None).await
    }

    /// Contesta a quien pide permiso.
    pub fn responder(&self, peticion: u64, respuesta: Respuesta) {
        let mut d = self.0.dentro();
        let Some(i) = d.peticiones.iter().position(|p| p.peticion.id == peticion) else {
            return;
        };
        let p = d.peticiones.remove(i);
        drop(d);
        if respuesta == Respuesta::Siempre && !p.peticion.de_paso {
            self.0.fiarse(&p.peticion.de, false);
        }
        // Si se ha ido mientras tanto, no hay a quién contestar.
        let _ = p.contesta.send(respuesta);
        self.0.publicar();
    }

    /// Deja de fiarse de uno: la próxima vez se pregunta. Lo que tenga a medias se corta.
    pub fn olvidar(&self, quien: &Huella) {
        let suyas: Vec<_> = {
            let mut d = self.0.dentro();
            d.conocidos.remove(quien);
            if let Some(v) = d.aparatos.get_mut(quien) {
                v.aparato.de_confianza = false;
            }
            let suyas = d.sesiones.values().filter(|s| s.huella == *quien);
            suyas.cloned().collect()
        };
        for sesion in suyas {
            sesion.cerrar(&self.0, Some(Fallo::Parado));
        }
        self.0.soltar_si_no_es_mio(quien);
        self.0.guardar_conocidos();
        self.0.publicar();
    }

    /// Para algo que va o viene.
    pub fn parar(&self, traslado: u64) {
        let (corte, sesion) = {
            let d = self.0.dentro();
            let Some(t) = d.traslados.iter().find(|t| t.ficha.id == traslado) else {
                return;
            };
            let sesion = d.sesiones.values().find(|s| s.traslado == traslado);
            (t.corte.clone(), sesion.cloned())
        };
        corte.cancel();
        if let Some(sesion) = sesion {
            sesion.cerrar(&self.0, Some(Fallo::Parado));
        }
    }

    /// Quita de la vista uno que ya ha acabado.
    pub fn quitar(&self, traslado: u64) {
        self.0.dentro().traslados.retain(|t| {
            t.ficha.id != traslado || matches!(t.ficha.marcha, Marcha::Esperando | Marcha::EnMarcha)
        });
        self.0.publicar();
    }
}

impl Dentro {
    /// Lo apunta entre los de confianza. Falta guardarlo.
    pub fn conocer(&mut self, de: &Aparato, comprobado: bool) {
        let donde = self.aparatos.get_mut(&de.huella).and_then(|v| {
            v.aparato.de_confianza = true;
            v.sitio.as_ref().map(|s| (s.ip, s.puerto))
        });
        let habia = self.conocidos.get(&de.huella);
        let antes = habia.is_some_and(|c| c.comprobado);
        let mio = habia.is_some_and(|c| c.mio);
        let conocido = Conocido {
            huella: de.huella.to_string(),
            nombre: de.nombre.clone(),
            clase: de.clase,
            undaload: de.undaload,
            comprobado: comprobado || antes,
            donde,
            mio,
        };
        self.conocidos.insert(de.huella, conocido);
        self.noes.remove(&de.huella);
    }

    /// Lo deja como estaba antes de apuntarlo. Falta guardarlo.
    pub fn como_antes(&mut self, quien: &Huella, antes: Option<Conocido>) {
        if let Some(v) = self.aparatos.get_mut(quien) {
            v.aparato.de_confianza = antes.is_some();
        }
        match antes {
            Some(antes) => _ = self.conocidos.insert(*quien, antes),
            None => _ = self.conocidos.remove(quien),
        }
    }
}

impl Yo {
    pub fn dentro(&self) -> MutexGuard<'_, Dentro> {
        cogido(&self.dentro)
    }

    pub fn numero(&self) -> u64 {
        self.siguiente.fetch_add(1, Ordering::Relaxed)
    }

    pub fn presentacion(&self) -> Presentacion {
        let puerto = match &self.dentro().estado {
            Estado::Encendida(donde) => donde.first().map_or(PUERTO, |(_, p)| *p),
            _ => PUERTO,
        };
        Presentacion::mia(&cogido(&self.alias), &self.identidad.huella(), puerto)
    }

    async fn anunciar(&self) {
        let (mia, voces) = (self.presentacion(), self.dentro().voces.clone());
        futures_util::future::join_all(voces.iter().map(|v| v.anunciar(&mia))).await;
    }

    async fn oir(self: Arc<Self>, voz: Voz) {
        let mia = self.identidad.huella().to_string();
        // Si la toma se rompe, se vuelve a abrir al cambiar de red.
        while let Ok(Oido { sitio, dicho }) = voz.oir(&mia).await {
            if dicho.protocol == "http" {
                self.ver_sin_cifrar(&dicho);
                continue;
            }
            let Some(huella) = Huella::leer(&dicho.fingerprint) else {
                continue;
            };
            // Quien repite su aviso no hace que se le llame tres veces.
            if self.esta_en(&huella, &sitio) && dicho.announce != Some(true) {
                continue;
            }
            let Ok(turno) = self.llamadas.clone().try_acquire_owned() else {
                continue;
            };
            let yo = self.clone();
            tokio::spawn(async move {
                let _turno = turno;
                // Si no contesta o no es quien decía, como si no hubiera hablado.
                let _ = yo.conocer(sitio, Some(huella)).await;
            });
        }
    }

    fn esta_en(&self, huella: &Huella, sitio: &Sitio) -> bool {
        let d = self.dentro();
        let visto = d.aparatos.get(huella);
        visto.is_some_and(|v| v.faltas == 0 && v.sitio.as_ref() == Some(sitio))
    }

    /// Le llama, comprueba quién es y lo pone en la lista.
    async fn conocer(&self, sitio: Sitio, esperada: Option<Huella>) -> Result<Huella, Fallo> {
        let mia = self.presentacion();
        let (huella, suya) = saludar(&self.identidad, &mia, &sitio, esperada).await?;
        if huella == self.identidad.huella() {
            return Err(Fallo::Otro("esa dirección es la de este Mac".to_owned()));
        }
        self.ver(huella, &suya, sitio);
        Ok(huella)
    }

    /// Apunta que uno está, y dónde.
    pub fn ver(&self, huella: Huella, dicho: &Presentacion, sitio: Sitio) {
        let mut d = self.dentro();
        // Uno de confianza cabe siempre: ha demostrado quién es, y llenar la lista no puede taparlo.
        let suyo = d.aparatos.contains_key(&huella) || d.conocidos.contains_key(&huella);
        if !suyo && d.aparatos.len() >= MAX_APARATOS {
            return;
        }
        let conocido = d.conocidos.get_mut(&huella).map(|c| {
            let ahora = Some((sitio.ip, sitio.puerto));
            let nombre = limpio(&dicho.alias, MAX_NOMBRE);
            let cambia = c.donde != ahora || c.nombre != nombre;
            (c.donde, c.nombre) = (ahora, nombre);
            cambia
        });
        let aparato = retrato(huella, dicho, conocido.is_some());
        let visto = Visto {
            aparato,
            sitio: Some(sitio),
            faltas: 0,
        };
        let nuevo = d.aparatos.insert(huella, visto).is_none();
        let mio = d.conocidos.get(&huella).is_some_and(|c| c.mio);
        drop(d);
        if nuevo && mio {
            self.por_contar.notify_one();
            self.avisar_a_las_iguales();
        }
        if conocido == Some(true) {
            self.guardar_conocidos();
        }
        self.publicar();
    }

    /// Con el cifrado apagado no hay forma de saber que es él. Se enseña para poder decir qué le falta.
    pub fn ver_sin_cifrar(&self, dicho: &Presentacion) {
        let huella = Huella::de_texto(&format!("sin cifrar {}", dicho.fingerprint));
        let mut d = self.dentro();
        let sin_cifrar = d.aparatos.values().filter(|v| !v.aparato.cifrado).count();
        let cabe = d.aparatos.len() < MAX_APARATOS && sin_cifrar < MAX_SIN_CIFRAR;
        if !cabe && !d.aparatos.contains_key(&huella) {
            return;
        }
        let aparato = Aparato {
            cifrado: false,
            undaload: false,
            ..retrato(huella, dicho, false)
        };
        let visto = Visto {
            aparato,
            sitio: None,
            faltas: 0,
        };
        d.aparatos.insert(huella, visto);
        drop(d);
        self.publicar();
    }

    /// Quién es el que habla: lo que ya se sabía de él o lo que dice ahora.
    pub fn retrato_de(&self, huella: Huella, dicho: &Presentacion) -> Aparato {
        let de_confianza = self.dentro().conocidos.contains_key(&huella);
        retrato(huella, dicho, de_confianza)
    }

    /// Dónde está uno ahora.
    pub fn sitio_de(&self, quien: &Huella) -> Option<(Aparato, Sitio)> {
        let d = self.dentro();
        let v = d.aparatos.get(quien)?;
        Some((v.aparato.clone(), v.sitio.clone()?))
    }

    pub fn fiarse(&self, de: &Aparato, comprobado: bool) {
        self.dentro().conocer(de, comprobado);
        self.guardar_conocidos();
    }

    /// Lo cuenta como mucho una vez por minuto: cualquiera de la red puede llamar.
    pub fn llama_uno_anterior(&self, nombre: String) {
        let cual = self.numero();
        {
            let mut d = self.dentro();
            let hace_poco =
                |(cuando, ..): &(Instant, u64, String)| cuando.elapsed() < Duration::from_secs(60);
            if d.anterior.as_ref().is_some_and(hace_poco) {
                return;
            }
            d.anterior = Some((Instant::now(), cual, nombre));
        }
        self.publicar();
    }

    /// Lo que se corta al apagar o al cambiar de red.
    pub(crate) fn corte(&self) -> CancellationToken {
        self.dentro().corte.clone()
    }

    pub fn guardar_conocidos(&self) {
        let mut todos: Vec<_> = self.dentro().conocidos.values().cloned().collect();
        todos.sort_by(|a, b| a.huella.cmp(&b.huella));
        (self.guardar)(todos);
    }

    /// Pregunta quién hay mientras alguien mira la lista. Sin nadie mirando, no hace nada.
    async fn rondar(&self) {
        let mut mirando = self.mirando.subscribe();
        loop {
            if mirando.wait_for(|si| *si).await.is_err() {
                return;
            }
            self.poner_buscando(true);
            let ronda = async {
                loop {
                    tokio::join!(self.anunciar(), self.repasar());
                    self.poner_buscando(false);
                    tokio::time::sleep(RONDA).await;
                }
            };
            tokio::select! {
                () = ronda => {}
                _ = mirando.wait_for(|si| !*si) => {}
            }
        }
    }

    /// En cuál de las redes en las que se escucha está `ip`.
    pub fn red_de(&self, ip: Ipv4Addr) -> Option<Red> {
        let d = self.dentro();
        d.redes.iter().find(|r| r.contiene(ip)).cloned()
    }

    fn poner_buscando(&self, si: bool) {
        self.dentro().buscando = si;
        self.publicar();
    }

    /// Llama a los que están en la lista y a los de confianza que faltan.
    async fn repasar(&self) {
        let por_llamar: Vec<(Huella, Sitio)> = {
            let d = self.dentro();
            let vistos = d
                .aparatos
                .iter()
                .filter_map(|(h, v)| Some((*h, v.sitio.clone()?)));
            let de_antes = d.conocidos.iter().filter_map(|(h, c)| {
                let (ip, puerto) = c.donde.filter(|_| !d.aparatos.contains_key(h))?;
                let red = d.redes.iter().find(|r| r.contiene(ip))?.clone();
                Some((*h, Sitio { red, ip, puerto }))
            });
            vistos.chain(de_antes).collect()
        };
        let llamadas = por_llamar.into_iter().map(|(huella, sitio)| async move {
            if self.conocer(sitio, Some(huella)).await.is_err() {
                self.falta(&huella);
            }
        });
        futures_util::future::join_all(llamadas).await;
    }

    fn falta(&self, huella: &Huella) {
        let mut d = self.dentro();
        let Some(v) = d.aparatos.get_mut(huella) else {
            return;
        };
        v.faltas += 1;
        if v.faltas >= FALTAS {
            d.aparatos.remove(huella);
            drop(d);
            self.publicar();
        }
    }

    /// Apunta algo que empieza y da lo que hace falta para contarlo.
    pub fn empezar(self: &Arc<Self>, ficha: Traslado) -> (Arc<Avance>, CancellationToken) {
        let (avance, corte) = (Arc::<Avance>::default(), CancellationToken::new());
        let mut d = self.dentro();
        d.traslados.insert(
            0,
            EnCurso {
                ficha,
                avance: avance.clone(),
                corte: corte.clone(),
                antes: (Instant::now(), 0),
                sesion: None,
            },
        );
        let mut acabados = 0;
        d.traslados.retain(|t| {
            let vivo = matches!(t.ficha.marcha, Marcha::Esperando | Marcha::EnMarcha);
            acabados += usize::from(!vivo);
            vivo || acabados <= MAX_ACABADOS
        });
        drop(d);
        self.publicar();
        if !self.contando.swap(true, Ordering::AcqRel) {
            let yo = self.clone();
            tokio::spawn(async move { yo.contar().await });
        }
        (avance, corte)
    }

    /// Cambia la ficha de un traslado y lo enseña.
    pub fn cambiar(&self, id: u64, como: impl FnOnce(&mut EnCurso)) {
        let mut d = self.dentro();
        if let Some(t) = d.traslados.iter_mut().find(|t| t.ficha.id == id) {
            como(t);
            t.al_dia();
        }
        drop(d);
        self.publicar();
    }

    /// Pone al día lo que se mueve. Acaba cuando no se mueve nada.
    async fn contar(&self) {
        loop {
            tokio::time::sleep(RITMO_DE_FOTOS).await;
            let mut d = self.dentro();
            let mut alguno = false;
            for t in &mut d.traslados {
                match t.ficha.marcha {
                    Marcha::EnMarcha => {
                        t.al_dia();
                        alguno = true;
                    }
                    Marcha::Esperando => alguno = true,
                    _ => {}
                }
            }
            if !alguno {
                self.contando.store(false, Ordering::Release);
                return;
            }
            drop(d);
            self.publicar();
        }
    }

    /// Hace la foto de ahora. Si no ha cambiado nada, no molesta a nadie.
    pub fn publicar(&self) {
        let d = self.dentro();
        let mut aparatos: Vec<Aparato> = d.aparatos.values().map(|v| v.aparato.clone()).collect();
        aparatos.extend(
            d.conocidos
                .iter()
                .filter(|(h, _)| !d.aparatos.contains_key(h))
                .map(|(h, c)| Aparato {
                    huella: *h,
                    nombre: c.nombre.clone(),
                    modelo: String::new(),
                    clase: c.clase,
                    undaload: c.undaload,
                    de_confianza: true,
                    presente: false,
                    cifrado: true,
                }),
        );
        // Primero los que están, y de ellos los de confianza. Entre iguales, por su nombre: si bailaran, se
        // acabaría pulsando al que no es.
        aparatos.sort_by_key(|a| {
            (
                !a.presente,
                !a.de_confianza,
                a.nombre.to_lowercase(),
                a.huella,
            )
        });
        let foto = Foto {
            estado: d.estado.clone(),
            buscando: d.buscando,
            aparatos,
            peticiones: d.peticiones.iter().map(|p| p.peticion.clone()).collect(),
            traslados: d.traslados.iter().map(|t| t.ficha.clone()).collect(),
            pareja: d
                .pareja
                .as_ref()
                .and_then(crate::pareja::EnCurso::a_la_vista),
            acabada: d.acabada.clone(),
            anterior: d.anterior.as_ref().map(|(_, n, quien)| (*n, quien.clone())),
        };
        self.foto.send_if_modified(|antes| {
            let cambia = *antes != foto;
            *antes = foto;
            cambia
        });
    }
}

impl EnCurso {
    fn al_dia(&mut self) {
        let bytes = self.avance.bytes.load(Ordering::Relaxed);
        self.ficha.bytes = bytes.min(self.ficha.total);
        self.ficha.hechos = self.avance.hechos.load(Ordering::Relaxed);
        if self.ficha.marcha != Marcha::EnMarcha {
            self.ficha.velocidad = 0;
            return;
        }
        let (cuando, iba) = self.antes;
        let pasado = cuando.elapsed().as_secs_f64();
        // Con menos tiempo la cifra salta tanto que no se puede leer.
        if pasado >= 0.8 {
            let ahora = bytes.saturating_sub(iba) as f64 / pasado;
            let antes = self.ficha.velocidad as f64;
            let suave = if antes > 0.0 {
                antes * 0.5 + ahora * 0.5
            } else {
                ahora
            };
            self.ficha.velocidad = suave as u64;
            self.antes = (Instant::now(), bytes);
        }
    }
}

fn retrato(huella: Huella, dicho: &Presentacion, de_confianza: bool) -> Aparato {
    let nombre = limpio(&dicho.alias, MAX_NOMBRE);
    Aparato {
        huella,
        nombre: if nombre.is_empty() {
            "Aparato sin nombre".to_owned()
        } else {
            nombre
        },
        modelo: limpio(dicho.device_model.as_deref().unwrap_or(""), MAX_NOMBRE),
        clase: Clase::de(dicho.device_type.as_deref()),
        undaload: dicho.es_undaload(),
        de_confianza,
        presente: true,
        cifrado: true,
    }
}

pub(crate) fn cogido<T>(que: &Mutex<T>) -> MutexGuard<'_, T> {
    que.lock().unwrap_or_else(PoisonError::into_inner)
}
