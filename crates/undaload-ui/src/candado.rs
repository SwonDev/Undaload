//! Lo de adultos y las búsquedas recientes, detrás de Touch ID o de la contraseña del Mac. Solo tapa lo que se ve
//! en Undaload: los archivos siguen en su carpeta como cualquier otro.
//!
//! Que algo se pueda enseñar ahora lo dice [`se_ensena`], y nadie más: la Biblioteca, la búsqueda, «Continuar»,
//! las descargas, la paleta, la barra de menús y el asistente preguntan aquí.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use undaload_sources::Category;

use crate::adultos;
use crate::biblioteca::{Ficha, Sitio};
use crate::continuar;
use crate::errores::Sujeto;
use crate::runtime::{self, Evento};
use crate::state::{Alta, Fila, Resultado, State, Tono};

/// Con la ventana sin verse este rato, se vuelve a cerrar.
const SIN_VERSE: Duration = Duration::from_secs(2 * 60);

/// Para qué se ha pedido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Para {
    /// Para ver lo que tapa.
    Ver,
    /// Para buscar lo que hay escrito, que es de adultos.
    Buscar,
    /// Para ir a la categoría de adultos.
    Categoria,
    /// Para ver los modelos de adultos.
    Modelos,
    /// Para dejar de pedirlo.
    Quitarlo,
}

/// Lo que contesta macOS a quien pregunta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dice {
    Es,
    /// Lo ha dejado o no ha acertado.
    No,
    /// Este Mac no tiene con qué preguntar.
    SinForma,
}

/// Quién pregunta: en la app, macOS; en las pruebas, nadie.
pub type Portero = Arc<dyn Fn(&'static str, Box<dyn Fn(Dice) + Send + Sync>) + Send + Sync>;

/// Cómo está.
#[derive(Clone)]
pub struct Candado {
    pub portero: Portero,
    abierto: bool,
    preguntando: bool,
    sin_verse: Option<Instant>,
}

impl Default for Candado {
    fn default() -> Self {
        Self {
            portero: Arc::new(|_, contesta| contesta(Dice::SinForma)),
            abierto: false,
            preguntando: false,
            sin_verse: None,
        }
    }
}

/// ¿Está tapado?
pub fn cerrado(s: &State) -> bool {
    s.preferencias.con_candado && !s.candado.abierto
}

textos! { /// Lo que se contesta a quien pide algo tapado.
pub const TAPADO: &str = t!("Eso está guardado con Touch ID: ábrelo tú en la app y vuelve a pedirlo"); }

/// ¿No se enseña ahora nada de adultos? Por el candado, o porque la persona ha elegido no verlo.
pub fn tapado(s: &State) -> bool {
    cerrado(s) || adultos::apagado(s)
}

/// Por qué no se enseña, dicho a quien lo pide.
pub fn por_que_no(s: &State) -> &'static str {
    if adultos::apagado(s) {
        *adultos::APAGADO
    } else {
        *TAPADO
    }
}

/// ¿Se puede enseñar ahora algo? `adulta` dice si es para adultos, y solo se pregunta si hoy no se enseña.
pub fn se_ensena(s: &State, adulta: impl FnOnce() -> bool) -> bool {
    !tapado(s) || !adulta()
}

/// ¿Es para adultos una descarga? Lo dice la persona y, si no, cómo se pidió, su nombre o su carpeta.
pub fn es_de_adultos(s: &State, f: &Fila) -> bool {
    let en_su_ruta = || {
        f.ruta
            .as_ref()
            .is_some_and(|r| continuar::identificar(Path::new(r)).es_adulta())
    };
    s.biblioteca
        .dicho_de_la_descarga(&f.id)
        .unwrap_or_else(|| continuar::es_adulta_la_fila(s, f) || en_su_ruta())
}

/// Lo pedido a Civitai solo lo tapa el candado: quien acaba de bajarlo tiene que ver por dónde va.
fn de_civitai_y_abierto(s: &State, clave: &str) -> bool {
    !cerrado(s) && continuar::se_pidio_a_civitai(s, clave)
}

pub fn deja_ver_la_fila(s: &State, f: &Fila) -> bool {
    de_civitai_y_abierto(s, &f.id) || se_ensena(s, || es_de_adultos(s, f))
}

pub fn deja_ver_la_ficha(s: &State, f: &Ficha) -> bool {
    se_ensena(s, || f.adulta || continuar::es_adulta_la_ficha(s, f, None))
}

/// Lo que de una búsqueda ha llegado y ahora no se enseña. Se queda guardado: al abrir el candado, sale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FueraDeLaVista {
    /// Lo de adultos de Civitai, por el candado.
    de_civitai: bool,
    /// Lo de adultos de los demás en una búsqueda de modelos, porque la persona ha elegido no verlo.
    de_los_demas: bool,
}

/// Qué se queda fuera en una búsqueda de esa categoría.
pub(crate) fn fuera_de_la_vista(s: &State, categoria: Option<Category>) -> FueraDeLaVista {
    FueraDeLaVista {
        de_civitai: cerrado(s),
        de_los_demas: categoria == Some(Category::Modelos) && tapado(s),
    }
}

impl FueraDeLaVista {
    fn esta(self, r: &Resultado) -> bool {
        if r.hit.procedencia.adulta {
            self.de_civitai
        } else {
            self.de_los_demas && r.hit.category == Category::Adult
        }
    }

    /// Lo que sí se enseña. Lo normal es que sea todo, y entonces no se copia nada.
    pub(crate) fn sin_ello(self, filas: &[Resultado]) -> Cow<'_, [Resultado]> {
        if filas.iter().any(|r| self.esta(r)) {
            Cow::Owned(filas.iter().filter(|r| !self.esta(r)).cloned().collect())
        } else {
            Cow::Borrowed(filas)
        }
    }
}

/// Lo de adultos de Civitai no mira cómo se quiere ver lo demás: solo lo tapa el candado. Se ha puesto su cuenta para eso.
pub fn deja_ver_lo_de_civitai(s: &State, adulta: bool) -> bool {
    !adulta || !cerrado(s)
}

/// ¿Se busca en Civitai, con la cuenta de la persona? Entonces se puede pedir lo de adultos con sus palabras.
fn es_en_civitai(s: &State, categoria: Option<Category>) -> bool {
    categoria == Some(Category::Modelos)
        && crate::cuentas::lista(s, undaload_sources::cuentas::Sitio::Civitai)
}

pub fn deja_ver_el_resultado(s: &State, r: &Resultado) -> bool {
    if r.hit.procedencia.adulta {
        return deja_ver_lo_de_civitai(s, true);
    }
    se_ensena(s, || {
        r.hit.category == Category::Adult
            || s.es_de_busqueda_de_adultos(&r.clave())
            || continuar::se_sabe_de_adultos(s, &r.clave())
            || continuar::identificar(Path::new(&r.hit.title)).es_adulta()
    })
}

/// ¿Y algo recién pedido, que aún no está en la lista?
pub fn deja_ver_el_alta(s: &State, clave: &str, alta: &Alta) -> bool {
    de_civitai_y_abierto(s, clave)
        || se_ensena(s, || {
            continuar::se_pidio_de_adultos(s, clave)
                || continuar::identificar(Path::new(&alta.titulo)).es_adulta()
        })
}

/// ¿Se puede buscar esto ahora?
pub fn deja_buscar(s: &State, categoria: Option<Category>, texto: &str) -> bool {
    if es_en_civitai(s, categoria) && !cerrado(s) {
        return true;
    }
    se_ensena(s, || adultos::lo_pide(texto, categoria))
}

/// Lo que consta de una descarga fuera de ella: lo que ha dicho la persona y si se pidió como de adultos.
pub(crate) type Consta = (Option<bool>, bool);

pub(crate) fn consta(s: &State, f: &Fila) -> Consta {
    (
        s.biblioteca.dicho_de_la_descarga(&f.id),
        continuar::se_pidio_de_adultos(s, &f.id),
    )
}

/// Las descargas que se pueden enseñar.
pub fn filas(s: &State) -> Vec<Fila> {
    sin_las_tapadas(s, s.filas())
}

pub(crate) fn sin_las_tapadas(s: &State, mut filas: Vec<Fila>) -> Vec<Fila> {
    if tapado(s) {
        filas.retain(|f| deja_ver_la_fila(s, f));
    }
    filas
}

/// Cómo se nombra una descarga donde tiene que salir aunque esté tapada.
pub fn titulo(s: &State, f: &Fila) -> String {
    if deja_ver_la_fila(s, f) {
        f.titulo()
    } else {
        t!("Una de tus descargas").to_owned()
    }
}

/// Lo mismo de algo recién pedido.
pub fn titulo_del_alta(s: &State, clave: &str, alta: &Alta) -> String {
    if deja_ver_el_alta(s, clave, alta) {
        alta.nombre()
    } else {
        t!("Una de tus descargas").to_owned()
    }
}

/// Pide a macOS que compruebe quién es.
pub fn pedir(s: &mut State, para: Para) {
    // Ninguna huella lo enseña si se ha elegido no verlo: se dice dónde se cambia.
    if adultos::apagado(s) && !matches!(para, Para::Ver | Para::Quitarlo) {
        return s.avisar(Tono::Mal(Sujeto::LaApp), *adultos::APAGADO);
    }
    if s.candado.preguntando || !s.preferencias.con_candado {
        return;
    }
    s.candado.preguntando = true;
    let motivo = match para {
        Para::Ver | Para::Buscar | Para::Categoria | Para::Modelos => {
            t!("enseñar tus búsquedas recientes y lo de adultos")
        }
        Para::Quitarlo => t!("dejar de pedírtelo"),
    };
    let (buzon, pulso) = (s.entorno.buzon(), s.entorno.pulso.clone());
    (s.candado.portero.clone())(
        motivo,
        Box::new(move |dice| {
            buzon.enviar(Evento::Candado(para, dice));
            pulso.notify_one();
        }),
    );
}

/// Lo pone, o pide permiso para quitarlo.
pub fn alternar(s: &mut State) {
    if s.preferencias.con_candado {
        return pedir(s, Para::Quitarlo);
    }
    runtime::preferir(s, |p| p.con_candado = true);
    cerrar(s);
}

pub(crate) fn contestado(s: &mut State, para: Para, dice: Dice) {
    s.candado.preguntando = false;
    match (dice, para) {
        (Dice::Es, Para::Ver | Para::Buscar | Para::Categoria | Para::Modelos) => {
            s.candado.abierto = true;
            s.candado.sin_verse = None;
            mezclar_lo_buscado(s);
            adultos::al_cambiar(s);
            match para {
                Para::Buscar => runtime::buscar(s),
                Para::Categoria => {
                    s.categoria = Some(Category::Adult);
                    s.abierto = s.abierto.take().filter(|_| s.busqueda.is_some());
                    runtime::repetir(s);
                }
                Para::Modelos => {
                    crate::explorar::elegir_clase(s, undaload_sources::explorar::Clase::Adultos);
                }
                Para::Ver | Para::Quitarlo => {}
            }
        }
        (Dice::Es, Para::Quitarlo) => {
            runtime::preferir(s, |p| p.con_candado = false);
            mezclar_lo_buscado(s);
            adultos::al_cambiar(s);
        }
        (Dice::No, _) => {}
        (Dice::SinForma, _) => sin_forma(s),
    }
}

/// Se dice cuando el Mac no tiene con qué preguntar quién es.
pub(crate) fn sin_forma(s: &mut State) {
    s.avisar(
        Tono::Mal(Sujeto::LaApp),
        t!("Este Mac no puede comprobar quién eres: ponle una contraseña en Ajustes del Sistema"),
    );
}

/// Lo tapa otra vez, y deja de enseñar lo que hubiera abierto.
pub fn cerrar(s: &mut State) {
    s.candado.abierto = false;
    s.candado.sin_verse = None;
    // Volver atrás no puede enseñar lo que se tapa.
    s.donde.olvidar();
    s.biblioteca
        .vueltas
        .retain(|v| !matches!(v, crate::biblioteca::acciones::Vuelta::Recientes(_)));
    recoger(s);
    adultos::al_cambiar(s);
}

/// Deja de enseñar lo de adultos que hubiera abierto.
pub(crate) fn recoger(s: &mut State) {
    s.hojeo.olvidar_callados();
    let mut algo = recoger_la_biblioteca(s);
    algo |= recoger_la_busqueda(s);
    let abierta = s.descarga_abierta.as_ref().and_then(|id| s.fila_por_id(id));
    if abierta.is_some_and(|f| !deja_ver_la_fila(s, &f)) {
        s.descarga_abierta = None;
        algo = true;
    }
    algo |= recoger_lo_que_se_ve(s);
    // Un cuadro puede llevar el nombre de lo que había detrás.
    if algo {
        s.dialogo = None;
    }
}

/// Lo de adultos de una búsqueda en «Todo» vuelve a su sitio entre lo demás, si se eligió así.
pub(crate) fn mezclar_lo_buscado(s: &mut State) {
    let sin_adultos = s.busqueda.as_ref().is_some_and(|b| b.sin_adultos);
    let mezcla = adultos::se_mezcla(
        s,
        s.busqueda.as_ref().and_then(|b| b.categoria),
        sin_adultos,
    );
    let fuera = fuera_de_la_vista(s, s.busqueda.as_ref().and_then(|b| b.categoria));
    if let Some(b) = &mut s.busqueda
        && (b.con_adultos, b.fuera_de_la_vista) != (mezcla, fuera)
    {
        (b.con_adultos, b.fuera_de_la_vista) = (mezcla, fuera);
        s.reordenar();
    }
}

fn recoger_la_biblioteca(s: &mut State) -> bool {
    s.biblioteca.con_nombres = false;
    // Lo elegido que deja de verse no puede seguir elegido: se movería o se tiraría sin saberlo.
    let elegidos = s.biblioteca.elegidos();
    let suyo = |id: &i64| s.biblioteca.ficha(*id).is_some_and(|f| f.adulta);
    if elegidos.iter().any(suyo) {
        s.biblioteca.elegidas.clear();
    }
    if s.biblioteca.sitio != Sitio::Adultos {
        // En otro sitio puede estar abierta la de algo suyo: mezclada, en los favoritos o en una colección.
        let abierta = s.biblioteca.abierta.as_ref();
        let ids = abierta
            .and_then(|c| s.biblioteca.de_clave(c))
            .map(|e| e.ids);
        let suya = ids
            .iter()
            .flatten()
            .filter_map(|id| s.biblioteca.ficha(*id));
        if !suya.into_iter().any(|f| f.adulta) {
            return false;
        }
    }
    s.biblioteca.elegidas.clear();
    if adultos::apagado(s) {
        s.biblioteca.sitio = Sitio::Todo;
        s.biblioteca.dentro = None;
    }
    s.biblioteca.abierta.take().is_some()
}

/// La categoría, lo buscado y la ficha abierta.
fn recoger_la_busqueda(s: &mut State) -> bool {
    let en_su_categoria = s.categoria.take_if(|c| *c == Category::Adult).is_some();
    let buscado = s
        .busqueda
        .as_ref()
        .is_some_and(|b| !deja_buscar(s, b.categoria, &b.texto));
    let abierto = s
        .abierto
        .as_ref()
        .is_some_and(|r| !deja_ver_el_resultado(s, r));
    if buscado || en_su_categoria {
        s.busqueda = None;
        s.resultados.clear();
        s.entera = None;
        s.consulta = rune::TextEdit::default();
    }
    if buscado || en_su_categoria || abierto {
        s.abierto = None;
    }
    // De una búsqueda corriente se va lo de adultos, y lo demás se queda.
    let habia = s.resultados.len();
    let fuera = fuera_de_la_vista(s, s.busqueda.as_ref().and_then(|b| b.categoria));
    let mut iba = false;
    if let Some(b) = &mut s.busqueda {
        iba = std::mem::take(&mut b.con_adultos) | (b.fuera_de_la_vista != fuera);
        b.fuera_de_la_vista = fuera;
        if b.categoria != Some(Category::Adult) {
            s.resultados
                .retain(|r| r.hit.category != Category::Adult && !fuera.esta(r));
        }
    }
    let mezclado = s.resultados.len() != habia;
    if mezclado {
        s.reagrupar();
    }
    // Con muchos se ordena aparte: lo que venga de camino se pidió con ellos dentro y ya no vale.
    if mezclado || iba {
        s.reordenar();
    }
    buscado || en_su_categoria || abierto || mezclado
}

/// Lo que se está viendo, leyendo u oyendo, en esta ventana o en otra.
fn recoger_lo_que_se_ve(s: &mut State) -> bool {
    let tapado = |s: &State, id: &str, ruta: &Path| continuar::es_adulta(s, id, ruta);
    let mut algo = false;
    if let Some(v) = &s.viendo
        && tapado(s, &v.id, &v.ruta)
    {
        if v.es_musica() {
            crate::musica::cerrar(s);
        } else {
            crate::reproduccion::cerrar(s);
        }
        s.flotante = None;
        algo = true;
    }
    let otras: Vec<String> = s
        .cine
        .otras
        .iter()
        .filter_map(crate::reproduccion::otras::Otra::viendo)
        .filter(|v| tapado(s, &v.id, &v.ruta))
        .map(|v| v.id.clone())
        .collect();
    for id in otras {
        crate::reproduccion::soltar(s, &id);
        algo = true;
    }
    let leyendo = s.visor.abierto.as_ref().is_some_and(|a| {
        let ruta = a.pase.hermanos.get(a.pase.puesto).cloned();
        tapado(
            s,
            a.pase.descarga.as_deref().unwrap_or_default(),
            &ruta.unwrap_or_else(|| a.pase.titulo.clone().into()),
        )
    });
    if leyendo {
        crate::visor::cerrar(s);
        algo = true;
    }
    algo |= crate::visor::otras::cerrar_los_que(s, |s, pase| {
        tapado(s, pase.descarga.as_deref().unwrap_or_default(), pase.ruta())
    });
    algo
}

/// ¿Se está viendo algo en una ventana suya, aunque la principal no se vea? Quien lo mira está delante.
fn en_otra_ventana(s: &State) -> bool {
    let en_marcha = |v: &crate::reproduccion::Viendo| !v.es_musica() && !v.parado();
    s.flotante.is_some() && s.viendo.as_ref().is_some_and(en_marcha)
        || s.cine
            .otras
            .iter()
            .filter_map(crate::reproduccion::otras::Otra::viendo)
            .any(en_marcha)
        || crate::navegador::puente::delante(s)
}

/// Como si la ventana llevara ya su rato sin verse.
#[cfg(test)]
pub(crate) fn pasa_el_rato(s: &mut State) {
    s.candado.sin_verse = Instant::now().checked_sub(SIN_VERSE);
}

/// Lo cierra cuando la ventana lleva un rato sin verse. Dice si ha cambiado algo.
pub(crate) fn latir(s: &mut State, ahora: Instant, visible: bool) -> bool {
    if !s.preferencias.con_candado || !s.candado.abierto {
        return false;
    }
    if visible || en_otra_ventana(s) {
        s.candado.sin_verse = None;
        return false;
    }
    let desde = *s.candado.sin_verse.get_or_insert(ahora);
    if ahora.saturating_duration_since(desde) < SIN_VERSE {
        return false;
    }
    cerrar(s);
    true
}

pub(crate) mod mac {
    use rune_objc::foundation::NSString;
    use rune_objc::{AnyObject, BOOL, RcBlock, Retained, class, from_objc_bool, msg_send};

    use super::Dice;

    /// `LAPolicyDeviceOwnerAuthentication`: Touch ID o el Apple Watch y, si no hay o falla, la contraseña.
    const EL_DUENO: isize = 2;

    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}

    /// Pregunta sin esperar. `motivo` acaba la frase «Undaload quiere…».
    pub fn preguntar(motivo: &'static str, contesta: Box<dyn Fn(Dice) + Send + Sync>) {
        let motivo = NSString::from_str(motivo);
        // SAFETY: `LAContext` se crea aquí y la contestación lo retiene hasta que llega; el bloque es `Send` y
        // `Sync`, que es lo que hace falta para que macOS lo llame desde otro hilo.
        unsafe {
            let nuevo: *mut AnyObject = msg_send![class!(LAContext), new];
            let Some(contexto) = Retained::from_retained(nuevo) else {
                return contesta(Dice::SinForma);
            };
            let nada = std::ptr::null_mut::<*mut AnyObject>();
            let puede: BOOL =
                msg_send![contexto.as_ptr(), canEvaluatePolicy: EL_DUENO, error: nada];
            if !from_objc_bool(puede) {
                return contesta(Dice::SinForma);
            }
            let suyo = contexto.clone();
            let bloque = RcBlock::new(move |bien: BOOL, _: *mut AnyObject| {
                let _vive = &suyo;
                contesta(if from_objc_bool(bien) {
                    Dice::Es
                } else {
                    Dice::No
                });
            });
            let () = msg_send![
                contexto.as_ptr(),
                evaluatePolicy: EL_DUENO,
                localizedReason: motivo.as_objc_ptr(),
                reply: &*bloque
            ];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(dice: Dice) -> State {
        let mut s = State::default();
        s.preferencias.con_candado = true;
        s.candado.portero = Arc::new(move |_, contesta| contesta(dice.clone()));
        s
    }

    #[test]
    fn solo_se_abre_y_se_quita_si_es_la_persona() {
        for (dice, abre) in [(Dice::Es, true), (Dice::No, false), (Dice::SinForma, false)] {
            let mut s = con(dice.clone());
            assert!(cerrado(&s));
            contestado(&mut s, Para::Ver, dice.clone());
            assert_eq!(cerrado(&s), !abre, "{dice:?}");
            let mut s = con(dice.clone());
            alternar(&mut s);
            assert!(s.preferencias.con_candado, "se pregunta antes");
            contestado(&mut s, Para::Quitarlo, dice);
            assert_eq!(s.preferencias.con_candado, !abre);
        }
    }

    #[test]
    fn sin_verse_un_rato_se_cierra_y_por_un_momento_no() {
        let mut s = con(Dice::Es);
        contestado(&mut s, Para::Ver, Dice::Es);
        let hoy = Instant::now();
        assert!(!latir(&mut s, hoy, false));
        assert!(!latir(&mut s, hoy + SIN_VERSE / 2, true));
        assert!(!latir(&mut s, hoy + SIN_VERSE, false), "vuelve a contar");
        assert!(latir(&mut s, hoy + SIN_VERSE * 2, false) && cerrado(&s));
    }

    use crate::escenas::ESCENAS;

    fn escena(cual: &str) -> State {
        let mut s = State::default();
        let suya = ESCENAS.iter().find(|e| e.0 == cual).expect("la escena");
        (suya.1)(&mut s);
        s
    }

    fn abierto(s: &mut State) {
        s.preferencias.con_candado = true;
        s.candado.abierto = true;
    }

    /// Lo que se queda a la vista al irse: es por lo que se cierra solo.
    #[test]
    fn al_cerrarse_se_van_la_categoria_lo_buscado_y_la_ficha_abierta() {
        let mut s = escena("detalle");
        abierto(&mut s);
        assert!(s.busqueda.is_some() && s.abierto.is_some());
        // Una búsqueda corriente se queda como estaba.
        cerrar(&mut s);
        assert!(s.busqueda.is_some() && s.abierto.is_some() && !s.resultados.is_empty());
        abierto(&mut s);
        s.categoria = Some(Category::Adult);
        if let Some(b) = &mut s.busqueda {
            b.categoria = Some(Category::Adult);
        }
        cerrar(&mut s);
        assert!(s.categoria.is_none() && s.busqueda.is_none() && s.abierto.is_none());
        assert!(s.resultados.is_empty() && s.consulta.text.is_empty());
        // Solo la categoría, sin haber buscado nada.
        let mut s = State::default();
        abierto(&mut s);
        s.categoria = Some(Category::Adult);
        cerrar(&mut s);
        assert!(s.categoria.is_none());
    }

    /// Una búsqueda en «Todo» con dos resultados: uno es de adultos.
    fn revuelta() -> State {
        let mut s = State::default();
        s.entorno.infra.privada(true);
        s.preferencias.privada = true;
        runtime::lanzar(&mut s, "sintel", crate::consultor::Filtros::default());
        let de = |titulo, categoria| {
            let fuente = undaload_sources::SourceKind::OTRA_DE_MUESTRA;
            crate::escenas::resultado(titulo, fuente, categoria, 1, 9)
        };
        s.busqueda.as_mut().expect("búsqueda").brutos = vec![
            de("Sintel 2010", Category::Movies),
            de("Sintel, una parodia", Category::Adult),
        ];
        s.reordenar();
        s
    }

    #[test]
    fn el_candado_quita_lo_mezclado_y_al_abrirlo_vuelve_a_su_sitio() {
        let mut s = revuelta();
        assert_eq!(s.resultados.len(), 1);
        assert_eq!(s.busqueda.as_ref().map(|b| b.de_adultos), Some(1));
        adultos::elegir(&mut s, adultos::Adultos::ConLoDemas);
        assert_eq!(s.resultados.len(), 2, "al elegirlo se ve en el acto");
        abierto(&mut s);
        s.abierto = s.resultados.last().cloned();
        cerrar(&mut s);
        assert!(s.busqueda.is_some(), "la búsqueda no era de eso");
        assert_eq!(s.resultados.len(), 1);
        assert!(s.abierto.is_none());
        contestado(&mut s, Para::Ver, Dice::Es);
        assert_eq!(s.resultados.len(), 2);
        adultos::elegir(&mut s, adultos::Adultos::NoEnsenarlo);
        assert_eq!(s.resultados.len(), 1);
        // Aquí ninguna huella sirve: se dice dónde se cambia y no se pregunta.
        pedir(&mut s, Para::Categoria);
        assert!(!s.candado.preguntando);
        assert_eq!(s.aviso.as_ref().expect("aviso").texto, *adultos::APAGADO);
    }

    /// Con miles se ordena en otro hilo, y puede acabar con el candado ya echado.
    #[test]
    fn lo_que_se_estaba_ordenando_al_echarlo_no_vuelve_a_meterlo() {
        let mut s = revuelta();
        adultos::elegir(&mut s, adultos::Adultos::ConLoDemas);
        s.preferencias.con_candado = true;
        s.resultados.clear();
        let criterio = s.criterio;
        cerrar(&mut s);
        assert_ne!(s.criterio, criterio, "lo pedido antes ya no vale");
        assert!(
            s.resultados
                .iter()
                .all(|r| r.hit.category != Category::Adult)
        );
    }

    /// Lo de adultos de Civitai no depende de cómo se quiera ver lo demás. El candado sí lo tapa, y al abrirlo vuelve.
    #[test]
    fn lo_de_civitai_solo_lo_tapa_el_candado() {
        let modelo = |titulo: &str, fuente, adulta| {
            let mut r = crate::escenas::resultado(titulo, fuente, Category::Modelos, 1, 1);
            r.hit.procedencia.adulta = adulta;
            r
        };
        let mut de_otro = modelo(
            "Faro tres",
            undaload_sources::SourceKind::HuggingFace,
            false,
        );
        de_otro.hit.category = Category::Adult;
        let civitai = undaload_sources::SourceKind::Civitai;
        let mut s = State {
            categoria: Some(Category::Modelos),
            busqueda: Some(crate::state::Busqueda {
                texto: "faro".to_owned(),
                categoria: Some(Category::Modelos),
                brutos: vec![
                    modelo("Faro uno", civitai, false),
                    modelo("Faro dos", civitai, true),
                    de_otro,
                ],
                ..Default::default()
            }),
            ..State::default()
        };
        s.reordenar();
        let salen = |s: &State| {
            let mut t: Vec<_> = s.resultados.iter().map(|r| r.hit.title.clone()).collect();
            t.sort();
            t
        };
        for modo in [
            adultos::Adultos::NoEnsenarlo,
            adultos::Adultos::EnSuSeccion,
            adultos::Adultos::ConLoDemas,
        ] {
            adultos::elegir(&mut s, modo);
            assert_eq!(salen(&s), ["Faro dos", "Faro uno"], "{modo:?}");
            let suyo = s.resultados.iter().find(|r| r.hit.procedencia.adulta);
            assert!(deja_ver_el_resultado(&s, suyo.expect("el de adultos")));
        }
        s.preferencias.con_candado = true;
        s.abierto = s
            .resultados
            .iter()
            .find(|r| r.hit.procedencia.adulta)
            .cloned();
        cerrar(&mut s);
        assert_eq!(salen(&s), ["Faro uno"]);
        assert!(s.abierto.is_none() && s.busqueda.is_some());
        contestado(&mut s, Para::Ver, Dice::Es);
        assert_eq!(salen(&s), ["Faro dos", "Faro uno"]);
    }

    /// Lo que se baja de Civitai se ve en Descargas se enseñe como se enseñe lo demás. El candado sí lo tapa.
    #[test]
    fn lo_bajado_de_civitai_se_ve_en_descargas() {
        let mut s = escena("descargas");
        let id = s.filas()[0].id.clone();
        let se_ve = |s: &State| {
            let en_la_lista = filas(s).iter().any(|f| f.id == id);
            assert_eq!(
                en_la_lista,
                deja_ver_la_fila(s, &s.fila_por_id(&id).expect("fila"))
            );
            en_la_lista
        };
        s.preferencias.adultos = adultos::Adultos::NoEnsenarlo;
        continuar::marcar_adulta(&mut s, "lo pedido");
        continuar::aceptada(&mut s, "lo pedido", &id);
        assert!(!se_ve(&s), "lo de los demás no se enseña");
        continuar::marcar_de_civitai(&mut s, "lo de civitai");
        assert!(deja_ver_el_alta(&s, "lo de civitai", &Alta::default()));
        continuar::aceptada(&mut s, "lo de civitai", &id);
        assert!(se_ve(&s));
        assert!(
            continuar::se_pidio_de_adultos(&s, &id),
            "y sigue siendo de adultos"
        );
        for modo in adultos::Adultos::TODOS {
            s.preferencias.adultos = modo;
            assert!(se_ve(&s), "{modo:?}");
        }
        s.preferencias.con_candado = true;
        assert!(!se_ve(&s));
        assert!(!deja_ver_el_alta(&s, "lo de civitai", &Alta::default()));
        continuar::al_quitar(&mut s, &id);
        assert!(!continuar::se_pidio_a_civitai(&s, &id));
    }

    /// Con su cuenta se busca en modelos lo que sea, también si se ha elegido no ver lo de adultos.
    #[test]
    fn buscar_modelos_con_su_cuenta_solo_lo_para_el_candado() {
        let mut s = State::default();
        s.preferencias.adultos = adultos::Adultos::NoEnsenarlo;
        let pide = |s: &State, c| deja_buscar(s, c, "porno");
        assert!(!pide(&s, Some(Category::Modelos)), "sin cuenta");
        s.preferencias.cuentas.insert(
            undaload_sources::cuentas::Sitio::Civitai.id().to_owned(),
            "ola".to_owned(),
        );
        assert!(pide(&s, Some(Category::Modelos)));
        assert!(!pide(&s, None) && !pide(&s, Some(Category::Adult)));
        s.preferencias.con_candado = true;
        assert!(!pide(&s, Some(Category::Modelos)));
    }

    #[test]
    fn lo_que_ha_salido_sin_pedirlo_se_ve_de_una_pulsacion() {
        let mut s = revuelta();
        crate::mas::ver_los_de_adultos(&mut s);
        assert_eq!(s.categoria, Some(Category::Adult));
        let b = s.busqueda.as_ref().expect("la misma búsqueda");
        assert_eq!((b.texto.as_str(), b.categoria), ("sintel", s.categoria));
        assert_eq!(
            s.resultados.len(),
            1,
            "sin esperar a que contesten otra vez"
        );
        assert!(crate::embudo::de(b).cuentas().all(|(_, c)| c.cuadra()));
    }

    #[test]
    fn al_cerrarse_deja_de_verse_de_leerse_y_de_oirse() {
        for (cual, se_ve) in [
            (
                "reproductor",
                (|s| s.viendo.is_some()) as fn(&State) -> bool,
            ),
            ("flotante", |s| s.viendo.is_some() || s.flotante.is_some()),
            ("musica-entera", |s| s.viendo.is_some()),
            ("visor-comic", |s| s.visor.abierto.is_some()),
        ] {
            let mut s = escena(cual);
            abierto(&mut s);
            assert!(se_ve(&s), "{cual}");
            cerrar(&mut s);
            assert!(se_ve(&s), "{cual}: lo que no es de adultos sigue");
            abierto(&mut s);
            let ids = [
                s.viendo.as_ref().map(|v| v.id.clone()),
                s.visor
                    .abierto
                    .as_ref()
                    .map(|a| a.pase.descarga.clone().unwrap_or_default()),
            ];
            for id in ids.into_iter().flatten() {
                continuar::marcar_adulta(&mut s, &id);
            }
            cerrar(&mut s);
            assert!(!se_ve(&s), "{cual}");
        }
    }

    #[test]
    fn echado_no_se_busca_ni_se_entra_en_su_categoria_sin_abrirlo() {
        let mut s = con(Dice::Es);
        s.entorno = crate::runtime::Entorno::aislado();
        s.categoria = Some(Category::Adult);
        assert!(runtime::lanzar(&mut s, "algo", Default::default()).is_none());
        assert!(s.categoria.is_none() && s.busqueda.is_none());
        s.consulta = rune::TextEdit::new("videos porno");
        assert!(undaload_sources::rank::pide_adultos(&s.consulta.text));
        runtime::buscar(&mut s);
        assert!(s.busqueda.is_none() && s.candado.preguntando);
        contestado(&mut s, Para::Buscar, Dice::Es);
        assert!(s.busqueda.is_some(), "se busca en cuanto se abre");
        // Lo demás se busca como siempre.
        let mut s = con(Dice::No);
        s.entorno = crate::runtime::Entorno::aislado();
        assert!(runtime::lanzar(&mut s, "Metropolis", Default::default()).is_some());
    }

    #[test]
    fn echado_las_descargas_de_adultos_no_salen_ni_se_nombran() {
        let mut s = escena("descargas");
        let todas = s.filas();
        let suya = todas[0].clone();
        continuar::marcar_adulta(&mut s, &suya.id);
        assert_eq!(filas(&s).len(), todas.len(), "sin candado, como siempre");
        s.preferencias.con_candado = true;
        assert!(filas(&s).iter().all(|f| f.id != suya.id));
        assert_eq!(filas(&s).len(), todas.len() - 1);
        assert_ne!(titulo(&s, &suya), suya.titulo());
        // Tampoco le llega al asistente al preguntarle, ni se propone para hacer sitio.
        s.entorno = crate::runtime::Entorno::aislado();
        s.borrador = rune::TextEdit::new("¿qué tengo?");
        runtime::preguntar(&mut s);
        assert!(!s.preguntado.descargas.is_empty());
        assert!(s.preguntado.descargas.iter().all(|(id, _)| *id != suya.id));
        s.candado.abierto = true;
        assert_eq!(titulo(&s, &suya), suya.titulo());
        s.descarga_abierta = Some(suya.id);
        cerrar(&mut s);
        assert!(s.descarga_abierta.is_none());
    }
}
