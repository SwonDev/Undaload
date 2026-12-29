//! Las teles y los altavoces de casa: encontrarlos, ponerles algo y manejarlo desde aquí.
//!
//! Hay dos familias: las que llevan lo de Google ([`cast`]) y las que llevan el estándar de los
//! fabricantes ([`dlna`]). Aquí se tratan igual: una lista de [`Tele`] y, para la elegida, un
//! [`Mando`]. Las de Apple las lleva macOS y no pasan por aquí.
//!
//! Lo que contesta un aparato de la red es tan de fiar como lo que llega de Internet: se mide antes de
//! leerlo, y solo se habla con la dirección que ha contestado.

mod admite;
mod buscar;
mod casa;
mod cast;
mod dlna;
mod mdns;
pub(crate) mod textos;

use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::sync::mpsc as aviso;
use std::time::Duration;

use tokio::sync::{mpsc, watch};

pub use admite::Admite;
pub(crate) use admite::Familia;
pub use buscar::{Busqueda, Destinos, Hallazgo, Traba, buscar};
pub use casa::{Red, redes};

/// Un nombre más largo no cabe en la lista, y ninguno de verdad lo es.
const MAX_NOMBRE: usize = 60;

/// Qué clase de aparato es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    /// Tiene pantalla.
    Tele,
    /// Solo suena.
    Altavoz,
}

/// Un aparato de casa al que se le puede poner algo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tele {
    /// El que se da a sí mismo; no cambia aunque cambie de dirección.
    pub id: String,
    /// Como la llama quien vive en la casa.
    pub nombre: String,
    /// Marca y modelo, si los dice.
    pub modelo: String,
    /// Qué es.
    pub clase: Clase,
    pub(crate) ip: Ipv4Addr,
    /// Por dónde se llega a ella.
    pub(crate) red: Red,
    medio: Medio,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Medio {
    Cast { puerto: u16 },
    Dlna(Box<dlna::Servicios>),
}

impl Tele {
    /// Una de mentira, para las escenas y las pruebas.
    #[must_use]
    pub fn de_muestra(id: &str, nombre: &str, modelo: &str, clase: Clase) -> Self {
        Self {
            id: id.to_owned(),
            nombre: nombre.to_owned(),
            modelo: modelo.to_owned(),
            clase,
            ip: Ipv4Addr::LOCALHOST,
            red: Red::propia(),
            medio: Medio::Cast { puerto: 0 },
        }
    }

    /// Quién puede pedir lo que se le envía: ella y nadie más.
    #[must_use]
    pub fn quien(&self) -> crate::emision::Quien {
        crate::emision::Quien::Esta {
            tele: self.ip,
            desde: self.red.ip,
        }
    }

    /// Pregunta qué admite. Si no contesta, lo que admiten todas las de su familia.
    pub async fn que_admite(&self) -> Admite {
        match &self.medio {
            Medio::Cast { .. } => Admite::cast(&self.modelo),
            Medio::Dlna(servicios) => {
                let dicho = dlna::formatos(&self.red, servicios).await;
                Admite::dlna(dicho.as_deref().unwrap_or_default(), &self.modelo)
            }
        }
    }
}

/// Deja un nombre de aparato en condiciones de enseñarse: una línea, sin caracteres raros ni «[LG]».
pub(crate) fn limpio(nombre: &str) -> String {
    let visible: String = nombre
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        // Los que cambian el sentido de la escritura dejarían disfrazar el nombre.
        .filter(|c| !c.is_control() && !undaload_sistema::letras::no_ocupa(*c))
        .filter(|c| !matches!(c, '[' | ']'))
        .take(MAX_NOMBRE * 4)
        .collect();
    let junto = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    junto.chars().take(MAX_NOMBRE).collect()
}

/// Algo que se le pone a una tele.
#[derive(Clone, Debug, PartialEq)]
pub struct Puesta {
    /// Cuál es, para distinguir lo que se cuenta de ella de lo de la anterior.
    pub numero: u64,
    /// Dónde lo pide.
    pub url: String,
    /// Tipo de contenido.
    pub mime: String,
    /// Lo que enseña la tele.
    pub titulo: String,
    /// Solo suena.
    pub de_audio: bool,
    /// Segundo desde el que empieza, contado desde el principio de lo que se sirve.
    pub desde: f64,
    /// Cuánto dura lo que se sirve, si se sabe.
    pub duracion: Option<f64>,
    /// Los subtítulos que van aparte.
    pub textos: Option<Textos>,
    /// Los subtítulos van dentro de la lista de trozos: hay que encenderlos.
    pub textos_dentro: bool,
    /// Se puede ir a cualquier parte pidiendo desde un byte.
    pub entero: bool,
    /// Empieza en marcha.
    pub sonar: bool,
}

/// Unos subtítulos que la tele pide aparte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Textos {
    /// Dónde los pide.
    pub url: String,
    /// Código de dos letras de su idioma, si se sabe.
    pub idioma: Option<&'static str>,
}

/// En qué anda la tele.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fase {
    /// Llamándola.
    #[default]
    Conectando,
    /// Ha contestado y espera que se le ponga algo.
    Conectada,
    /// Cargando lo que se le ha puesto.
    Cargando,
    /// Se ve o se oye en ella.
    Viendose,
    /// Ha llegado al final.
    Acabada,
    /// No puede con ese formato.
    NoAdmite,
    /// La han parado desde el mando.
    Parada,
    /// Está con otra cosa: alguien ha puesto algo suyo.
    Ocupada,
    /// No contesta: se ha apagado o ha perdido la red.
    Perdida,
}

impl Fase {
    /// Ya no se va a ver nada más de esto.
    #[must_use]
    pub fn terminal(self) -> bool {
        matches!(self, Self::Parada | Self::Ocupada | Self::Perdida)
    }
}

/// Lo que se sabe de la tele.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estado {
    /// De qué puesta es.
    pub numero: u64,
    /// En qué anda.
    pub fase: Fase,
    /// Segundo por el que va lo que se sirve.
    pub tiempo: f64,
    /// En pausa.
    pub pausa: bool,
    /// Parada porque le faltan datos.
    pub esperando: bool,
    /// Volumen, de 0 a 100, si se deja mover desde aquí.
    pub volumen: Option<f32>,
    /// Sin sonido.
    pub silencio: bool,
}

#[derive(Debug)]
enum Pedido {
    Poner(Box<Puesta>),
    Sonar(bool),
    Ir(f64),
    Volumen(f32),
    Silencio(bool),
}

/// Lo que se le ha pedido a la tele y aún no se ha hecho.
struct Pedidos {
    llegan: mpsc::UnboundedReceiver<Pedido>,
    cola: VecDeque<Pedido>,
}

impl Pedidos {
    /// El siguiente; nada cuando se ha soltado el mando, aunque quedaran: ya solo importa pararla. De los que
    /// se dan a rachas, como arrastrar el volumen, solo cuenta el último.
    async fn siguiente(&mut self) -> Option<Pedido> {
        if self.cola.is_empty() {
            let uno = self.llegan.recv().await?;
            self.cola.push_back(uno);
        }
        while let Ok(otro) = self.llegan.try_recv() {
            self.cola
                .retain(|p| std::mem::discriminant(p) != std::mem::discriminant(&otro));
            self.cola.push_back(otro);
        }
        if self.llegan.is_closed() {
            return None;
        }
        self.cola.pop_front()
    }
}

/// El mando de una tele. Al soltarlo, la tele deja de reproducir lo que se le puso.
#[derive(Debug)]
pub struct Mando {
    pedidos: mpsc::UnboundedSender<Pedido>,
    estado: watch::Receiver<Estado>,
    acabado: aviso::Receiver<()>,
}

impl Mando {
    /// Llama a `tele`. Hay que hacerlo dentro de un runtime de Tokio.
    #[must_use]
    pub fn de(tele: &Tele) -> Self {
        let (pedidos, llegan) = mpsc::unbounded_channel();
        let recibidos = Pedidos {
            llegan,
            cola: VecDeque::new(),
        };
        let (cuenta, estado) = watch::channel(Estado::default());
        let (al_acabar, acabado) = aviso::channel();
        let tele = tele.clone();
        tokio::spawn(async move {
            match &tele.medio {
                Medio::Cast { puerto } => cast::manejar(&tele, *puerto, recibidos, &cuenta).await,
                Medio::Dlna(servicios) => dlna::manejar(&tele, servicios, recibidos, &cuenta).await,
            }
            drop(al_acabar);
        });
        Self {
            pedidos,
            estado,
            acabado,
        }
    }

    // Si ya no hay quien atienda, el estado dice por qué.
    fn pedir(&self, que: Pedido) {
        let _ = self.pedidos.send(que);
    }

    /// Le pone algo en lugar de lo que tenga.
    pub fn poner(&self, puesta: Puesta) {
        self.pedir(Pedido::Poner(Box::new(puesta)));
    }

    /// Sigue o pausa.
    pub fn sonar(&self, si: bool) {
        self.pedir(Pedido::Sonar(si));
    }

    /// Va a un segundo de lo que se sirve.
    pub fn ir_a(&self, segundo: f64) {
        if segundo.is_finite() {
            self.pedir(Pedido::Ir(segundo.max(0.0)));
        }
    }

    /// Cambia el volumen de la tele, de 0 a 100.
    pub fn volumen(&self, volumen: f32) {
        self.pedir(Pedido::Volumen(volumen.clamp(0.0, 100.0)));
    }

    /// Quita o devuelve el sonido de la tele.
    pub fn callar(&self, si: bool) {
        self.pedir(Pedido::Silencio(si));
    }

    /// Lo último que se sabe de ella.
    #[must_use]
    pub fn estado(&self) -> Estado {
        self.estado.borrow().clone()
    }

    /// Lo suelta y espera a que la tele se entere, como mucho `plazo`. Para el hilo que llama.
    pub fn despedirse(self, plazo: Duration) {
        let Self {
            pedidos, acabado, ..
        } = self;
        drop(pedidos);
        // Se cierra al acabar: no llega ningún aviso, solo el fin.
        let _ = acabado.recv_timeout(plazo);
    }
}

/// Lleva la cuenta de lo que se dice de la tele, y solo avisa si cambia.
struct Cuenta<'a> {
    a: &'a watch::Sender<Estado>,
    ahora: Estado,
    /// Acaba de saltar: lo que diga la tele hasta que llegue es de antes.
    salto: Option<(f64, tokio::time::Instant)>,
}

/// Lo que tarda en notarse un salto.
const GRACIA_SALTO: Duration = Duration::from_secs(4);
/// A menos de esto del destino, ya ha saltado.
const CERCA: f64 = 3.0;
/// A menos de esto del final, pararse es haber terminado.
const CASI: f64 = 8.0;

impl<'a> Cuenta<'a> {
    fn nueva(a: &'a watch::Sender<Estado>) -> Self {
        Self {
            a,
            ahora: Estado::default(),
            salto: None,
        }
    }

    fn fase(&mut self, fase: Fase) {
        self.ahora.fase = fase;
        self.contar();
    }

    fn contar(&self) {
        self.a.send_if_modified(|antes| {
            let cambia = *antes != self.ahora;
            if cambia {
                antes.clone_from(&self.ahora);
            }
            cambia
        });
    }

    fn empieza(&mut self, puesta: &Puesta) {
        self.ahora.numero = puesta.numero;
        self.ahora.tiempo = puesta.desde;
        self.ahora.pausa = !puesta.sonar;
        self.ahora.esperando = false;
        self.salto = None;
        self.fase(Fase::Cargando);
    }

    fn salta(&mut self, a: f64) {
        self.ahora.tiempo = a;
        self.salto = Some((a, tokio::time::Instant::now()));
        self.contar();
    }

    /// Va por `segundo`, según la tele.
    fn va_por(&mut self, segundo: f64) {
        if let Some((a, cuando)) = self.salto
            && (segundo - a).abs() > CERCA
            && cuando.elapsed() < GRACIA_SALTO
        {
            return;
        }
        self.salto = None;
        if segundo.is_finite() && segundo >= 0.0 {
            self.ahora.tiempo = segundo;
        }
    }

    /// Se ha parado sola: ¿ha terminado o la han parado?
    fn se_para(&mut self, duracion: Option<f64>) {
        let acabada = duracion.is_none_or(|d| self.ahora.tiempo >= d - CASI);
        self.fase(if acabada { Fase::Acabada } else { Fase::Parada });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_nombres_se_ensenan_en_una_linea_y_sin_trampas() {
        assert_eq!(limpio("[LG] webOS TV OLED65B9\n"), "LG webOS TV OLED65B9");
        assert_eq!(limpio("Sal\u{202e}ón\u{7}"), "Salón");
        assert_eq!(limpio(&"a".repeat(5_000)).chars().count(), MAX_NOMBRE);
        assert_eq!(limpio(" \t "), "");
    }

    #[tokio::test]
    async fn de_una_racha_solo_cuenta_lo_ultimo_y_al_soltarla_nada() {
        let (envia, llegan) = mpsc::unbounded_channel();
        let mut p = Pedidos {
            llegan,
            cola: VecDeque::new(),
        };
        for v in 0..50_u8 {
            envia.send(Pedido::Volumen(v.into())).expect("cabe");
        }
        envia.send(Pedido::Sonar(false)).expect("cabe");
        envia.send(Pedido::Ir(5.0)).expect("cabe");
        envia.send(Pedido::Ir(9.0)).expect("cabe");
        assert!(matches!(p.siguiente().await, Some(Pedido::Volumen(v)) if v == 49.0));
        assert!(matches!(p.siguiente().await, Some(Pedido::Sonar(false))));
        assert!(matches!(p.siguiente().await, Some(Pedido::Ir(a)) if a == 9.0));
        envia.send(Pedido::Volumen(3.0)).expect("cabe");
        drop(envia);
        assert!(p.siguiente().await.is_none());
    }

    #[tokio::test]
    async fn tras_un_salto_no_se_vuelve_atras_por_lo_que_llega_tarde() {
        let (a, mira) = watch::channel(Estado::default());
        let mut c = Cuenta::nueva(&a);
        c.va_por(100.0);
        c.salta(600.0);
        c.va_por(101.0);
        assert_eq!(c.ahora.tiempo, 600.0);
        c.va_por(601.0);
        c.va_por(602.0);
        assert_eq!(c.ahora.tiempo, 602.0);
        c.va_por(f64::NAN);
        assert_eq!(c.ahora.tiempo, 602.0);
        c.se_para(Some(3_600.0));
        assert_eq!(mira.borrow().fase, Fase::Parada);
        c.va_por(3_595.0);
        c.se_para(Some(3_600.0));
        assert_eq!(mira.borrow().fase, Fase::Acabada);
    }
}
