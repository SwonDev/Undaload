//! La Biblioteca por obra: una serie con sus temporadas, una película con todas sus copias. Sale sola de los nombres
//! y de las fichas públicas, y manda siempre lo que corrija la persona.
//!
//! De aquí solo sale el título, y solo de lo que consta que es una obra publicada: nunca lo de adultos ni un vídeo
//! de la persona.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use undaload_engines::store::Apuntada;
use undaload_sources::archivo::{self, DeObra};
use undaload_sources::entera::Episodio;
use undaload_sources::fichas::Serie;
use undaload_sources::fichas::detalle::{Candidata, Detalle, Hallada, Que};
use undaload_sources::publicacion::{Numero, nombre_llano};

use super::{Biblioteca, Clase, Ficha, lectura::Grupo};

const SERIE: &str = "serie:";
const CINE: &str = "cine:";
/// Correcciones encadenadas que se siguen: «esta va con aquella, y aquella con esa».
const SALTOS: usize = 5;

/// De qué obra es un archivo, tal como se guarda con lo leído de su nombre.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leida {
    pub clave: String,
    pub titulo: String,
    pub año: Option<u16>,
    pub parte: Option<Parte>,
    /// Consta que es algo publicado: se puede preguntar por su título.
    pub publica: bool,
}

/// Qué parte es: temporada y episodios, o un número corrido.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Parte {
    /// Nada si va numerada de corrido o por fechas.
    pub temporada: Option<u32>,
    pub desde: u32,
    pub hasta: u32,
    /// El número es un día: año, y mes y día juntos.
    pub de_fecha: bool,
}

impl Leida {
    pub fn de(ruta: &Path) -> Option<Self> {
        archivo::leer(ruta).map(Self::from)
    }
}

impl From<DeObra> for Leida {
    fn from(leido: DeObra) -> Self {
        let DeObra {
            llano,
            titulo,
            año,
            parte,
            publica,
        } = leido;
        let parte = match parte {
            Some(Numero::Episodios {
                temporada,
                desde,
                hasta,
            }) => Some(Parte {
                temporada: Some(temporada),
                desde,
                hasta,
                de_fecha: false,
            }),
            Some(Numero::Absoluto { desde, hasta }) => Some(Parte {
                temporada: None,
                desde,
                hasta,
                de_fecha: false,
            }),
            Some(Numero::Fecha { año, mes, dia }) => {
                let dia = u32::from(año) * 10_000 + u32::from(mes) * 100 + u32::from(dia);
                Some(Parte {
                    temporada: None,
                    desde: dia,
                    hasta: dia,
                    de_fecha: true,
                })
            }
            Some(Numero::Temporadas { .. }) | None => None,
        };
        let clave = if parte.is_some() {
            format!("{SERIE}{llano}")
        } else {
            clave_de_cine(&llano, año)
        };
        Self {
            clave,
            titulo,
            año,
            parte,
            publica,
        }
    }
}

fn clave_de_cine(llano: &str, año: Option<u16>) -> String {
    match año {
        Some(a) => format!("{CINE}{llano}:{a}"),
        None => format!("{CINE}{llano}"),
    }
}

impl Parte {
    /// «T1 · E3», «E12», «14/3/2024».
    pub fn escrita(&self) -> String {
        if self.de_fecha {
            let (d, m, a) = (
                self.desde % 100,
                self.desde / 100 % 100,
                self.desde / 10_000,
            );
            return format!("{d}/{m}/{a}");
        }
        let tramo = if self.desde == self.hasta {
            format!("E{}", self.desde)
        } else {
            format!("E{}-{}", self.desde, self.hasta)
        };
        match self.temporada {
            Some(t) => format!("T{t} · {tramo}"),
            None => tramo,
        }
    }

    /// La que ha escrito la persona: «1x3», «12».
    fn dicha(texto: &str) -> Option<Self> {
        let (temporada, desde) = match texto.split_once('x') {
            Some((t, e)) => (Some(t.parse().ok()?), e.parse().ok()?),
            None => (None, texto.parse().ok()?),
        };
        Some(Self {
            temporada,
            desde,
            hasta: desde,
            de_fecha: false,
        })
    }

    pub fn clave(&self) -> String {
        match self.temporada {
            Some(t) => format!("{t}x{}", self.desde),
            None => self.desde.to_string(),
        }
    }

    /// Para ordenar: lo que va sin temporada, por su número.
    pub fn puesto(&self) -> (u32, u32) {
        (self.temporada.unwrap_or(0), self.desde)
    }
}

/// La obra de un archivo, ya unida con las demás.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeCasa {
    pub clave: String,
    /// «Silo», «Metropolis (1927)».
    pub titulo: String,
    pub año: Option<u16>,
    pub serie: bool,
    pub publica: bool,
}

impl DeCasa {
    /// Como se junta en la rejilla.
    pub fn grupo(&self) -> Grupo {
        Grupo {
            clave: self.clave.clone(),
            titulo: self.titulo.clone(),
        }
    }

    /// Solo el nombre, que es lo que se pregunta y se busca.
    pub fn nombre(&self) -> &str {
        match self.año {
            Some(a) if !self.serie => self
                .titulo
                .strip_suffix(&format!(" ({a})"))
                .unwrap_or(&self.titulo),
            _ => &self.titulo,
        }
    }

    pub fn que(&self) -> Que {
        if self.serie {
            Que::Serie
        } else {
            Que::Pelicula
        }
    }
}

/// Lo averiguado de una obra, como se guarda.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Averiguada {
    Una(Arc<Detalle>),
    /// Varias se llaman así: hay que decir cuál.
    Varias(Vec<Candidata>),
    Ninguna,
}

impl From<Hallada> for Averiguada {
    fn from(h: Hallada) -> Self {
        match h {
            Hallada::Una(d) => Self::Una(Arc::from(d)),
            Hallada::Varias(v) => Self::Varias(v),
            Hallada::Ninguna => Self::Ninguna,
        }
    }
}

/// Lo que se sabe de las obras, además de sus nombres.
#[derive(Clone, Debug, Default)]
pub struct Saber {
    pub apuntadas: HashMap<String, Apuntada>,
    pub averiguadas: HashMap<String, Averiguada>,
}

impl Saber {
    pub fn leer(apuntadas: Vec<Apuntada>) -> Self {
        let averiguadas = apuntadas
            .iter()
            .filter_map(|a| {
                let suya = serde_json::from_str(a.ficha.as_deref()?).ok()?;
                Some((a.clave.clone(), suya))
            })
            .collect();
        Self {
            apuntadas: apuntadas
                .into_iter()
                // Ya está leída aparte: en memoria no hace falta dos veces.
                .map(|mut a| {
                    a.ficha = None;
                    (a.clave.clone(), a)
                })
                .collect(),
            averiguadas,
        }
    }

    /// Pone lo recién leído de la base. Lo que se ha averiguado en privado no está en ella, y se conserva.
    pub fn poner(&mut self, leido: Self) {
        self.apuntadas = leido.apuntadas;
        self.averiguadas.extend(leido.averiguadas);
    }

    /// Lo que la persona ha apuntado de un archivo: sus estrellas.
    pub fn marca(&self, f: &Ficha) -> Option<&Apuntada> {
        if self.apuntadas.is_empty() {
            return None;
        }
        let dice = |a: &&Apuntada| a.estrellas.is_some();
        let suya = self.apuntadas.get(&clave_de_marca(f));
        suya.filter(dice)
            .or_else(|| self.apuntadas.get(&clave_de_antes(f)?).filter(dice))
    }

    pub fn detalle(&self, clave: &str) -> Option<&Arc<Detalle>> {
        match self.averiguadas.get(clave)? {
            Averiguada::Una(d) => Some(d),
            _ => None,
        }
    }
}

/// Con qué se apunta algo que no es de ninguna obra: su nombre y lo que mide, que se conservan al moverlo.
pub fn clave_de_archivo(f: &Ficha) -> String {
    clave_de(&f.e.ruta, f.e.tamano)
}

/// La misma, de uno que aún no está en la Biblioteca.
pub(super) fn clave_de(ruta: &Path, tamano: u64) -> String {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    format!("archivo:{nombre}:{tamano}")
}

/// Con qué se apunta que está visto o cuántas estrellas tiene: su episodio, su película o él mismo.
pub fn clave_de_marca(f: &Ficha) -> String {
    match (&f.obra, &f.parte) {
        (Some(o), Some(p)) => format!("{}#{}", o.clave, p.clave()),
        (Some(o), None) => o.clave.clone(),
        _ => clave_de_archivo(f),
    }
}

/// Con qué se habría apuntado antes de saber cómo se llama de verdad: lo marcado entonces no se pierde.
pub fn clave_de_antes(f: &Ficha) -> Option<String> {
    let leida = f.antes.as_ref().or(f.l.obra.as_ref())?;
    if f.obra.as_ref().is_some_and(|o| o.clave == leida.clave) {
        return None;
    }
    Some(match &leida.parte {
        Some(p) => format!("{}#{}", leida.clave, p.clave()),
        None => leida.clave.clone(),
    })
}

/// Junta cada archivo con lo suyo: lo que ha corregido la persona, lo que dicen las fichas y, al final, los nombres.
pub fn unir(fichas: &mut [Ficha], saber: &Saber) {
    let mut leidas: Vec<Option<DeCasa>> = Vec::with_capacity(fichas.len());
    for f in fichas.iter_mut() {
        let (obra, parte) = corregida(f, saber);
        // Una serie sin decir cuál es de sus partes no se puede poner en su sitio.
        leidas.push(obra.filter(|o| !o.serie || parte.is_some()));
        f.parte = parte;
    }
    con_su_ano(&mut leidas);
    por_su_ficha(&mut leidas, saber);
    nombrar(&mut leidas, saber);
    for (f, o) in fichas.iter_mut().zip(leidas) {
        f.poner_obra(o.map(Arc::new));
        if let Some(a) = saber.apuntadas.get(&clave_de_archivo(f)) {
            super::suyos::aplicar(f, a);
        }
    }
}

fn corregida(f: &Ficha, saber: &Saber) -> (Option<DeCasa>, Option<Parte>) {
    let leida = f.l.obra.as_ref();
    let mut parte = leida.and_then(|l| l.parte);
    let mut o = leida.map(|l| DeCasa {
        clave: l.clave.clone(),
        titulo: l.titulo.clone(),
        año: l.año,
        serie: l.parte.is_some(),
        publica: l.publica,
    });
    // La suya primero: corregir uno solo no toca a los demás.
    let mut clave = Some(clave_de_archivo(f))
        .filter(|c| saber.apuntadas.get(c).is_some_and(|a| a.va_con.is_some()));
    clave = clave.or_else(|| o.as_ref().map(|o| o.clave.clone()));
    for _ in 0..SALTOS {
        let Some(a) = clave.as_ref().and_then(|c| saber.apuntadas.get(c)) else {
            break;
        };
        let Some(va_con) = &a.va_con else { break };
        if va_con.is_empty() {
            return (None, None);
        }
        // «serie:silo#1x3»: también se ha dicho cuál es.
        let (va_con, dicha) = match va_con.split_once('#') {
            Some((obra, p)) => (obra.to_owned(), Parte::dicha(p)),
            None => (va_con.clone(), None),
        };
        parte = dicha.or(parte);
        let serie = va_con.starts_with(SERIE);
        if !serie {
            parte = None;
        }
        o = Some(DeCasa {
            clave: va_con.clone(),
            titulo: a.titulo.clone().unwrap_or_default(),
            año: a.año,
            serie,
            // Lo ha dicho la persona.
            publica: true,
        });
        if clave.as_ref() == Some(&va_con) {
            break;
        }
        clave = Some(va_con);
    }
    (o, parte)
}

/// Una película sin año va con la única que se llama igual y lo dice. Dos series con años distintos no son la misma.
fn con_su_ano(todas: &mut [Option<DeCasa>]) {
    let mut años: HashMap<(bool, String), BTreeSet<u16>> = HashMap::new();
    let llano = |o: &DeCasa| (o.serie, sin_ano(o));
    for o in todas.iter().flatten() {
        let suyos = años.entry(llano(o)).or_default();
        suyos.extend(o.año);
    }
    for o in todas.iter_mut().flatten() {
        let (serie, nombre) = llano(o);
        let suyos = &años[&(serie, nombre.clone())];
        if serie {
            if suyos.len() > 1
                && let Some(a) = o.año
            {
                o.clave = format!("{SERIE}{nombre}:{a}");
            }
        } else if o.año.is_none()
            && suyos.len() == 1
            && let Some(a) = suyos.first()
        {
            o.año = Some(*a);
            o.clave = clave_de_cine(&nombre, Some(*a));
        }
    }
}

/// «dune» de «cine:dune:2021».
fn sin_ano(o: &DeCasa) -> String {
    let nombre = o.clave.split_once(':').map_or("", |(_, n)| n);
    match o.año.and_then(|a| nombre.strip_suffix(&format!(":{a}"))) {
        Some(n) => n.to_owned(),
        None => nombre.to_owned(),
    }
}

/// Las que tienen la misma ficha son la misma: «Money Heist» y «La casa de papel».
fn por_su_ficha(todas: &mut [Option<DeCasa>], saber: &Saber) {
    let mut cuantas: HashMap<&str, usize> = HashMap::new();
    for o in todas.iter().flatten() {
        *cuantas.entry(&o.clave).or_default() += 1;
    }
    let mut manda: HashMap<&str, (usize, String)> = HashMap::new();
    for (clave, n) in &cuantas {
        let Some(d) = saber.detalle(clave) else {
            continue;
        };
        let suya = manda.entry(d.id.as_str()).or_default();
        // A igual número, siempre la misma.
        if (*n, clave.to_string()) > *suya {
            *suya = (*n, clave.to_string());
        }
    }
    let cambian: HashMap<String, String> = cuantas
        .keys()
        .filter_map(|c| {
            let (_, a) = manda.get(saber.detalle(c)?.id.as_str())?;
            (a != c).then(|| (c.to_string(), a.clone()))
        })
        .collect();
    for o in todas.iter_mut().flatten() {
        if let Some(a) = cambian.get(&o.clave) {
            o.clave.clone_from(a);
        }
    }
}

/// Todos los de una obra, con el mismo título: el que le puso la persona, el de su ficha o el que más se repite.
fn nombrar(todas: &mut [Option<DeCasa>], saber: &Saber) {
    let mut dichos: HashMap<String, BTreeMap<String, usize>> = HashMap::new();
    let mut años: HashMap<String, Option<u16>> = HashMap::new();
    for o in todas.iter().flatten() {
        *dichos
            .entry(o.clave.clone())
            .or_default()
            .entry(o.nombre().to_owned())
            .or_default() += 1;
        let suyo = años.entry(o.clave.clone()).or_default();
        *suyo = suyo.or(o.año);
    }
    let titulos: HashMap<String, (String, Option<u16>)> = dichos
        .into_iter()
        .map(|(clave, nombres)| {
            let d = saber.detalle(&clave);
            let puesto = saber
                .apuntadas
                .values()
                .find(|a| a.va_con.as_ref() == Some(&clave))
                .and_then(|a| a.titulo.clone());
            let nombre = puesto
                .or_else(|| d.map(|d| d.nombre.clone()))
                .filter(|n| !n.is_empty())
                .or_else(|| {
                    // El más repetido y, a igualdad, el que lleva tildes y mayúsculas puestas.
                    let cuidado = |n: &str| {
                        n.chars()
                            .filter(|c| !c.is_ascii() || c.is_uppercase())
                            .count()
                    };
                    nombres
                        .iter()
                        .max_by_key(|(n, veces)| (**veces, cuidado(n)))
                        .map(|(n, _)| n.clone())
                })
                .unwrap_or_default();
            let año = años
                .get(&clave)
                .copied()
                .flatten()
                .or(d.and_then(|d| d.año));
            (clave, (nombre, año))
        })
        .collect();
    for o in todas.iter_mut().flatten() {
        let Some((nombre, año)) = titulos.get(&o.clave) else {
            continue;
        };
        o.año = *año;
        o.titulo = match año {
            Some(a) if !o.serie => format!("{nombre} ({a})"),
            _ => nombre.clone(),
        };
    }
}

/// La clave que tendría una obra que se llama así, dicho por la persona.
pub fn clave_dicha(titulo: &str, año: Option<u16>, serie: bool) -> String {
    let llano = nombre_llano(titulo).join(" ");
    if serie {
        format!("{SERIE}{llano}")
    } else {
        clave_de_cine(&llano, año)
    }
}

/// Un episodio de una obra: el que se tiene, o el que falta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capitulo {
    pub numero: u32,
    pub hasta: u32,
    /// Sus copias, la mejor primero. Ninguna si falta.
    pub ids: Vec<i64>,
    /// Día en que se emitió, «2026-03-14», si se sabe.
    pub fecha: Option<String>,
    pub de_fecha: bool,
}

impl Capitulo {
    pub fn falta(&self) -> bool {
        self.ids.is_empty()
    }
}

/// Una temporada con lo que hay y lo que falta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Temporada {
    /// Nada si va de corrido.
    pub numero: Option<u32>,
    pub capitulos: Vec<Capitulo>,
}

impl Temporada {
    pub fn faltan(&self) -> Vec<u32> {
        let sin = self.capitulos.iter().filter(|c| c.falta());
        sin.map(|c| c.numero).collect()
    }

    pub fn tengo(&self) -> usize {
        self.capitulos.iter().filter(|c| !c.falta()).count()
    }

    pub fn ids(&self) -> Vec<i64> {
        let suyos = self.capitulos.iter().filter_map(|c| c.ids.first());
        suyos.copied().collect()
    }

    pub fn titulo(&self) -> String {
        match self.numero {
            Some(0) => t!("Especiales").to_owned(),
            Some(n) => tf!("Temporada {n}"),
            None => t!("Episodios").to_owned(),
        }
    }
}

/// Las temporadas de una serie de la casa. Lo que falta solo se dice de lo ya emitido y si su ficha numera igual que
/// los archivos: decir que falta lo que se tiene con otro número sería mentir.
pub fn temporadas(b: &Biblioteca, clave: &str, hoy: &str) -> Vec<Temporada> {
    let serie = b.saber.detalle(clave).and_then(|d| d.serie.as_ref());
    temporadas_con(b, clave, serie, hoy)
}

/// Lo mismo, con la ficha que se diga.
pub fn temporadas_con(
    b: &Biblioteca,
    clave: &str,
    serie: Option<&Serie>,
    hoy: &str,
) -> Vec<Temporada> {
    let mut hay: BTreeMap<Option<u32>, BTreeMap<u32, Capitulo>> = BTreeMap::new();
    let suyos = b.por_obra.suyos(clave).iter().map(|i| &b.fichas[*i]);
    for f in suyos.filter(|f| f.e.tirado == 0) {
        let (Some(o), Some(p)) = (&f.obra, &f.parte) else {
            continue;
        };
        if o.clave != clave {
            continue;
        }
        let c = hay
            .entry(p.temporada)
            .or_default()
            .entry(p.desde)
            .or_insert_with(|| Capitulo {
                numero: p.desde,
                hasta: p.hasta,
                ids: Vec::new(),
                fecha: None,
                de_fecha: p.de_fecha,
            });
        c.hasta = c.hasta.max(p.hasta);
        c.ids.push(f.e.id);
    }
    for c in hay.values_mut().flat_map(BTreeMap::values_mut) {
        c.ids
            .sort_by_key(|id| std::cmp::Reverse(b.ficha(*id).map(|f| f.e.tamano)));
    }
    if let Some(serie) = serie {
        for t in serie.temporadas.iter().filter(|t| t.numero > 0) {
            // De corrido, los archivos no dicen temporada y su ficha solo tiene una.
            let suya = if serie.corrida && hay.contains_key(&None) {
                None
            } else {
                Some(t.numero)
            };
            let de_corrido = !serie.corrida && hay.keys().all(Option::is_none);
            if de_corrido {
                break;
            }
            completar(hay.entry(suya).or_default(), &t.episodios, hoy);
        }
        hay.retain(|_, c| !c.is_empty());
    }
    hay.into_iter()
        .map(|(numero, c)| Temporada {
            numero,
            capitulos: c.into_values().collect(),
        })
        .collect()
}

fn completar(hay: &mut BTreeMap<u32, Capitulo>, publicos: &[Episodio], hoy: &str) {
    let ultimo = publicos.iter().map(|e| e.numero).max().unwrap_or(0);
    // Con un número que su ficha no tiene, cuentan de otra manera.
    if hay
        .values()
        .any(|c| c.de_fecha || c.numero > ultimo && c.numero > 0)
    {
        return;
    }
    let cubiertos: BTreeSet<u32> = hay.values().flat_map(|c| c.numero..=c.hasta).collect();
    for e in publicos {
        if let Some(c) = hay.get_mut(&e.numero) {
            c.fecha = Some(e.fecha.clone()).filter(|f| !f.is_empty());
        } else if !cubiertos.contains(&e.numero) && !e.fecha.is_empty() && e.fecha.as_str() <= hoy {
            hay.insert(
                e.numero,
                Capitulo {
                    numero: e.numero,
                    hasta: e.numero,
                    ids: Vec::new(),
                    fecha: Some(e.fecha.clone()),
                    de_fecha: false,
                },
            );
        }
    }
}

/// El siguiente que se va a emitir: temporada, episodio y día.
pub fn proximo(d: &Detalle, hoy: &str) -> Option<(u32, u32, String)> {
    let serie = d.serie.as_ref()?;
    serie
        .temporadas
        .iter()
        .flat_map(|t| t.episodios.iter().map(move |e| (t.numero, e)))
        .filter(|(_, e)| e.fecha.as_str() > hoy)
        .min_by(|a, b| a.1.fecha.cmp(&b.1.fecha))
        .map(|(t, e)| (t, e.numero, e.fecha.clone()))
}

/// ¿Se puede preguntar por ella? Ni lo de adultos ni lo que no consta que sea una obra.
pub fn se_pregunta(f: &Ficha) -> bool {
    !f.adulta
        && f.e.tirado == 0
        && matches!(f.l.clase, Clase::Series | Clase::Peliculas)
        // Lo que ha bajado la app también es algo publicado, aunque su nombre no lo diga.
        && f.obra
            .as_ref()
            .is_some_and(|o| (o.publica || f.e.bajado) && !o.titulo.is_empty())
}

#[cfg(test)]
mod pruebas;
