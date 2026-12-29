//! Averigua qué es cada obra de la Biblioteca: primero en la ficha que ya hay junto a sus archivos y después, si se
//! deja, en las públicas. De una en una y despacio, empezando por lo que se está viendo; lo que se sabe no se vuelve
//! a preguntar.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use undaload_engines::biblioteca::nfo::{self, De, Nfo};
use undaload_engines::fallos::Diciendo as _;
use undaload_engines::store::Apuntada;
use undaload_sources::fichas::detalle::{
    self, Candidata, Dato, Detalle, Fuente, Hallada, Que, Quien,
};

use super::obras::{Averiguada, Saber, se_pregunta};
use super::obrero::Obrero;
use super::{Biblioteca, Clase, Noticia, Sitio, cambios};
use crate::consultor::ahora;
use crate::formato;
use crate::runtime::Evento;
use crate::state::State;

/// Una serie en emisión cambia cada semana; lo demás, casi nunca. Lo que no se encontró, dentro de un mes.
const DE_LO_QUE_SIGUE: i64 = 3 * 24 * 60 * 60;
const DE_LO_DEMAS: i64 = 180 * 24 * 60 * 60;
const DE_LO_QUE_NO_ESTA: i64 = 30 * 24 * 60 * 60;
/// Entre una obra y la siguiente: nadie tiene que notar que se pregunta por una biblioteca entera.
const DESCANSO: Duration = Duration::from_millis(1_500);
const PLAZO: Duration = Duration::from_secs(25);
const PLAZO_TOR: Duration = Duration::from_secs(60);
/// Cada cuántas nuevas se vuelve a juntar todo: una ficha puede decir que dos obras son la misma.
const TANDA: usize = 20;
/// De lo que se enseña, por cuántas se empieza. Las demás van después, por su orden en el índice.
const A_LA_VISTA: usize = 500;

/// Veces que se pregunta lo que la persona busca en un cuadro: unos cinco minutos.
const INSISTE: u32 = 14;

/// Cuándo se vuelve a preguntar por una que no se ha podido saber: a los cinco minutos, a la hora y, desde ahí, cada día.
const OTRA_VEZ: [i64; 3] = [5 * 60, 60 * 60, 24 * 60 * 60];
/// Fallos seguidos que ya no son de una obra: se deja descansar a todas.
const SEGUIDOS: u32 = 3;

/// Entre cuáles se busca: el título, y si es de una serie.
pub type Pedido = (String, bool);

/// Lo que se lleva entre manos.
#[derive(Debug, Default)]
pub struct Averiguando {
    /// Cuántas veces se ha olvidado todo: lo que se preguntó antes de la última ya no vale.
    vuelta: u64,
    /// Por la que se está preguntando.
    ahora: Option<String>,
    /// Las que ya han tenido respuesta entera en esta sesión, también que no están: no se insiste.
    hechas: HashSet<String>,
    /// Las que no: hasta cuándo se dejan y cuántas veces van.
    esperan: HashMap<String, (i64, usize)>,
    /// Fallos seguidos, y hasta cuándo no se pregunta por ninguna.
    seguidos: u32,
    descansa: i64,
    /// Cuándo hay quien avise de que toca volver.
    avisara: Option<i64>,
    /// Las que solo se han mirado aquí, porque no había red: cuando la haya, se pregunta.
    solo_aqui: HashSet<String>,
    /// Las que han llegado desde la última vez que se juntó todo.
    nuevas: usize,
    /// Entre las que hay que elegir, de la obra que se está corrigiendo.
    pub candidatas: Option<(Pedido, Result<Vec<Candidata>, String>)>,
    /// Cuántas búsquedas se han hecho en un cuadro: solo vale lo que llega de la última.
    buscadas: Arc<AtomicU64>,
}

impl Averiguando {
    /// Se vuelve a preguntar por ella aunque antes fallara.
    pub(super) fn fallo_olvidado(&mut self, clave: &str) {
        self.hechas.remove(clave);
        self.solo_aqui.remove(clave);
        self.esperan.remove(clave);
        // Lo pide la persona: no espera a que descansen las demás.
        (self.seguidos, self.descansa) = (0, 0);
    }

    /// Esa no se ha podido saber, o ha llegado a medias: se deja para luego.
    fn para_luego(&mut self, clave: &str, ahora: i64) {
        let (hasta, van) = self.esperan.entry(clave.to_owned()).or_default();
        *hasta = ahora + OTRA_VEZ[(*van).min(OTRA_VEZ.len() - 1)];
        *van += 1;
    }

    /// Han fallado varias seguidas: no es de esas obras, y preguntar por las demás solo gastaría.
    fn ha_fallado(&mut self, ahora: i64) {
        self.seguidos += 1;
        if self.seguidos >= SEGUIDOS {
            self.descansa = ahora + OTRA_VEZ[0];
        }
    }

    /// Cuándo hay algo que volver a preguntar.
    fn cuando(&self) -> Option<i64> {
        let suyas = self.esperan.values().map(|(hasta, _)| *hasta);
        let primera = suyas.min()?;
        Some(primera.max(self.descansa))
    }
}

/// Deja a alguien encargado de avisar cuando toque volver a preguntar, si no lo hay ya para antes: mientras, no se mira nada.
fn avisar_luego(s: &mut State) {
    let a = &mut s.biblioteca.averiguando;
    let antes = |c: &i64| a.avisara.is_none_or(|ya| *c < ya);
    let Some(cuando) = a.cuando().filter(antes) else {
        return;
    };
    a.avisara = Some(cuando);
    let espera = u64::try_from(cuando - ahora()).unwrap_or(0).max(1);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        tokio::time::sleep(Duration::from_secs(espera)).await;
        buzon.enviar(Evento::Biblioteca(Noticia::OtraVez));
    });
}

/// Toca volver a preguntar por lo que no se pudo saber.
pub(super) fn otra_vez(s: &mut State) {
    let ahora = ahora();
    let a = &mut s.biblioteca.averiguando;
    a.avisara = a.avisara.filter(|cuando| *cuando > ahora);
    seguir(s);
}

/// Lo que ha llegado de una obra.
pub struct Llegada {
    vuelta: u64,
    clave: String,
    /// Cuál había elegido la persona al preguntar.
    elegida: Option<String>,
    /// Se ha preguntado fuera, y no solo mirado aquí.
    fuera: bool,
    fin: Result<Averiguada, String>,
}

#[cfg(test)]
impl Llegada {
    /// Una ficha cualquiera de esa obra, como si se acabara de preguntar por la elegida.
    pub(super) fn de_muestra(s: &State, clave: &str, elegida: Option<&str>) -> Self {
        Self {
            vuelta: s.biblioteca.averiguando.vuelta,
            clave: clave.to_owned(),
            elegida: elegida.map(str::to_owned),
            fuera: true,
            fin: Ok(Averiguada::Una(Arc::new(Detalle::default()))),
        }
    }
}

/// Pregunta por la siguiente, si no se está preguntando ya por otra.
pub fn seguir(s: &mut State) {
    let a = &s.biblioteca.averiguando;
    if a.ahora.is_some() || !s.biblioteca.cargada {
        return;
    }
    if a.descansa > ahora() {
        juntar_lo_nuevo(s);
        return avisar_luego(s);
    }
    let hay_red = se_puede(s);
    // De lo que está en un servidor de casa se le pregunta a él, y a nadie más.
    let sale =
        |f: &super::Ficha| hay_red && !f.de_servidor() && (sale_sola(s, f) || la_eligio(s, f));
    let Some((clave, archivo, nombre, año, que, red)) = siguiente(&s.biblioteca, ahora(), sale)
    else {
        juntar_lo_nuevo(s);
        return avisar_luego(s);
    };
    let elegida = s
        .biblioteca
        .saber
        .apuntadas
        .get(&clave)
        .and_then(|a| a.elegida.clone());
    let pedida = elegida.clone();
    s.biblioteca.averiguando.ahora = Some(clave.clone());
    let vuelta = s.biblioteca.averiguando.vuelta;
    let privada = s.preferencias.privada;
    let (infra, buzon, motores) = (s.entorno.infra(), s.entorno.buzon(), s.entorno.motores());
    let de_servidor = undaload_engines::servidores::es_de_servidor(&archivo);
    s.entorno.lanzar(async move {
        let suya = if de_servidor {
            motores.ficha_de_servidor(&archivo).await.ok()
        } else {
            tokio::task::spawn_blocking(move || match que {
                Que::Serie => nfo::de_serie(&archivo),
                Que::Pelicula => nfo::de_pelicula(&archivo),
            })
            .await
            .ok()
            .flatten()
        };
        let fin = if red {
            let publica = async {
                let red = infra
                    .transporte_de_obras()
                    .ok_or(t!("la búsqueda privada no está lista"))?;
                let plazo = plazo(privada);
                let pregunta = async {
                    match elegida {
                        Some(id) => detalle::por_id(red.as_ref(), &id, que)
                            .await
                            .map(|d| Hallada::Una(Box::new(d))),
                        None => detalle::averiguar(red.as_ref(), &nombre, año, que).await,
                    }
                };
                tokio::time::timeout(plazo, pregunta)
                    .await
                    .diciendo("fichas", t!("no contesta a tiempo"))?
            };
            publica.await
        } else {
            Ok(Hallada::Ninguna)
        };
        let fin = match (suya, fin) {
            (Some(n), Ok(Hallada::Una(d))) => Ok(Averiguada::Una(Arc::new(con_la_suya(*d, n)))),
            (Some(n), _) => {
                let mut suya = de_nfo(&clave, n);
                if de_servidor {
                    let que = std::mem::take(&mut suya.fuentes[0].que);
                    let casa = t!("Tu servidor de casa");
                    suya.fuentes = vec![Fuente::nueva(casa, String::new(), que)];
                }
                Ok(Averiguada::Una(Arc::new(suya)))
            }
            (None, fin) => fin.map(Averiguada::from),
        };
        if red {
            tokio::time::sleep(DESCANSO).await;
        }
        buzon.enviar(Evento::Biblioteca(Noticia::Obra(Box::new(Llegada {
            vuelta,
            clave,
            elegida: pedida,
            fuera: red,
            fin,
        }))));
    });
}

/// Lo que se espera a que contesten: por Tor, más.
pub(super) fn plazo(privada: bool) -> Duration {
    if privada { PLAZO_TOR } else { PLAZO }
}

/// ¿Se puede preguntar fuera? En una compilación de trabajo, no: lo que abran las pruebas no sale del Mac. En un
/// recorrido sí, que su Internet es de mentira.
pub(crate) fn se_puede(s: &State) -> bool {
    s.preferencias.fichas_de_casa && hay_salida(s)
}

/// ¿Se puede preguntar algo fuera de este Mac?
pub(crate) fn hay_salida(s: &State) -> bool {
    use undaload_sistema::desarrollo::{admite_servidores_de_aqui, solo_en_este_mac};
    !s.sin_red && (!solo_en_este_mac() || admite_servidores_de_aqui())
}

/// ¿Puede salir su título sin que la persona lo pida cada vez? El de lo que bajó la app ya había salido al buscarlo;
/// el de lo que ya tenía, solo si ha dicho que sí, y el de lo que está en su servidor de casa, nunca.
pub fn sale_sola(s: &State, f: &super::Ficha) -> bool {
    !f.de_servidor()
        && !es_callada(s, f)
        && (f.e.bajado || s.preferencias.fichas_de_lo_mio == Some(true))
}

/// Lo que no se pregunta ni con permiso: lo de adultos, también con la duda, y lo que se pidió en privado.
fn es_callada(s: &State, f: &super::Ficha) -> bool {
    crate::continuar::es_adulta_la_ficha(s, f, None)
        || crate::fuera::es_reservada(s, f)
        || f.e.adulto != Some(false) && f.senas.insinua()
}

/// La persona la ha buscado y elegido entre las públicas: esa ya se sabe cuál es.
fn la_eligio(s: &State, f: &super::Ficha) -> bool {
    let apuntadas = &s.biblioteca.saber.apuntadas;
    let suya = f.obra.as_ref().and_then(|o| apuntadas.get(&o.clave));
    suya.is_some_and(|a| a.elegida.is_some()) && !crate::continuar::es_adulta_la_ficha(s, f, None)
}

/// Cuenta las obras que ya tenía la persona y por las que habría que pedirle permiso.
pub(super) fn contar_las_mias(s: &mut State) {
    let mias = if s.preferencias.fichas_de_lo_mio.is_some() {
        0
    } else {
        let b = &s.biblioteca;
        let hay = |suyos: &[usize], bajada: bool| {
            let mut fichas = suyos.iter().map(|i| &b.fichas[*i]);
            fichas.any(|f| {
                f.e.bajado == bajada && se_pregunta(f) && !es_callada(s, f) && !f.de_servidor()
            })
        };
        let obras = b.por_obra.todas().iter();
        obras
            .filter(|(_, suyos)| hay(suyos, false) && !hay(suyos, true))
            .count()
    };
    s.biblioteca.mias = mias;
}

/// Cuántas se ofrecen a la persona, si toca ofrecérselo: una vez, y donde se ven.
pub fn se_ofrece(s: &State) -> Option<usize> {
    let b = &s.biblioteca;
    let aqui = matches!(
        b.sitio,
        Sitio::Todo | Sitio::Clase(Clase::Peliculas | Clase::Series)
    ) && b.dentro.is_none();
    let falta = s.preferencias.fichas_de_casa && s.preferencias.fichas_de_lo_mio.is_none();
    (aqui && falta && b.mias > 0).then_some(b.mias)
}

/// Lo que dice la persona de las que ya tenía. Las que ya se averiguaron se quedan.
pub fn permitir_las_mias(s: &mut State, si: bool) {
    crate::runtime::preferir(s, |p| p.fichas_de_lo_mio = Some(si));
    s.biblioteca.mias = 0;
    seguir(s);
}

/// Lo último es si se puede preguntar fuera por ella, o solo mirar aquí.
type Siguiente = (String, PathBuf, String, Option<u16>, Que, bool);

/// La que toca: la que se está mirando, las que se ven y después las demás.
fn siguiente(b: &Biblioteca, hoy: i64, sale: impl Fn(&super::Ficha) -> bool) -> Option<Siguiente> {
    let abierta = b.dentro.iter().map(|g| g.clave.as_str());
    let a_la_vista = b
        .entradas
        .iter()
        .take(A_LA_VISTA)
        .filter_map(|e| b.ficha(e.ids[0])?.obra.as_ref())
        .map(|o| o.clave.as_str());
    let demas = b.por_obra.todas().iter().map(|(clave, _)| clave.as_str());
    abierta.chain(a_la_vista).chain(demas).find_map(|clave| {
        let a = &b.averiguando;
        let espera = a.esperan.get(clave).is_some_and(|(hasta, _)| hoy < *hasta);
        if espera || a.hechas.contains(clave) || !caduca(b, clave, hoy, true) {
            return None;
        }
        // Si puede salir se mira despacio, y solo de la que vaya a tocar.
        let suyos = b.por_obra.suyos(clave).iter().map(|i| &*b.fichas[*i]);
        let mut fichas = suyos.filter(|f| se_pregunta(f)).peekable();
        let primera = *fichas.peek()?;
        let fuera = fichas.find(|f| sale(f));
        let (f, red) = (fuera.unwrap_or(primera), fuera.is_some());
        let o = f.obra.as_ref()?;
        let mirada = !red && a.solo_aqui.contains(clave);
        let toca = !mirada && caduca(b, clave, hoy, red);
        toca.then(|| {
            (
                clave.to_owned(),
                f.e.ruta.clone(),
                o.nombre().to_owned(),
                o.año,
                o.que(),
                red,
            )
        })
    })
}

fn caduca(b: &Biblioteca, clave: &str, hoy: i64, red: bool) -> bool {
    let cuando = b.saber.apuntadas.get(clave).map_or(0, |a| a.preguntada);
    let dura = match b.saber.averiguadas.get(clave) {
        // Sin red solo se mira lo que hay junto al archivo, y con una vez por sesión basta.
        None => return true,
        Some(Averiguada::Una(d)) if d.serie.as_ref().is_some_and(|s| s.sigue) => DE_LO_QUE_SIGUE,
        Some(Averiguada::Una(_)) => DE_LO_DEMAS,
        Some(_) => DE_LO_QUE_NO_ESTA,
    };
    red && !(0..dura).contains(&(hoy - cuando))
}

/// Ha llegado lo de una: se guarda y se sigue con la siguiente.
pub(super) fn recibir(s: &mut State, llegada: Llegada) {
    let Llegada {
        vuelta,
        clave,
        elegida,
        fuera,
        fin,
    } = llegada;
    let b = &mut s.biblioteca;
    // Se olvidó mientras contestaban: guardarlo ahora sería no haberlo olvidado.
    if vuelta != b.averiguando.vuelta {
        return;
    }
    if b.averiguando.ahora.as_ref() == Some(&clave) {
        b.averiguando.ahora = None;
    }
    // Mientras contestaban se ha dicho que es otra: se pregunta por esa.
    let apuntada = b.saber.apuntadas.get(&clave);
    if apuntada.and_then(|a| a.elegida.as_ref()) != elegida.as_ref() {
        return seguir(s);
    }
    match fin {
        Ok(averiguada) => {
            let averiguada = con_su_fecha(averiguada);
            let a_medias = matches!(&averiguada, Averiguada::Una(d) if d.a_medias);
            // Lo que no se ha podido preguntar no se da por sabido.
            let sin_red = averiguada == Averiguada::Ninguna && !fuera;
            // También lo que en privado no se apunta: sin esto se preguntaría sin fin.
            if fuera {
                b.averiguando.seguidos = 0;
                if a_medias {
                    b.averiguando.para_luego(&clave, ahora());
                } else {
                    b.averiguando.esperan.remove(&clave);
                    b.averiguando.hechas.insert(clave.clone());
                }
            } else {
                b.averiguando.solo_aqui.insert(clave.clone());
            }
            b.averiguando.nuevas += usize::from(matches!(averiguada, Averiguada::Una(_)));
            let texto = serde_json::to_string(&averiguada).ok();
            let saber = Arc::make_mut(&mut b.saber);
            saber.averiguadas.insert(clave.clone(), averiguada);
            // En privado no queda escrito qué se ha preguntado.
            if !s.preferencias.privada && !a_medias && !sin_red {
                let ahora = ahora();
                apuntar_sola(s, &clave, move |a| {
                    a.ficha = texto;
                    a.preguntada = ahora;
                });
            }
        }
        Err(e) => {
            b.averiguando.para_luego(&clave, ahora());
            b.averiguando.ha_fallado(ahora());
            undaload_sistema::diario::anotar("fichas", e);
        }
    }
    if s.biblioteca.averiguando.nuevas >= TANDA {
        juntar_lo_nuevo(s);
    }
    seguir(s);
}

fn juntar_lo_nuevo(s: &mut State) {
    if std::mem::take(&mut s.biblioteca.averiguando.nuevas) > 0
        && let Some(obrero) = &s.biblioteca.obrero
    {
        obrero.releer();
    }
}

/// Cambia lo que la persona dice de una obra, y lo guarda.
pub(super) fn apuntar(s: &mut State, clave: &str, cambio: impl FnOnce(&mut Apuntada)) {
    apuntar_de(s, clave, false, cambio);
}

/// Lo mismo con lo que averigua la app.
fn apuntar_sola(s: &mut State, clave: &str, cambio: impl FnOnce(&mut Apuntada)) {
    apuntar_de(s, clave, true, cambio);
}

/// Lo mismo con muchas a la vez, y en una sola escritura.
pub(super) fn apuntar_todas<T>(
    s: &mut State,
    cuales: &[(String, T)],
    cambio: impl Fn(&mut Apuntada, &T),
) {
    let saber = Arc::make_mut(&mut s.biblioteca.saber);
    let guardar: Vec<Apuntada> = cuales
        .iter()
        .map(|(clave, que)| cambiada(saber, clave, |a| cambio(a, que)))
        .collect();
    let claves = cuales.iter().map(|(clave, _)| clave.clone());
    cambios::escribir_obras(s, claves, move |motores| {
        if let Err(e) = motores.store().guardar_obras(&guardar) {
            undaload_sistema::diario::anotar("biblioteca", e);
        }
    });
}

fn apuntar_de(s: &mut State, clave: &str, sola: bool, cambio: impl FnOnce(&mut Apuntada)) {
    let guardar = cambiada(Arc::make_mut(&mut s.biblioteca.saber), clave, cambio);
    cambios::escribir_obra(s, clave, sola, move |motores| {
        if let Err(e) = motores.store().guardar_obras(&[guardar]) {
            undaload_sistema::diario::anotar("biblioteca", e);
        }
    });
}

/// Cambia lo apuntado de una obra, y da lo que hay que guardar de ella.
fn cambiada(saber: &mut Saber, clave: &str, cambio: impl FnOnce(&mut Apuntada)) -> Apuntada {
    let suya = saber
        .apuntadas
        .entry(clave.to_owned())
        .or_insert_with(|| Apuntada {
            clave: clave.to_owned(),
            ..Apuntada::default()
        });
    // En memoria la ficha está leída aparte: para no borrarla al guardar otra cosa, se vuelve a escribir.
    suya.ficha = None;
    cambio(suya);
    let mut guardar = suya.clone();
    suya.ficha = None;
    if guardar.ficha.is_none() && guardar.preguntada > 0 {
        guardar.ficha = saber
            .averiguadas
            .get(clave)
            .and_then(|a| serde_json::to_string(a).ok());
    }
    guardar
}

/// Empieza otra búsqueda en un cuadro. Lo que devuelve dice si sigue siendo la última.
pub(super) fn otra_busqueda(s: &State) -> impl Fn() -> bool + use<> {
    let buscadas = s.biblioteca.averiguando.buscadas.clone();
    let mia = buscadas.fetch_add(1, Ordering::Relaxed) + 1;
    move || buscadas.load(Ordering::Relaxed) == mia
}

/// Lo que se deja pasar después de cada vez que no contestan: cada una, algo más.
pub(super) fn calma(intento: u32) -> Duration {
    Duration::from_secs(u64::from(intento.min(6)) * 5)
}

/// Pregunta hasta que contesten. La primera vez que no, avisa con `aun_no` y sigue por detrás: que no contesten no es que
/// no haya nada. Nada si ha dejado de valer o no ha contestado nadie en todo ese rato.
pub(super) async fn insistir<T, F>(
    vale: impl Fn() -> bool,
    calma: impl Fn(u32) -> Duration,
    pregunta: impl Fn() -> F,
    aun_no: impl Fn(),
) -> Option<T>
where
    F: Future<Output = Result<T, String>>,
{
    for intento in 1..=INSISTE {
        match pregunta().await {
            Ok(hay) => return vale().then_some(hay),
            Err(motivo) => undaload_sistema::diario::anotar("fichas", motivo),
        }
        if !vale() {
            return None;
        }
        if intento == 1 {
            aun_no();
        }
        tokio::time::sleep(calma(intento)).await;
        if !vale() {
            return None;
        }
    }
    None
}

/// Busca entre cuáles elegir, para «No es esta».
pub fn buscar_candidatas(s: &mut State, titulo: &str, que: Que) {
    let titulo = titulo.trim().to_owned();
    if titulo.is_empty() || !s.preferencias.fichas_de_casa {
        return;
    }
    let pedido = (titulo.clone(), que == Que::Serie);
    if !se_puede(s) {
        let no = t!("Ahora mismo no hay conexión para buscarla").to_owned();
        s.biblioteca.averiguando.candidatas = Some((pedido, Err(no)));
        return;
    }
    s.biblioteca.averiguando.candidatas = None;
    let vale = otra_busqueda(s);
    let plazo = plazo(s.preferencias.privada);
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let pregunta = || {
            let (infra, titulo) = (infra.clone(), titulo.clone());
            async move {
                let red = infra
                    .transporte_de_obras()
                    .ok_or_else(|| "la búsqueda privada no está lista".to_owned())?;
                tokio::time::timeout(plazo, detalle::candidatas(red.as_ref(), &titulo, que))
                    .await
                    .unwrap_or_else(|tarda| Err(tarda.to_string()))
            }
        };
        let llega =
            |fin| buzon.enviar(Evento::Biblioteca(Noticia::Candidatas(pedido.clone(), fin)));
        let aun_no = || llega(Err(t!("Sigo buscando").to_owned()));
        if let Some(hay) = insistir(vale, calma, pregunta, aun_no).await {
            llega(Ok(hay));
        }
    });
}

/// Olvida lo averiguado en internet. Lo que ha dicho la persona se queda.
pub fn olvidar(s: &mut State) {
    let b = &mut s.biblioteca;
    Arc::make_mut(&mut b.saber).averiguadas.clear();
    b.averiguando = Averiguando {
        vuelta: b.averiguando.vuelta + 1,
        ..Averiguando::default()
    };
    for a in Arc::make_mut(&mut b.saber).apuntadas.values_mut() {
        a.preguntada = 0;
    }
    let olvidar = |motores: &undaload_engines::manager::EngineManager| {
        if let Err(e) = motores.store().olvidar_fichas() {
            undaload_sistema::diario::anotar("biblioteca", e);
        }
    };
    cambios::escribir(s, olvidar, Obrero::releer);
}

/// La ficha pública con lo que dice la de junto al archivo, que la puso alguien a propósito.
fn con_la_suya(mut d: Detalle, n: Nfo) -> Detalle {
    let mut suyos = Vec::new();
    d.nombre = n.titulo;
    if !n.sinopsis.is_empty() {
        d.sinopsis = n.sinopsis;
        suyos.push(Dato::DeQueVa);
    }
    if !n.generos.is_empty() {
        d.generos = n.generos;
        suyos.push(Dato::Genero);
    }
    if n.nota.is_some() {
        d.nota = n.nota;
        suyos.push(Dato::Nota);
    }
    for f in &mut d.fuentes {
        f.que.retain(|dato| !suyos.contains(dato));
    }
    d.fuentes.insert(0, fuente_propia(suyos));
    d
}

fn de_nfo(clave: &str, n: Nfo) -> Detalle {
    debug_assert!(n.de != De::Episodio);
    let mut d = Detalle {
        id: format!("nfo:{clave}"),
        nombre: n.titulo,
        otros: n.original.into_iter().collect(),
        año: n.año,
        sinopsis: n.sinopsis,
        generos: n.generos,
        direccion: n.direccion,
        reparto: n
            .reparto
            .into_iter()
            .map(|(nombre, papel)| Quien { nombre, papel })
            .collect(),
        nota: n.nota,
        minutos: n.minutos,
        imdb: n.imdb,
        ..Detalle::default()
    };
    d.fuentes = vec![fuente_propia(d.puestos())];
    d
}

/// La que ya estaba en la carpeta: no tiene página que enlazar.
fn fuente_propia(que: Vec<Dato>) -> Fuente {
    Fuente::nueva(t!("La ficha de su carpeta"), String::new(), que)
}

/// Apunta que lo que trae se ha leído ahora.
fn con_su_fecha(averiguada: Averiguada) -> Averiguada {
    let Averiguada::Una(mut d) = averiguada else {
        return averiguada;
    };
    for f in &mut Arc::make_mut(&mut d).fuentes {
        if f.cuando == 0 {
            f.cuando = ahora();
        }
    }
    Averiguada::Una(d)
}

/// Hoy, como lo escriben las fichas.
pub fn hoy() -> String {
    formato::dia_y_hora(ahora()).0
}

#[cfg(test)]
mod pruebas {
    use std::path::Path;

    use undaload_engines::store::Elemento;

    use super::*;
    use crate::biblioteca::{Ficha, Lectura};

    /// Que no contesten no es que no haya ninguna: se dice una vez que se sigue buscando, y lo que llega después vale. Si ya
    /// se busca otra cosa, no.
    #[tokio::test]
    async fn si_no_contestan_se_insiste_hasta_que_llega() {
        use std::cell::Cell;
        let sin_calma = |_: u32| Duration::ZERO;
        let s = State::default();
        let (van, dichas) = (Cell::new(0), Cell::new(0));
        let pregunta = || {
            van.set(van.get() + 1);
            let van = van.get();
            async move {
                match van {
                    1 | 2 => Err("contesta 503".to_owned()),
                    n => Ok(n),
                }
            }
        };
        let aun_no = || dichas.set(dichas.get() + 1);
        let hay = insistir(otra_busqueda(&s), sin_calma, pregunta, aun_no).await;
        assert_eq!((hay, dichas.get()), (Some(3), 1));

        van.set(0);
        let vieja = otra_busqueda(&s);
        let _nueva = otra_busqueda(&s);
        assert_eq!(insistir(vieja, sin_calma, pregunta, aun_no).await, None);
        assert_eq!((van.get(), dichas.get()), (1, 1), "ya se busca otra cosa");
    }

    fn con(rutas: &[&str]) -> Biblioteca {
        let fichas = rutas
            .iter()
            .zip(1..)
            .map(|(r, id)| {
                let ruta = Path::new("/yo").join(r);
                let l = Lectura::de(&ruta, false, &["/yo".into()]);
                let e = Elemento {
                    id,
                    ruta,
                    ..Elemento::default()
                };
                Ficha::nueva(e, l)
            })
            .collect();
        let mut b = Biblioteca::default();
        b.poner_fichas(Arc::new(fichas));
        b
    }

    fn toca(b: &Biblioteca, red: bool) -> Option<String> {
        siguiente(b, 1_000_000_000, |_| red).map(|(_, _, nombre, ..)| nombre)
    }

    /// Solo se pide el título, y de un vídeo de la persona o de adultos, ni eso.
    #[test]
    fn se_pregunta_por_el_titulo_y_solo_de_las_obras() {
        let b = con(&[
            "Vídeos/Boda de Ana 2019.mp4",
            "Adultos/Series/Algo.S01E01.mkv",
        ]);
        assert_eq!(toca(&b, true), None);
        let b = con(&[
            "Vídeos/Boda de Ana 2019.mp4",
            "Películas/Metropolis (1927).mkv",
        ]);
        assert_eq!(toca(&b, true).as_deref(), Some("Metropolis"), "sin el año");
    }

    /// Se busca la siguiente cada poco: con una biblioteca ya mirada no puede costar nada.
    #[test]
    fn lo_ya_preguntado_no_se_vuelve_a_mirar() {
        let mut b = con(&["Silo/Silo.S01E01.mkv", "Películas/Metropolis (1927).mkv"]);
        let claves: Vec<String> = b
            .fichas
            .iter()
            .filter_map(|f| Some(f.obra.as_ref()?.clave.clone()))
            .collect();
        assert_eq!(claves.len(), 2);
        b.averiguando.hechas.extend(claves);
        let miradas = std::cell::Cell::new(0);
        let sale = |_: &Ficha| {
            miradas.set(miradas.get() + 1);
            true
        };
        assert!(siguiente(&b, 1_000_000_000, sale).is_none());
        assert_eq!(miradas.get(), 0);
    }

    /// De lo pedido en privado se lee la ficha que haya a su lado, pero su título no sale; con la búsqueda privada, va
    /// por Tor. Si de la misma serie hay algo que no lo es, se pregunta por eso.
    #[test]
    fn lo_pedido_en_privado_no_se_pregunta() {
        let mut b = con(&["Silo/Silo.S01E01.mkv", "Silo/Silo.S01E02.mkv"]);
        let privadas = |b: &mut Biblioteca, cuales: &[i64]| {
            let suyas = b.fichas.iter();
            let mut fichas: Vec<Ficha> = suyas.map(|f| Ficha::clone(f)).collect();
            for f in &mut fichas {
                f.e.privado = cuales.contains(&f.e.id);
            }
            b.poner_fichas(Arc::new(fichas));
        };
        let fuera = |b: &Biblioteca| {
            let hoy = 1_000_000_000;
            siguiente(b, hoy, |f| !f.e.privado).map(|(_, ruta, .., red)| (ruta, red))
        };
        privadas(&mut b, &[1, 2]);
        assert_eq!(fuera(&b), Some(("/yo/Silo/Silo.S01E01.mkv".into(), false)));
        b.averiguando.solo_aqui.insert("serie:silo".to_owned());
        assert_eq!(fuera(&b), None, "ya se ha mirado aquí");
        privadas(&mut b, &[1]);
        assert_eq!(fuera(&b), Some(("/yo/Silo/Silo.S01E02.mkv".into(), true)));
    }

    /// Un fallo no dura hasta que se vuelve a abrir la app: se deja un rato, cada vez más, y se vuelve a preguntar.
    #[test]
    fn lo_que_falla_se_vuelve_a_preguntar_mas_tarde() {
        const HOY: i64 = 1_000_000_000;
        let mut b = con(&["Películas/Metropolis (1927).mkv"]);
        let clave = "cine:metropolis:1927";
        let toca = |b: &Biblioteca, cuando: i64| siguiente(b, cuando, |_| true).is_some();
        let mut cuando = HOY;
        for espera in [5 * 60, 60 * 60, 24 * 60 * 60, 24 * 60 * 60] {
            assert!(toca(&b, cuando));
            b.averiguando.para_luego(clave, cuando);
            assert_eq!(b.averiguando.cuando(), Some(cuando + espera));
            assert!(!toca(&b, cuando + espera - 1));
            cuando += espera;
        }
        // Lo que dice la persona se mira ya.
        b.averiguando.para_luego(clave, cuando);
        b.averiguando.fallo_olvidado(clave);
        assert!(toca(&b, cuando));
        assert_eq!(b.averiguando.cuando(), None);
    }

    /// Si fallan varias seguidas no se recorre la biblioteca entera para nada.
    #[test]
    fn con_varios_fallos_seguidos_descansan_todas() {
        let mut a = Averiguando::default();
        for i in 0..SEGUIDOS {
            assert_eq!(a.descansa, 0, "{i}");
            a.para_luego(&format!("obra {i}"), 1_000);
            a.ha_fallado(1_000 + i64::from(i));
        }
        let vuelve = 1_000 + i64::from(SEGUIDOS - 1) + 5 * 60;
        assert_eq!(a.descansa, vuelve);
        assert_eq!(a.cuando(), Some(vuelve), "ninguna antes");
    }

    /// En privado no se guarda la respuesta: aun así, no se vuelve a preguntar una y otra vez.
    #[test]
    fn no_se_insiste_y_lo_que_no_se_pudo_se_pregunta_al_haber_red() {
        let mut b = con(&["Películas/Metropolis (1927).mkv"]);
        let clave = "cine:metropolis:1927".to_owned();
        b.averiguando.solo_aqui.insert(clave.clone());
        assert_eq!(toca(&b, false), None);
        assert!(toca(&b, true).is_some(), "ya hay red");
        b.averiguando.hechas.insert(clave.clone());
        Arc::make_mut(&mut b.saber)
            .averiguadas
            .insert(clave, Averiguada::Ninguna);
        assert_eq!(toca(&b, true), None);
    }
}
