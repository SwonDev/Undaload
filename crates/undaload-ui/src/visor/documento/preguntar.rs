//! Preguntar por un libro o un PDF, o que diga de qué va. Contesta el modelo de este Mac, que se carga si hace falta: lo
//! que se lee no sale de él. Cada cosa que dice lleva el sitio del que sale, que se abre al pulsarlo.
//!
//! De un libro solo se le da lo que hay hasta la página que se mira, y se le dice que no cuente nada más: los conocidos
//! se los sabe. El libro entero, solo si la persona lo pide. De uno largo no cabe todo, así que van los párrafos que
//! tienen que ver con la pregunta, por sus palabras y por lo que significan, y lo último leído.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use rune::{El, Tx, col, row};
use rune_kit::{Button, ButtonVariant, TextInput};
use tokio::task::AbortHandle;
use undaload_brain::AssistantConfig;
use undaload_brain::agente::cerebro::Modelo;
use undaload_brain::agente::lector::{self, MARCA, MAX_LEIDO};
use undaload_brain::client::{ChatClient, ChatError};
use undaload_brain::ocurrente::es_de_este_mac;
use undaload_engines::taller::lectura::{Libro, Sitio};

use super::libro::llana;
use crate::idioma::text;
use crate::runtime::Evento;
use crate::state::{Pantalla, State};
use crate::visor::{Visor, con};
use crate::vista::{Lienzo, principal};

/// Letras que se le dan. Deja sitio para lo que une los trozos.
pub(super) const CABEN: usize = MAX_LEIDO - 2_000;
/// De ellas, las de lo último que se ha leído, o un tercio si caben pocas.
const LO_ULTIMO: usize = 12_000;
/// Las del principio de cada capítulo, al resumir uno largo.
const DE_CADA_UNO: usize = 900;
/// Lo que se espera: leer cuarenta mil letras son unos segundos, y en un Mac modesto, un rato.
const PLAZO: std::time::Duration = std::time::Duration::from_secs(180);
/// Cada cuánto se mira si ya ha acabado con lo otro.
const ENTRE_MIRADAS: std::time::Duration = std::time::Duration::from_millis(300);
/// Lo que se queda señalado en la página el trozo de una cita.
const SENALADA: f64 = 6.0;
/// Delante de un pasaje que no sigue al de antes.
const HUECO: &str = "[…] ";

/// Qué parte de lo que hay se le ha dado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cubre {
    Todo,
    /// El principio de cada capítulo y lo último.
    Principios,
    /// Los párrafos que tienen que ver.
    LosQueTocan,
}

/// Por qué no ha contestado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum NoContesta {
    /// Aún no se ha descargado, o este Mac no puede con él.
    SinInstalar,
    /// La persona ha elegido uno que está en otro sitio.
    DeFuera,
    /// Son fotos de páginas, o aún no se ha leído nada.
    SinTexto,
    Fallo(String),
}

/// De dónde sale algo de lo que ha dicho.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cita {
    /// Dónde empieza la frase.
    pub sitio: Sitio,
    /// Lo que mide, en bytes.
    pub mide: u32,
    pub frase: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Respuesta {
    pub dicho: String,
    pub cubre: Cubre,
    pub citas: Vec<Cita>,
}

/// Lo que se está haciendo mientras no contesta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Fase {
    #[default]
    Leyendo,
    /// Se está cargando en memoria.
    Despertando,
    /// Está contestando a otra cosa.
    Ocupado,
}

/// Lo que se ha preguntado, y en qué ha quedado.
#[derive(Debug, Default)]
pub(super) struct Preguntas {
    preguntado: bool,
    /// Lo que se preguntó; vacío, un resumen.
    que: String,
    /// Sobre el libro entero, y no solo lo leído.
    entero: bool,
    /// Falta leer el documento: se pregunta en cuanto esté.
    pub esperando: bool,
    fase: Fase,
    pub sale: Option<Result<Respuesta, NoContesta>>,
    /// La frase a la que se ha ido, y hasta cuándo se señala, desde que se pinta.
    senalada: Option<(Sitio, u32, Option<f64>)>,
    tarea: Option<Tarea>,
    pide: u64,
}

/// Se está contestando. Al soltarla, se deja.
#[derive(Debug)]
struct Tarea(AbortHandle);

impl Drop for Tarea {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Lo que se cuenta de la pregunta con ese número.
pub(super) struct Llega {
    pide: u64,
    que: Que,
}

enum Que {
    Va(Fase),
    Sale(Result<Respuesta, NoContesta>),
}

impl Preguntas {
    fn pensando(&self) -> bool {
        self.preguntado && self.sale.is_none()
    }

    pub fn recibir(&mut self, llega: Llega) {
        if llega.pide != self.pide {
            return;
        }
        match llega.que {
            Que::Va(fase) => self.fase = fase,
            Que::Sale(sale) => {
                self.tarea = None;
                self.sale = Some(sale);
            }
        }
    }

    /// La frase que hay que señalar, si se acaba de ir a una.
    pub fn senalada(&self) -> Option<(Sitio, u32)> {
        self.senalada.map(|(sitio, mide, _)| (sitio, mide))
    }

    /// Deja de señalarla cuando toca. Dice si ha cambiado algo.
    pub fn latir(&mut self, ahora: f64, tx: &mut Tx) -> bool {
        let Some((_, _, hasta)) = &mut self.senalada else {
            return false;
        };
        let hasta = *hasta.get_or_insert(ahora + SENALADA);
        if ahora < hasta {
            tx.wake_after(std::time::Duration::from_secs_f64(hasta - ahora + 0.01));
            return false;
        }
        self.senalada = None;
        true
    }

    /// Una a la espera, para las escenas.
    pub(super) fn a_la_espera(que: &str, fase: Fase) -> Self {
        Self {
            preguntado: true,
            que: que.to_owned(),
            fase,
            ..Self::default()
        }
    }

    /// Una ya contestada, para las escenas.
    pub(super) fn de_muestra(que: &str, sale: Result<Respuesta, NoContesta>) -> Self {
        Self {
            preguntado: true,
            que: que.to_owned(),
            sale: Some(sale),
            ..Self::default()
        }
    }
}

/// De dónde se contesta.
pub(super) struct Material {
    /// Se prepara fuera del hilo de la ventana.
    pub libro: Box<dyn FnOnce() -> Arc<Libro> + Send>,
    /// Hasta dónde se ha leído. Nada, si no hay nada que callar.
    pub hasta: Option<Sitio>,
}

/// Un visor al que se le pregunta por lo que enseña.
pub(super) trait Contesta: Visor {
    fn preguntas(&mut self) -> &mut Preguntas;
    fn las_preguntas(&self) -> &Preguntas;
    /// Nada si aún se está leyendo: al acabar hay que llamar a [`seguir`].
    fn material(&mut self, s: &mut State) -> Option<Material>;
    /// Su archivo, por si ya está en el índice de la Biblioteca.
    fn archivo(&self) -> &std::path::Path;
    /// Se puede ir más allá de donde se va leyendo.
    fn se_lee_poco_a_poco(&self) -> bool;
    /// Se ha leído algo.
    fn hay_algo_leido(&self) -> bool;
    /// Lo que falta por leer, si aún no se puede contestar.
    fn cuanto_falta(&self) -> Option<String>;
    /// «Página 12».
    fn donde_esta(&self, a: Sitio) -> String;
    fn ir_a_la_cita(&mut self, s: &mut State, a: Sitio);
    fn cerrar_panel(&mut self);
}

/// Las palabras de una pregunta que dicen algo, en llano.
fn palabras(texto: &str) -> HashSet<String> {
    let llano: String = texto.chars().map(llana).collect();
    llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| p.chars().count() > 3 || p.chars().any(|c| c >= '\u{2E80}'))
        .flat_map(|p| {
            // En chino las palabras van pegadas: valen las parejas de letras.
            let letras: Vec<char> = p.chars().collect();
            if letras.first().is_some_and(|c| *c >= '\u{2E80}') {
                letras.windows(2).map(|w| w.iter().collect()).collect()
            } else {
                vec![p.to_owned()]
            }
        })
        .collect()
}

/// Un párrafo de los que se le dan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pasaje {
    pub sitio: Sitio,
    texto: String,
    /// Entre el de antes y este falta algo.
    tras_hueco: bool,
}

impl Pasaje {
    pub fn para_el(&self) -> String {
        let antes = if self.tras_hueco { HUECO } else { "" };
        format!("{antes}{}", self.texto)
    }
}

/// Los párrafos que hay hasta `hasta`, sin pasarse ni una letra.
fn leidos(libro: &Libro, hasta: Option<Sitio>) -> Vec<(Sitio, &str)> {
    let mut salen = Vec::new();
    for (c, capitulo) in libro.capitulos.iter().enumerate() {
        for (b, bloque) in capitulo.bloques.iter().enumerate() {
            let aqui = Sitio {
                capitulo: c as u32,
                bloque: b as u32,
                byte: 0,
            };
            if hasta.is_some_and(|h| aqui >= h) {
                return salen;
            }
            let Some(texto) = bloque.texto() else {
                continue;
            };
            let fin = match hasta {
                Some(h) if (h.capitulo, h.bloque) == (aqui.capitulo, aqui.bloque) => {
                    texto.floor_char_boundary(h.byte as usize)
                }
                _ => texto.len(),
            };
            if aqui >= libro.comienzo && !texto[..fin].trim().is_empty() {
                salen.push((aqui, &texto[..fin]));
            }
        }
    }
    salen
}

/// ¿Sale ese párrafo de alguno de esos trozos del índice, o al revés? El índice junta los espacios y corta por donde
/// le cabe, así que se compara un pedazo.
fn es_de(parrafo: &str, trozos: &[String]) -> bool {
    const PEDAZO: usize = 60;
    let junto = parrafo.split_whitespace().collect::<Vec<_>>().join(" ");
    if junto.is_empty() {
        return false;
    }
    let corte = |t: &str, desde: usize| -> String { t.chars().skip(desde).take(PEDAZO).collect() };
    let suyo = corte(&junto, 0);
    trozos.iter().any(|t| {
        let medio = corte(t, (t.chars().count() / 2).saturating_sub(PEDAZO / 2));
        t.contains(&suyo) || (medio.chars().count() == PEDAZO && junto.contains(&medio))
    })
}

/// Lo que se le da para contestar a `pregunta`, o para resumir si va vacía, hasta `caben` letras. `parecidos`: lo que
/// dice el índice que significa lo mismo. Nada si no hay texto.
fn escoger(
    caben: usize,
    libro: &Libro,
    hasta: Option<Sitio>,
    pregunta: &str,
    parecidos: &[String],
) -> Option<(Vec<Pasaje>, Cubre)> {
    let todos = leidos(libro, hasta);
    let mide = |t: &str| t.chars().count() + MARCA + HUECO.len();
    let total: usize = todos.iter().map(|(_, t)| mide(t)).sum();
    if total == 0 {
        return None;
    }
    let mut van: HashSet<usize> = HashSet::new();
    let mut quedan = caben;
    let mut meter = |i: usize, tope: &mut usize| {
        if van.contains(&i) {
            return true;
        }
        let suyo = mide(todos[i].1);
        if suyo > *tope {
            return false;
        }
        *tope -= suyo;
        van.insert(i)
    };
    let buscadas = palabras(pregunta);
    let cubre = if total <= caben {
        (0..todos.len()).for_each(|i| {
            meter(i, &mut quedan);
        });
        Cubre::Todo
    } else {
        // De un libro a medias, lo último que ha pasado hace falta casi siempre. De uno entero, solo al resumirlo.
        if hasta.is_some() || buscadas.is_empty() {
            let lo_ultimo = LO_ULTIMO.min(caben / 3);
            let mut ultimo = lo_ultimo;
            for i in (0..todos.len()).rev() {
                if !meter(i, &mut ultimo) {
                    break;
                }
            }
            quedan -= lo_ultimo;
        }
        if buscadas.is_empty() {
            let mut suyo = (u32::MAX, 0);
            // Con muchos capítulos, menos de cada uno: que entren todos.
            let cuantos = todos.last().map_or(1, |(a, _)| a.capitulo as usize + 1);
            let de_cada_uno = DE_CADA_UNO.min(quedan / cuantos.max(1));
            for (i, (a, t)) in todos.iter().enumerate() {
                if suyo.0 != a.capitulo {
                    suyo = (a.capitulo, 0);
                }
                if suyo.1 < de_cada_uno && meter(i, &mut quedan) {
                    suyo.1 += mide(t);
                }
            }
            Cubre::Principios
        } else {
            // Lo que sale en pocos párrafos dice más que lo que sale en todos.
            let suyas: Vec<HashSet<String>> = todos
                .iter()
                .map(|(_, t)| palabras(t).intersection(&buscadas).cloned().collect())
                .collect();
            let mut veces: HashMap<&str, usize> = HashMap::new();
            for p in suyas.iter().flatten() {
                *veces.entry(p).or_default() += 1;
            }
            let nota = |i: usize| -> f64 {
                let vale = |p: &String| (todos.len() as f64 / veces[p.as_str()] as f64).ln() + 0.1;
                suyas[i].iter().map(vale).sum()
            };
            let mut orden: Vec<(usize, f64)> = (0..todos.len())
                .filter(|i| !suyas[*i].is_empty())
                .map(|i| (i, nota(i)))
                .collect();
            // A igualdad, lo más cerca de donde se va.
            orden.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.cmp(&a.0)));
            let iguales = (0..todos.len()).filter(|i| es_de(todos[*i].1, parecidos));
            // Uno de los que se parecen y uno de los que lo dicen con sus palabras: que ninguno llene el sitio.
            let (mut por_palabras, mut por_sentido) = (orden.into_iter().map(|(i, _)| i), iguales);
            loop {
                let par = [por_sentido.next(), por_palabras.next()];
                if par == [None, None] {
                    break;
                }
                for i in par.into_iter().flatten() {
                    // Con el de antes y el de después: un párrafo suelto no se entiende.
                    for j in i.saturating_sub(1)..=(i + 1).min(todos.len() - 1) {
                        meter(j, &mut quedan);
                    }
                }
            }
            Cubre::LosQueTocan
        }
    };
    if van.is_empty() {
        // Nada lo nombra, o es un solo párrafo que no cabe: el principio, cortado.
        let (sitio, t) = todos[0];
        let texto = t.chars().take(caben.saturating_sub(100)).collect();
        let solo = Pasaje {
            sitio,
            texto,
            tras_hueco: false,
        };
        return Some((vec![solo], Cubre::Principios));
    }
    let mut salen = Vec::with_capacity(van.len());
    let mut antes = None;
    for (i, (sitio, t)) in todos.iter().enumerate().filter(|(i, _)| van.contains(i)) {
        salen.push(Pasaje {
            sitio: *sitio,
            texto: (*t).to_owned(),
            tras_hueco: antes.is_some_and(|a: usize| a + 1 != i),
        });
        antes = Some(i);
    }
    Some((salen, cubre))
}

/// Las frases de un párrafo, sin los espacios de los lados.
fn frases(texto: &str) -> Vec<Range<usize>> {
    let mut salen = Vec::new();
    let mut de = 0;
    let mut letras = texto.char_indices().peekable();
    while let Some((i, c)) = letras.next() {
        let sigue = letras.peek().map(|(_, c)| *c);
        let acaba = match c {
            '.' | '?' | '!' | '…' => sigue.is_none_or(char::is_whitespace),
            '。' | '？' | '！' | '\n' => true,
            _ => sigue.is_none(),
        };
        if acaba {
            let a = i + c.len_utf8();
            let suya = &texto[de..a];
            let (antes, despues) = (
                suya.len() - suya.trim_start().len(),
                suya.len() - suya.trim_end().len(),
            );
            if !suya.trim().is_empty() {
                salen.push(de + antes..a - despues);
            }
            de = a;
        }
    }
    salen
}

/// De ese pasaje, la frase que más tiene que ver con lo que se ha dicho.
fn cita(p: &Pasaje, buscadas: &HashSet<String>) -> Cita {
    let todas = frases(&p.texto);
    let comunes = |r: &Range<usize>| palabras(&p.texto[r.clone()]).intersection(buscadas).count();
    // A igualdad, la primera.
    let mejor = todas.iter().rev().max_by_key(|r| comunes(r));
    let r = mejor.cloned().unwrap_or(0..p.texto.len());
    Cita {
        sitio: Sitio {
            byte: p.sitio.byte + r.start as u32,
            ..p.sitio
        },
        mide: r.len() as u32,
        frase: p.texto[r].split_whitespace().collect::<Vec<_>>().join(" "),
    }
}

/// Pregunta `que`, o pide un resumen si va vacío. `entero`: también lo que aún no se ha leído.
fn preguntar<V: Contesta>(v: &mut V, s: &mut State, que: &str, entero: bool) {
    let que = que.trim().to_owned();
    let pide = s.entorno.numero();
    *v.preguntas() = Preguntas {
        preguntado: true,
        que: que.clone(),
        entero,
        pide,
        ..Preguntas::default()
    };
    let config = s.asistente.clone();
    let de_aqui = !config.motor_elegido
        || config
            .direccion_elegida
            .as_deref()
            .is_some_and(es_de_este_mac);
    let propio = s
        .entorno
        .modelo_propio()
        .filter(|_| config.motor_elegido || s.modelo.disponible());
    let propio = match propio.ok_or(NoContesta::SinInstalar) {
        Ok(propio) if de_aqui => propio,
        no => {
            v.preguntas().sale = Some(Err(no.err().unwrap_or(NoContesta::DeFuera)));
            return;
        }
    };
    let Some(material) = v.material(s) else {
        v.preguntas().esperando = true;
        return;
    };
    let hasta = material.hasta.filter(|_| !entero);
    let (numero, buzon) = (s.visor.numero, s.entorno.buzon());
    let parecidos = crate::recuerdos::parecidos(s, v.archivo(), &que);
    let pregunta = match (que.is_empty(), hasta) {
        (false, _) => que.clone(),
        (true, Some(_)) => t!(
            "Resume de qué ha ido hasta aquí: quién sale, qué ha pasado y cómo están las cosas ahora."
        )
        .to_owned(),
        (true, None) => t!("Resume de qué va y qué es lo más importante que dice.").to_owned(),
    };
    // Lo que ella iba a decir puede esperar: el modelo contesta a uno cada vez.
    crate::vista::undine::ceder(s);
    let tarea = s.entorno.lanzar_cortable(async move {
        let cuenta =
            |que: Que| buzon.enviar(Evento::DeVisor(numero, Box::new(Llega { pide, que })));
        let contesta = async {
            // Lo primero: sin nada que leer no hace falta despertar a nadie.
            let (pasajes, cubre) = reunir(CABEN, material.libro, hasta, que.clone(), parecidos)
                .await
                .ok_or(NoContesta::SinTexto)?;
            let para_el: Vec<String> = pasajes.iter().map(Pasaje::para_el).collect();
            if propio.contestando() {
                cuenta(Que::Va(Fase::Ocupado));
                while propio.contestando() {
                    tokio::time::sleep(ENTRE_MIRADAS).await;
                }
            }
            if propio.ya_cargado(&config.chat_model).await.is_none() {
                cuenta(Que::Va(Fase::Despertando));
            }
            let (para_el, pregunta, cuenta) = (&para_el, pregunta.as_str(), &cuenta);
            let entero = hasta.is_none();
            let pedir = |config: AssistantConfig| async move {
                cuenta(Que::Va(Fase::Leyendo));
                let config = AssistantConfig {
                    limite: PLAZO,
                    ..config
                };
                let cerebro = Modelo {
                    cliente: ChatClient::de(&config),
                    razona: config.razona,
                    nombre: config.chat_model,
                };
                let dicho = lector::del_libro(&cerebro, para_el, entero, pregunta);
                tokio::time::timeout(PLAZO, dicho)
                    .await
                    .unwrap_or(Err(ChatError::Tarde))
            };
            let dicho = propio
                .atender(config, |noticia| buzon.enviar(noticia.into()), pedir)
                .await
                .map_err(|e| NoContesta::Fallo(e.message()))?;
            let mut buscadas = palabras(&dicho.dicho);
            buscadas.extend(palabras(&que));
            let citas = dicho.citas.iter().filter_map(|i| pasajes.get(*i));
            Ok(Respuesta {
                citas: citas.map(|p| cita(p, &buscadas)).collect(),
                dicho: dicho.dicho,
                cubre,
            })
        };
        let sale = contesta.await;
        cuenta(Que::Sale(sale));
    });
    v.preguntas().tarea = Some(Tarea(tarea));
}

/// Junta los pasajes. Solo si no caben todos se mira cuáles significan lo mismo que la pregunta.
pub(super) async fn reunir(
    caben: usize,
    libro: Box<dyn FnOnce() -> Arc<Libro> + Send>,
    hasta: Option<Sitio>,
    que: String,
    parecidos: Option<impl Future<Output = Vec<String>> + Send>,
) -> Option<(Vec<Pasaje>, Cubre)> {
    let (libro, que) = (libro, Arc::<str>::from(que));
    let suya = Arc::clone(&que);
    let (libro, salen) = tokio::task::spawn_blocking(move || {
        let libro = libro();
        let salen = escoger(caben, &libro, hasta, &suya, &[]);
        (libro, salen)
    })
    .await
    .ok()?;
    let salen = salen?;
    if salen.1 == Cubre::Todo || que.is_empty() {
        return Some(salen);
    }
    let parecidos = match parecidos {
        Some(p) => p.await,
        None => Vec::new(),
    };
    if parecidos.is_empty() {
        return Some(salen);
    }
    tokio::task::spawn_blocking(move || escoger(caben, &libro, hasta, &que, &parecidos))
        .await
        .ok()?
}

/// Ya se ha leído lo que faltaba: hace la pregunta que esperaba, si la hay.
pub(super) fn seguir<V: Contesta>(v: &mut V, s: &mut State) {
    let p = v.preguntas();
    if std::mem::take(&mut p.esperando) {
        let (que, entero) = (p.que.clone(), p.entero);
        preguntar(v, s, &que, entero);
    }
}

fn preguntar_lo_escrito<V: Contesta>(s: &mut State, tx: &mut Tx) {
    con::<V>(s, tx, |v, s, _, _| {
        let que = s.visor.escribe.text.clone();
        if que.trim().is_empty() {
            return;
        }
        // Sin haber leído nada solo se puede preguntar por el libro entero, y el botón ya lo dice.
        let entero = v.se_lee_poco_a_poco() && !v.hay_algo_leido();
        preguntar(v, s, &que, entero);
    });
}

/// Lo que se ve al preguntar, dentro de su panel.
pub(super) fn ver<V: Contesta>(v: &V, s: &State, l: &Lienzo) -> El {
    let p = v.las_preguntas();
    let pequeno = |que: &str| {
        text(que.to_owned())
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap()
    };
    let poco_a_poco = v.se_lee_poco_a_poco();
    let sin_leer = poco_a_poco && !v.hay_algo_leido();
    let pensando = p.pensando();
    let explica = if sin_leer {
        t!("Aún no has leído nada. Si preguntas por el libro entero, puede contarte lo que viene.")
    } else if poco_a_poco {
        t!("Contesta Undine en este Mac, solo con lo que llevas leído: no te cuenta lo que viene.")
    } else {
        t!("Contesta Undine en este Mac, solo con lo que dice este documento.")
    };
    let preguntar_a = if sin_leer {
        t!("Preguntar al libro entero")
    } else {
        t!("Preguntar")
    };
    let escrito = crate::visor::otras::este(s).escribe.text.trim();
    let mut botones = row().w_full().gap(8.0).flex_wrap().child(
        Button::new(preguntar_a)
            .skin(principal(&l.k, &l.tk))
            .disabled(pensando || escrito.is_empty())
            .on_press(preguntar_lo_escrito::<V>)
            .build(&l.k)
            .key("preguntar"),
    );
    if !sin_leer {
        let resumir = if poco_a_poco {
            t!("Resumir lo leído")
        } else {
            t!("Resumirlo")
        };
        botones = botones.child(
            Button::new(resumir)
                .disabled(pensando)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    con::<V>(s, tx, |v, s, _, _| preguntar(v, s, "", false));
                })
                .build(&l.k)
                .key("resumir-lo-leido"),
        );
    }
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .px(8.0)
        .child(pequeno(explica))
        .child(
            TextInput::new(&crate::visor::otras::este(s).escribe)
                .label(t!("Tu pregunta"))
                .placeholder(if poco_a_poco {
                    t!("¿Quién era el capitán?")
                } else {
                    t!("¿Qué dice de los plazos?")
                })
                .width(None)
                .on_edit(crate::visor::otras::campo(s, |v| &mut v.escribe))
                .on_submit(|s: &mut State, tx: &mut Tx| preguntar_lo_escrito::<V>(s, tx))
                .build(&l.k)
                .key("pregunta-de-libro"),
        )
        .child(botones);
    if !p.preguntado {
        return cuerpo;
    }
    let que = match (p.que.is_empty(), poco_a_poco) {
        (false, _) => p.que.as_str(),
        (true, true) => t!("Lo que llevas leído"),
        (true, false) => t!("De qué va"),
    };
    let sale = col().w_full().gap(8.0).pt(6.0).child(
        rune::text(que.to_owned())
            .role("heading")
            .font(l.k.ty.ui_medium)
            .color(l.tk.tinta[0])
            .wrap(),
    );
    cuerpo.child(match &p.sale {
        None => sale.child(leyendo::<V>(v, l)),
        Some(Ok(r)) => sale.children(contestada(v, l, r)),
        Some(Err(no)) => sale
            .child(
                text(match no {
                    NoContesta::SinInstalar => {
                        t!("Para contestar hace falta Undine, y aún no está lista en este Mac.")
                            .to_owned()
                    }
                    NoContesta::DeFuera => t!(
                        "El modelo que has elegido para Undine no está en este Mac, y lo que lees no sale de él. Elige el de la app en Ajustes."
                    )
                    .to_owned(),
                    NoContesta::SinTexto => {
                        t!("Aquí no hay texto con el que contestar.").to_owned()
                    }
                    NoContesta::Fallo(motivo) => motivo.clone(),
                })
                .role("alert")
                .font(l.k.ty.ui)
                .color(l.tk.warn)
                .wrap(),
            )
            .children(matches!(no, NoContesta::SinInstalar).then(|| {
                row().child(
                    Button::new(t!("Preparar a Undine"))
                        .on_press(|s: &mut State, tx: &mut Tx| {
                            crate::visor::salir(s, tx);
                            s.pantalla = Pantalla::Asistente;
                        })
                        .build(&l.k)
                        .key("preparar-el-asistente"),
                )
            })),
    })
}

fn leyendo<V: Contesta>(v: &V, l: &Lienzo) -> El {
    let falta = v.cuanto_falta().filter(|_| v.las_preguntas().esperando);
    let dicho = falta.unwrap_or_else(|| {
        match v.las_preguntas().fase {
            Fase::Despertando => t!("Despertando a Undine"),
            Fase::Ocupado => t!("Está con otra cosa. Te contesta en cuanto acabe"),
            Fase::Leyendo if v.se_lee_poco_a_poco() && !v.las_preguntas().entero => {
                t!("Leyendo lo que llevas")
            }
            Fase::Leyendo => t!("Leyéndolo"),
        }
        .to_owned()
    });
    row()
        .w_full()
        .gap(10.0)
        .items_center()
        .live_region(rune::LiveRegion::Polite)
        .child(crate::vista::marea::olita(l))
        .child(
            text(dicho)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            Button::new(t!("Dejarlo"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    con::<V>(s, tx, |v, _, _, _| *v.preguntas() = Preguntas::default());
                })
                .build(&l.k)
                .key("dejar-de-preguntar"),
        )
}

/// Con qué ha contestado, dicho a la persona.
pub(super) fn con_que(cubre: Cubre, entero: bool) -> &'static str {
    match (cubre, entero) {
        (Cubre::Todo, false) => t!("Con todo lo que llevas leído. Puede equivocarse."),
        (Cubre::Principios, false) => {
            t!("Con el principio de cada capítulo y lo último que has leído. Puede equivocarse.")
        }
        (Cubre::LosQueTocan, false) => {
            t!("Con los párrafos que hablan de eso y lo último que has leído. Puede equivocarse.")
        }
        (Cubre::Todo, true) => t!("Con el texto entero. Puede equivocarse."),
        (Cubre::Principios, true) => {
            t!("Con el principio de cada parte y el final. Puede equivocarse.")
        }
        (Cubre::LosQueTocan, true) => {
            t!("Con los párrafos que hablan de eso. Puede equivocarse.")
        }
    }
}

/// Lo que ha dicho, de dónde sale cada cosa y con qué ha contestado.
fn contestada<V: Contesta>(v: &V, l: &Lienzo, r: &Respuesta) -> Vec<El> {
    let p = v.las_preguntas();
    let entero = p.entero || !v.se_lee_poco_a_poco();
    let pequeno = |que: &str| {
        text(que.to_owned())
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap()
    };
    let mut salen = vec![
        rune::text(r.dicho.clone())
            .key("respuesta-de-libro")
            .font(l.k.ty.body)
            .color(l.tk.tinta[0])
            .wrap()
            .selectable(true)
            .live_region(rune::LiveRegion::Polite),
    ];
    if !r.citas.is_empty() {
        let filas = r
            .citas
            .iter()
            .enumerate()
            .map(|(i, c)| una_cita::<V>(v, l, i, c));
        salen.push(
            col()
                .key("citas-de-libro")
                .role("list")
                .label(t!("De dónde sale"))
                .w_full()
                .children(filas),
        );
    }
    salen.push(pequeno(con_que(r.cubre, entero)));
    if r.citas.is_empty() {
        salen.push(pequeno(t!("No ha señalado de dónde lo saca.")));
        // Puede que esté más adelante. Que lo cuente lo decide quien lee.
        if !entero && !p.que.is_empty() {
            salen.push(
                Button::new(t!("Preguntar al libro entero"))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<V>(s, tx, |v, s, _, _| {
                            let que = v.preguntas().que.clone();
                            preguntar(v, s, &que, true);
                        });
                    })
                    .build(&l.k)
                    .key("preguntar-al-entero"),
            );
            salen.push(pequeno(t!("Puede contarte lo que viene.")));
        }
    }
    salen
}

fn una_cita<V: Contesta>(v: &V, l: &Lienzo, i: usize, c: &Cita) -> El {
    let (sitio, mide, compacto) = (c.sitio, c.mide, l.compacto);
    let donde = v.donde_esta(sitio);
    row()
        .key(format!("cita-{i}"))
        .role("button")
        .label(crate::idioma::dicho(tf!(
            "Cita {}, {donde}: {}",
            i + 1,
            c.frase
        )))
        .w_full()
        .gap(10.0)
        .px(8.0)
        .py(8.0)
        .items_start()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State, tx: &mut Tx| {
            con::<V>(s, tx, |v, s, _, _| {
                v.ir_a_la_cita(s, sitio);
                v.preguntas().senalada = Some((sitio, mide, None));
                // En estrecho el panel tapa la página.
                if compacto {
                    v.cerrar_panel();
                }
            });
        })
        .child(
            text(format!("{}", i + 1))
                .font(l.k.ty.ui_medium)
                .color(l.tk.accent)
                .min_w(14.0),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(donde)
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .wrap(),
                )
                .child(
                    rune::text(c.frase.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .max_lines(3),
                ),
        )
}

#[cfg(test)]
mod pruebas {
    use undaload_engines::taller::lectura::{Bloque, Capitulo, Parrafo};

    use super::*;

    fn libro(capitulos: Vec<Vec<String>>) -> Libro {
        let p = |texto: String| {
            Bloque::Parrafo(Parrafo {
                texto,
                ..Parrafo::default()
            })
        };
        Libro {
            capitulos: capitulos
                .into_iter()
                .map(|c| Capitulo {
                    bloques: c.into_iter().map(p).collect(),
                })
                .collect(),
            ..Libro::default()
        }
    }

    fn en(capitulo: u32, bloque: u32, byte: u32) -> Sitio {
        Sitio {
            capitulo,
            bloque,
            byte,
        }
    }

    fn junto(pasajes: &[Pasaje]) -> String {
        pasajes.iter().map(|p| p.para_el() + "\n").collect()
    }

    #[test]
    fn lo_que_viene_despues_no_se_le_da_si_no_se_pide() {
        let l = libro(vec![
            vec![
                "Llegó el capitán.".into(),
                "Traía un cofre. El asesino es él.".into(),
            ],
            vec!["Al final muere.".into()],
        ]);
        for que in ["", "¿Quién es el asesino?"] {
            // La página acaba en medio del segundo párrafo.
            let (pasajes, cubre) =
                escoger(CABEN, &l, Some(en(0, 1, 16)), que, &[]).expect("algo lleva");
            assert_eq!(junto(&pasajes), "Llegó el capitán.\nTraía un cofre.\n");
            assert_eq!(cubre, Cubre::Todo);
        }
        assert_eq!(
            escoger(CABEN, &l, Some(en(0, 0, 0)), "", &[]),
            None,
            "aún no se ha leído nada"
        );
        let (todo, _) = escoger(CABEN, &l, None, "", &[]).expect("entero");
        assert!(junto(&todo).ends_with("Al final muere.\n"));
    }

    fn largo() -> Libro {
        let relleno = |c: usize, i: usize| {
            format!(
                "Párrafo {i} del capítulo {c}. {}",
                "Llovía sin parar. ".repeat(20)
            )
        };
        let mut capitulos: Vec<Vec<String>> = (0..12)
            .map(|c| (0..40).map(|i| relleno(c, i)).collect())
            .collect();
        capitulos[2][7] = "La brújula del faro estaba rota, y Ana la guardó.".into();
        capitulos[5][20] = "Aquel aparato que señalaba el norte volvió a su caja de madera, bien envuelto en un paño, \
                            y nadie más preguntó por él en todo el invierno."
            .into();
        capitulos[11][39] = "La brújula apareció en el fondo del mar.".into();
        libro(capitulos)
    }

    #[test]
    fn de_uno_largo_van_los_que_tienen_que_ver_y_lo_ultimo() {
        let (l, hasta) = (largo(), Some(en(9, 0, 5_000)));
        let que = "¿Qué pasó con la brújula?";
        let (pasajes, cubre) = escoger(CABEN, &l, hasta, que, &[]).expect("lleva");
        let texto = junto(&pasajes);
        assert_eq!(cubre, Cubre::LosQueTocan);
        assert!(texto.contains("Ana la guardó") && !texto.contains("fondo del mar"));
        assert!(texto.contains("Párrafo 6 del capítulo 2") && texto.contains(HUECO));
        assert!(
            texto.contains("Párrafo 0 del capítulo 9"),
            "lo último leído"
        );
        assert!(!texto.contains("señalaba el norte"));
        assert!(texto.chars().count() + pasajes.len() * MARCA <= MAX_LEIDO);

        let (entero, _) = escoger(CABEN, &l, None, que, &[]).expect("entero");
        assert!(junto(&entero).contains("fondo del mar"));

        // Con menos sitio van menos, pero siguen siendo los que lo dicen.
        let (pocos, _) = escoger(7_000, &l, hasta, que, &[]).expect("lleva");
        let pocos = junto(&pocos);
        assert!(pocos.contains("Ana la guardó") && pocos.chars().count() <= 7_000);

        let (pasajes, cubre) = escoger(CABEN, &l, hasta, "", &[]).expect("lleva");
        let texto = junto(&pasajes);
        assert_eq!(cubre, Cubre::Principios);
        for c in 0..=9 {
            assert!(
                texto.contains(&format!("Párrafo 0 del capítulo {c}.")),
                "{c}"
            );
        }
        assert!(!texto.contains("capítulo 10."));
        assert!(texto.chars().count() + pasajes.len() * MARCA <= MAX_LEIDO);
    }

    #[test]
    fn lo_que_significa_lo_mismo_tambien_va_aunque_no_lo_diga_igual() {
        // Como lo guarda el índice: de un párrafo a otro y con los espacios juntos.
        let parecido = "Llovía sin parar. Aquel aparato que señalaba el norte volvió a su caja de madera, bien \
                        envuelto en un paño, y nadie más preguntó por él en todo el invierno. Párrafo 21";
        let l = largo();
        let que = "¿Qué pasó con la brújula?";
        let (pasajes, _) = escoger(CABEN, &l, None, que, &[parecido.to_owned()]).expect("lleva");
        let texto = junto(&pasajes);
        assert!(texto.contains("señalaba el norte") && texto.contains("Ana la guardó"));
    }

    #[test]
    fn la_cita_es_la_frase_que_lo_dice_y_donde_esta() {
        let texto = "Subió al faro. Allí vio una brújula rota. Luego se fue a casa.";
        let p = Pasaje {
            sitio: en(3, 4, 0),
            texto: texto.into(),
            tras_hueco: false,
        };
        let c = cita(&p, &palabras("Encontró una brújula rota en el faro"));
        assert_eq!(c.frase, "Allí vio una brújula rota.");
        assert_eq!((c.sitio.capitulo, c.sitio.bloque), (3, 4));
        let de = c.sitio.byte as usize;
        assert_eq!(&texto[de..de + c.mide as usize], c.frase);
        // Sin nada en común, la primera; y sin puntos, entero.
        assert_eq!(cita(&p, &HashSet::new()).frase, "Subió al faro.");
        assert_eq!(frases("灯塔在海边。他走了。").len(), 2);
        assert_eq!(frases("sin punto").len(), 1);
    }

    #[test]
    fn en_chino_tambien_se_encuentra() {
        assert!(palabras("灯塔在哪里？").contains("灯塔"));
        assert_eq!(palabras("¿Y él?").len(), 0);
    }
}
