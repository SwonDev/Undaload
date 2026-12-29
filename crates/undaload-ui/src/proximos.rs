//! Lo que se sigue, puesto en el calendario: de cada serie, cuándo sale lo siguiente y qué falta de lo que ya se tiene.
//!
//! Las fechas salen de la ficha de la Biblioteca o, si de esa serie aún no hay nada en ella, de la pública. Se pregunta
//! de fondo, con el permiso de las demás fichas, y se guarda aparte de lo que se apunta de cada episodio.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use undaload_engines::engine::EstadoDescarga;
use undaload_engines::guardado;
use undaload_sources::fichas::Serie;
use undaload_sources::fichas::detalle::{self, Hallada, Que};
use undaload_sources::publicacion::{self, Numero, nombre_llano};

use crate::biblioteca::{averiguar, obras};
use crate::consultor::InfraRed;
use crate::continuar;
use crate::formato;
use crate::runtime;
use crate::seguidos::{self, Seguidos};
use crate::state::State;

const ARCHIVO: &str = "series.json";
/// Una en emisión cambia cada semana; lo demás, casi nunca.
const DE_LO_QUE_SIGUE: i64 = 24 * 60 * 60;
const DE_LO_DEMAS: i64 = 30 * 24 * 60 * 60;
/// Por cuántas se pregunta en cada vuelta: que seguir veinte de golpe no sean veinte preguntas de golpe.
const POR_VUELTA: usize = 6;
const PLAZO: Duration = Duration::from_secs(45);
/// Los días que se dicen por su nombre; más allá, con la fecha.
const CERCA: i64 = 7;
/// Un paquete de más archivos no dice nada nuevo de una serie.
const PARTES: usize = 400;

/// Lo público de una serie que se sigue. Sin ella, no se ha encontrado o hay varias que se llaman así.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Publica {
    cuando: i64,
    serie: Option<Arc<Serie>>,
}

impl Publica {
    fn caduca(&self, ahora: i64) -> bool {
        let dura = match &self.serie {
            Some(s) if s.sigue => DE_LO_QUE_SIGUE,
            _ => DE_LO_DEMAS,
        };
        !(0..dura).contains(&(ahora - self.cuando))
    }
}

/// Las fichas públicas de lo que se sigue, por el nombre con el que se sigue.
#[derive(Debug, Default)]
pub struct Publicas {
    ruta: Option<PathBuf>,
    /// Se puede preguntar por ellas; lo pone al día la interfaz.
    pub permiso: bool,
    pub de: BTreeMap<String, Publica>,
}

impl Publicas {
    /// Lo guardado junto a `seguidos`.
    pub fn leer(&mut self, seguidos: Option<&Path>) {
        self.ruta = seguidos.map(|r| r.with_file_name(ARCHIVO));
        self.de = self
            .ruta
            .as_deref()
            .and_then(|r| guardado::leer(r, |b| serde_json::from_slice(b).ok()))
            .unwrap_or_default();
    }

    /// Lo que las guarda, para hacerlo sin tener cogido el registro.
    fn por_guardar(&self) -> Option<impl FnOnce() + Send + 'static> {
        let ruta = self.ruta.clone()?;
        let bytes = serde_json::to_vec(&self.de).ok()?;
        Some(move || {
            // Es una copia de algo público: si no se puede guardar, se vuelve a pedir.
            let _ = guardado::guardar(&ruta, &bytes);
        })
    }

    /// Para las escenas y las pruebas: como si se acabara de preguntar.
    pub(crate) fn poner(&mut self, nombre: &str, serie: Serie) {
        let suya = Publica {
            cuando: crate::consultor::ahora(),
            serie: Some(Arc::new(serie)),
        };
        self.de.insert(nombre.to_owned(), suya);
    }
}

/// Pregunta por las series que faltan o que ya pueden haber cambiado. Dice si hay algo nuevo.
pub(crate) async fn preguntar(
    series: &[String],
    seguidos: &Seguidos,
    infra: &Arc<InfraRed>,
    ahora: i64,
) -> bool {
    let tocan: Vec<String> = {
        let mut registro = seguidos::abrir(seguidos);
        let suyas = &mut registro.publicas;
        // Lo que ya no se sigue no se recuerda.
        suyas.de.retain(|nombre, _| series.contains(nombre));
        if !suyas.permiso {
            return false;
        }
        let toca = |s: &&String| suyas.de.get(*s).is_none_or(|p| p.caduca(ahora));
        series
            .iter()
            .filter(toca)
            .take(POR_VUELTA)
            .cloned()
            .collect()
    };
    let mut hay = false;
    for nombre in tocan {
        let Some(red) = infra.transporte_de_obras() else {
            break;
        };
        let pregunta = detalle::averiguar(red.as_ref(), &nombre, None, Que::Serie);
        let serie = match tokio::time::timeout(PLAZO, pregunta).await {
            Ok(Ok(Hallada::Una(d))) => d.serie.map(Arc::new),
            // Con varias que se llaman así, las fechas de una serían mentira para la otra.
            Ok(Ok(Hallada::Varias(_) | Hallada::Ninguna)) => None,
            // Sin respuesta vale lo que hubiera, y se pregunta en la vuelta siguiente.
            Ok(Err(_)) | Err(_) => continue,
        };
        hay = true;
        let suya = Publica {
            cuando: ahora,
            serie,
        };
        seguidos::abrir(seguidos).publicas.de.insert(nombre, suya);
    }
    if hay {
        let escribir = seguidos::abrir(seguidos).publicas.por_guardar();
        if let Some(escribir) = escribir {
            escribir();
        }
    }
    hay
}

/// El episodio que va a salir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sale {
    /// «2026-12-31».
    pub fecha: String,
    pub temporada: u32,
    pub episodio: u32,
}

/// Lo que falta de una temporada de la que ya se tiene algo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Faltan {
    pub temporada: u32,
    pub episodios: Vec<u32>,
}

impl Faltan {
    /// «Te faltan 3 de la T2».
    pub fn dicho(&self) -> String {
        match self.episodios.len() {
            1 => tf!("Te falta 1 de la T{}", self.temporada),
            n => tf!("Te faltan {n} de la T{}", self.temporada),
        }
    }
}

/// Una serie que se sigue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seguida {
    /// Como la sigue la persona.
    pub nombre: String,
    pub sale: Option<Sale>,
    pub faltan: Option<Faltan>,
    /// Un archivo suyo, para enseñar su carátula.
    pub archivo: Option<i64>,
}

/// Lo que se recuerda hasta que cambie algo: mirarlo cuesta lo que haya en Descargas.
#[derive(Debug, Default)]
pub struct Recordado(RefCell<Option<(Huella, Rc<Vec<Seguida>>)>>);

#[derive(Debug, PartialEq)]
struct Huella {
    hoy: String,
    series: Vec<String>,
    indice: u64,
    fichas: usize,
    /// Qué hay en Descargas y si ha dado error. Por dónde va cada una cambia sin parar, y aquí da igual.
    descargas: u64,
}

impl Recordado {
    /// Ha cambiado lo que se tiene, lo que baja o lo que se sabe.
    pub(crate) fn olvidar(&self) {
        self.0.borrow_mut().take();
    }
}

fn que_hay(s: &State) -> u64 {
    let mut suma = DefaultHasher::new();
    for f in s.filas_hechas().iter() {
        f.id.hash(&mut suma);
        (f.estado == EstadoDescarga::Error).hash(&mut suma);
    }
    suma.finish()
}

/// Las que se siguen, primero la que antes sale; las que no tienen fecha, en el orden en que se siguieron.
pub fn seguidas(s: &State) -> Rc<Vec<Seguida>> {
    let b = &s.biblioteca;
    let huella = Huella {
        hoy: averiguar::hoy(),
        series: s.preferencias.series.clone(),
        indice: b.numero_de_indice(),
        fichas: b.saber.averiguadas.len(),
        descargas: que_hay(s),
    };
    if let Some((suya, ya)) = &*s.proximos.0.borrow()
        && *suya == huella
    {
        return Rc::clone(ya);
    }
    let hechas = Rc::new(mirar(s, &huella.hoy));
    *s.proximos.0.borrow_mut() = Some((huella, Rc::clone(&hechas)));
    hechas
}

/// Los episodios que están en Descargas, por el nombre llano de su serie. Lo que ha dado error no cuenta.
fn de_camino(s: &State) -> BTreeMap<String, BTreeSet<(u32, u32)>> {
    let mut hay: BTreeMap<String, BTreeSet<(u32, u32)>> = BTreeMap::new();
    for f in s.filas_hechas().iter() {
        if f.estado == EstadoDescarga::Error {
            continue;
        }
        let mut partes = continuar::partes_de(s, f);
        partes.truncate(PARTES);
        if partes.is_empty() {
            let leida = publicacion::leer(&f.nombre, true);
            partes.extend(leida.numero.map(|n| (leida.serie, n)));
        }
        for (serie, numero) in partes {
            if let Numero::Episodios {
                temporada,
                desde,
                hasta,
            } = numero
            {
                let suyos = hay.entry(nombre_llano(&serie).join(" ")).or_default();
                suyos.extend((desde..=hasta.min(desde.saturating_add(99))).map(|e| (temporada, e)));
            }
        }
    }
    hay
}

fn mirar(s: &State, hoy: &str) -> Vec<Seguida> {
    if s.preferencias.series.is_empty() {
        return Vec::new();
    }
    let de_camino = de_camino(s);
    let publicas: Vec<Option<Arc<Serie>>> = {
        let registro = seguidos::abrir(&s.entorno.seguidos);
        let de = |nombre| registro.publicas.de.get(nombre)?.serie.clone();
        s.preferencias.series.iter().map(de).collect()
    };
    let mut todas: Vec<Seguida> = s
        .preferencias
        .series
        .iter()
        .zip(publicas)
        .map(|(nombre, publica)| una(s, nombre, publica.as_deref(), &de_camino, hoy))
        .collect();
    let fecha = |x: &Seguida| match &x.sale {
        Some(sale) => (false, sale.fecha.clone()),
        None => (true, String::new()),
    };
    todas.sort_by_key(fecha);
    todas
}

fn una(
    s: &State,
    nombre: &str,
    publica: Option<&Serie>,
    de_camino: &BTreeMap<String, BTreeSet<(u32, u32)>>,
    hoy: &str,
) -> Seguida {
    let b = &s.biblioteca;
    let suyos = [Some(nombre), publica.map(|p| p.nombre.as_str())];
    let mut claves = suyos.into_iter().flatten().map(|n| b.clave_de_serie(n));
    let clave = claves.find_map(|c| c);
    let detalle = clave.as_ref().and_then(|c| b.saber.detalle(c));
    // La de la Biblioteca puede haberla elegido la persona: manda.
    let serie = detalle.and_then(|d| d.serie.as_ref()).or(publica);
    let temporadas = clave
        .as_ref()
        .map(|c| obras::temporadas_con(b, c, serie, hoy))
        .unwrap_or_default();
    let mut tengo: BTreeSet<(u32, u32)> = BTreeSet::new();
    for t in &temporadas {
        for c in t.capitulos.iter().filter(|c| !c.falta() && !c.de_fecha) {
            let hasta = c.hasta.min(c.numero.saturating_add(99));
            tengo.extend((c.numero..=hasta).map(|e| (t.numero.unwrap_or(1), e)));
        }
    }
    let mut nombres: BTreeSet<String> = [nombre]
        .into_iter()
        .chain(publica.map(|p| p.nombre.as_str()))
        .chain(detalle.map(|d| d.nombre.as_str()))
        .map(|n| nombre_llano(n).join(" "))
        .collect();
    nombres.remove("");
    let bajando = |t: u32, e: u32| {
        let suyo = |n: &String| de_camino.get(n).is_some_and(|v| v.contains(&(t, e)));
        nombres.iter().any(suyo) || s.faltan.pedido(nombre, t, e, &s.altas)
    };
    let faltan = temporadas.iter().find_map(|t| {
        // De la que no se tiene nada no falta nada: es que no se ha empezado.
        let numero = t.numero.filter(|n| *n > 0)?;
        if t.tengo() == 0 {
            return None;
        }
        let episodios: Vec<u32> = t
            .capitulos
            .iter()
            // Lo de hoy aún está saliendo.
            .filter(|c| c.falta() && c.fecha.as_deref().is_some_and(|f| f < hoy))
            .map(|c| c.numero)
            .filter(|e| !bajando(numero, *e))
            .collect();
        (!episodios.is_empty()).then_some(Faltan {
            temporada: numero,
            episodios,
        })
    });
    Seguida {
        nombre: nombre.to_owned(),
        sale: serie.and_then(|x| lo_que_sale(x, &tengo, hoy)),
        faltan,
        archivo: temporadas
            .iter()
            .flat_map(|t| &t.capitulos)
            .find_map(|c| c.ids.first().copied()),
    }
}

/// El primero que sale desde hoy y que no se tiene ya.
fn lo_que_sale(serie: &Serie, tengo: &BTreeSet<(u32, u32)>, hoy: &str) -> Option<Sale> {
    serie
        .temporadas
        .iter()
        .flat_map(|t| t.episodios.iter().map(move |e| (t.numero, e)))
        .filter(|(t, e)| e.fecha.as_str() >= hoy && !tengo.contains(&(*t, e.numero)))
        .min_by(|a, b| {
            let puesto = |x: &(u32, &undaload_sources::entera::Episodio)| (x.0, x.1.numero);
            a.1.fecha
                .cmp(&b.1.fecha)
                .then_with(|| puesto(a).cmp(&puesto(b)))
        })
        .map(|(temporada, e)| Sale {
            fecha: e.fecha.clone(),
            temporada,
            episodio: e.numero,
        })
}

/// Días desde 1970 de una fecha escrita como «2026-12-31».
fn en_dias(fecha: &str) -> Option<i64> {
    let mut p = fecha.splitn(3, '-').map(|x| x.parse::<i64>().ok());
    let (año, mes, dia) = (p.next()??, p.next()??, p.next()??);
    ((1..=12).contains(&mes) && (1..=31).contains(&dia)).then(|| formato::dias_hasta(año, mes, dia))
}

/// Cuándo es, visto desde hoy: «Hoy», «Mañana», «El jueves». Nada si queda más de una semana.
pub fn que_dia(fecha: &str, hoy: &str) -> Option<&'static str> {
    // El uno de enero de 1970 fue jueves.
    textos! { const DIAS: [&str; 7] = [
        t!("El jueves"),
        t!("El viernes"),
        t!("El sábado"),
        t!("El domingo"),
        t!("El lunes"),
        t!("El martes"),
        t!("El miércoles"),
    ]; }
    let (suyo, hoy) = (en_dias(fecha)?, en_dias(hoy)?);
    match suyo - hoy {
        0 => Some(t!("Hoy")),
        1 => Some(t!("Mañana")),
        // A siete días el nombre sería el de hoy.
        2..CERCA => Some(DIAS[suyo.rem_euclid(7) as usize]),
        _ => None,
    }
}

/// «14 ene», para lo que queda más lejos; con su año si no es dentro de unos meses.
pub fn fecha_corta(fecha: &str, hoy: &str) -> String {
    const MEDIO_AÑO: i64 = 183;
    let Some(dia) = en_dias(fecha) else {
        return fecha.to_owned();
    };
    let corta = formato::dia_sin_hora(dia * 86_400);
    if en_dias(hoy).is_some_and(|h| dia - h < MEDIO_AÑO) {
        corta
    } else {
        format!("{corta} {}", fecha.split('-').next().unwrap_or_default())
    }
}

/// La serie que se sigue y se llama así.
pub fn la_que_se_llama(s: &State, nombre: &str) -> Option<Seguida> {
    runtime::sigue_serie(s, nombre).then(|| {
        let suyas = seguidas(s);
        let suya = suyas.iter().find(|x| x.nombre.eq_ignore_ascii_case(nombre));
        suya.cloned()
    })?
}

#[cfg(test)]
mod pruebas;
