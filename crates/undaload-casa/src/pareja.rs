//! Dos Undaload que se conocen: en uno sale un número y en el otro se escribe.
//!
//! El número lo inventa el que llama y no viaja nunca. El que contesta no lo sabe, así que ni lo enseña ni puede
//! dejarlo caer: lo escribe la persona, que lo ha leído en la otra pantalla. Con él los dos hacen un SPAKE2, que saca
//! la misma clave solo si el número es el mismo y si cada uno habla con quien cree. Eso último lo dan las huellas de
//! los certificados que se han visto al cifrar: a quien se ponga en medio y lo reenvíe todo le salen dos claves
//! distintas.
//!
//! De lo que pasa por el cable no se puede sacar el número, ni probando después con calma. A quien esté en medio le
//! queda probar, con una posibilidad entre un millón cada vez: tres contra el que lo enseña, que después saca otro, y
//! contra el que escribe, una cada vez que la persona lo hace. Lo que esto no arregla es que alguien la engañe para que
//! escriba otro número.
//!
//! De nadie se fía ninguno hasta el final. Primero demuestra que lo sabe el que contesta, después el que llama, la
//! persona de este lado confirma y entonces lo apuntan los dos.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use hyper::body::Incoming;
use hyper::{Request, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use spake2::{Ed25519Group, Password, Spake2};
use tokio::sync::oneshot;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::cliente::{Linea, Sitio};
use crate::escucha::{Respuesta, estado, json, leer_json, no};
use crate::mensajes::Presentacion;
use crate::vecindad::{Acabada, Aparato, Como, Conocido, Numero, Pareja, Paso, Vecindad, Yo};
use crate::{Fallo, Huella};

pub(crate) const CAMINO: &str = "/api/undaload/v1/pareja";
/// Lo que vale el número.
const PLAZO: Duration = Duration::from_secs(120);
/// Lo que tiene la persona para confirmar cuando ya está escrito.
const CONFIRMAR: Duration = Duration::from_secs(120);
/// Las veces que se puede escribir un número.
pub const INTENTOS: u8 = 3;
/// Entre que alguien llama y empieza de verdad.
const ARRANQUE: Duration = Duration::from_secs(10);
/// Lo que tarda como mucho una respuesta que no depende de nadie.
const CIERRE: Duration = Duration::from_secs(8);
/// Lo que quien llamó tiene para decir que al final no: puede que no le llegara la respuesta.
const SE_DESHACE: Duration = Duration::from_secs(60);
const TOPE: usize = 4 * 1024;
/// En la primera, que no se decía, bastaba un sí. En la segunda se comparaban dos números que quien estuviera en
/// medio podía calcular. Con ninguna de las dos se empareja.
const VERSION: u8 = 3;

#[derive(Serialize, Deserialize)]
#[serde(tag = "paso", rename_all = "lowercase")]
enum Dice {
    Llama {
        quien: Presentacion,
        #[serde(default)]
        version: u8,
    },
    /// Aquí ya está el número a la vista. Contesta cuando la persona de allí lo escriba. Si llega otra vez, el de
    /// antes no era.
    Escribe { mensaje: String },
    /// Era ese, y esta es la prueba de que aquí también se sabe.
    Era { prueba: String },
    /// La persona de aquí lo ha confirmado, y quedan emparejados. O se deja, y puede que por haber fallado mucho.
    Cierra {
        si: bool,
        #[serde(default)]
        agotado: bool,
    },
}

#[derive(Serialize, Deserialize)]
struct Recibe {
    #[serde(default)]
    version: u8,
}

#[derive(Serialize, Deserialize)]
struct Escrito {
    mensaje: String,
    prueba: String,
}

#[derive(Serialize, Deserialize)]
struct Dicho {
    si: bool,
}

/// Una pareja a medio hacer.
pub(crate) struct EnCurso {
    pub paso: Option<Paso>,
    con: Aparato,
    /// Ha llamado el otro: aquí se escribe.
    llaman: bool,
    /// Lo que espera a la persona: el número en un lado y que lo confirme en el otro.
    escribe: Option<oneshot::Sender<String>>,
    confirma: Option<oneshot::Sender<()>>,
    quedan: u8,
    /// La que ha salido de lo último que se ha escrito aquí. Falta saber si es la del otro.
    clave: Option<Clave>,
    /// El otro ha demostrado que sabe el número.
    probada: bool,
    /// Hasta cuándo se puede escribir, y hasta cuándo se espera lo que toque ahora.
    limite: Option<Instant>,
    hasta: Instant,
    corte: CancellationToken,
    cual: u64,
}

/// La última que ha cerrado otro, y qué se sabía de él hasta entonces.
pub(crate) struct Cerrada {
    con: Huella,
    cuando: Instant,
    antes: Option<Conocido>,
}

/// Quien esperaba algo de ella deja de esperar.
impl Drop for EnCurso {
    fn drop(&mut self) {
        self.corte.cancel();
    }
}

impl EnCurso {
    fn nueva(con: Aparato, llaman: bool, cual: u64) -> Self {
        Self {
            paso: None,
            con,
            llaman,
            escribe: None,
            confirma: None,
            quedan: INTENTOS,
            clave: None,
            probada: false,
            limite: None,
            hasta: Instant::now() + ARRANQUE,
            corte: CancellationToken::new(),
            cual,
        }
    }

    pub fn a_la_vista(&self) -> Option<Pareja> {
        Some(Pareja {
            con: self.con.clone(),
            paso: self.paso.clone()?,
        })
    }
}

/// En qué lado se está. Va dentro de lo que se calcula: lo de uno no vale devuelto como si fuera del otro.
#[derive(Clone, Copy)]
enum Lado {
    Llama,
    Contesta,
}

/// Lo que sale del número y de las dos huellas. Solo coincide con la del otro si las tres cosas son las mismas.
struct Clave(Vec<u8>);

impl Clave {
    fn prueba(&self, de: Lado) -> Option<Hmac<Sha256>> {
        let papel: &[u8] = match de {
            Lado::Llama => b"undaload pareja 3 llama",
            Lado::Contesta => b"undaload pareja 3 contesta",
        };
        // Admite claves de cualquier largo.
        let mut suma = Hmac::<Sha256>::new_from_slice(&self.0).ok()?;
        suma.update(papel);
        Some(suma)
    }

    fn demuestra(&self, de: Lado) -> String {
        let suma = self.prueba(de).map(|s| s.finalize().into_bytes());
        suma.map(|s| URL_SAFE_NO_PAD.encode(s)).unwrap_or_default()
    }

    /// Tarda lo mismo acierte o no.
    fn vale(&self, de: Lado, prueba: &str) -> bool {
        let Ok(suya) = URL_SAFE_NO_PAD.decode(prueba) else {
            return false;
        };
        self.prueba(de)
            .is_some_and(|s| s.verify_slice(&suya).is_ok())
    }
}

/// Un intento de sacar la misma clave. Es de usar y tirar.
struct Intento(Spake2<Ed25519Group>);

impl Intento {
    fn nuevo(lado: Lado, numero: &str, llama: &Huella, contesta: &Huella) -> (Self, String) {
        let quien = |papel: &[u8], h: &Huella| {
            spake2::Identity::new(
                &[
                    b"undaload pareja 3 ".as_slice(),
                    papel,
                    h.bytes().as_slice(),
                ]
                .concat(),
            )
        };
        let (llama, contesta) = (quien(b"llama ", llama), quien(b"contesta ", contesta));
        let numero = Password::new(numero);
        let (suyo, mensaje) = match lado {
            Lado::Llama => Spake2::start_a(&numero, &llama, &contesta),
            Lado::Contesta => Spake2::start_b(&numero, &llama, &contesta),
        };
        (Self(suyo), URL_SAFE_NO_PAD.encode(mensaje))
    }

    fn acabar(self, mensaje: &str) -> Option<Clave> {
        let mensaje = URL_SAFE_NO_PAD.decode(mensaje).ok()?;
        self.0.finish(&mensaje).ok().map(Clave)
    }
}

/// Quita la pareja a medias al acabar, salga como salga.
struct Limpia(Option<Arc<Yo>>, u64);

impl Limpia {
    fn de(yo: &Arc<Yo>, cual: u64) -> Self {
        Self(Some(yo.clone()), cual)
    }

    /// Ya no hace falta: sigue.
    fn deja(mut self) {
        self.0 = None;
    }
}

impl Drop for Limpia {
    fn drop(&mut self) {
        if let Some(yo) = &self.0 {
            yo.acabar(self.1, Como::Dejada);
        }
    }
}

impl Vecindad {
    /// Empieza a emparejarse con otro Undaload: enseña un número y acaba cuando en el otro lo han escrito y aquí se ha
    /// confirmado.
    ///
    /// # Errors
    /// Si no contesta, si alguien lo deja, si se escribe mal demasiadas veces o si se pasa el tiempo.
    pub async fn emparejar(&self, quien: &Huella) -> Result<(), Fallo> {
        let yo = &self.0;
        let (con, sitio) = yo.sitio_de(quien).ok_or(Fallo::NoContesta)?;
        let cual = yo.numero();
        let suya = EnCurso::nueva(con, false, cual);
        let corte = suya.corte.clone();
        {
            let mut d = yo.dentro();
            if d.pareja.is_some() {
                return Err(Fallo::Otro("ya te estás emparejando con otro".to_owned()));
            }
            d.pareja = Some(suya);
        }
        let _limpia = Limpia::de(yo, cual);
        let fin = tokio::select! {
            biased;
            // Hasta el final se puede dejar, y el otro puede tardar en contestar a posta.
            () = corte.cancelled() => Err(Fallo::Parado),
            fin = self.conocerse(cual, quien, &sitio) => fin,
        };
        if let Err(e) = &fin {
            self.dejarlo(sitio, *quien, *e == Fallo::Agotado);
            return fin;
        }
        yo.guardar_conocidos();
        yo.publicar();
        Ok(())
    }

    async fn conocerse(&self, cual: u64, quien: &Huella, sitio: &Sitio) -> Result<(), Fallo> {
        let yo = &self.0;
        let mut linea = Linea::abrir(&yo.identidad, sitio, Some(*quien)).await?;
        let llama = Dice::Llama {
            quien: yo.presentacion(),
            version: VERSION,
        };
        let llega = tokio::time::timeout(CIERRE, linea.decir(CAMINO, &llama));
        let (r, dicho) = llega.await.unwrap_or(Err(Fallo::NoContesta))?;
        let anterior = || {
            Fallo::Otro(
                "lleva una versión anterior de Undaload: actualízala allí y prueba otra vez"
                    .to_owned(),
            )
        };
        match r {
            StatusCode::OK => {}
            // La primera versión no entiende ni la pregunta.
            StatusCode::BAD_REQUEST => return Err(anterior()),
            StatusCode::UPGRADE_REQUIRED => {
                return Err(Fallo::Otro(
                    "lleva una versión más nueva de Undaload: actualiza la de este Mac y prueba otra vez".to_owned(),
                ));
            }
            otro => return Err(de_estado(otro)),
        }
        let suya: Recibe = serde_json::from_slice(&dicho).map_err(|_| Fallo::Cortado)?;
        if suya.version < VERSION {
            return Err(anterior());
        }

        let numero = Numero::nuevo();
        let mio = yo.identidad.huella();
        let hasta = Instant::now() + PLAZO;
        let mut acertado = None;
        for quedan in (1..=INTENTOS).rev() {
            yo.poner(
                cual,
                Paso::Ensena {
                    numero: numero.clone(),
                    quedan,
                },
            );
            let (intento, mensaje) = Intento::nuevo(Lado::Llama, numero.cifras(), &mio, quien);
            let escribe = Dice::Escribe { mensaje };
            let espera = linea.decir(CAMINO, &escribe);
            // Un poco más que el otro, que es quien corta.
            let (r, dicho) = tokio::time::timeout_at(hasta + CIERRE, espera)
                .await
                .unwrap_or(Err(Fallo::Caducado))?;
            match r {
                StatusCode::OK => {}
                StatusCode::REQUEST_TIMEOUT => return Err(Fallo::Caducado),
                otro => return Err(de_estado(otro)),
            }
            let suyo: Escrito = serde_json::from_slice(&dicho).map_err(|_| Fallo::Cortado)?;
            // Antes de enseñar nada nuestro: lo demuestra primero quien dice haberlo leído aquí.
            acertado = intento
                .acabar(&suyo.mensaje)
                .filter(|c| c.vale(Lado::Contesta, &suyo.prueba));
            if acertado.is_some() {
                break;
            }
        }
        let Some(clave) = acertado else {
            return Err(Fallo::Agotado);
        };
        let era = Dice::Era {
            prueba: clave.demuestra(Lado::Llama),
        };
        decir_si(&mut linea, &era).await?;
        drop(linea);

        let confirmado = yo.pedir_que_confirme(cual).ok_or(Fallo::Parado)?;
        match tokio::time::timeout(CONFIRMAR, confirmado).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => return Err(Fallo::Parado),
            Err(_) => return Err(Fallo::Caducado),
        }
        // La persona ha podido tardar más de lo que aguanta abierta una conexión callada.
        let cerrar = async {
            let mut linea = Linea::abrir(&yo.identidad, sitio, Some(*quien)).await?;
            let cierra = Dice::Cierra {
                si: true,
                agotado: false,
            };
            decir_si(&mut linea, &cierra).await
        };
        tokio::time::timeout(CIERRE, cerrar)
            .await
            .unwrap_or(Err(Fallo::NoContesta))?;
        yo.queda_hecha(cual)
    }

    /// Le dice al otro que no espere más, y que si ya lo había cerrado lo deshaga. Si no se entera, vuelve a probar un
    /// rato.
    fn dejarlo(&self, sitio: Sitio, quien: Huella, agotado: bool) {
        let yo = self.0.clone();
        tokio::spawn(async move {
            for _ in 0..5 {
                let decir = async {
                    let mut linea = Linea::abrir(&yo.identidad, &sitio, Some(quien)).await?;
                    let cierra = Dice::Cierra { si: false, agotado };
                    linea.decir(CAMINO, &cierra).await
                };
                if let Ok(Ok(_)) = tokio::time::timeout(CIERRE, decir).await {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });
    }

    /// Lo que la persona ha escrito, que ha leído en la pantalla del otro. Dice si se estaba esperando.
    pub fn escribir_numero(&self, numero: &str) -> bool {
        let mut d = self.0.dentro();
        let Some(p) = &mut d.pareja else { return false };
        let Some(escribe) = p.escribe.take() else {
            return false;
        };
        p.paso = Some(Paso::Comprueba);
        let _ = escribe.send(numero.to_owned());
        drop(d);
        self.0.publicar();
        true
    }

    /// La persona confirma en el lado que enseñaba el número. Antes de que esté bien escrito en el otro no hace nada.
    pub fn confirmar_pareja(&self) {
        let mut d = self.0.dentro();
        let Some(p) = &mut d.pareja else { return };
        let Some(confirma) = p.confirma.take() else {
            return;
        };
        p.paso = Some(Paso::Cierra);
        let _ = confirma.send(());
        drop(d);
        self.0.publicar();
    }

    /// Lo deja la persona de aquí. Vale en cualquier momento, también después de confirmar.
    pub fn dejar_pareja(&self) {
        self.0.dentro().pareja = None;
        self.0.publicar();
    }
}

/// Lo dice y espera un sí.
async fn decir_si(linea: &mut Linea, que: &Dice) -> Result<(), Fallo> {
    let decir = tokio::time::timeout(CIERRE, linea.decir(CAMINO, que));
    let (r, dicho) = decir.await.unwrap_or(Err(Fallo::NoContesta))?;
    let si = serde_json::from_slice::<Dicho>(&dicho).is_ok_and(|d| d.si);
    if r == StatusCode::OK && si {
        Ok(())
    } else {
        Err(Fallo::Rechazado)
    }
}

fn de_estado(r: StatusCode) -> Fallo {
    match r {
        StatusCode::CONFLICT => Fallo::Ocupado,
        StatusCode::NOT_FOUND => Fallo::Otro("no lleva Undaload".to_owned()),
        _ => Fallo::Rechazado,
    }
}

impl Yo {
    fn poner(&self, cual: u64, paso: Paso) {
        let mut d = self.dentro();
        if let Some(p) = d.pareja.as_mut().filter(|p| p.cual == cual) {
            p.paso = Some(paso);
        }
        drop(d);
        self.publicar();
    }

    fn pedir_que_confirme(&self, cual: u64) -> Option<oneshot::Receiver<()>> {
        let (confirma, confirmado) = oneshot::channel();
        let mut d = self.dentro();
        let p = d.pareja.as_mut().filter(|p| p.cual == cual)?;
        p.paso = Some(Paso::Confirma);
        p.confirma = Some(confirma);
        drop(d);
        self.publicar();
        Some(confirmado)
    }

    /// Acaba esa, si sigue. Quien enseñaba el número ya sabe cómo por su lado; a quien lo escribía se le cuenta.
    fn acabar(&self, cual: u64, como: Como) {
        let mut d = self.dentro();
        if d.pareja.as_ref().is_some_and(|p| p.cual == cual) {
            d.acaba(como);
        }
        drop(d);
        self.publicar();
    }

    /// Los dos lo saben y la persona ha confirmado. Aquí aún se ha podido dejar.
    fn queda_hecha(&self, cual: u64) -> Result<(), Fallo> {
        let mut d = self.dentro();
        let vale = |p: &EnCurso| p.cual == cual && !p.corte.is_cancelled();
        if !d.pareja.as_ref().is_some_and(vale) {
            return Err(Fallo::Parado);
        }
        if let Some(p) = d.pareja.take() {
            d.conocer(&p.con, true);
        }
        Ok(())
    }

    /// Acaba con lo que haya si se pasa el tiempo de lo que tocaba, que va cambiando.
    fn vigilar(self: &Arc<Self>, cual: u64, corte: CancellationToken) {
        let yo = self.clone();
        tokio::spawn(async move {
            loop {
                let hasta = {
                    let d = yo.dentro();
                    match d.pareja.as_ref().filter(|p| p.cual == cual) {
                        Some(p) => p.hasta,
                        None => return,
                    }
                };
                if hasta <= Instant::now() {
                    return yo.acabar(cual, Como::Caducada);
                }
                tokio::select! {
                    () = corte.cancelled() => return,
                    () = tokio::time::sleep_until(hasta) => {}
                }
            }
        });
    }

    /// Pide el número a la persona. Nada si no toca: lo empezó otro, ya está escrito o no quedan intentos.
    fn pedir_numero(&self, huella: &Huella) -> Option<(u64, Instant, oneshot::Receiver<String>)> {
        let mut d = self.dentro();
        let suya = |p: &&mut EnCurso| {
            p.llaman && p.con.huella == *huella && !p.probada && p.escribe.is_none()
        };
        let p = d.pareja.as_mut().filter(suya)?;
        if p.quedan == 0 {
            // Otro número se pide empezando de nuevo.
            d.acaba(Como::Agotada);
            drop(d);
            self.publicar();
            return None;
        }
        let (escribe, escrito) = oneshot::channel();
        let limite = *p.limite.get_or_insert_with(|| Instant::now() + PLAZO);
        p.escribe = Some(escribe);
        p.clave = None;
        p.paso = Some(Paso::Escribe { quedan: p.quedan });
        // Quien pregunta corta antes, y le dice al otro por qué.
        p.hasta = limite + CIERRE;
        let cual = p.cual;
        drop(d);
        self.publicar();
        Some((cual, limite, escrito))
    }

    /// Con lo que se ha escrito, saca la clave y gasta el intento, valga o no.
    fn intentar(&self, cual: u64, huella: &Huella, numero: &str, mensaje: &str) -> Option<Escrito> {
        let mio = self.identidad.huella();
        let (intento, suyo) = Intento::nuevo(Lado::Contesta, numero, huella, &mio);
        let clave = intento.acabar(mensaje);
        let mut d = self.dentro();
        let p = d.pareja.as_mut().filter(|p| p.cual == cual)?;
        p.quedan = p.quedan.checked_sub(1)?;
        p.hasta = Instant::now() + CIERRE;
        let clave = clave?;
        let prueba = clave.demuestra(Lado::Contesta);
        p.clave = Some(clave);
        Some(Escrito {
            mensaje: suyo,
            prueba,
        })
    }

    /// ¿Demuestra que él también sabe el número? Solo tiene una oportunidad por cada vez que se escribe.
    fn comprobar(&self, huella: &Huella, prueba: &str) -> bool {
        let mut d = self.dentro();
        let suya = |p: &&mut EnCurso| p.llaman && p.con.huella == *huella;
        let Some(p) = d.pareja.as_mut().filter(suya) else {
            return false;
        };
        let Some(clave) = p.clave.take() else {
            return false;
        };
        let vale = clave.vale(Lado::Llama, prueba);
        if vale {
            p.probada = true;
            p.paso = Some(Paso::Falta);
            p.hasta = Instant::now() + CONFIRMAR + CIERRE;
        } else {
            d.acaba(Como::Dejada);
        }
        drop(d);
        self.publicar();
        vale
    }

    /// Lo cierra quien llamó. Con un sí, solo si ha demostrado que sabe el número; con un no, también lo que él mismo
    /// acabe de cerrar. Dice si ha servido de algo.
    fn cierra(&self, huella: &Huella, si: bool, agotado: bool) -> bool {
        let mut d = self.dentro();
        let vale = |p: &EnCurso| p.llaman && p.con.huella == *huella && (!si || p.probada);
        if d.pareja.as_ref().is_some_and(vale) {
            // Todo de una vez: nadie ve que ya no se espera sin ver también en qué ha quedado.
            let gastados = d.pareja.as_ref().is_some_and(|p| p.quedan == 0);
            let como = match (si, agotado && gastados) {
                (true, _) => Como::Hecha,
                (false, true) => Como::Agotada,
                (false, false) => Como::Dejada,
            };
            if let Some(con) = d.acaba(como)
                && si
            {
                let antes = d.conocidos.get(huella).cloned();
                d.conocer(&con, true);
                d.cerrada = Some(Cerrada {
                    con: *huella,
                    cuando: Instant::now(),
                    antes,
                });
            }
            return true;
        }
        let suya = |c: &Cerrada| c.con == *huella && c.cuando.elapsed() < SE_DESHACE;
        if si || !d.cerrada.as_ref().is_some_and(suya) {
            return false;
        }
        if let Some(c) = d.cerrada.take() {
            d.como_antes(&c.con, c.antes);
        }
        true
    }
}

impl crate::vecindad::Dentro {
    /// Quita la que haya y, si aquí se escribía, apunta cómo ha acabado. Da con quién era.
    fn acaba(&mut self, como: Como) -> Option<Aparato> {
        let p = self.pareja.take()?;
        if p.llaman && p.paso.is_some() {
            self.acabada = Some(Acabada {
                cual: p.cual,
                con: p.con.clone(),
                como,
            });
        }
        Some(p.con.clone())
    }
}

/// Lo que hace el que contesta.
pub(crate) async fn atender(
    yo: &Arc<Yo>,
    peticion: Request<Incoming>,
    huella: Huella,
) -> Respuesta {
    let dice = match leer_json(peticion.into_body(), TOPE).await {
        Ok(dice) => dice,
        Err(r) => return r,
    };
    match dice {
        Dice::Llama { quien, version } => {
            if Huella::leer(&quien.fingerprint) != Some(huella) {
                return estado(StatusCode::FORBIDDEN);
            }
            let con = yo.retrato_de(huella, &quien);
            if version < VERSION {
                // Se quedaría fiándose uno solo, o de quien no es. Allí sale que no, y aquí por qué.
                yo.llama_uno_anterior(con.nombre);
                return no(
                    StatusCode::UPGRADE_REQUIRED,
                    "Hace falta una versión más nueva de Undaload",
                );
            }
            let suya = EnCurso::nueva(con, true, yo.numero());
            let (cual, corte) = (suya.cual, suya.corte.clone());
            {
                let mut d = yo.dentro();
                // Uno a la vez: con dos no se sabría de quién es el número.
                if d.pareja.is_some() {
                    return no(StatusCode::CONFLICT, "Se está emparejando con otro");
                }
                d.pareja = Some(suya);
            }
            // Si no sigue, que no deje a los demás sin poder emparejarse.
            yo.vigilar(cual, corte);
            json(&Recibe { version: VERSION })
        }
        Dice::Escribe { mensaje } => {
            let Some((cual, limite, escrito)) = yo.pedir_numero(&huella) else {
                return estado(StatusCode::FORBIDDEN);
            };
            // Si quien enseña el número se va mientras se escribe, aquí tampoco se espera.
            let limpia = Limpia::de(yo, cual);
            let numero = match tokio::time::timeout_at(limite, escrito).await {
                Ok(Ok(numero)) => numero,
                Ok(Err(_)) => return estado(StatusCode::FORBIDDEN),
                Err(_) => {
                    yo.acabar(cual, Como::Caducada);
                    return estado(StatusCode::REQUEST_TIMEOUT);
                }
            };
            match yo.intentar(cual, &huella, &numero, &mensaje) {
                Some(suyo) => {
                    // Desde aquí lo acaba quien vigila el tiempo.
                    limpia.deja();
                    json(&suyo)
                }
                None => estado(StatusCode::FORBIDDEN),
            }
        }
        Dice::Era { prueba } => {
            if yo.comprobar(&huella, &prueba) {
                json(&Dicho { si: true })
            } else {
                estado(StatusCode::FORBIDDEN)
            }
        }
        Dice::Cierra { si, agotado } => {
            let hecho = yo.cierra(&huella, si, agotado);
            if hecho {
                yo.guardar_conocidos();
            }
            yo.publicar();
            if hecho {
                json(&Dicho { si })
            } else {
                estado(StatusCode::FORBIDDEN)
            }
        }
    }
}

/// Para quien ataca: el mensaje de quien llama con ese número, y cómo se saca la prueba con lo que contesten.
#[cfg(test)]
pub(crate) fn un_mensaje_de_quien_llama(
    numero: &str,
    llama: &Huella,
    contesta: &Huella,
) -> (impl FnOnce(&str) -> String, String) {
    let (intento, mensaje) = Intento::nuevo(Lado::Llama, numero, llama, contesta);
    let prueba = move |suyo: &str| intento.acabar(suyo).unwrap().demuestra(Lado::Llama);
    (prueba, mensaje)
}

/// Lo que contesta quien escribe ese número a ese mensaje.
#[cfg(test)]
pub(crate) fn lo_que_contesta(
    numero: &str,
    (llama, contesta): (&Huella, &Huella),
    mensaje: &str,
) -> serde_json::Value {
    let (intento, suyo) = Intento::nuevo(Lado::Contesta, numero, llama, contesta);
    let prueba = intento.acabar(mensaje).unwrap().demuestra(Lado::Contesta);
    serde_json::json!({"mensaje": suyo, "prueba": prueba})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn huella(par: &str) -> Huella {
        Huella::leer(&par.repeat(32)).unwrap()
    }

    /// Los dos lados de un intento, con lo que cada uno cree. Dice si a los dos les vale lo del otro.
    fn intento(
        (numero, llama, contesta): (&str, &Huella, &Huella),
        (otro, su_llama, su_contesta): (&str, &Huella, &Huella),
    ) -> bool {
        let (uno, m1) = Intento::nuevo(Lado::Llama, numero, llama, contesta);
        let (dos, m2) = Intento::nuevo(Lado::Contesta, otro, su_llama, su_contesta);
        let (uno, dos) = (uno.acabar(&m2).unwrap(), dos.acabar(&m1).unwrap());
        let vale = uno.vale(Lado::Contesta, &dos.demuestra(Lado::Contesta));
        assert_eq!(
            vale,
            dos.vale(Lado::Llama, &uno.demuestra(Lado::Llama)),
            "o los dos o ninguno"
        );
        // Lo de uno devuelto como si fuera del otro no vale nunca.
        assert!(!uno.vale(Lado::Contesta, &uno.demuestra(Lado::Llama)));
        vale
    }

    #[test]
    fn solo_sale_la_misma_clave_con_el_mismo_numero_y_las_mismas_huellas() {
        let (a, b, m) = (huella("AA"), huella("BB"), huella("CC"));
        assert!(intento(("482913", &a, &b), ("482913", &a, &b)));
        assert!(!intento(("482913", &a, &b), ("482914", &a, &b)));
        // Con alguien en medio cada uno ve otra huella, aunque el número sea el bueno.
        assert!(!intento(("482913", &a, &m), ("482913", &m, &b)));
        assert!(!intento(("482913", &a, &b), ("482913", &b, &a)));
    }

    #[test]
    fn un_mensaje_que_no_lo_es_no_da_ninguna_clave() {
        let (a, b) = (huella("AA"), huella("BB"));
        let nuevo = |lado| Intento::nuevo(lado, "000000", &a, &b);
        let (_, suyo) = nuevo(Lado::Llama);
        for malo in ["", "%", "QQ", suyo.as_str()] {
            assert!(nuevo(Lado::Llama).0.acabar(malo).is_none(), "{malo}");
        }
    }

    #[test]
    fn el_numero_son_seis_cifras_y_no_sale_en_el_diario() {
        for _ in 0..200 {
            let n = Numero::nuevo();
            assert_eq!(n.cifras().len(), 6);
            assert!(n.cifras().bytes().all(|b| b.is_ascii_digit()));
            assert_eq!(n.leido().len(), 7);
            assert!(!format!("{n:?}").contains(n.cifras()));
        }
    }
}
