//! Momentos: lo poco que merece celebrarse, una vez y sin estorbar. Aquí se decide cuándo; el dibujo
//! está en `vista/momentos.rs`.
//!
//! Ninguno miente: «la primera» lo es de verdad, y a quien ya usaba la app no se le cuenta lo que ya
//! había hecho. Sale uno cada vez, espera a que se pueda ver y se aparta en cuanto se toca algo.

use std::collections::HashSet;
use std::time::Duration;

use rune::{Live, Tx};
use undaload_engines::EstadoDescarga;
use undaload_engines::detalle::Archivo;
use undaload_engines::estadisticas::Totales;
use undaload_sources::hit::parse_quality;

use crate::formato;
use crate::programas::Instalacion;
use crate::reproduccion::{Clase, Fase};
use crate::seguimiento::Vistos;
use crate::state::{Dialogo, Pantalla, State, Tono};
use undaload_voz::Sonido;

/// Con menos bajado, haber devuelto lo mismo no dice nada.
const MINIMO_DEVUELTO: u64 = 1 << 30;
/// Dos capítulos seguidos no son una temporada.
const TEMPORADA_MINIMA: usize = 3;
/// Segundos sin escribir para que algo pueda salir.
const SIN_ESCRIBIR: f64 = 1.2;
/// Segundos que tarda la luz en recorrer una fila terminada.
const REPASO: f32 = 0.9;
/// Segundos que tarda en apartarse.
const APARTARSE: f32 = 0.15;

/// Algo que ha salido bien.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Momento {
    /// Ha terminado la primera descarga; lleva su nombre.
    PrimeraDescarga(String),
    /// Otros pueden llegar a este Mac en eD2k.
    IdAlta,
    /// Se ve algo aquí por primera vez.
    PrimeraVez,
    /// Han terminado todos los capítulos de una descarga, sin huecos desde el primero.
    Temporada {
        /// Cuál, si todos los capítulos son de la misma.
        numero: Option<i64>,
        /// Cuántos capítulos trae.
        capitulos: usize,
        /// Nombre de la descarga.
        nombre: String,
    },
    /// Se ha compartido tanto como se ha bajado.
    Devuelto {
        /// Bytes compartidos.
        subido: u64,
    },
    /// Un programa está en Aplicaciones.
    Instalado,
}

impl Momento {
    /// Segundos que dura su dibujo.
    fn dura(&self) -> f32 {
        match self {
            Self::PrimeraVez => 1.0,
            Self::Instalado => 1.2,
            Self::IdAlta => 1.4,
            Self::PrimeraDescarga(_) => 1.5,
            Self::Temporada { .. } | Self::Devuelto { .. } => 1.7,
        }
    }

    /// Con qué se recuerda que ya pasó, si solo pasa una vez.
    fn clave(&self) -> Option<&'static str> {
        match self {
            Self::PrimeraDescarga(_) => Some(PRIMERA_DESCARGA),
            Self::IdAlta => Some(ID_ALTA),
            Self::PrimeraVez => Some(PRIMERA_VEZ),
            Self::Devuelto { .. } => Some(DEVUELTO),
            Self::Temporada { .. } | Self::Instalado => None,
        }
    }

    /// Lo que se dice. Los que ocurren en su propia pantalla ya se explican allí.
    fn palabras(&self) -> Option<(String, String)> {
        match self {
            Self::PrimeraDescarga(nombre) => Some((
                t!("Tu primera descarga ya está aquí").to_owned(),
                nombre.clone(),
            )),
            Self::IdAlta => Some((
                t!("Ya te encuentran").to_owned(),
                t!("Tienes ID alta: otros pueden llegar a tu Mac en eD2k").to_owned(),
            )),
            Self::Temporada {
                numero,
                capitulos,
                nombre,
            } => Some((
                match numero {
                    Some(n) => tf!("Temporada {n}: del capítulo 1 al {capitulos}, todos aquí"),
                    None => tf!("{capitulos} capítulos seguidos, todos aquí"),
                },
                nombre.clone(),
            )),
            Self::Devuelto { subido } => Some((
                t!("Has subido tanto como has descargado").to_owned(),
                tf!(
                    "{} compartidos con otras personas",
                    formato::tamano(*subido)
                ),
            )),
            Self::PrimeraVez | Self::Instalado => None,
        }
    }
}

const PRIMERA_DESCARGA: &str = "primera-descarga";
const PRIMERA_VEZ: &str = "primera-vez";
const ID_ALTA: &str = "id-alta";
const DEVUELTO: &str = "devuelto";
/// Se ha visto la ID baja: la alta será una noticia.
const ID_BAJA: &str = "id-baja";
/// Se ha visto que se debía: igualar será una noticia.
const DEBIA: &str = "debia";

/// Un dibujo en marcha.
struct EnCurso {
    momento: Momento,
    /// De 0 a 1.
    avance: f32,
    /// Lo que queda de él al apartarse, de 1 a 0.
    fuerza: f32,
    apartando: bool,
    antes: Option<f64>,
}

/// Las filas que acaban de terminar, y por dónde va la luz que las recorre.
struct Repaso {
    ids: HashSet<String>,
    avance: f32,
    antes: Option<f64>,
}

/// Memoria de los momentos y el que esté en marcha.
pub struct Momentos {
    vividos: Vistos,
    /// Hay algo apuntado que aún no se ha mandado escribir.
    por_guardar: bool,
    /// Ya había descargas al abrir la app.
    veterana: bool,
    espera: Option<Momento>,
    curso: Option<EnCurso>,
    /// Avance y fuerza, para el sombreador.
    pub(crate) vivo: Live<[f32; 4]>,
    repaso: Option<Repaso>,
    /// Lo mismo, para la luz de las filas.
    pub(crate) vivo_repaso: Live<[f32; 4]>,
    /// Se ha pulsado una tecla desde la última vuelta.
    tecla: bool,
    escrito: Option<f64>,
}

impl Default for Momentos {
    fn default() -> Self {
        Self {
            vividos: Vistos::default(),
            por_guardar: false,
            veterana: false,
            espera: None,
            curso: None,
            vivo: Live::new([0.0; 4]),
            repaso: None,
            vivo_repaso: Live::new([0.0; 4]),
            tecla: false,
            escrito: None,
        }
    }
}

impl Momentos {
    /// El que se está dibujando.
    pub(crate) fn en_curso(&self) -> Option<&Momento> {
        self.curso.as_ref().map(|c| &c.momento)
    }

    /// ¿Acaba de terminar esta descarga?
    pub(crate) fn repasa(&self, id: &str) -> bool {
        self.repaso.as_ref().is_some_and(|r| r.ids.contains(id))
    }

    /// La persona ha tocado algo: lo que hubiera se aparta.
    pub fn tocar(&mut self) {
        if let Some(curso) = &mut self.curso {
            curso.apartando = true;
        }
    }

    /// Se ha pulsado una tecla.
    pub fn teclear(&mut self) {
        self.tecla = true;
        self.tocar();
    }

    /// ¿Se ha escrito hace menos de `margen` segundos?
    pub(crate) fn escribe(&self, ahora: f64, margen: f64) -> bool {
        self.tecla || self.escrito.is_some_and(|t| ahora - t < margen)
    }

    /// La última tecla fue en `ahora`, y ya se ha soltado.
    #[cfg(test)]
    pub(crate) fn apuntar_tecla(&mut self, ahora: f64) {
        self.tecla = false;
        self.escrito = Some(ahora);
    }

    /// ¿Se estrenó en esta sesión? Quien ya tenía descargas al abrir no.
    pub(crate) fn estrena(&self) -> bool {
        !self.veterana
    }

    /// ¿Ha pasado ya esto, que solo pasa una vez?
    pub(crate) fn ya(&self, clave: &str) -> bool {
        self.vivido(clave)
    }

    pub(crate) fn apuntar_ya(&mut self, clave: &str) {
        self.apuntar(clave);
    }

    fn vivido(&self, clave: &str) -> bool {
        self.vividos.contiene(clave)
    }

    fn apuntar(&mut self, clave: &str) {
        if self.vividos.apuntar(clave.to_owned()) {
            self.por_guardar = true;
        }
    }

    /// ¿Espera ya uno como este? Puede traer cifras de hace un rato.
    fn espera(&self, este: &Momento) -> bool {
        self.espera
            .as_ref()
            .is_some_and(|m| std::mem::discriminant(m) == std::mem::discriminant(este))
    }

    /// Queda para cuando se pueda ver. Si ya esperaba otro se queda el que solo pasa una vez: el que
    /// se pierde también se da por vivido, porque después ya no sería verdad.
    fn pedir(&mut self, nuevo: Momento) {
        if self.espera(&nuevo) {
            self.espera = Some(nuevo);
            return;
        }
        let pierde = match self.espera.take() {
            Some(otro) if otro.clave().is_some() && nuevo.clave().is_none() => {
                self.espera = Some(otro);
                Some(nuevo)
            }
            otro => {
                self.espera = Some(nuevo);
                otro
            }
        };
        if let Some(clave) = pierde.and_then(|m| m.clave()) {
            self.apuntar(clave);
        }
    }
}

/// Lee lo ya vivido y da por hecho lo que demuestren las descargas de antes.
pub(crate) fn empezar(s: &mut State) {
    let ruta = s.entorno.junto_a_ajustes("momentos.json");
    s.momentos.vividos = Vistos::leer(ruta.as_deref());
    let motores = s.entorno.motores();
    let almacen = motores.store();
    let descargas = almacen.listar().unwrap_or_default();
    s.momentos.veterana = !descargas.is_empty();
    let terminada = descargas
        .iter()
        .any(|d| d.estado == EstadoDescarga::Completada);
    let vista = descargas
        .iter()
        .any(|d| matches!(almacen.ultima_vista(&d.infohash), Ok(Some(_))));
    // Quien vació su lista también había descargado antes de que esto existiera.
    let estrena = ruta.is_some_and(|r| !r.exists());
    let bajado = almacen.totales().is_ok_and(|t| t.bajado > 0);
    if terminada || estrena && bajado {
        s.momentos.apuntar(PRIMERA_DESCARGA);
    }
    if vista {
        s.momentos.apuntar(PRIMERA_VEZ);
    }
}

/// Han terminado estas descargas, por identificador y nombre.
pub(crate) fn al_terminar(s: &mut State, terminadas: &[(String, String)]) {
    let Some((_, nombre)) = terminadas.first() else {
        return;
    };
    crate::sonidos::pedir(s, Sonido::Termina);
    // Solo se ve en su lista: en otra sección ya lo dicen el aviso y el Dock.
    if s.pantalla == Pantalla::Descargas && !s.oceano.quieto.get() {
        s.momentos.repaso = Some(Repaso {
            ids: terminadas.iter().map(|(id, _)| id.clone()).collect(),
            avance: 0.0,
            antes: None,
        });
    }
    if !s.momentos.vivido(PRIMERA_DESCARGA)
        && !matches!(s.momentos.espera, Some(Momento::PrimeraDescarga(_)))
    {
        s.momentos.pedir(Momento::PrimeraDescarga(nombre.clone()));
        return;
    }
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let terminadas = terminadas.to_vec();
    s.entorno.lanzar(async move {
        for (id, nombre) in terminadas {
            let Ok(detalle) = motores.detalle(&id).await else {
                continue;
            };
            if let Some((numero, capitulos)) = temporada(&detalle.archivos) {
                buzon.enviar(crate::runtime::Evento::Momento(Momento::Temporada {
                    numero,
                    capitulos,
                    nombre,
                }));
                return;
            }
        }
    });
}

/// Para las pruebas de otros módulos: la primera descarga ya se celebró.
#[cfg(test)]
pub(crate) fn ya_hubo_primera(s: &mut State) {
    s.momentos.apuntar(PRIMERA_DESCARGA);
}

/// Llega uno que hubo que averiguar por detrás.
pub(crate) fn recibir(s: &mut State, momento: Momento) {
    s.momentos.pedir(momento);
}

/// Si estos archivos son capítulos seguidos desde el 1 y están todos, de qué temporada y cuántos. De
/// los que no trae la descarga nadie sabe, así que no se dice que la serie esté completa.
fn temporada(archivos: &[Archivo]) -> Option<(Option<i64>, usize)> {
    let mut capitulos = Vec::new();
    for a in archivos {
        if Clase::de(&a.ruta) != Some(Clase::Video) {
            continue;
        }
        let leido = parse_quality(&a.ruta.file_stem()?.to_string_lossy());
        let Some(episodio) = leido.episode else {
            continue;
        };
        // Uno que la persona dejó sin bajar es un hueco.
        if !a.elegido {
            return None;
        }
        capitulos.push((leido.season.unwrap_or(1), episodio));
    }
    capitulos.sort_unstable();
    capitulos.dedup();
    let seguidos = capitulos
        .chunk_by(|a, b| a.0 == b.0)
        .all(|t| t.iter().zip(1..).all(|((_, episodio), n)| *episodio == n));
    if capitulos.len() < TEMPORADA_MINIMA || !seguidos {
        return None;
    }
    let (primera, ultima) = (capitulos.first()?.0, capitulos.last()?.0);
    Some(((primera == ultima).then_some(primera), capitulos.len()))
}

/// Se sabe si la ID de eD2k es alta. `pedido`: la persona acaba de mandar abrir los puertos.
pub(crate) fn con_id(s: &mut State, alta: bool, pedido: bool) {
    let m = &mut s.momentos;
    if !alta {
        m.apuntar(ID_BAJA);
        return;
    }
    if m.espera(&Momento::IdAlta) {
        return;
    }
    let era_baja = m.vivido(ID_BAJA);
    let estrena = !m.vivido(ID_ALTA) && (era_baja || !m.veterana);
    if estrena || era_baja && pedido {
        m.pedir(Momento::IdAlta);
    } else {
        m.apuntar(ID_ALTA);
    }
    if m.vividos.olvidar(ID_BAJA) {
        m.por_guardar = true;
    }
}

/// Llega lo bajado y lo compartido desde el primer día.
pub(crate) fn con_totales(s: &mut State, totales: &Totales) {
    let m = &mut s.momentos;
    if totales.subido < totales.bajado {
        m.apuntar(DEBIA);
    } else if totales.bajado >= MINIMO_DEVUELTO && m.vivido(DEBIA) && !m.vivido(DEVUELTO) {
        m.pedir(Momento::Devuelto {
            subido: totales.subido,
        });
    }
}

/// Lo que se ve se está moviendo.
pub(crate) fn al_ver(s: &mut State) {
    if !s.momentos.vivido(PRIMERA_VEZ)
        && s.momentos.espera.is_none()
        && crate::reproduccion::en_la_ventana(s).is_some_and(|v| v.con_imagen() && !v.es_un_trozo)
    {
        s.momentos.pedir(Momento::PrimeraVez);
    }
}

/// Un programa ha quedado instalado.
pub(crate) fn al_instalar(s: &mut State) {
    s.momentos.pedir(Momento::Instalado);
}

/// ¿Está a la vista el sitio de este momento, sin nada más importante delante?
fn cabe(s: &State, momento: &Momento) -> bool {
    if s.arrastrando || !s.percances.is_empty() {
        return false;
    }
    let sin_dialogo = s.dialogo.is_none();
    let en_la_ventana = crate::reproduccion::en_la_ventana(s);
    let sin_ver = en_la_ventana.is_none();
    let sin_queja = s.aviso.as_ref().is_none_or(|a| !a.tono.malo());
    match momento {
        Momento::PrimeraVez => {
            sin_dialogo && en_la_ventana.is_some_and(|v| v.fase == Fase::Abierto)
        }
        Momento::Instalado => {
            let suyo = matches!(
                s.dialogo,
                Some(Dialogo::Instalar {
                    paso: Instalacion::Hecha(_),
                    ..
                })
            );
            sin_ver && (sin_dialogo || suyo)
        }
        Momento::IdAlta => {
            sin_ver
                && (sin_dialogo && sin_queja || matches!(s.dialogo, Some(Dialogo::Puertos { .. })))
        }
        Momento::PrimeraDescarga(_) | Momento::Temporada { .. } | Momento::Devuelto { .. } => {
            sin_dialogo && sin_ver && sin_queja
        }
    }
}

/// Avanza hasta `ahora`. Devuelve si hay que volver a montar la pantalla.
pub(crate) fn avanzar(s: &mut State, ahora: f64, visible: bool, tx: &mut Tx) -> bool {
    let repaso = avanzar_repaso(s, ahora, visible, tx);
    let momento = avanzar_momento(s, ahora, visible, tx);
    guardar(s);
    momento || repaso
}

/// Lo apuntado desde la última vuelta, en la cola: la ventana no espera al disco.
pub(crate) fn guardar(s: &mut State) {
    if std::mem::take(&mut s.momentos.por_guardar)
        && let Some(escribir) = s.momentos.vividos.por_guardar()
    {
        s.entorno.en_fila(escribir);
    }
}

fn avanzar_repaso(s: &mut State, ahora: f64, visible: bool, tx: &mut Tx) -> bool {
    let Some(repaso) = &mut s.momentos.repaso else {
        return false;
    };
    let dt = repaso
        .antes
        .replace(ahora)
        .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
    repaso.avance += dt / REPASO;
    if !visible || repaso.avance >= 1.0 || s.pantalla != Pantalla::Descargas {
        s.momentos.repaso = None;
        s.momentos.vivo_repaso.set([0.0; 4]);
        return true;
    }
    s.momentos.vivo_repaso.set([repaso.avance, 1.0, 0.0, 0.0]);
    tx.wake_after(Duration::ZERO);
    false
}

fn avanzar_momento(s: &mut State, ahora: f64, visible: bool, tx: &mut Tx) -> bool {
    if std::mem::take(&mut s.momentos.tecla) {
        s.momentos.escrito = Some(ahora);
    }
    if let Some(mut curso) = s.momentos.curso.take() {
        curso.apartando |= !cabe(s, &curso.momento);
        let dt = curso
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        curso.avance += dt / curso.momento.dura();
        if curso.apartando {
            curso.fuerza -= dt / APARTARSE;
        }
        if !visible || curso.avance >= 1.0 || curso.fuerza <= 0.0 {
            s.momentos.vivo.set([0.0; 4]);
            return true;
        }
        s.momentos.vivo.set([curso.avance, curso.fuerza, 0.0, 0.0]);
        s.momentos.curso = Some(curso);
        tx.wake_after(Duration::ZERO);
        return false;
    }
    let Some(momento) = s.momentos.espera.take() else {
        return false;
    };
    if !visible || !cabe(s, &momento) {
        // Lo que lo tapa se quita con un gesto, y ese gesto ya trae otra vuelta.
        s.momentos.espera = Some(momento);
        return false;
    }
    let escribiendo = s
        .momentos
        .escrito
        .map(|t| SIN_ESCRIBIR - (ahora - t))
        .filter(|falta| *falta > 0.0);
    if let Some(falta) = escribiendo {
        s.momentos.espera = Some(momento);
        tx.wake_after(Duration::from_secs_f64(falta));
        return false;
    }
    if let Some(clave) = momento.clave() {
        s.momentos.apuntar(clave);
    }
    // El vídeo ya trae el suyo.
    if momento != Momento::PrimeraVez {
        crate::sonidos::pedir(s, Sonido::Logro);
    }
    // Con su diálogo delante, ya lo cuenta él.
    if s.dialogo.is_none()
        && let Some((texto, detalle)) = momento.palabras()
    {
        s.poner_aviso(crate::errores::Aviso {
            texto: texto.to_owned(),
            detalle,
            tono: Tono::Bien,
            hasta: None,
            lleva: None,
        });
    }
    // Con «Reducir movimiento» quedan las palabras.
    if !s.oceano.quieto.get() {
        s.momentos.curso = Some(EnCurso {
            momento,
            avance: 0.0,
            fuerza: 1.0,
            apartando: false,
            antes: None,
        });
        tx.wake_after(Duration::ZERO);
    }
    true
}

#[cfg(test)]
mod pruebas {
    use std::path::PathBuf;

    use rune::{Env, Key, Mods, Runtime};
    use undaload_engines::store::Descarga;
    use undaload_engines::{EngineKind, Transferencia};

    use super::*;
    use crate::runtime::{Evento, aplicar};
    use crate::state::Puertos;

    fn app() -> Runtime<State> {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| s.pantalla = Pantalla::Ajustes);
        pasar(&mut rt, 0.1);
        rt
    }

    /// Deja correr el reloj, fotograma a fotograma, sin tocar nada.
    fn pasar(rt: &mut Runtime<State>, segundos: f32) {
        for _ in 0..(segundos * 60.0).ceil() as u32 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn pedir(rt: &mut Runtime<State>, momento: Momento) {
        rt.update(|s, tx| {
            recibir(s, momento);
            tx.request_poll();
        });
    }

    fn en_curso(rt: &Runtime<State>) -> bool {
        rt.state.momentos.en_curso().is_some()
    }

    fn primera() -> Momento {
        Momento::PrimeraDescarga("Sintel".to_owned())
    }

    fn aviso(rt: &Runtime<State>) -> &str {
        rt.state.aviso.as_ref().map_or("", |a| a.texto.as_str())
    }

    #[test]
    fn se_dibuja_una_vez_y_no_deja_nada() {
        let mut rt = app();
        assert!(rt.find("momento").is_none(), "sin momento no hay capa");
        pedir(&mut rt, primera());
        pasar(&mut rt, 0.4);
        assert!(en_curso(&rt) && rt.find("momento").is_some());
        assert_eq!(aviso(&rt), "Tu primera descarga ya está aquí");
        pasar(&mut rt, 1.6);
        assert!(!en_curso(&rt) && rt.find("momento").is_none());
        assert!(rt.state.momentos.vivido(PRIMERA_DESCARGA));
    }

    #[test]
    fn tocar_algo_lo_aparta_sin_comerse_el_gesto() {
        let mut rt = app();
        pedir(&mut rt, primera());
        pasar(&mut rt, 0.4);
        rt.click("seccion-Fuentes");
        assert_eq!(rt.state.pantalla, Pantalla::Fuentes, "la pulsación llega");
        pasar(&mut rt, 0.3);
        assert!(!en_curso(&rt));
        // Y con el teclado.
        pedir(&mut rt, Momento::Devuelto { subido: 2 << 30 });
        pasar(&mut rt, 0.4);
        assert!(en_curso(&rt));
        rt.key(rune::KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        pasar(&mut rt, 0.3);
        assert!(!en_curso(&rt));
    }

    #[test]
    fn espera_a_que_se_cierre_el_dialogo_y_a_que_se_deje_de_escribir() {
        let mut rt = app();
        rt.update(|s, _| crate::runtime::abrir_anadir(s));
        pedir(&mut rt, primera());
        pasar(&mut rt, 1.0);
        assert!(!en_curso(&rt) && aviso(&rt).is_empty());
        assert!(
            !rt.state.momentos.vivido(PRIMERA_DESCARGA),
            "aún no se ha visto"
        );
        rt.key(rune::KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        pasar(&mut rt, 0.4);
        assert!(rt.state.dialogo.is_none());
        assert!(!en_curso(&rt), "acaba de tocar una tecla");
        pasar(&mut rt, 1.2);
        assert!(en_curso(&rt), "sale solo, sin otro gesto");
    }

    #[test]
    fn no_tapa_una_queja() {
        let mut rt = app();
        rt.update(|s, _| {
            s.avisar(
                Tono::Mal(crate::errores::Sujeto::LaApp),
                "Se ha llenado el disco",
            )
        });
        pedir(&mut rt, primera());
        pasar(&mut rt, 0.5);
        assert!(!en_curso(&rt));
        assert_eq!(aviso(&rt), "Se ha llenado el disco");
    }

    #[test]
    fn con_reducir_movimiento_quedan_las_palabras() {
        let mut rt = app();
        rt.set_system_reduced_motion(true);
        pasar(&mut rt, 0.1);
        pedir(&mut rt, primera());
        pasar(&mut rt, 0.2);
        assert!(!en_curso(&rt) && rt.find("momento").is_none());
        assert_eq!(aviso(&rt), "Tu primera descarga ya está aquí");
        assert!(rt.state.momentos.vivido(PRIMERA_DESCARGA));
    }

    #[test]
    fn el_de_instalar_sale_sobre_su_dialogo() {
        let mut rt = app();
        rt.update(|s, _| {
            s.dialogo = Some(Dialogo::Instalar {
                id: "a".into(),
                nombre: "OBS".into(),
                paso: Instalacion::Copiando,
            });
        });
        pasar(&mut rt, 0.1);
        rt.update(|s, tx| {
            let hecha = Instalacion::Hecha("/Applications/OBS.app".into());
            crate::programas::recibir_paso(s, "a", hecha);
            tx.request_poll();
        });
        pasar(&mut rt, 0.3);
        assert!(en_curso(&rt) && rt.find("instalado").is_some());
        assert!(aviso(&rt).is_empty(), "ya lo dice el diálogo");
    }

    fn transferencia(id: &str, estado: EstadoDescarga) -> Transferencia {
        Transferencia {
            infohash: id.into(),
            nombre: format!("Archivo {id}"),
            progreso: if estado == EstadoDescarga::Completada {
                100.0
            } else {
                40.0
            },
            estado,
            tamano: Some(10),
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    fn descarga(estado: EstadoDescarga) -> Descarga {
        Descarga {
            infohash: "a".repeat(40),
            nombre: "Antigua".into(),
            motor: EngineKind::Rqbit,
            estado,
            progreso: 100.0,
            tamano: Some(4),
            ruta: None,
        }
    }

    #[test]
    fn la_primera_lo_es_de_verdad() {
        let mut s = State::default();
        al_terminar(&mut s, &[("a".into(), "Una".into())]);
        al_terminar(&mut s, &[("b".into(), "Otra".into())]);
        assert_eq!(
            s.momentos.espera,
            Some(Momento::PrimeraDescarga("Una".into())),
            "la segunda no le quita el sitio"
        );
        // A quien ya tenía descargas no se le cuenta ninguna.
        let mut s = State::default();
        let motores = s.entorno.motores();
        motores
            .store()
            .alta(&descarga(EstadoDescarga::Completada))
            .expect("guardar");
        empezar(&mut s);
        al_terminar(&mut s, &[("b".into(), "Otra".into())]);
        assert_eq!(s.momentos.espera, None);
    }

    #[test]
    fn igualar_solo_cuenta_si_antes_se_debia() {
        let totales = |bajado: u64, subido: u64| Totales {
            bajado,
            subido,
            ratio: 0.0,
            terminadas: 0,
        };
        let gib = 1 << 30;
        let mut s = State::default();
        con_totales(&mut s, &totales(3 * gib, 4 * gib));
        assert_eq!(s.momentos.espera, None, "ya era así al abrir la app");
        con_totales(&mut s, &totales(10, 5));
        con_totales(&mut s, &totales(10, 20));
        assert_eq!(s.momentos.espera, None, "con diez bytes no dice nada");
        con_totales(&mut s, &totales(3 * gib, 3 * gib));
        assert_eq!(
            s.momentos.espera.take(),
            Some(Momento::Devuelto { subido: 3 * gib })
        );
        s.momentos.apuntar(DEVUELTO);
        con_totales(&mut s, &totales(9 * gib, 3 * gib));
        con_totales(&mut s, &totales(9 * gib, 9 * gib));
        assert_eq!(s.momentos.espera, None, "una vez en la vida");
    }

    #[test]
    fn la_id_alta_es_noticia_cuando_se_consigue() {
        let mut s = State::default();
        con_id(&mut s, true, false);
        assert_eq!(s.momentos.espera.take(), Some(Momento::IdAlta), "estrena");
        s.momentos.apuntar(ID_ALTA);
        con_id(&mut s, true, false);
        assert_eq!(s.momentos.espera, None, "ya la tenía");
        con_id(&mut s, false, false);
        con_id(&mut s, true, true);
        assert_eq!(
            s.momentos.espera,
            Some(Momento::IdAlta),
            "la había perdido y la ha pedido"
        );
        // A quien ya usaba la app y siempre la tuvo no se le cuenta.
        let mut s = State::default();
        s.momentos.veterana = true;
        con_id(&mut s, true, false);
        assert_eq!(s.momentos.espera, None);
        // Y llega desde el resultado de abrir los puertos.
        let mut s = State::default();
        let puertos = Puertos {
            bien: true,
            texto: String::new(),
            guia: None,
            falta_permiso: None,
            id_alta: Some(true),
            mudanza: None,
            filtrada: false,
            cortafuegos: false,
            delante: None,
            partes: crate::state::Partes {
                torrents: crate::state::Llegan::Si,
                ..Default::default()
            },
        };
        aplicar(&mut s, Evento::Puertos(puertos, false));
        assert_eq!(s.momentos.espera, Some(Momento::IdAlta));
    }

    fn archivos(nombres: &[&str]) -> Vec<Archivo> {
        let uno = |(indice, ruta): (usize, &&str)| Archivo {
            indice,
            ruta: PathBuf::from(ruta),
            tamano: 10,
            bajado: 10,
            elegido: true,
            prioritario: false,
            recuperable: None,
        };
        nombres.iter().enumerate().map(uno).collect()
    }

    #[test]
    fn un_capitulo_sin_bajar_es_un_hueco() {
        let mut a = archivos(&["S01E01.mkv", "S01E02.mkv", "S01E03.mkv", "S01E04.mkv"]);
        assert_eq!(temporada(&a), Some((Some(1), 4)));
        a[3].elegido = false;
        assert_eq!(temporada(&a), None);
    }

    #[test]
    fn lo_que_espera_no_se_da_por_vivido() {
        let mut s = State::default();
        let totales = |bajado, subido| Totales {
            bajado,
            subido,
            ratio: 0.0,
            terminadas: 0,
        };
        con_totales(&mut s, &totales(4 << 30, 1 << 30));
        con_totales(&mut s, &totales(4 << 30, 4 << 30));
        con_totales(&mut s, &totales(4 << 30, 5 << 30));
        assert!(!s.momentos.vivido(DEVUELTO), "nadie lo ha visto");
        assert_eq!(
            s.momentos.espera.take(),
            Some(Momento::Devuelto { subido: 5 << 30 })
        );
        con_id(&mut s, true, false);
        con_id(&mut s, true, false);
        assert!(!s.momentos.vivido(ID_ALTA));
        assert_eq!(s.momentos.espera, Some(Momento::IdAlta));
    }

    #[test]
    fn quien_vacio_su_lista_no_estrena_nada() {
        let base = std::env::temp_dir().join(format!("undaload-momentos-{}", std::process::id()));
        let entorno = crate::runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"));
        let mut s = State {
            entorno: entorno.expect("entorno"),
            ..State::default()
        };
        empezar(&mut s);
        assert!(
            !s.momentos.vivido(PRIMERA_DESCARGA),
            "aún no ha bajado nada"
        );
        let motores = s.entorno.motores();
        for bajado in [0, 900] {
            let store = motores.store();
            store
                .registrar_trafico(0, "a", bajado, Some(0))
                .expect("tráfico");
        }
        empezar(&mut s);
        assert!(s.momentos.vivido(PRIMERA_DESCARGA));
        drop((s, motores));
        std::fs::remove_dir_all(&base).expect("limpieza");
    }

    #[test]
    fn una_temporada_esta_entera_con_todos_sus_numeros() {
        let de = |nombres: &[&str]| temporada(&archivos(nombres));
        let entera = [
            "Serie/Serie.S02E03.mkv",
            "Serie/Serie.S02E01.mkv",
            "Serie/Serie.S02E02.mkv",
            "Serie/Serie.S02E02.srt",
        ];
        assert_eq!(de(&entera), Some((Some(2), 3)));
        assert_eq!(de(&entera[..2]), None, "falta el segundo");
        assert_eq!(de(&["S01E04.mkv", "S01E05.mkv", "S01E06.mkv"]), None);
        assert_eq!(de(&["S01E01.mkv", "S01E02.mkv"]), None, "dos son pocos");
        assert_eq!(
            de(&["S01E01.mkv", "S01E02.mkv", "S02E01.mkv", "S02E02.mkv"]),
            Some((None, 4)),
            "varias temporadas"
        );
        assert_eq!(
            de(&["Disco/01.flac", "Disco/02.flac", "Disco/03.flac"]),
            None
        );
    }

    #[test]
    fn la_fila_que_termina_se_ilumina_y_se_apaga() {
        let mut rt = app();
        rt.update(|s, tx| {
            s.pantalla = Pantalla::Descargas;
            s.transferencias = vec![transferencia("a", EstadoDescarga::Completada)];
            s.momentos.apuntar(PRIMERA_DESCARGA);
            al_terminar(s, &[("a".into(), "Archivo a".into())]);
            tx.request_poll();
        });
        pasar(&mut rt, 0.3);
        assert!(rt.find("repaso").is_some());
        pasar(&mut rt, 1.0);
        assert!(rt.find("repaso").is_none());
    }

    #[test]
    fn pausar_se_ve_antes_de_que_conteste_el_motor() {
        let mut s = State {
            transferencias: vec![transferencia("a", EstadoDescarga::Descargando)],
            ..State::default()
        };
        crate::runtime::ordenar(&mut s, crate::runtime::Orden::Pausar, "a");
        assert_eq!(s.transferencias[0].estado, EstadoDescarga::Pausada);
        let llega = |s: &mut State, estado| {
            let panorama = undaload_engines::manager::Panorama {
                filas: vec![transferencia("a", estado)],
                ..Default::default()
            };
            aplicar(s, Evento::Motores(Ok((panorama, Vec::new()))));
        };
        // Una lista de antes de la orden no la devuelve a como estaba.
        llega(&mut s, EstadoDescarga::Descargando);
        assert_eq!(s.transferencias[0].estado, EstadoDescarga::Pausada);
        // Lo que haya terminado mientras tanto no se tapa.
        llega(&mut s, EstadoDescarga::Completada);
        assert_eq!(s.transferencias[0].estado, EstadoDescarga::Completada);
        // En cuanto contesta manda lo que diga el motor.
        aplicar(&mut s, Evento::Contestada("a".into()));
        llega(&mut s, EstadoDescarga::Descargando);
        assert_eq!(s.transferencias[0].estado, EstadoDescarga::Descargando);
    }
}
