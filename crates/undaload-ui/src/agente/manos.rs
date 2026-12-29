//! Las manos de Undine fuera de Undaload: usa la ventana de cualquier app por detrás de lo que esté haciendo la persona, y se
//! para con el botón o con Escape, esté delante la app que esté. Lo que se puede tocar lo decide
//! `undaload_brain::agente::ventana`; aquí se comprueba de quién es la ventana, se pregunta en el sitio y se guarda cómo estaba
//! cada cosa.
//!
//! Sin usarse no hay nada en marcha: los dos procesos de [`cua`](super::cua) se abren con la primera orden y mueren al rato de
//! la última.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rune::Tx;
use tokio::sync::oneshot;
use undaload_brain::agente::cua::Aparte;
use undaload_brain::agente::ventana::{
    self, App, Cambio, Clase, Conductor, Consecuencia, Control, Fallo, Fin, Leida, Motivo, Papel,
    Paso, Pregunta, Sabe, Toque, Ventana, Vuelta, deshacer,
};
use undaload_brain::agente::{Hecho, Respuesta};
use undaload_engines::componentes::{Componente, EstadoComponente, GestorComponentes};
use undaload_engines::fallos::en_frase;
use undaload_manos::ax;

use super::DePaso;
use super::apps::{self, Abre, Permitida};
use super::cua::{Cua, NoTocado, Programas};
use super::hacer::{Responde, Tarjeta, dentro};
use super::limites::{self, ATASCADA, DelEncargo, Ha};
use crate::errores::Sujeto;
use crate::fuera::undine::Puerta;
use crate::icons;
use crate::manejo::{self, Escape};
use crate::runtime::{Buzon, Evento};
use crate::state::{Pantalla, State, Tono};

/// Lo que se espera a que se abra la ventana.
const ABRIRSE: Duration = Duration::from_secs(10);
const ENTRE_MIRADAS: Duration = Duration::from_millis(150);
/// Lo que se espera a la persona antes de darlo por un no.
const PACIENCIA: Duration = Duration::from_secs(600);
/// Cada cuánto se mira, manejándola, si macOS sigue dejando.
const SIGUE_EL_PERMISO: Duration = Duration::from_millis(250);
/// Lo que tarda en estar delante una ventana que ya está abierta.
const PONERSE_DELANTE: Duration = Duration::from_millis(700);
/// Lo que tiene que llevar la persona sin tocar nada para ponerle un momento otra ventana delante.
const QUIETA: Duration = Duration::from_secs(3);
/// Lo que siguen abiertos los procesos tras la última orden: arrancarlos cuesta más que un paso.
const DE_GUARDIA: Duration = Duration::from_secs(45);
/// Cada cuánto se mira si ya está el permiso, con el ajuste a la vista.
const MIRAR_PERMISO: Duration = Duration::from_secs(1);
textos! { pub(super) const NO_ESTABAS: &str = t!("Me he quedado esperando tu respuesta y no lo he hecho. Pídemelo otra vez cuando quieras."); }
/// Lo mismo, para el modelo.
pub(super) const LO_DECIDE_ELLA: &str = "Se ha quedado en algo que tiene que decidir la persona, y no ha contestado. No está hecho: díselo al acabar.";
textos! { const NO_SE_ABRE: &str = t!("No se ha podido abrir esa ventana."); }

/// Lo que se pide a las manos.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Encargo {
    /// Leer la ventana, abriéndola si hace falta.
    Ver {
        abre: Option<Abre>,
        busca: Option<String>,
    },
    /// Hacer eso en ella.
    Tocar {
        pasos: Vec<Paso>,
        avisa: Option<Consecuencia>,
    },
}

/// Lo que llega de las manos.
#[derive(Debug)]
pub enum Noticia {
    /// Hay que preguntarle a la persona antes de un toque.
    Pregunta(Pregunta, oneshot::Sender<Respuesta>),
    /// Está haciendo esto.
    Haciendo(String),
    /// Algo ha cambiado, y se ha comprobado.
    Cambiado(Cambio),
    /// Se ha preguntado y no ha contestado nadie.
    NadieContesta,
    /// El último cambio está como antes.
    Devuelto,
    /// Han terminado con lo que se les pidió, o por qué no se ha podido ni empezar.
    Fin(App, Result<Vuelta, String>),
    /// Han terminado de devolverlo todo. Falso, si algo no ha vuelto.
    FinDeDevolver(bool),
}

/// Los procesos que miran y pulsan, mientras estén abiertos. Los comparten las órdenes de una misma conversación.
type Abiertos = Arc<tokio::sync::Mutex<Option<Cua>>>;

/// Las manos, vistas desde la app.
#[derive(Debug, Default)]
pub struct Manos {
    en_uso: Option<EnUso>,
    /// Cuántas veces se han usado: lo que llegue de unas que ya se pararon no cuenta.
    vez: u64,
    abiertos: Abiertos,
    /// La última lectura de cada app, por su identificador: lo que se toca va por sus números.
    leidas: HashMap<String, Leida>,
    /// Las apps que la persona ha dejado usar en esta conversación.
    dejadas: Vec<String>,
    /// La de lo que está haciendo ahora, y si se ha atascado con ella.
    pub(super) del_encargo: DelEncargo,
    /// Al decir que sí, ha dicho que siempre.
    para_siempre: bool,
    /// macOS deja a Undaload usar otras apps. Solo se mira con el ajuste a la vista o al ir a usarlas.
    pub permiso: bool,
    /// Cómo se da, para enseñar el de otro macOS. Si no, el de este.
    pub(crate) como: Option<undaload_manos::permiso::Permiso>,
    /// Una ventana de mentira en vez de la de verdad.
    #[cfg(test)]
    pub(crate) mesa: Option<Arc<super::pruebas::Mesa>>,
    /// Con qué se usan apps de verdad en la medida, que no tiene ventana ni ajustes.
    #[cfg(test)]
    pub(crate) de_verdad: Option<DeVerdad>,
}

/// El gestor de sus piezas y la carpeta donde se abren.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct DeVerdad(pub GestorComponentes, pub PathBuf);

#[cfg(test)]
impl std::fmt::Debug for DeVerdad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("DeVerdad")
            .field(&self.1)
            .finish_non_exhaustive()
    }
}

/// ¿Se han pedido apps de verdad? Solo en el Mac de pruebas: ver `medida/otras_apps.rs`.
#[cfg(test)]
pub(crate) fn con_apps_de_verdad() -> bool {
    std::env::var_os("UNDALOAD_APPS_DE_VERDAD").is_some()
}

/// La última ventana que ha leído, como la ve el modelo.
#[cfg(test)]
pub(crate) fn la_ultima_ventana(s: &State) -> String {
    let todas = s.agente.manos.leidas.iter();
    let contadas = todas.map(|(paquete, l)| {
        let app = App {
            paquete: paquete.clone(),
            nombre: paquete.clone(),
        };
        l.contada(&app, None)
    });
    contadas.collect::<Vec<_>>().join("\n")
}

/// Las apps que se han usado en esta conversación.
#[cfg(test)]
pub(crate) fn las_usadas(s: &State) -> Vec<String> {
    let m = &s.agente.manos;
    let mut todas: Vec<String> = m.dejadas.iter().chain(m.leidas.keys()).cloned().collect();
    todas.sort();
    todas.dedup();
    todas
}

/// ¿Deja macOS usar esa app? La medida no tiene ventana, y lo que falte se ve al leer.
fn deja(app: &App) -> bool {
    #[cfg(test)]
    if con_apps_de_verdad() {
        return true;
    }
    manejo::permitido(&app.paquete)
}

/// En marcha. Al soltarlo se corta y mueren sus procesos.
#[derive(Debug)]
struct EnUso {
    trabajo: u64,
    /// Su sitio entre los pasos de esa tarea.
    paso: usize,
    hilo: tokio::task::AbortHandle,
    escape: Option<Escape>,
    /// Está en otra app, donde Escape tiene que valer. En la página basta con tocarla.
    fuera: bool,
    /// Va a tocar, y no solo a leer.
    tocaba: bool,
    /// Dónde se contesta al asistente. Al devolver algo no espera nadie.
    responde: Option<Responde>,
    /// Se quedó en algo que tiene que decidir la persona, y no ha dicho que no: no estaba, o se le deja a ella.
    falta: Option<String>,
}

impl Drop for EnUso {
    fn drop(&mut self) {
        self.hilo.abort();
    }
}

impl Manos {
    /// Apunta que una web está en uso por ese paso. Se corta como las demás, y dice de qué vez es.
    pub(super) fn ocupar(
        &mut self,
        (trabajo, paso): (u64, usize),
        responde: Responde,
        lanzar: impl FnOnce(u64) -> tokio::task::AbortHandle,
    ) {
        self.vez += 1;
        self.en_uso = Some(EnUso {
            trabajo,
            paso,
            hilo: lanzar(self.vez),
            escape: None,
            fuera: false,
            tocaba: false,
            responde: Some(responde),
            falta: None,
        });
    }

    /// Se queda ahí porque la persona no está, o porque se le deja a ella.
    pub(super) fn dejar_para_ella(&mut self, que: String) {
        if let Some(m) = &mut self.en_uso {
            m.falta = Some(que);
        }
    }

    /// Lo que se le ha dejado a ella, si se ha quedado en eso.
    pub(super) fn para_ella(&mut self) -> Option<String> {
        self.en_uso.as_mut()?.falta.take()
    }

    /// El paso que las usa y dónde se le contesta, si son de esa vez.
    pub(super) fn de_la_vez(&mut self, vez: u64) -> Option<(u64, usize, &mut Option<Responde>)> {
        let m = self.en_uso.as_mut().filter(|_| self.vez == vez)?;
        Some((m.trabajo, m.paso, &mut m.responde))
    }

    #[cfg(test)]
    pub(super) fn vez_de_ahora(&self) -> u64 {
        self.vez
    }

    /// Las corta, y cierra sus procesos.
    pub(super) fn soltar(&mut self) {
        self.en_uso = None;
        // Quien los estuviera usando ya se ha cortado, y con él se cierran.
        self.abiertos = Abiertos::default();
    }

    /// Otra conversación: ni lo leído ni lo que dejó usar valen ya.
    pub(super) fn olvidar(&mut self) {
        self.soltar();
        self.leidas.clear();
        self.dejadas.clear();
        self.del_encargo = DelEncargo::default();
        self.para_siempre = false;
    }

    /// La ha dejado usar en esta conversación.
    pub(super) fn la_ha_dejado(&self, app: &App) -> bool {
        self.dejadas.contains(&app.paquete)
    }

    pub(super) fn olvidar_que_la_dejo(&mut self, app: &App) {
        self.dejadas.retain(|d| *d != app.paquete);
    }

    /// Ha contestado que sí a la que se le estaba preguntando, y si es para siempre.
    pub(super) fn ha_dicho_que_si(&mut self, siempre: bool) {
        self.para_siempre = siempre;
    }

    /// ¿Hay algo a medias?
    pub(super) fn ocupadas(&self) -> bool {
        self.en_uso.is_some()
    }
}

/// ¿Las ha encendido la persona?
#[must_use]
pub fn puestas(s: &State) -> bool {
    s.componentes.get(&Componente::Manos) == Some(&EstadoComponente::Listo)
}

/// ¿Deja macOS usar alguna? Desde la 27.3 la persona elige además cuáles, y eso se mira al ir a usar cada una.
fn permitido() -> bool {
    crate::sistema::asa().is_some() && undaload_manos::permiso::hay_alguna()
}

/// Pide a macOS poder usarlas.
pub fn pedir_permiso() {
    manejo::pedir_permiso("com.apple.finder");
}

/// ¿Se pueden usar ahora con esa app?
///
/// # Errors
/// Por qué no, para que se lo cuente a la persona.
pub(super) fn se_puede(s: &State, app: &App) -> Result<(), String> {
    let por_la_extension = la_puerta(s, app).is_some();
    if !por_la_extension && !puestas(s) && app.paquete == "com.apple.finder" {
        return Err(
            "The window of the Finder needs «Manejar otras apps», which they have not turned on in Undaload's settings. But what is in a folder, and moving, \
             renaming or binning it, needs no setting: archivos, in the group carpetas. Use that, and do not ask them to turn anything on for it."
                .into(),
        );
    }
    if !por_la_extension && !puestas(s) {
        return Err(
            "They have not turned on «Manejar otras apps» in Undaload's settings, under the assistant. Tell them it is there."
                .into(),
        );
    }
    if s.agente.manos.ocupadas() {
        return Err("There is still something going on in another app. Wait a little.".into());
    }
    ventana::se_mira(app).map_err(|motivo| ventana::para_el_modelo(motivo).to_owned())?;
    #[cfg(test)]
    if con_apps_de_verdad() && !de_mentira(s) && !apps::es_de_prueba(&app.paquete) {
        return Err("Not in the tests: only the apps made for them.".to_owned());
    }
    if apps::permitida(s, app) == Permitida::Nunca {
        return Err(format!(
            "They have said you never use {}. They can change it in Undaload's settings.",
            app.nombre
        ));
    }
    if !por_la_extension && !de_mentira(s) && !deja(app) {
        return Err(ventana::para_el_modelo(Motivo::SinPermiso).to_owned());
    }
    Ok(())
}

#[cfg(test)]
fn de_mentira(s: &State) -> bool {
    s.agente.manos.mesa.is_some()
}

#[cfg(not(test))]
fn de_mentira(_: &State) -> bool {
    false
}

/// Con qué se va a mirar y pulsar.
enum Origen {
    /// El navegador de la persona, por nuestra extensión.
    Extension(Arc<Puerta>),
    Cua {
        gestor: Box<GestorComponentes>,
        carpeta: PathBuf,
        buzon: Buzon,
        abiertos: Abiertos,
    },
    #[cfg(test)]
    Mesa(Arc<super::pruebas::Mesa>),
}

/// La extensión de ese navegador, si la persona la ha encendido para Undine y está al otro lado.
fn la_puerta(s: &State, app: &App) -> Option<Arc<Puerta>> {
    let puerta = s.fuera.puertas.get(&app.paquete);
    puerta.filter(|p| p.abierta()).cloned()
}

/// Con qué se va a manejar esa app, si se puede.
fn origen(s: &State, app: &App) -> Result<Origen, String> {
    se_puede(s, app)?;
    #[cfg(test)]
    if let Some(mesa) = s.agente.manos.mesa.clone() {
        return Ok(Origen::Mesa(mesa));
    }
    #[cfg(test)]
    if let Some(DeVerdad(gestor, carpeta)) = s.agente.manos.de_verdad.clone() {
        return Ok(Origen::Cua {
            gestor: Box::new(gestor),
            carpeta,
            buzon: s.entorno.buzon(),
            abiertos: Arc::clone(&s.agente.manos.abiertos),
        });
    }
    // Por la extensión se va a la página y no a la ventana: es más rápido y funciona con cualquier pestaña.
    if let Some(puerta) = la_puerta(s, app) {
        return Ok(Origen::Extension(puerta));
    }
    let (Some(gestor), Some(carpeta)) = (
        s.entorno.componentes().cloned(),
        s.entorno.junto_a_ajustes("manos-en-uso"),
    ) else {
        return Err((*NO_SE_ABRE).to_owned());
    };
    Ok(Origen::Cua {
        gestor: Box::new(gestor),
        carpeta,
        buzon: s.entorno.buzon(),
        abiertos: Arc::clone(&s.agente.manos.abiertos),
    })
}

/// Quien mira y pulsa.
enum Mano {
    Extension {
        puerta: Arc<Puerta>,
        app: App,
    },
    Cua {
        cua: tokio::sync::OwnedMutexGuard<Option<Cua>>,
        proceso: i32,
        app: App,
        /// Avisos de macOS que ya estaban puestos al empezar: son de otra cosa.
        de_antes: Vec<i64>,
    },
    #[cfg(test)]
    Mesa(Arc<super::pruebas::Mesa>),
}

impl Mano {
    /// Abre la app si no lo está, o `abre` en ella, y espera a que su ventana se pueda leer.
    async fn abrir(origen: Origen, app: App, abre: Option<Abre>) -> Result<Self, String> {
        let (gestor, carpeta, buzon, abiertos) = match origen {
            Origen::Cua {
                gestor,
                carpeta,
                buzon,
                abiertos,
            } => (gestor, carpeta, buzon, abiertos),
            Origen::Extension(puerta) => {
                if let Some(Abre::Web(direccion)) = &abre
                    && !puerta.abrir(direccion).await
                {
                    return Err((*NO_SE_ABRE).to_owned());
                }
                return Ok(Self::Extension { puerta, app });
            }
            #[cfg(test)]
            Origen::Mesa(mesa) => return Ok(Self::Mesa(mesa)),
        };
        let mut cua = abiertos.lock_owned().await;
        if cua.is_none() {
            let avisar = move |componente, estado| {
                buzon.enviar(Evento::Componente(componente, estado));
            };
            let con = gestor.asegurar_manos(&avisar).await.map_err(en_frase)?;
            let nuevo = Cua::arrancar(&carpeta, |enchufe| Programas::de(&con, enchufe)).await?;
            *cua = Some(nuevo);
        }
        let limite = Instant::now() + ABRIRSE;
        let la_suya = apps::la_de_delante();
        let mut proceso = crate::sistema::proceso_de(&app.paquete);
        let mut pedida = abre.is_some() || proceso.is_none();
        if pedida && !apps::abrir_detras(&app, abre.as_ref()) {
            return Err((*NO_SE_ABRE).to_owned());
        }
        let mut mano = loop {
            if let Some(proceso) = proceso {
                break Self::Cua {
                    cua,
                    proceso,
                    app,
                    de_antes: ax::avisos_del_sistema(),
                };
            }
            if Instant::now() >= limite {
                return Err((*NO_SE_ABRE).to_owned());
            }
            tokio::time::sleep(ENTRE_MIRADAS).await;
            proceso = crate::sistema::proceso_de(&app.paquete);
        };
        // Recién abierta, la ventana tarda en estar entera: vale cuando dos lecturas seguidas dan lo mismo.
        let mut antes: Option<Ventana> = None;
        loop {
            match mano.leer().await {
                Ok(v)
                    if !pedida
                        || antes.as_ref().is_some_and(|a| a.igual(&v))
                        || Instant::now() >= limite =>
                {
                    mano.dejar_delante(pedida.then_some(la_suya).flatten());
                    return Ok(mano);
                }
                Ok(v) => antes = Some(v),
                Err(motivo) if Instant::now() >= limite => return Err(mano.motivo(motivo)),
                // Abierta y sin ninguna ventana: al pedírsela otra vez saca una.
                Err(_) if !pedida => {
                    pedida = true;
                    mano.pedir_ventana();
                }
                Err(_) => {}
            }
            tokio::time::sleep(ENTRE_MIRADAS).await;
        }
    }

    /// Hay apps que al abrirse se ponen delante ellas solas: vuelve la que tenía la persona.
    fn dejar_delante(&self, la_suya: Option<String>) {
        match self {
            Self::Cua { app, .. } => {
                let quitada = la_suya.filter(|suya| *suya != app.paquete);
                if let Some(suya) = quitada
                    && apps::la_de_delante().as_ref() == Some(&app.paquete)
                {
                    apps::poner_delante(&suya);
                }
            }
            Self::Extension { .. } => {}
            #[cfg(test)]
            Self::Mesa(_) => {}
        }
    }

    fn pedir_ventana(&mut self) {
        match self {
            Self::Cua { app, .. } => {
                apps::abrir_detras(app, None);
            }
            Self::Extension { .. } => {}
            #[cfg(test)]
            Self::Mesa(_) => {}
        }
    }

    /// Por qué no se ha podido leer: que macOS no deje no es que la ventana no conteste.
    fn motivo(&self, dicho: String) -> String {
        match self {
            Self::Cua { proceso, .. } if ax::negado(*proceso) => {
                ventana::para_el_modelo(Motivo::SinPermiso).to_owned()
            }
            _ => dicho,
        }
    }

    async fn leer(&self) -> Result<Ventana, String> {
        match self {
            Self::Cua {
                cua,
                proceso,
                app,
                de_antes,
            } => {
                let cua = cua.as_ref().ok_or(*NO_SE_ABRE)?;
                let pide = || {
                    let ahora = ax::avisos_del_sistema();
                    ahora.iter().any(|aviso| !de_antes.contains(aviso))
                };
                let pedia = pide();
                let aparte = Aparte {
                    de: apps::es_su_proceso(*proceso, &app.paquete).then(|| app.paquete.clone()),
                    ..Aparte::default()
                };
                let mut ventana = cua.leer(*proceso, aparte).await?;
                // En Ajustes, que no haya un campo de contraseña no se le cree: se mira aparte.
                let a_la_vista = ventana.controles.iter().any(|c| c.papel == Papel::Secreto);
                let secreto = if app.clase() == Clase::Ajustes && !a_la_vista {
                    let proceso = *proceso;
                    let mirado =
                        tokio::task::spawn_blocking(move || ax::hay_secreto(proceso)).await;
                    let mirado = mirado.ok().flatten();
                    mirado
                        .ok_or_else(|| t!("No se ha podido leer esa ventana entera.").to_owned())?
                } else {
                    false
                };
                // Al final otra vez: macOS puede haberla pedido mientras se leía.
                ventana.pide_clave = pedia || secreto || pide();
                Ok(ventana)
            }
            Self::Extension { puerta, app } => {
                let leida = puerta.leer(&app.paquete).await;
                leida.ok_or_else(|| t!("No se ha podido leer esa ventana entera.").to_owned())
            }
            #[cfg(test)]
            Self::Mesa(mesa) => Ok(mesa.leer()),
        }
    }

    async fn tocar(
        &self,
        ventana: &Ventana,
        sobre: Option<&Control>,
        toque: &Toque,
    ) -> Result<(), Fallo> {
        match self {
            Self::Cua { cua, app, .. } => {
                let cua = cua.as_ref().ok_or(Fallo::NoContesta)?;
                let mut hecho = cua.tocar(ventana, sobre, toque).await;
                // Hay menús que no se dejan con la ventana detrás. Si la persona no está tocando nada, se pone delante un momento
                // y vuelve la suya. La primera vez no ha tocado nada.
                if hecho == Err(NoTocado::Tapada) && apps::quieta() > QUIETA {
                    let la_suya = apps::la_de_delante();
                    if apps::poner_delante(&app.paquete) {
                        tokio::time::sleep(PONERSE_DELANTE).await;
                        hecho = cua.tocar(ventana, sobre, toque).await;
                        if let Some(suya) = la_suya.filter(|suya| *suya != app.paquete) {
                            apps::poner_delante(&suya);
                        }
                    }
                }
                match hecho {
                    // Hay veces que dice que no y la app sí le ha hecho caso: lo que cuenta es lo que se lea después.
                    Ok(()) | Err(NoTocado::No(_)) => Ok(()),
                    Err(NoTocado::Tapada) => Err(Fallo::Tapada),
                    Err(NoTocado::NoSeSabe) => Err(Fallo::SinComprobar),
                }
            }
            Self::Extension { puerta, .. } => {
                if puerta.tocar(sobre, toque).await {
                    Ok(())
                } else {
                    Err(Fallo::Tapada)
                }
            }
            #[cfg(test)]
            Self::Mesa(mesa) => {
                mesa.tocar(sobre, toque);
                Ok(())
            }
        }
    }
}

/// Lo que ve quien maneja la ventana.
struct EnPantalla {
    mano: Mano,
    /// La última lectura: lo que se toca se busca en ella.
    vista: Mutex<Option<Ventana>>,
    vez: u64,
    buzon: Buzon,
}

impl EnPantalla {
    /// Hace `que` y lo deja a medias en cuanto macOS retire el permiso.
    async fn mientras_deje<T>(
        &self,
        que: impl Future<Output = Result<T, Fallo>>,
    ) -> Result<T, Fallo> {
        let app = match &self.mano {
            Mano::Cua { app, .. } => app,
            // Quien la quita es ella, en su navegador, y entonces deja de contestar.
            Mano::Extension { .. } => return que.await,
            #[cfg(test)]
            Mano::Mesa(_) => return que.await,
        };
        let retirado = async {
            while deja(app) {
                tokio::time::sleep(SIGUE_EL_PERMISO).await;
            }
        };
        let hecho = tokio::select! {
            biased;
            () = retirado => return Err(Fallo::SinPermiso),
            hecho = que => hecho,
        };
        // Con el permiso de una app para otra, la última palabra la tiene cada lectura.
        hecho.map_err(|fallo| match &self.mano {
            Mano::Cua { proceso, .. } if ax::negado(*proceso) => Fallo::SinPermiso,
            _ => fallo,
        })
    }

    fn contar(&self, noticia: Noticia) {
        self.buzon.enviar(Evento::DeLasManos(self.vez, noticia));
    }
}

impl Conductor for EnPantalla {
    async fn mirar(&self) -> Result<Ventana, Fallo> {
        let leida = async { self.mano.leer().await.map_err(|_| Fallo::NoContesta) };
        let ventana = self.mientras_deje(leida).await?;
        *self.vista.lock().unwrap_or_else(PoisonError::into_inner) = Some(ventana.clone());
        Ok(ventana)
    }

    async fn tocar(&self, sobre: Option<&Control>, toque: &Toque) -> Result<(), Fallo> {
        let vista = self
            .vista
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let vista = vista.ok_or(Fallo::NoContesta)?;
        self.mientras_deje(self.mano.tocar(&vista, sobre, toque))
            .await
    }

    async fn preguntar(&self, que: &Pregunta) -> bool {
        let (responde, oye) = oneshot::channel();
        self.contar(Noticia::Pregunta(que.clone(), responde));
        let dicho = tokio::time::timeout(PACIENCIA, oye).await;
        if dicho.is_err() {
            self.contar(Noticia::NadieContesta);
        }
        matches!(dicho, Ok(Ok(Respuesta::Si(_))))
    }

    fn haciendo(&self, sobre: Option<&Control>, toque: &Toque) {
        self.contar(Noticia::Haciendo(en_marcha(sobre, toque)));
    }

    fn cambiado(&self, cambio: &Cambio) {
        self.contar(Noticia::Cambiado(cambio.clone()));
    }
}

/// Qué se hace, para que se lea mientras se hace. Lo que ponga la ventana va entre comillas: lo ha escrito ella.
fn en_marcha(sobre: Option<&Control>, toque: &Toque) -> String {
    let que = sobre
        .map(|c| c.rotulo.as_str())
        .filter(|r| !r.trim().is_empty());
    let que = que.map(|r| dentro(&corto(r)));
    match (toque, que) {
        (Toque::Pulsar, Some(que)) => tf!("Pulsando «{que}»"),
        (Toque::Abrir, Some(que)) => tf!("Abriendo «{que}»"),
        (Toque::Poner(_) | Toque::Escribir(_), Some(que)) => tf!("Escribiendo en «{que}»"),
        (Toque::Poner(_) | Toque::Escribir(_), None) => t!("Escribiendo").to_owned(),
        (Toque::Menu(ruta), _) => tf!("Eligiendo «{}» en el menú", dentro(&ruta.join(" › "))),
        (Toque::Tecla(tecla), _) => tf!("Pulsando {}", tecla.dibujada()),
        (Toque::Abajo | Toque::Arriba, _) => t!("Buscando más abajo o más arriba").to_owned(),
        (Toque::Pulsar | Toque::Abrir, None) => t!("Pulsando").to_owned(),
    }
}

/// Lo justo de un rótulo para una línea.
fn corto(rotulo: &str) -> String {
    const LETRAS: usize = 60;
    let nombre = rotulo.split(ventana::SEPARA).next().unwrap_or_default();
    if nombre.chars().count() <= LETRAS {
        return nombre.to_owned();
    }
    let corto: String = nombre.chars().take(LETRAS).collect();
    format!("{corto}…")
}

/// Lanza algo con las manos y lo deja apuntado, con Escape listo para pararlo.
fn lanzar<F: Future<Output = Noticia> + Send + 'static>(
    s: &mut State,
    app: App,
    abre: Option<Abre>,
    (trabajo, paso): (u64, usize),
    responde: Option<Responde>,
    que: impl FnOnce(EnPantalla) -> F + Send + 'static,
    si_no_se_abre: impl FnOnce(String) -> Noticia + Send + 'static,
) -> Result<(), (String, Option<Responde>)> {
    let origen = match origen(s, &app) {
        Ok(origen) => origen,
        Err(motivo) => return Err((motivo, responde)),
    };
    s.agente.manos.vez += 1;
    let vez = s.agente.manos.vez;
    let buzon = s.entorno.buzon();
    let hilo = s.entorno.lanzar_cortable(async move {
        let noticia = match Mano::abrir(origen, app, abre).await {
            Ok(mano) => {
                let vista = Mutex::new(None);
                let buzon = buzon.clone();
                que(EnPantalla {
                    mano,
                    vista,
                    vez,
                    buzon,
                })
                .await
            }
            Err(motivo) => si_no_se_abre(motivo),
        };
        buzon.enviar(Evento::DeLasManos(vez, noticia));
    });
    s.agente.manos.en_uso = Some(EnUso {
        trabajo,
        paso,
        hilo,
        escape: Escape::poner(parar),
        fuera: true,
        tocaba: false,
        responde,
        falta: None,
    });
    contar_como_se_para(s);
    Ok(())
}

/// Cierra los procesos si en un rato no se han vuelto a usar.
fn cerrar_luego(s: &State) {
    let abiertos = Arc::clone(&s.agente.manos.abiertos);
    let (vez, buzon) = (s.agente.manos.vez, s.entorno.buzon());
    s.entorno.lanzar(async move {
        tokio::time::sleep(DE_GUARDIA).await;
        // Si alguien los está usando, los cerrará él cuando acabe.
        if abiertos.try_lock().is_ok() {
            buzon.enviar(Evento::ManosSinUso(vez));
        }
    });
}

/// Ha pasado el rato: si nadie los ha vuelto a usar, se cierran.
pub(crate) fn sin_uso(s: &mut State, vez: u64) {
    if s.agente.manos.vez == vez && !s.agente.manos.ocupadas() {
        s.agente.manos.abiertos = Abiertos::default();
    }
}

/// La tarea en marcha y cuál es su último paso.
pub(super) fn el_paso_de_ahora(s: &State) -> Option<(u64, usize)> {
    let t = super::la_que_hay(s)?;
    Some((t.id, t.pasos.len().checked_sub(1)?))
}

/// Usa una app para el paso que tiene en marcha Undine. La persona ya ha dicho que sí a usarla.
pub(super) fn usar(s: &mut State, app: App, encargo: Encargo, escrito: &str, responde: Responde) {
    let Some(donde) = el_paso_de_ahora(s) else {
        return;
    };
    // Entre pedirla y usarla ha podido cambiar.
    if let Err(motivo) = limites::puede(s, &app) {
        let _ = responde.send(Err(motivo));
        return;
    }
    limites::usa(s, &app);
    let siempre = std::mem::take(&mut s.agente.manos.para_siempre);
    if siempre {
        apps::decir(s, &app, true);
    } else if !s.agente.manos.la_ha_dejado(&app) {
        s.agente.manos.dejadas.push(app.paquete.clone());
    }
    let ensenada = s.agente.manos.leidas.get(&app.paquete).cloned();
    let (abre, busca, pasos, avisa) = match encargo {
        Encargo::Ver { abre, busca } => (abre, busca, None, None),
        Encargo::Tocar { pasos, avisa } => (None, None, Some(pasos), avisa),
    };
    if pasos.is_some() && ensenada.is_none() {
        let _ = responde.send(Err("Read its window first, with ver_app.".to_owned()));
        return;
    }
    let sabe = Sabe {
        escrito: escrito.to_owned(),
        avisa,
    };
    let toca = pasos.is_some();
    let (suya, otra) = (app.clone(), app.clone());
    let que = move |con: EnPantalla| async move {
        let vuelta = match (pasos, ensenada) {
            (Some(pasos), Some(ensenada)) => {
                Ok(ventana::hacer(&con, &suya, &ensenada, &pasos, &sabe).await)
            }
            (_, ensenada) => con.mirar().await.map_err(por_que_no).map(|v| {
                let leida = match ensenada {
                    Some(antes) => antes.sigue(v),
                    None => Leida::nueva(v),
                };
                Vuelta {
                    fin: if leida.ventana().pide_clave {
                        Fin::Persona(Motivo::Clave)
                    } else {
                        Fin::Hechos
                    },
                    dice: leida.contada(&suya, busca.as_deref()),
                    leida: Some(leida),
                }
            }),
        };
        Noticia::Fin(suya, vuelta)
    };
    let hecho = lanzar(s, app, abre, donde, Some(responde), que, move |motivo| {
        Noticia::Fin(otra, Err(motivo))
    });
    if let Some(m) = s.agente.manos.en_uso.as_mut().filter(|_| hecho.is_ok()) {
        m.tocaba = toca;
    }
    if let Err((motivo, Some(responde))) = hecho {
        let _ = responde.send(Err(motivo));
    }
}

/// Una ventana sin nada que tocar y sin título es que no se ha podido ver lo que hay.
fn como_ha_ido(v: &Vuelta, tocaba: bool, antes: Option<&Leida>) -> Ha {
    let vacia = v.leida.as_ref().is_none_or(|l| {
        let v = l.ventana();
        v.titulo.is_empty() && v.controles.iter().all(|c| c.papel == Papel::Letrero)
    });
    let sigue_igual = v
        .leida
        .as_ref()
        .zip(antes)
        .is_some_and(|(ahora, antes)| ahora.ventana().igual(antes.ventana()));
    match v.fin {
        Fin::Hechos if vacia => Ha::Fallado,
        Fin::Hechos if sigue_igual => Ha::Mirado,
        Fin::Hechos if tocaba => Ha::Avanzado,
        Fin::Hechos => Ha::Mirado,
        _ => Ha::Fallado,
    }
}

fn por_que_no(fallo: Fallo) -> String {
    match fallo {
        Fallo::SinPermiso => ventana::para_el_modelo(Motivo::SinPermiso).to_owned(),
        _ => "Its window cannot be read now.".to_owned(),
    }
}

/// Deja como estaba todo lo que cambió un paso, del último cambio al primero.
pub fn devolver(s: &mut State, trabajo: u64, paso: usize) {
    if s.agente.manos.ocupadas() {
        return;
    }
    // Lo que dice [`se_puede`] es para el modelo; esto lo lee la persona.
    let falta = if !puestas(s) {
        Some(t!(
            "Enciende «Manejar otras apps» en Ajustes para poder devolverlo"
        ))
    } else if !de_mentira(s) && !permitido() {
        Some(t!(
            "Da permiso a «Manejar otras apps» en Ajustes para poder devolverlo"
        ))
    } else {
        None
    };
    if let Some(falta) = falta {
        return s.avisar(Tono::Mal(Sujeto::LaApp), falta);
    }
    let suyo = super::trabajo(s, trabajo).and_then(|t| t.pasos.get(paso));
    let cambios = suyo.map(|p| p.cambios.clone()).unwrap_or_default();
    let Some(app) = cambios.first().map(|c| c.app.clone()) else {
        return;
    };
    let que = move |con: EnPantalla| async move {
        for cambio in cambios.iter().rev() {
            if deshacer(&con, cambio).await != Ok(true) {
                return Noticia::FinDeDevolver(false);
            }
            con.contar(Noticia::Devuelto);
        }
        Noticia::FinDeDevolver(true)
    };
    let nombre = app.nombre.clone();
    let hecho = lanzar(s, app, None, (trabajo, paso), None, que, |_| {
        Noticia::FinDeDevolver(false)
    });
    if let Err((motivo, _)) = hecho {
        s.avisar(Tono::Mal(Sujeto::llamado(nombre)), motivo);
    }
}

/// Lo que se ve debajo del paso mientras hay manos en marcha.
fn contar_como_se_para(s: &mut State) {
    let Some(m) = &s.agente.manos.en_uso else {
        return;
    };
    let dicho = match (&m.escape, &m.responde) {
        (Some(_), _) => t!("Se para con Escape, estés en la app que estés"),
        (None, Some(_)) => t!("Se para con el botón de parar"),
        (None, None) => t!("En ello"),
    };
    let (trabajo, paso) = (m.trabajo, m.paso);
    if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
        p.manejando = Some(dicho);
    }
    super::tocar_mensaje(s, trabajo, |_| {});
}

/// Escape: para la tarea que las está usando, o deja de devolver.
fn parar(s: &mut State) {
    let Some((trabajo, espera)) = s
        .agente
        .manos
        .en_uso
        .as_ref()
        .map(|m| (m.trabajo, m.responde.is_some()))
    else {
        return;
    };
    if espera {
        super::parar(s, trabajo);
    } else {
        terminar_de_devolver(s, false);
    }
}

/// Las corta porque se ha parado su tarea. Lo ya cambiado se queda apuntado, para poder devolverlo.
pub(super) fn cortar(s: &mut State, trabajo: u64) {
    let paso = s.agente.manos.en_uso.as_ref();
    let Some(paso) = paso.filter(|m| m.trabajo == trabajo).map(|m| m.paso) else {
        return;
    };
    s.agente.manos.soltar();
    if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
        p.manejando = None;
        // Un toque pudo llegar justo antes, y ya no hay quien lo compruebe.
        t!("Se paró a medias. Mira allí cómo ha quedado lo último.").clone_into(&mut p.nota);
    }
}

fn terminar_de_devolver(s: &mut State, todo: bool) {
    let Some(m) = s.agente.manos.en_uso.take() else {
        return;
    };
    let (trabajo, paso) = (m.trabajo, m.paso);
    drop(m);
    if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
        p.manejando = None;
        p.nota = if todo {
            t!("Está como antes.").to_owned()
        } else {
            t!("No he podido devolverlo todo. Lo que falta sigue en la lista, para que lo cambies tú.").to_owned()
        };
    }
    super::tocar_mensaje(s, trabajo, |_| {});
}

/// Lo que se le dice a la persona de cómo ha acabado. Los cambios salen aparte.
fn para_la_persona(fin: Fin) -> &'static str {
    match fin {
        Fin::Hechos => "",
        Fin::AMedias => t!("No he podido hacerlo todo"),
        Fin::Persona(Motivo::Clave) => t!("Pide tu contraseña o un permiso: eso lo haces tú"),
        Fin::Persona(Motivo::GuardaClaves | Motivo::Undaload | Motivo::OtraApp) => {
            t!("Esto lo tienes que hacer tú")
        }
        Fin::Persona(Motivo::SinComprobar) => {
            t!("Lo he tocado, pero no he podido comprobar cómo ha quedado. Míralo allí")
        }
        Fin::Persona(Motivo::SinPermiso) => {
            t!("macOS ha dejado de darme permiso, y me he parado ahí")
        }
        Fin::Negado => t!("Dijiste que no"),
    }
}

/// Lo que se pregunta antes de un toque. Lo que ponga la ventana, y lo que vaya a escribir el modelo, va entre comillas y
/// entero: lo ha escrito otro.
fn tarjeta(que: &Pregunta) -> Tarjeta {
    let rotulo = if que.rotulo.is_empty() {
        t!("algo sin nombre").to_owned()
    } else {
        tf!("«{}»", dentro(&que.rotulo))
    };
    let dice = match &que.toque {
        Toque::Pulsar => tf!("Pulsar {rotulo}"),
        Toque::Abrir => tf!("Abrir {rotulo}"),
        Toque::Poner(texto) | Toque::Escribir(texto) if que.rotulo.is_empty() => {
            tf!("Escribir «{}»", dentro(texto))
        }
        Toque::Poner(texto) | Toque::Escribir(texto) => {
            tf!("Escribir «{}» en {rotulo}", dentro(texto))
        }
        Toque::Menu(ruta) => tf!("Elegir «{}» en el menú", dentro(&ruta.join(" › "))),
        Toque::Tecla(tecla) => tf!("Pulsar {}", tecla.dibujada()),
        Toque::Abajo | Toque::Arriba => t!("Desplazar la ventana").to_owned(),
    };
    let pasa = match que.porque {
        Consecuencia::Paga => t!("Puede que con esto pagues o compres algo."),
        Consecuencia::Envia => t!("Con esto se manda o se publica, y ya no se puede retirar."),
        Consecuencia::Borra => t!("Con esto se borra o se pierde algo para siempre."),
        Consecuencia::Permisos => t!("Cambia permisos, instala algo o abre tu Mac a otros."),
        Consecuencia::Ordenes => {
            t!("Son órdenes para tu Mac: hace lo que diga ahí, sin preguntar más.")
        }
        Consecuencia::SaleAlgo => t!("Ese texto no lo has escrito tú, y le llega a la web."),
        Consecuencia::Mueve => {
            t!(
                "Puede que con esto se copien, se muevan o se tiren archivos. Mira a qué carpeta van."
            )
        }
        Consecuencia::Abre => t!("Parece un programa, y al abrirlo se pone en marcha."),
        Consecuencia::Cierra => {
            t!("Cierra la app o tu sesión. Guarda antes lo que tengas a medias.")
        }
        Consecuencia::NoSeSabe => {
            t!("No sé qué hace ese botón ni si se puede deshacer. Míralo en la ventana.")
        }
    };
    let verbo = match (&que.toque, que.porque) {
        (_, Consecuencia::Paga) => t!("Sí, adelante"),
        (Toque::Poner(_) | Toque::Escribir(_), _) => t!("Escribirlo"),
        (Toque::Abrir, _) => t!("Abrirlo"),
        (Toque::Menu(_), _) => t!("Elegirlo"),
        _ => t!("Pulsarlo"),
    };
    let app = dentro(&que.app.nombre);
    let donde = match (que.panel.is_empty(), que.junto.is_empty()) {
        (true, _) => tf!("En {app}"),
        (false, true) => tf!("En {app}, en «{}»", dentro(&que.panel)),
        (false, false) => tf!(
            "En {app}, en «{}», junto a «{}»",
            dentro(&que.panel),
            dentro(&que.junto)
        ),
    };
    Tarjeta {
        icono: &icons::PROGRAMA,
        que: dice,
        donde,
        pasa: pasa.to_owned(),
        verbo,
        todo: None,
        envio: None,
        lista: Vec::new(),
        casillas: None,
    }
}

/// Atiende a las manos.
pub(crate) fn recibir(s: &mut State, vez: u64, noticia: Noticia) {
    // De unas que ya se pararon no cuenta nada: al soltar la pregunta, quien la hizo recibe un no.
    if s.agente.manos.vez != vez {
        return;
    }
    let Some(m) = &mut s.agente.manos.en_uso else {
        return;
    };
    let (trabajo, paso) = (m.trabajo, m.paso);
    match noticia {
        Noticia::Pregunta(que, responde) => {
            if !limites::se_pregunta(s, &que) {
                let _ = responde.send(Respuesta::No);
                return;
            }
            // Lo que llega aquí no tiene vuelta: se pregunta también con todo encargado.
            // Mientras decide, Escape vuelve a ser suyo.
            if let Some(m) = &mut s.agente.manos.en_uso {
                m.escape = None;
            }
            super::preguntar_de_ventana(s, trabajo, tarjeta(&que), responde);
        }
        Noticia::Haciendo(que) => {
            if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
                p.que = que;
            }
            super::tocar_mensaje(s, trabajo, |_| {});
        }
        Noticia::NadieContesta => s.agente.manos.dejar_para_ella((*NO_ESTABAS).to_owned()),
        Noticia::Cambiado(cambio) => {
            if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
                p.cambios.push(cambio);
            }
            super::tocar_mensaje(s, trabajo, |_| {});
        }
        Noticia::Devuelto => {
            if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
                p.cambios.pop();
            }
            super::tocar_mensaje(s, trabajo, |_| {});
        }
        Noticia::Fin(app, hecho) => {
            let responde = m.responde.take();
            let para_ella = m.falta.take();
            let tocaba = m.tocaba;
            s.agente.manos.en_uso = None;
            cerrar_luego(s);
            // Si no ha contestado a tiempo, su pregunta sigue puesta y ya no sirve.
            super::quitar_la_de_ventana(s, trabajo);
            let negado = matches!(&hecho, Ok(v) if v.fin == Fin::Negado);
            let falta = para_ella.is_some() && negado;
            // Lo que ponga la ventana es de otros, también cuando algo no ha salido: lo que venga después lo tiene en cuenta.
            let ajeno = tf!("la ventana de {}", app.nombre);
            // Con un no suyo no está atascada, salvo que insista, y pararse a esperarla tampoco lo es.
            let atascada = match &hecho {
                Ok(_) if falta => false,
                Ok(_) if negado => limites::negado(s),
                Ok(v) if matches!(v.fin, Fin::Persona(_)) => false,
                Ok(v) => {
                    let ha = como_ha_ido(v, tocaba, s.agente.manos.leidas.get(&app.paquete));
                    s.agente.manos.del_encargo.va(ha)
                }
                Err(_) => s.agente.manos.del_encargo.va(Ha::Fallado),
            };
            let (nota, dicho) = match hecho {
                Err(mut motivo) => {
                    if atascada {
                        motivo.push_str(ATASCADA);
                    }
                    (t!("No he podido leer su ventana").to_owned(), Err(motivo))
                }
                Ok(vuelta) => {
                    if let Some(leida) = vuelta.leida {
                        s.agente.manos.leidas.insert(app.paquete.clone(), leida);
                    }
                    let mut texto = vuelta.dice;
                    if falta {
                        texto.push('\n');
                        texto.push_str(LO_DECIDE_ELLA);
                    }
                    if atascada {
                        texto.push_str(ATASCADA);
                    }
                    let nota = para_ella.filter(|_| negado);
                    let nota = nota.unwrap_or_else(|| para_la_persona(vuelta.fin).to_owned());
                    let hecho = Hecho {
                        ajeno: Some(ajeno),
                        ..if negado && !falta {
                            Hecho::negado(texto)
                        } else {
                            Hecho::dice(texto)
                        }
                    };
                    (nota, Ok(hecho))
                }
            };
            if let Some(p) = super::trabajo(s, trabajo).and_then(|t| t.pasos.get_mut(paso)) {
                p.nota = nota;
                p.que = tf!("Usar {}", app.nombre);
                p.manejando = None;
                if negado {
                    p.marcha = if falta { DePaso::Falta } else { DePaso::Negado };
                }
            }
            if let Some(responde) = responde {
                let _ = responde.send(dicho);
            }
            super::tocar_mensaje(s, trabajo, |_| {});
        }
        Noticia::FinDeDevolver(todo) => terminar_de_devolver(s, todo),
    }
}

/// La persona ha contestado: Escape vuelve a parar.
pub(super) fn sigue(s: &mut State) {
    let Some(m) = s.agente.manos.en_uso.as_mut().filter(|m| m.fuera) else {
        return;
    };
    if m.escape.is_none() {
        m.escape = Escape::poner(parar);
    }
    contar_como_se_para(s);
}

/// Lo enciende: se descarga y se comprueba, y macOS pide el permiso cuando ya está.
pub fn encender(s: &mut State) {
    let Some(gestor) = s.entorno.componentes().cloned() else {
        return s.avisar(Tono::Mal(Sujeto::LaApp), t!("Ahora no se puede instalar"));
    };
    let preparando = EstadoComponente::Preparando {
        que: String::new(),
        progreso: 0.0,
    };
    s.componentes.insert(Componente::Manos, preparando);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let suyo = buzon.clone();
        let avisar = move |componente, estado| {
            suyo.enviar(Evento::Componente(componente, estado));
        };
        // Si no ha podido, el motivo ya ha llegado con su estado.
        let puesto = gestor.asegurar_manos(&avisar).await.is_ok();
        buzon.enviar(Evento::ManosPuestas(puesto));
    });
}

/// Ha terminado de instalarse, o de quitarse.
pub(crate) fn puestas_o_no(s: &mut State, puesto: bool) {
    if puesto {
        s.agente.manos.permiso = permitido();
        if !s.agente.manos.permiso {
            pedir_permiso();
        }
    }
}

/// Lo quita del disco. El permiso de macOS lo retira la persona, que es de quien es.
pub fn apagar(s: &mut State) {
    if let Some(trabajo) = s.agente.manos.en_uso.as_ref().map(|m| m.trabajo) {
        super::parar(s, trabajo);
        s.agente.manos.soltar();
    }
    s.componentes.remove(&Componente::Manos);
    let Some(gestor) = s.entorno.componentes().cloned() else {
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        if let Err(e) = gestor.quitar_manos().await {
            let motivo = en_frase(e);
            buzon.enviar(Evento::Componente(
                Componente::Manos,
                EstadoComponente::Fallo {
                    motivo,
                    reintento_en: Duration::ZERO,
                },
            ));
        }
    });
}

/// Con el ajuste a la vista y sin permiso, mira si ya se ha dado. En otro caso no hace nada.
pub(super) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    if s.pantalla != Pantalla::Ajustes || s.agente.manos.permiso || !puestas(s) {
        return false;
    }
    s.agente.manos.permiso = permitido();
    if !s.agente.manos.permiso {
        crate::reloj::Reloj::Permiso.en(tx, MIRAR_PERMISO);
    }
    s.agente.manos.permiso
}

/// Una pregunta sobre una ventana que no existe, para enseñar cómo se ve.
pub(crate) fn pregunta_de_muestra(s: &mut State, que: &Pregunta) {
    let Some(id) = s.agente.trabajos.last().map(|t| t.id) else {
        return;
    };
    super::preguntar_de_ventana(s, id, tarjeta(que), oneshot::channel().0);
}
