//! La música y los audiolibros: la cola, la letra, la onda, el temporizador y la biblioteca.
//!
//! Lo que suena es [`State::viendo`], como un vídeo, y lo encadena `reproduccion::encadenar`. Esto es lo demás:
//! lo que sigue ahí aunque no suene nada. La cola se guarda, así que la app se abre con la canción en la que se
//! quedó, en pausa y sin arrancar ningún reproductor hasta que se le da.

pub mod cola;
mod cuentas;
pub mod etiquetar;
mod hoja;
pub mod indice;
mod letra;
pub mod listas;
mod onda;
pub(crate) mod parecida;
pub mod podcast;
mod traer;
mod ventanita;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, TextEdit, Tx};
use serde::{Deserialize, Serialize};
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::musica::{Cambios, Cancion, Lista, Oida, Pieza};
use undaload_engines::store::{Cuenta, ruta_movida};
use undaload_engines::taller::{Lanzador, Limites, Taller};
use undaload_reproductor::{BANDAS, Nivelado, TOPE_BANDA};

use crate::biblioteca;
use crate::errores::Sujeto;
use crate::reproduccion::{self, Fase, encadenar};
use crate::runtime::{Evento, preferir};
use crate::state::{Pantalla, State, Tono};
use crate::teclas::{self, Tecla, tecla as una};
use cola::{Cola, Tema};
pub use cuentas::{CURVAS, ahora_unix, curva_puesta};
pub use etiquetar::{Campo, Edicion};
pub use indice::{Indice, Junta};
pub use letra::{DeDonde, Letrero};
pub use listas::{Abierta, Escribiendo, Pestana, Vista};
pub use onda::Marejada;
pub use traer::{Noticia, clave_de_caratula, llegar};
pub(crate) use traer::{archivo_de_caratula, foto_de_caratula};
pub(crate) use traer::{dar_por_miradas, mirar_lo_que_hay, recibir};
pub use ventanita::Ventanita;
pub(crate) use ventanita::{MEDIDA as VENTANITA, de_muestra as ventanita_de_muestra};

/// Lo que retrocede un audiolibro al volver, según lo que se ha estado fuera.
const REPASO: [(i64, f64); 4] = [(10, 2.0), (120, 6.0), (3_600, 15.0), (86_400, 30.0)];
/// Lo que tarda en apagarse el sonido al dormirse.
const DORMIRSE: f64 = 12.0;

/// Dónde se ve lo que suena.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sitio {
    /// Toda la ventana.
    Entera,
    /// Abajo, mientras se hace otra cosa.
    #[default]
    Barra,
    /// En su ventana, encima de las demás apps.
    Ventanita,
}

/// Lo que hay al lado de la carátula.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Panel {
    /// La letra; en un libro, sus capítulos.
    #[default]
    Letra,
    /// Lo que viene después.
    Cola,
}

/// Cuándo se para sola.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dormir {
    /// A esa hora.
    A(Instant, u64),
    /// Al acabar lo que suena.
    AlAcabar,
    /// Al llegar a ese segundo, que es el final del capítulo.
    AlCapitulo(f64),
}

/// Qué desplegable está abierto sobre la barra o la cápsula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desplegado {
    /// La cola, encima de su botón.
    Cola,
    /// Velocidad.
    Velocidad,
    /// Temporizador.
    Dormir,
    /// Ecualizador, nivelado y fundido.
    Sonido,
}

/// Lo elegido para la música.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    /// Segundos que se funde una canción con la siguiente; cero, nada.
    pub fundido: f32,
    /// Con qué se igualan los volúmenes.
    pub nivelar: Nivelado,
    /// Decibelios de cada banda del ecualizador.
    pub bandas: [f32; BANDAS.len()],
    /// Las curvas de la persona, por nombre.
    pub curvas: BTreeMap<String, [f32; BANDAS.len()]>,
    /// Dónde se veía lo que sonaba.
    pub sitio: Sitio,
    /// Qué había al lado.
    pub panel: Panel,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self {
            fundido: 0.0,
            nivelar: Nivelado::No,
            bandas: [0.0; BANDAS.len()],
            curvas: BTreeMap::new(),
            sitio: Sitio::Barra,
            panel: Panel::Letra,
        }
    }
}

impl Ajustes {
    /// Lo que se salga de lo posible, a su sitio: el archivo de ajustes se puede tocar a mano.
    pub(crate) fn arreglar(&mut self) {
        let bien = |b: &mut [f32; BANDAS.len()]| {
            for db in b {
                *db = if db.is_finite() {
                    db.clamp(-TOPE_BANDA, TOPE_BANDA)
                } else {
                    0.0
                };
            }
        };
        bien(&mut self.bandas);
        self.curvas.values_mut().for_each(bien);
        self.fundido = if self.fundido.is_finite() {
            self.fundido.clamp(0.0, 12.0)
        } else {
            0.0
        };
    }
}

/// Todo lo de la música que no es el reproductor.
#[derive(Default)]
pub struct Musica {
    /// Los discos por los que acaba de pasar el puntero.
    pub(crate) senaladas: crate::biblioteca::Senaladas,
    /// Lo que suena y lo que viene.
    pub cola: Cola,
    /// La cola es de cuando la búsqueda privada estaba puesta: aunque se apague, no se guarda.
    pub(crate) en_privado: bool,
    /// Dónde se ve.
    pub sitio: Sitio,
    /// Lo que hay al lado de la carátula.
    pub panel: Panel,
    /// Por dónde iba la de la cola, si ahora no suena nada.
    pub segundo: f64,
    /// La barra se ha cerrado: la cola sigue guardada, y se puede volver a ella.
    pub guardada: bool,
    /// Lo que hay preparado detrás.
    pub(crate) enlace: encadenar::Enlace,
    /// Cuándo se para sola.
    pub dormir: Option<Dormir>,
    turno_dormir: u64,
    /// La letra de lo que suena.
    pub letra: Letrero,
    /// La forma de onda de lo que suena.
    pub onda: onda::Puesta,
    /// El mar que se mueve con ella.
    pub mar: Marejada,
    /// En una ventana estrecha, la letra o la cola han quitado el sitio a la carátula.
    pub panel_abierto: bool,
    sin_mirar: bool,
    /// Hay que enseñar en la cola la que suena, o en su letra y sus capítulos por dónde va.
    a_la_actual: bool,
    /// Hay que enseñar la pestaña puesta: en una ventana estrecha no caben todas.
    a_la_pestana: bool,
    /// El último capítulo que se ha enseñado.
    capitulo_a_la_vista: Option<usize>,
    /// Lo que se señala en la onda.
    pub senal: onda::Senal,
    /// Lo desplegado.
    pub desplegado: Option<Desplegado>,
    /// La ventana pequeña.
    pub ventanita: Option<Ventanita>,
    /// La biblioteca: canción a canción.
    pub fichas: Vec<Arc<Cancion>>,
    /// Y agrupada.
    pub indice: Rc<Indice>,
    /// Cuántas veces se ha pedido agruparlas: lo que llegue de una de antes no vale.
    vuelta: u64,
    /// Se están agrupando aparte.
    pub(crate) agrupando: bool,
    /// Cuándo se agruparon por última vez.
    agrupada: Option<Instant>,
    /// Las listas de la persona.
    pub listas: Vec<Lista>,
    /// Ya se ha leído la base.
    pub leida: bool,
    /// Los pódcast y las emisoras que se siguen.
    pub podcast: podcast::Podcast,
    /// Cómo se está mirando la biblioteca.
    pub vista: Vista,
    /// El nombre de la curva que se está guardando.
    pub nombre_de_curva: Option<TextEdit>,
    /// Donde va lo que se escribe en un cuadro que ya se ha cerrado.
    pub(crate) sobra: TextEdit,
    /// Etiquetas que se están cambiando.
    pub edicion: Option<Edicion>,
    /// Cuándo se pausó lo que suena.
    pausada: Option<Instant>,
    /// Segundo de la canción y del reloj en el que se supo por última vez.
    ancla: (f64, f64),
    /// Lo que se sabe de fuera de la biblioteca: lo que suena sin estar en ella.
    suelta: Option<Cancion>,
    /// Las que no se han podido leer en esta sesión.
    ilegibles: HashSet<PathBuf>,
    leyendo: bool,
    /// Las carátulas que han hecho falta al pintar.
    faltan: RefCell<HashSet<(String, PathBuf)>>,
    /// La del disco que suena con la búsqueda privada, para el Centro de control: dura lo que el disco.
    de_rato: RefCell<Option<(String, undaload_engines::de_rato::DeRato)>>,
    pedidas: HashSet<String>,
    /// De qué se sacaron las canciones la última vez.
    miradas: Option<u64>,
    /// Las favoritas que se trajeron de otra app y aún no están en la Biblioteca.
    por_llegar: HashSet<PathBuf>,
    /// Lo que se puede deshacer de las etiquetas, lo último al final.
    vueltas: Vec<etiquetar::Hecho>,
    /// Lo que se está deshaciendo. Hasta que acabe hacen falta sus originales.
    deshaciendo: Option<etiquetar::Hecho>,
    taller: Option<Taller>,
    de_fondo: Option<Taller>,
}

impl std::fmt::Debug for Musica {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Musica")
            .field("cola", &self.cola.temas().len())
            .field("sitio", &self.sitio)
            .field("fichas", &self.fichas.len())
            .finish_non_exhaustive()
    }
}

impl Musica {
    /// Hay algo en la cola y la persona no lo ha cerrado.
    pub fn hay(&self) -> bool {
        !self.cola.vacia() && !self.guardada
    }

    /// Ocupa la ventana, si suena algo.
    pub(crate) fn a_la_vista(&self) -> bool {
        self.sitio == Sitio::Entera
    }

    /// Lo que suena se cuenta como si nadie mirara la ventana, para medirlo.
    pub fn tapada_en_vivo(&mut self) {
        self.sin_mirar = true;
    }

    /// ¿Se trajo como favorita y se la espera?
    pub(crate) fn se_espera(&self, ruta: &Path) -> bool {
        self.por_llegar.contains(ruta)
    }

    /// Lo que se sabe de una canción, esté o no en la biblioteca.
    pub fn ficha(&self, ruta: &Path) -> Option<&Cancion> {
        self.indice
            .en(ruta)
            .and_then(|i| self.fichas.get(i))
            .map(Arc::as_ref)
            .or(self.suelta.as_ref().filter(|c| c.pieza.ruta == ruta))
    }

    /// La de la cola para un archivo, con lo que se sepa de él.
    pub(crate) fn tema_de(&self, pieza: Pieza) -> Tema {
        match self.ficha(&pieza.ruta) {
            Some(c) => Tema {
                pieza,
                ..Tema::de(c)
            },
            None => Tema::suelto(pieza),
        }
    }
}

/// Lee lo que se recuerda al abrir la app.
pub(crate) fn empezar(s: &mut State) {
    let suyos = &s.preferencias.musica;
    s.musica.panel = suyos.panel;
    // A pantalla completa sin haberlo pedido, taparía la app nada más abrirla.
    s.musica.sitio = Sitio::Barra;
    traer::base(s);
}

/// Vuelve a leer lo guardado: la base ha cambiado por otro lado. Lo que suena sigue.
pub(crate) fn releer(s: &State) {
    traer::base(s);
}

/// Como al abrir la app de verdad, para las pruebas en vivo.
pub fn empezar_en_vivo(s: &mut State) {
    biblioteca::obrero::empezar(s);
    empezar(s);
}

/// Pone estas canciones en la cola y empieza por la de `desde`.
pub fn tocar(s: &mut State, temas: Vec<Tema>, desde: usize) {
    if temas.is_empty() {
        return;
    }
    s.musica.cola.poner(temas, desde);
    s.musica.en_privado = s.preferencias.privada;
    crate::visor::documento::soltar_si_sobra(s);
    s.musica.guardada = false;
    encadenar::sonar(s, None, false);
    guardar_cola(s);
}

/// Como [`tocar`], barajadas y sin empezar siempre por la misma.
pub fn tocar_al_azar(s: &mut State, temas: Vec<Tema>) {
    if temas.is_empty() {
        return;
    }
    let desde = cuentas::al_azar(temas.len());
    s.musica.cola.aleatorio = true;
    tocar(s, temas, desde);
}

/// Las pone justo detrás de lo que suena o, con `al_final`, detrás de todo. Si no hay nada, empiezan.
pub fn encolar(s: &mut State, temas: Vec<Tema>, al_final: bool) {
    let cuantas = temas.len();
    if cuantas == 0 {
        return;
    }
    if !s.musica.hay() {
        tocar(s, temas, 0);
        return;
    }
    if al_final {
        s.musica.cola.al_final(temas);
    } else {
        s.musica.cola.a_continuacion(temas);
    }
    let donde = if al_final {
        t!("al final de la cola")
    } else {
        t!("a continuación")
    };
    let que = if cuantas == 1 {
        t!("Una canción").to_owned()
    } else {
        tf!("{cuantas} canciones")
    };
    s.avisar(Tono::Bien, format!("{que} {donde}"));
    cambiada(s);
}

/// La cola ha cambiado: lo que va detrás se piensa otra vez y se guarda.
pub(crate) fn cambiada(s: &mut State) {
    encadenar::repensar(s);
    guardar_cola(s);
}

/// Salta a una de la cola. La que ya suena se para, y sigue por donde iba.
pub fn ir_a_tema(s: &mut State, n: u64) {
    if s.musica.cola.actual().is_some_and(|t| t.n == n) {
        alternar(s);
    } else if s.musica.cola.ir_a(n) {
        encadenar::sonar(s, None, false);
        guardar_cola(s);
    }
}

/// Lleva una de la cola a otro puesto.
pub fn mover_tema(s: &mut State, n: u64, a: usize) {
    s.musica.cola.mover(n, a);
    cambiada(s);
}

/// Quita una de la cola.
pub fn quitar_tema(s: &mut State, n: u64) {
    if s.musica.cola.quitar(n) {
        cambiada(s);
    }
}

/// Deja solo la que suena.
pub fn limpiar_cola(s: &mut State) {
    s.musica.cola.limpiar();
    cambiada(s);
}

/// Baraja, o vuelve al orden de antes.
pub fn alternar_aleatorio(s: &mut State) {
    s.musica.cola.alternar_aleatorio();
    let que = if s.musica.cola.aleatorio {
        t!("Aleatorio, sin repetir ninguna")
    } else {
        t!("En su orden")
    };
    decir(s, que);
    cambiada(s);
}

/// Cambia qué se hace al acabar.
pub fn alternar_repetir(s: &mut State) {
    s.musica.cola.repetir = s.musica.cola.repetir.otro();
    let que = s.musica.cola.repetir.dicho();
    decir(s, que);
    cambiada(s);
}

fn decir(s: &mut State, que: &str) {
    if let Some(v) = &mut s.viendo {
        v.decir(que);
    }
}

/// Suena algo de la cola ahora mismo, o está en pausa con el reproductor abierto.
pub fn abierta(s: &State) -> bool {
    s.viendo
        .as_ref()
        .is_some_and(|v| v.de_audio && v.tema.is_some())
}

/// Suena, y no está en pausa.
pub fn sonando(s: &State) -> bool {
    abierta(s) && s.viendo.as_ref().is_some_and(|v| !v.parado())
}

/// Pausa o sigue. Sin reproductor, lo abre por donde iba.
pub fn alternar(s: &mut State) {
    if abierta(s) {
        reproduccion::alternar_pausa(s);
    } else {
        despertar(s, false);
    }
}

/// Abre la de la cola por donde se quedó.
pub fn despertar(s: &mut State, pausa: bool) {
    let desde = repasado(s, s.musica.segundo);
    s.musica.guardada = false;
    encadenar::sonar(s, Some(desde), pausa);
}

/// Pasa a la siguiente.
pub fn siguiente(s: &mut State) {
    encadenar::siguiente(s);
    guardar_cola(s);
}

/// Vuelve a la anterior.
pub fn anterior(s: &mut State) {
    if abierta(s) {
        encadenar::anterior(s);
    } else if s.musica.cola.retroceder().is_some() {
        encadenar::sonar(s, None, false);
    }
    guardar_cola(s);
}

/// La enseña en toda la ventana.
pub fn ampliar(s: &mut State) {
    if !s.musica.hay() {
        return;
    }
    if !abierta(s) {
        despertar(s, true);
    }
    s.musica.desplegado = None;
    s.musica.a_la_actual = true;
    poner_sitio(s, Sitio::Entera);
    s.foco = None;
}

/// La deja abajo.
pub fn reducir(s: &mut State) {
    s.musica.desplegado = None;
    poner_sitio(s, Sitio::Barra);
}

/// La saca a su ventana, o la devuelve.
pub fn alternar_ventanita(s: &mut State, tx: &mut Tx) {
    if s.musica.sitio == Sitio::Ventanita {
        reducir(s);
        crate::sistema::abrir_ventana();
    } else if s.musica.hay() {
        if let Some(v) = reproduccion::en_la_ventana(s)
            && v.entera.get()
        {
            tx.set_full_screen(false);
        }
        s.musica.desplegado = None;
        poner_sitio(s, Sitio::Ventanita);
        ventanita::abrir(s, tx);
    }
}

fn poner_sitio(s: &mut State, sitio: Sitio) {
    if s.musica.sitio == sitio {
        return;
    }
    s.musica.sitio = sitio;
    if sitio != Sitio::Ventanita {
        ventanita::recoger(s);
    }
}

/// Para y quita la barra. La cola se guarda, y desde Música se vuelve a ella.
pub fn cerrar(s: &mut State) {
    if abierta(s) {
        reproduccion::cerrar(s);
    }
    if let Some(de_paso) = &s.visor.suena {
        de_paso.parar();
    }
    s.musica.guardada = true;
    s.musica.dormir = None;
    s.musica.desplegado = None;
    poner_sitio(s, Sitio::Barra);
    guardar_cola(s);
}

/// Va a abrirse un vídeo: la música se aparta, y al cerrarlo sigue abajo, en pausa, por donde iba.
pub(crate) fn ceder(s: &mut State) {
    if abierta(s) {
        s.musica.pausada = Some(Instant::now());
        poner_sitio(s, Sitio::Barra);
        s.musica.desplegado = None;
    }
}

/// Se cierra lo que se estaba oyendo: se recuerda por dónde iba.
pub(crate) fn al_cerrar(s: &mut State) {
    if !abierta(s) {
        return;
    }
    if let Some(v) = &s.viendo {
        s.musica.segundo = if v.acabado {
            0.0
        } else {
            v.segundo_de_verdad()
        };
    }
    s.musica.enlace.dejar();
    s.musica.de_rato.take();
    guardar_cola(s);
}

/// ¿Es un audiolibro lo que suena?
pub fn es_libro(s: &State) -> bool {
    let Some(t) = s.musica.cola.actual() else {
        return false;
    };
    match ficha_de_lo_que_suena(s) {
        Some(c) => indice::es_libro(c),
        None => indice::es_libro(&Cancion {
            pieza: t.pieza.clone(),
            ..Cancion::default()
        }),
    }
}

/// Lo que se sabe de lo que suena.
pub fn ficha_de_lo_que_suena(s: &State) -> Option<&Cancion> {
    let t = s.musica.cola.actual()?;
    let en_disco = s.viendo.as_ref().and_then(reproduccion::Viendo::en_disco);
    en_disco
        .and_then(|r| s.musica.ficha(&r))
        .or_else(|| s.musica.ficha(&t.pieza.ruta))
}

/// Por dónde se dejó lo que se va a abrir, si es de los que se retoman: un audiolibro.
pub(crate) fn donde_se_dejo(s: &State) -> Option<f64> {
    let c = ficha_de_lo_que_suena(s)?;
    if !indice::es_libro(c) || c.oida.segundo <= 0.0 {
        return None;
    }
    let fuera = ahora_unix() - c.oida.ultima;
    Some((c.oida.segundo - repaso(fuera)).max(0.0))
}

/// Lo que conviene volver a oír tras estar fuera esos segundos.
fn repaso(fuera: i64) -> f64 {
    REPASO
        .iter()
        .rev()
        .find(|(desde, _)| fuera >= *desde)
        .map_or(0.0, |(_, cuanto)| *cuanto)
}

/// En un audiolibro, un poco antes de donde se quedó.
fn repasado(s: &State, segundo: f64) -> f64 {
    let fuera = s
        .musica
        .pausada
        .map_or(3_600, |p| p.elapsed().as_secs().cast_signed());
    if es_libro(s) {
        (segundo - repaso(fuera)).max(0.0)
    } else {
        segundo
    }
}

/// Se ha pausado o ha seguido.
pub(crate) fn al_pausar(s: &mut State) {
    let pausada = s.viendo.as_ref().is_some_and(|v| v.pausa);
    s.musica.pausada = pausada.then(Instant::now);
    if pausada {
        guardar_cola(s);
    }
}

/// Va a seguir: un libro retrocede un poco, para coger el hilo.
pub(crate) fn al_seguir(s: &mut State) {
    let Some(v) = s.viendo.as_ref().filter(|v| v.tema.is_some()) else {
        return;
    };
    let ahora = v.segundo_de_verdad();
    let desde = repasado(s, ahora);
    if s.musica.pausada.is_some() && ahora - desde > 0.5 {
        reproduccion::ir_a(s, desde, true);
    }
}

/// A qué velocidad se oye lo que va a sonar: cada audiolibro, a la suya; la música, a la normal.
pub(crate) fn velocidad(s: &State) -> f64 {
    ficha_de_lo_que_suena(s)
        .and_then(|c| c.oida.velocidad)
        .filter(|v| (0.25..=4.0).contains(v))
        .unwrap_or(1.0)
}

/// De lo que suena no se apunta nada: la búsqueda privada está puesta, o lo estaba cuando se puso.
pub(crate) fn en_privado(s: &State) -> bool {
    s.preferencias.privada || s.musica.en_privado
}

/// Se ha elegido otra velocidad. Se recuerda en los audiolibros.
pub(crate) fn recordar_velocidad(s: &mut State, velocidad: f64) {
    if es_libro(s) && !en_privado(s) {
        cambiar_oida(s, |o| o.velocidad = Some(velocidad));
    }
}

/// Cambia lo que se ha oído de lo que suena, y lo guarda.
fn cambiar_oida(s: &mut State, cambio: impl FnOnce(&mut Oida)) {
    let ruta = ficha_de_lo_que_suena(s).map(|c| c.pieza.ruta.clone());
    if let Some(ruta) = ruta {
        cambiar_oida_de(s, &ruta, cambio);
    }
}

/// Lo de una canción concreta.
pub(crate) fn cambiar_oida_de(s: &mut State, ruta: &Path, cambio: impl FnOnce(&mut Oida)) {
    let Some(i) = s.musica.indice.en(ruta) else {
        if let Some(c) = s.musica.suelta.as_mut().filter(|c| c.pieza.ruta == ruta) {
            cambio(&mut c.oida);
        }
        return;
    };
    let Some(c) = s.musica.fichas.get_mut(i).map(Arc::make_mut) else {
        return;
    };
    let antes = c.oida.clone();
    cambio(&mut c.oida);
    if c.oida == antes {
        return;
    }
    let (oida, ruta, libro) = (c.oida.clone(), ruta.to_owned(), c.oida.libro != antes.libro);
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || {
        let _ = almacen.guardar_oida(&ruta, &oida).ha_fallado("música");
    });
    if libro {
        reagrupar(s);
    }
}

/// Se ha oído lo que suena hasta el final, o casi.
pub(crate) fn apuntar_oida(s: &mut State) {
    if en_privado(s) {
        return;
    }
    cambiar_oida(s, |o| {
        o.veces += 1;
        o.ultima = ahora_unix();
        o.segundo = 0.0;
    });
}

/// ¿Lo que suena es una parte de un libro, y no la última?
fn queda_libro(s: &State) -> bool {
    let i = ficha_de_lo_que_suena(s).and_then(|c| s.musica.indice.en(&c.pieza.ruta));
    let suyo = i.and_then(|i| Some((i, s.musica.indice.album_de(i)?)));
    suyo.is_some_and(|(i, a)| a.libro && a.canciones.last() != Some(&i))
}

/// Apunta por dónde va. Un libro, para siempre; una canción, solo como la de la cola. Con `esperar` no vuelve
/// hasta que está en el disco.
pub(crate) fn apuntar_sitio(s: &mut State, esperar: bool) {
    let Some(v) = s.viendo.as_ref().filter(|v| v.tema.is_some()) else {
        return;
    };
    let (segundo, acabado) = (v.segundo_de_verdad(), v.acabado);
    // Los últimos segundos son el final solo si detrás no hay más libro: a mitad de él se volvería a oír la parte
    // entera.
    let cerca = v.duracion.is_some_and(|d| d - segundo < 20.0) && !queda_libro(s);
    s.musica.segundo = if acabado { 0.0 } else { segundo };
    if es_libro(s) && !en_privado(s) {
        cambiar_oida(s, |o| {
            o.segundo = if acabado || cerca { 0.0 } else { segundo };
            o.ultima = ahora_unix();
        });
    }
    if esperar {
        if let Some(texto) = texto_de_la_cola(s) {
            let motores = s.entorno.motores();
            let _ = motores
                .store()
                .guardar_estado_de_musica("cola", &texto)
                .ha_fallado("música");
        }
    } else {
        guardar_cola(s);
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Guardado {
    cola: Cola,
    segundo: f64,
    guardada: bool,
}

fn texto_de_la_cola(s: &State) -> Option<String> {
    #[derive(Serialize)]
    struct Prestado<'a> {
        cola: &'a Cola,
        segundo: f64,
        guardada: bool,
    }
    let m = &s.musica;
    // En privado no queda lo que se ha oído.
    if en_privado(s) {
        return None;
    }
    // Lo que está de paso no estará la próxima vez: se queda la cola de antes.
    if let Some(de_paso) = &s.visor.suena
        && m.cola
            .temas()
            .iter()
            .any(|t| de_paso.es_suyo(&t.pieza.ruta))
    {
        return None;
    }
    serde_json::to_string(&Prestado {
        cola: &m.cola,
        segundo: m.segundo,
        guardada: m.guardada,
    })
    .ok()
}

/// Lo de `de` está ahora en `a`: lo que iba a sonar de ahí, también.
pub(crate) fn se_mueve(s: &mut State, de: &Path, a: &Path) {
    let mut alguna = false;
    s.musica.cola.retocar(|t| {
        if let Some(ahora) = ruta_movida(&t.pieza.ruta, de, a) {
            t.pieza.ruta = ahora;
            alguna = true;
        }
    });
    if alguna {
        guardar_cola(s);
    }
}

pub(crate) fn guardar_cola(s: &State) {
    // Sin haber leído la base, lo de aquí borraría lo guardado.
    if !s.musica.leida {
        return;
    }
    let Some(texto) = texto_de_la_cola(s) else {
        return;
    };
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || {
        let _ = almacen
            .guardar_estado_de_musica("cola", &texto)
            .ha_fallado("música");
    });
}

/// Suena otra: la letra y la onda de antes ya no son suyas.
pub(crate) fn al_cambiar(s: &mut State) {
    s.musica.letra = Letrero::default();
    s.musica.onda.quitar();
    s.musica.pausada = None;
    s.musica.ancla = (0.0, 0.0);
    if let Some(Dormir::AlCapitulo(_)) = s.musica.dormir {
        s.musica.dormir = None;
    }
    reproduccion::detras::al_abrir(s);
    guardar_cola(s);
}

/// Lo que suena ya se puede leer: se busca lo que lo acompaña.
pub(crate) fn al_tener_archivo(s: &mut State) {
    let ruta = s.viendo.as_ref().and_then(reproduccion::Viendo::en_disco);
    let Some(ruta) = ruta else { return };
    // De lo que aún baja no se puede mirar entero lo que no está.
    let entero = s
        .viendo
        .as_ref()
        .is_some_and(|v| s.fila_por_id(&v.id).is_none_or(|f| f.terminada()));
    traer::lo_de_una(s, ruta, entero);
}

/// Pone el temporizador, o lo quita.
pub fn dormir(s: &mut State, cuando: Option<Dormir>) {
    s.musica.turno_dormir += 1;
    s.musica.desplegado = None;
    let turno = s.musica.turno_dormir;
    s.musica.dormir = cuando.map(|c| match c {
        Dormir::A(hora, _) => Dormir::A(hora, turno),
        otro => otro,
    });
    match s.musica.dormir {
        Some(Dormir::A(hora, _)) => {
            let buzon = s.entorno.buzon();
            // La hora de verdad, no los segundos que se vean: con la ventana tapada también llega.
            let espera = hora
                .saturating_duration_since(Instant::now())
                .saturating_sub(Duration::from_secs_f64(DORMIRSE));
            s.entorno.lanzar(async move {
                tokio::time::sleep(espera).await;
                buzon.enviar(Evento::Musica(Noticia::Dormir(turno)));
            });
            let minutos = hora.saturating_duration_since(Instant::now()).as_secs_f64() / 60.0;
            decir(s, &tf!("Se apaga en {} min", minutos.round()));
        }
        Some(Dormir::AlAcabar) => decir(s, t!("Se para al acabar esta")),
        Some(Dormir::AlCapitulo(_)) => decir(s, t!("Se para al acabar el capítulo")),
        None => decir(s, t!("Sin temporizador")),
    }
    encadenar::repensar(s);
}

/// Dentro de esos minutos.
pub fn dormir_en(s: &mut State, minutos: u64) {
    preferir(s, |p| p.cine.noche.minutos = minutos);
    let hora = Instant::now() + Duration::from_secs(minutos * 60);
    dormir(s, Some(Dormir::A(hora, 0)));
}

/// El segundo en el que acaba el capítulo por el que va.
pub(crate) fn fin_del_capitulo(s: &State) -> Option<f64> {
    reproduccion::capitulos::acaba(capitulo(s)?.1)
}

/// Al final del capítulo en el que se está.
pub fn dormir_al_capitulo(s: &mut State) {
    let fin = fin_del_capitulo(s);
    dormir(s, fin.map(Dormir::AlCapitulo).or(Some(Dormir::AlAcabar)));
}

/// El capítulo por el que va, y de qué.
pub fn capitulo(s: &State) -> Option<(usize, &reproduccion::Viendo)> {
    let v = s.viendo.as_ref().filter(|v| v.es_musica())?;
    Some((reproduccion::capitulos::actual(v)?, v))
}

/// Va al capítulo de detrás o al de delante. Hacia atrás, primero al principio de este.
pub fn saltar_capitulo(s: &mut State, paso: isize) {
    let Some((i, v)) = capitulo(s) else { return };
    let empezado = paso < 0 && v.ahora() - v.capitulos[i].desde > 3.0;
    let a = if empezado {
        i
    } else {
        i.saturating_add_signed(paso)
    };
    let Some(desde) = v.capitulos.get(a).map(|c| c.desde) else {
        return;
    };
    reproduccion::ir_a(s, desde, true);
}

/// Cambia algo del sonido y lo aplica ya. Con `fijo` lo guarda.
pub fn ajustar(s: &mut State, fijo: bool, cambio: impl FnOnce(&mut Ajustes)) {
    let antes = s.preferencias.musica.fundido;
    cambio(&mut s.preferencias.musica);
    s.preferencias.musica.arreglar();
    encadenar::al_ajustar(s);
    if (antes - s.preferencias.musica.fundido).abs() > 0.01 {
        encadenar::repensar(s);
    }
    if fijo {
        preferir(s, |_| {});
    }
}

/// Se está mirando la música de la Biblioteca.
pub fn en_su_seccion(s: &State) -> bool {
    let b = &s.biblioteca;
    s.pantalla == Pantalla::Biblioteca && b.sitio == EN_LA_BIBLIOTECA && b.dentro.is_none()
}

/// La enseña.
pub fn ir_a_su_seccion(s: &mut State) {
    biblioteca::ir(s, EN_LA_BIBLIOTECA);
}

const EN_LA_BIBLIOTECA: biblioteca::Sitio = biblioteca::Sitio::Clase(biblioteca::Clase::Musica);

/// Le gusta, o deja de gustarle.
pub fn alternar_favorita(s: &mut State, ruta: &Path) {
    let suya = s.musica.ficha(ruta).map(|c| (c.pieza.id, c.oida.favorita));
    if let Some((id, ya)) = suya {
        biblioteca::acciones::favorito(s, &[id], !ya);
        // Lo pulsado se ve en el acto.
        traer::leer_favoritas(s);
    }
}

/// Unas cuantas a la vez, como las de un disco: a Favoritos si falta alguna, y si no, fuera todas.
pub fn alternar_favoritas(s: &mut State, cuales: &[usize]) {
    let suyas = cuales.iter().filter_map(|i| s.musica.fichas.get(*i));
    let (ids, ya): (Vec<i64>, Vec<bool>) = suyas.map(|c| (c.pieza.id, c.oida.favorita)).unzip();
    biblioteca::acciones::favorito(s, &ids, ya.contains(&false));
    favoritas_al_dia(s);
}

/// Lo que se ha marcado en la Biblioteca se ve aquí en el acto.
pub(crate) fn favoritas_al_dia(s: &mut State) {
    traer::leer_favoritas(s);
}

/// La de la cola que suena.
pub fn alternar_favorita_actual(s: &mut State) {
    let ruta = ficha_de_lo_que_suena(s).map(|c| c.pieza.ruta.clone());
    if let Some(ruta) = ruta {
        alternar_favorita(s, &ruta);
    }
}

/// Marca como favoritas las que se traen de otra app, o les quita la marca si se deshace. La que aún no está en la
/// Biblioteca se marca en cuanto llegue.
pub(crate) fn favoritas_de_otra(s: &mut State, rutas: &[PathBuf], puestas: bool) {
    if rutas.is_empty() {
        return;
    }
    if puestas {
        s.musica.por_llegar.extend(rutas.iter().cloned());
        traer::marcar_las_que_llegan(s);
    } else {
        let suyas: HashSet<&PathBuf> = rutas.iter().collect();
        s.musica.por_llegar.retain(|r| !suyas.contains(r));
        let fichas = s.biblioteca.fichas.iter();
        let ids: Vec<i64> = fichas
            .filter(|f| f.e.favorito && suyas.contains(&f.e.ruta))
            .map(|f| f.e.id)
            .collect();
        if !ids.is_empty() {
            biblioteca::acciones::poner_favoritos(s, &ids, false);
            favoritas_al_dia(s);
        }
    }
    traer::guardar_las_que_faltan(s);
}

/// Cambia de golpe las veces que se han oído unas cuantas: de cada una, cuánto constaba y cuánto pasa a constar.
pub(crate) fn cambiar_cuentas(s: &mut State, cuales: Vec<(PathBuf, Cuenta, Cuenta)>) {
    if cuales.is_empty() {
        return;
    }
    let m = &mut s.musica;
    for (ruta, antes, ahora) in &cuales {
        let suya = m.indice.en(ruta).and_then(|i| m.fichas.get_mut(i));
        if let Some(c) = suya.filter(|c| (c.oida.veces, c.oida.ultima) == *antes) {
            let oida = &mut Arc::make_mut(c).oida;
            (oida.veces, oida.ultima) = *ahora;
        }
    }
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || {
        let _ = almacen.cambiar_oidas(&cuales).ha_fallado("música");
    });
}

/// Dice de unas canciones si son un audiolibro.
pub fn marcar_libro(s: &mut State, rutas: &[PathBuf], libro: bool) {
    let almacen = s.entorno.motores().store().clone();
    let mut cambian = Vec::new();
    for ruta in rutas {
        if let Some(c) = s
            .musica
            .indice
            .en(ruta)
            .and_then(|i| s.musica.fichas.get_mut(i))
            .map(Arc::make_mut)
        {
            c.oida.libro = Some(libro);
            cambian.push((ruta.clone(), c.oida.clone()));
        }
    }
    s.entorno.en_fila(move || {
        for (ruta, oida) in cambian {
            let _ = almacen.guardar_oida(&ruta, &oida).ha_fallado("música");
        }
    });
    reagrupar(s);
}

/// Con más canciones, se agrupan aparte.
const MUCHAS: usize = 2_000;

/// Han cambiado las canciones: se agrupan otra vez. Con miles tarda más que un fotograma y se hace aparte; mientras,
/// se ve lo de antes, que sigue hablando de las mismas.
pub(crate) fn reagrupar(s: &mut State) {
    // En la Biblioteca se llaman igual.
    crate::biblioteca::suyos::releer(s);
    if s.musica.fichas.len() <= MUCHAS {
        agrupar_ya(s);
        return;
    }
    let m = &mut s.musica;
    m.vuelta += 1;
    m.agrupando = true;
    m.agrupada = Some(Instant::now());
    let (vuelta, fichas, buzon) = (m.vuelta, m.fichas.clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let indice = tokio::task::spawn_blocking(move || Box::new(Indice::nuevo(&fichas)));
        if let Ok(indice) = indice.await {
            let noticia = traer::Noticia::Agrupadas(vuelta, indice);
            buzon.enviar(crate::runtime::Evento::Musica(noticia));
        }
    });
}

/// Sin esperar a nadie: con pocas, y en las escenas.
pub(crate) fn agrupar_ya(s: &mut State) {
    let indice = Indice::nuevo(&s.musica.fichas);
    agrupadas(s, indice);
}

/// Pone las canciones agrupadas, y la cola dice lo mismo que ellas.
fn agrupadas(s: &mut State, indice: Indice) {
    let m = &mut s.musica;
    m.vuelta += 1;
    m.agrupando = false;
    m.agrupada = Some(Instant::now());
    m.indice = Rc::new(indice);
    let (indice, fichas) = (m.indice.clone(), &m.fichas);
    m.cola.retocar(|t| {
        let suya = indice.en(&t.pieza.ruta).and_then(|i| fichas.get(i));
        if let Some(c) = suya
            && let Some(e) = &c.e
        {
            t.decir(&c.propio.sobre(e));
        }
    });
    let titulo = m.cola.actual().map(|t| (t.n, t.titulo.clone()));
    if let (Some(v), Some((n, titulo))) = (&mut s.viendo, titulo)
        && v.tema == Some(n)
    {
        v.titulo = titulo;
    }
}

/// Un archivo dice otra cosa: la biblioteca, y cómo es ahora, también.
pub(crate) fn mirar_otra_vez(s: &mut State, ruta: &Path, e: undaload_engines::musica::Etiquetas) {
    let e = undaload_engines::musica::Etiquetas { letra: None, ..e };
    let Some(i) = s.musica.indice.en(ruta) else {
        if let Some(c) = s.musica.suelta.as_mut().filter(|c| c.pieza.ruta == ruta) {
            c.e = Some(e);
        }
        return;
    };
    let Some(c) = s.musica.fichas.get_mut(i).map(Arc::make_mut) else {
        return;
    };
    if let Some(ahora) = Pieza::de(ruta, c.pieza.descarga.clone()) {
        c.pieza = Pieza {
            id: c.pieza.id,
            ..ahora
        };
    }
    c.e = Some(e.clone());
    let leida = [(c.pieza.clone(), e)];
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || {
        let _ = almacen.guardar_etiquetas(&leida).ha_fallado("música");
    });
}

/// Lo que cambia con lo que dice la persona de una canción sin tocar su archivo.
pub(crate) fn poner_propio(s: &mut State, cambios: Vec<(PathBuf, Cambios)>) {
    for (ruta, propio) in &cambios {
        if let Some(c) = s
            .musica
            .indice
            .en(ruta)
            .and_then(|i| s.musica.fichas.get_mut(i))
            .map(Arc::make_mut)
        {
            c.propio.clone_from(propio);
        }
    }
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.en_fila(move || {
        if almacen.guardar_propio(&cambios).ha_fallado("música") {
            let suya = cambios
                .into_iter()
                .next()
                .map_or(Sujeto::LaApp, |(ruta, _)| Sujeto::Archivo(ruta));
            let dicho = t!("No se ha podido guardar").to_owned();
            buzon.enviar(Evento::NoSePudo(suya, dicho));
        }
    });
    reagrupar(s);
}

/// El taller en el que se leen los archivos: el de lo que suena, o el que va sin prisa.
fn taller(s: &mut State, de_fondo: bool) -> Option<Taller> {
    let suyo = if de_fondo {
        &mut s.musica.de_fondo
    } else {
        &mut s.musica.taller
    };
    if suyo.is_none() {
        let limites = Limites {
            de_fondo,
            ..Limites::default()
        };
        *suyo = Some(Taller::nuevo(Lanzador::este().ok()?, limites));
    }
    suyo.clone()
}

/// Lo que hay delante se lleva las teclas: un desplegable, las etiquetas o una lista que se está escribiendo.
pub(crate) fn delante(s: &State) -> bool {
    let m = &s.musica;
    m.desplegado.is_some() || m.edicion.is_some() || m.vista.escribiendo.is_some()
}

/// Las flechas son de lo que se recorre con ellas si el teclado está ahí, y no del volumen ni del tiempo.
pub(crate) fn flechas_suyas(ev: &KeyEvent, tx: &Tx) -> bool {
    matches!(ev.key, Key::Up | Key::Down | Key::Left | Key::Right)
        && tx.focus_visible()
        && ["lineas", "panel-musica"]
            .iter()
            .any(|donde| tx.focus_within(donde))
}

pub(crate) fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    teclas::hacer(&TECLAS[..], &mut (), s, ev, tx)
}

textos! { /// Las de la música a toda ventana. Las demás son las de un vídeo.
pub(crate) const TECLAS: Vec<Tecla<()>> = vec![
    una("N", t!("Canción siguiente o anterior"), |(), s, _| {
        reproduccion::ver_siguiente(s);
    }),
    una("⇧N", t!("Canción siguiente o anterior"), |(), s, _| {
        anterior(s);
    }),
    una(
        "[",
        t!("Capítulo anterior o siguiente de un audiolibro"),
        |(), s, _| {
            saltar_capitulo(s, -1);
        },
    ),
    una(
        "]",
        t!("Capítulo anterior o siguiente de un audiolibro"),
        |(), s, _| {
            saltar_capitulo(s, 1);
        },
    ),
    una("Y", t!("Letra o cola de lo que suena"), |(), s, _| {
        poner_panel(s, Panel::Letra);
    }),
    una("Q", t!("Letra o cola de lo que suena"), |(), s, _| {
        poner_panel(s, Panel::Cola);
    }),
    una("U", t!("Aleatorio, repetir y favorita"), |(), s, _| {
        alternar_aleatorio(s);
    }),
    una("R", t!("Aleatorio, repetir y favorita"), |(), s, _| {
        alternar_repetir(s);
    }),
    una("B", t!("Aleatorio, repetir y favorita"), |(), s, _| {
        alternar_favorita_actual(s);
    }),
    una("I", t!("Etiquetas de lo que suena"), |(), s, _| {
        etiquetar::de_lo_que_suena(s);
    }),
    una("P", t!("En una ventana pequeña"), |(), s, tx| {
        alternar_ventanita(s, tx);
    }),
    // De un vídeo, y aquí no hay nada que mover.
    una("S", "", |(), _, _| {}),
    una("A", "", |(), _, _| {}),
    una("Z", "", |(), _, _| {}),
    una("X", "", |(), _, _| {}),
]; }

/// Cambia lo que hay al lado de la carátula.
pub fn poner_panel(s: &mut State, panel: Panel) {
    s.musica.panel = panel;
    s.musica.a_la_actual = true;
    preferir(s, |p| p.musica.panel = panel);
}

/// Abre o cierra un desplegable.
pub fn desplegar(s: &mut State, cual: Desplegado) {
    s.musica.desplegado = if s.musica.desplegado == Some(cual) {
        None
    } else {
        Some(cual)
    };
}

/// Escape: cierra lo desplegado. Dice si había algo.
pub(crate) fn escapar(s: &mut State) -> bool {
    s.musica.desplegado.take().is_some()
}

/// El segundo de verdad entre dos avisos del reproductor, según el reloj de la app.
fn segundo_fino(s: &mut State, ahora: f64) -> f64 {
    let Some(v) = &s.viendo else { return 0.0 };
    let t = v.ahora();
    let (sabido, cuando) = s.musica.ancla;
    if (t - sabido).abs() > 1e-6 || cuando <= 0.0 {
        s.musica.ancla = (t, ahora);
        return t;
    }
    if v.parado() || v.esperando || v.arrastre.is_some() {
        return t;
    }
    // Si dejan de llegar avisos, no se sigue solo para siempre.
    t + ((ahora - cuando).clamp(0.0, 2.5)) * v.velocidad()
}

/// Late con la app. Devuelve si hay que volver a montar la vista.
pub(crate) fn latir(s: &mut State, ahora: f64, visible: bool, tx: &mut Tx) -> bool {
    let mut cambio = ventanita::cuadrar(s);
    let visible = (visible || s.musica.ventanita.is_some()) && !s.musica.sin_mirar;
    encadenar::ajustar_cadencia(s, visible);
    traer::pedir_caratulas(s);
    if visible && std::mem::take(&mut s.musica.a_la_pestana) {
        let puesta = s.musica.vista.pestana.titulo();
        tx.scroll_into_view_in("pestanas-musica", format!("ficha-{puesta}"));
    }
    if !abierta(s) {
        return cambio;
    }
    let t = segundo_fino(s, ahora);
    let sonando = sonando(s);
    if visible {
        // La línea de la letra cambia en su momento, aunque nadie haya avisado.
        let (cambia, falta) = s.musica.letra.latir(t);
        cambio |= cambia;
        if cambia && let Some(i) = s.musica.letra.verso {
            // El verso que se canta, siempre a la vista. Si se está leyendo otra parte, no se quita.
            tx.scroll_center_unless_visible_in("letra", format!("verso-{i}"));
        }
        let de_nuevas = std::mem::take(&mut s.musica.a_la_actual);
        if de_nuevas && let Some(t) = s.musica.cola.actual() {
            tx.scroll_center_in("cola-grande", format!("en-cola-{}", t.n));
        }
        if de_nuevas && let Some(i) = s.musica.letra.verso {
            tx.scroll_center_in("letra", format!("verso-{i}"));
        }
        let capitulo = capitulo(s).map(|(i, _)| i);
        if let Some(i) = capitulo.filter(|_| de_nuevas || capitulo != s.musica.capitulo_a_la_vista)
        {
            tx.scroll_center_unless_visible_in("capitulos", format!("capitulo-{i}"));
        }
        s.musica.capitulo_a_la_vista = capitulo;
        if let Some(falta) = falta.filter(|_| sonando) {
            let velocidad = s
                .viendo
                .as_ref()
                .map_or(1.0, reproduccion::Viendo::velocidad);
            crate::reloj::Reloj::Capitulo.en(
                tx,
                Duration::from_secs_f64((falta / velocidad.max(0.1)).clamp(0.02, 5.0)),
            );
        }
        if let Some(Dormir::A(..)) = s.musica.dormir {
            crate::reloj::Reloj::Dormir.en(tx, Duration::from_secs(20));
        }
    }
    let se_ve_el_mar = visible && s.musica.a_la_vista() && s.flotante.is_none();
    let quieto = s.oceano.quieto.get();
    let onda = s.musica.onda.puesta();
    if se_ve_el_mar
        && s.musica
            .mar
            .avanzar(ahora, sonando.then(|| onda.map(|o| o.en(t))), quieto)
    {
        crate::reloj::Reloj::MarDeMusica.en(tx, s.oceano.sin_prisa().espera());
    }
    cambio
}

/// Lo que se abre con un clic en la biblioteca tiene que estar listo: ya se ha abierto y suena.
pub(crate) fn suena_esta(s: &State, ruta: &Path) -> bool {
    s.viendo
        .as_ref()
        .filter(|v| v.tema.is_some() && v.fase == Fase::Abierto)
        .is_some()
        && s.musica.cola.actual().is_some_and(|t| t.pieza.ruta == ruta)
}

/// Un campo de texto de la biblioteca con lo escrito.
fn escrito(campo: &TextEdit) -> String {
    campo.text.trim().to_owned()
}

#[cfg(test)]
mod tests;
