//! Poner cada cosa en su carpeta: propone cómo quedaría, por serie y temporada, disco, autor o número, y no
//! toca nada hasta que se dice que sí. Se hace entero o no se hace, y se deshace entero.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use undaload_engines::biblioteca::datos::{self, Datos};
use undaload_engines::directa::nombre_elegido;
use undaload_engines::manager::CambioDeSitio;
use undaload_engines::{EngineKind, descomprimir};

use serde::{Deserialize, Serialize};
use undaload_engines::biblioteca::nfo::{self, De, Nfo};
use undaload_sources::comic;
use undaload_sources::fichas::detalle::Detalle;

use super::acciones::{Cuadro, cuadro, en_fondo};
use super::{Clase, Ficha, Noticia, fila_de, filas_por_id, obras};
use crate::consultor::ahora;
use crate::descarga::Acceso;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

/// Lo que se considera recién llegado.
const NUEVO: i64 = 7 * 24 * 60 * 60;

/// Cómo se llaman las carpetas y los archivos al ordenarlos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Estilo {
    /// «Silo/Temporada 1/Silo - S01E03».
    #[default]
    Casa,
    /// «Silo/Temporada 1/Silo 1x03».
    Corto,
    /// Como lo piden Plex y Jellyfin: «Silo (2023)/Season 01/Silo (2023) - S01E03». Los dos exigen «Season», en
    /// inglés, y el año; de una película, su carpeta. Leído en sus manuales el 23-dic-2026.
    Servidor,
    /// En su carpeta, con el nombre que traen.
    ComoVienen,
}

impl Estilo {
    pub const TODOS: [Self; 4] = [Self::Casa, Self::Corto, Self::Servidor, Self::ComoVienen];

    /// Se elige viendo cómo queda.
    pub fn ejemplo(self) -> &'static str {
        match self {
            Self::Casa => "Silo - S01E03",
            Self::Corto => "Silo 1x03",
            Self::Servidor => t!("Para Plex o Jellyfin"),
            Self::ComoVienen => t!("Con su nombre"),
        }
    }
}

/// Algo que cambiaría de sitio.
#[derive(Clone, Debug, PartialEq)]
pub struct Propuesta {
    /// Dónde está.
    pub de: PathBuf,
    /// Dónde quedaría.
    pub a: PathBuf,
    /// La carpeta de la que no sale: las dos rutas se enseñan desde ella.
    pub base: PathBuf,
    /// Lo que va con él: subtítulos, carátula.
    con: Vec<(PathBuf, PathBuf)>,
    /// La persona la ha quitado del plan.
    pub quitada: bool,
    /// Hay otra que acabaría igual, o ya hay algo ahí: llevará un número.
    pub choca: bool,
}

/// Cómo quedarían las carpetas.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Lo que se ha mirado.
    pub ids: Vec<i64>,
    /// Lo que dice de sí mismo cada uno, leído una vez.
    datos: HashMap<PathBuf, Option<Datos>>,
    /// Aún se está mirando.
    pub leyendo: bool,
    pub propuestas: Vec<Propuesta>,
    /// Ya estaban en su sitio.
    pub en_su_sitio: usize,
    /// Los que se quedan donde están, contados por su porqué.
    pub se_quedan: BTreeMap<&'static str, usize>,
    /// Cómo se llaman.
    pub estilo: Estilo,
    /// Dejar junto a cada obra su ficha, para otros programas.
    pub con_fichas: bool,
    fichas: Vec<(PathBuf, String)>,
    pub solo_nuevo: bool,
    /// Nadie lo está mirando: es lo que acaba de llegar, y se aplica solo.
    solo: bool,
}

/// Uno de los que se van a colocar, con lo que hace falta saber de él.
#[derive(Clone)]
struct Pieza {
    ficha: Ficha,
    /// La carpeta que se ordena.
    base: PathBuf,
    /// Va dentro de una descarga de varios archivos, que se mueve entera.
    descarga: Option<PathBuf>,
    /// Por qué no se mueve.
    no: Option<&'static str>,
}

/// Propone poner en carpetas lo elegido o, sin nada elegido, todo lo que se ve.
pub fn las_que_se_ven(s: &mut State) {
    let elegidos = s.biblioteca.elegidos();
    proponer(s, (!elegidos.is_empty()).then_some(elegidos));
}

/// Propone cómo ordenar unos cuantos; sin decir cuáles, todos los que se están viendo.
pub fn proponer(s: &mut State, ids: Option<Vec<i64>>) {
    let ids = ids.unwrap_or_else(|| {
        s.biblioteca
            .entradas
            .iter()
            .flat_map(|e| e.ids.iter().copied())
            .collect()
    });
    if ids.is_empty() {
        s.avisar(Tono::Bien, t!("Aquí no hay nada que ordenar"));
        return;
    }
    let plan = Plan {
        ids,
        datos: HashMap::new(),
        leyendo: true,
        propuestas: Vec::new(),
        en_su_sitio: 0,
        se_quedan: BTreeMap::new(),
        estilo: s.preferencias.biblioteca.estilo,
        con_fichas: false,
        fichas: Vec::new(),
        solo_nuevo: false,
        solo: false,
    };
    cuadro(s, Cuadro::Organizar(Box::new(plan.clone())));
    pensar(s, plan);
}

/// Vuelve a pensarlo con otras reglas.
pub fn cambiar(s: &mut State, cambio: impl FnOnce(&mut Plan)) {
    let Some(Dialogo::Biblioteca(Cuadro::Organizar(plan))) = &mut s.dialogo else {
        return;
    };
    cambio(plan);
    plan.leyendo = true;
    let plan = plan.as_ref().clone();
    pensar(s, plan);
}

/// Quita una del plan, o la vuelve a poner.
pub fn alternar(s: &mut State, i: usize) {
    if let Some(Dialogo::Biblioteca(Cuadro::Organizar(plan))) = &mut s.dialogo
        && let Some(p) = plan.propuestas.get_mut(i)
    {
        p.quitada = !p.quitada;
    }
}

fn pensar(s: &State, mut plan: Plan) {
    let filas = filas_por_id(s);
    let raices: Vec<PathBuf> = s
        .biblioteca
        .carpetas
        .iter()
        .map(|(c, _)| c.clone())
        .chain(s.biblioteca.general.clone())
        .collect();
    let desde = ahora() - NUEVO;
    let piezas: Vec<Pieza> = plan
        .ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .filter(|f| !plan.solo_nuevo || f.e.anadido >= desde)
        .filter_map(|f| {
            let base = raices
                .iter()
                .filter(|r| f.e.ruta.starts_with(r))
                .max_by_key(|r| r.components().count())?
                .clone();
            let fila = fila_de(&filas, &f.e);
            let entera = fila
                .and_then(|d| d.ruta.as_deref())
                .map(PathBuf::from)
                .filter(|r| *r != f.e.ruta);
            let suelto = fila.is_some_and(|d| s.sueltos.contains_key(&d.id));
            let no = if fila.is_some_and(|d| s.propias.contains(&d.id)) {
                Some(t!("los compartes desde donde están"))
            } else if fila.is_some_and(|d| d.motor == EngineKind::Amule) {
                Some(t!("eD2k los comparte desde su carpeta"))
            } else if suelto {
                Some(t!(
                    "su torrent los tiene sueltos en una carpeta con más cosas"
                ))
            } else if super::acceso(s, fila, &f.e) != Acceso::Libre {
                Some(t!("el análisis no los ha dado por buenos"))
            } else if f.e.falta
                || !matches!(
                    super::donde(s, fila, &f.e),
                    super::Donde::Aqui | super::Donde::EnLaNube
                )
            {
                Some(t!("no están a mano"))
            } else if f.e.solo_lectura {
                Some(t!("su disco no deja cambiar nada"))
            } else {
                None
            };
            Some(Pieza {
                ficha: f.clone(),
                base,
                descarga: entera,
                no,
            })
        })
        .collect();
    let buzon = s.entorno.buzon();
    let saber = &s.biblioteca.saber;
    let con_detalle: Vec<_> = if plan.con_fichas {
        piezas
            .iter()
            .filter(|p| p.no.is_none() && !p.ficha.adulta)
            .map(|p| {
                let o = p.ficha.obra.as_ref();
                let d = o.and_then(|o| saber.detalle(&o.clave)).cloned();
                (p.ficha.e.ruta.clone(), p.ficha.clone(), d)
            })
            .collect()
    } else {
        Vec::new()
    };
    s.entorno.runtime.spawn_blocking(move || {
        for p in piezas
            .iter()
            .filter(|p| p.no.is_none() && !p.ficha.e.en_nube)
        {
            // De lo demás basta el nombre.
            let leer = matches!(p.ficha.l.clase, Clase::Musica | Clase::Libros)
                || p.ficha.l.clase == Clase::Comics && p.ficha.l.puesto.is_none();
            if leer {
                plan.datos
                    .entry(p.ficha.e.ruta.clone())
                    .or_insert_with(|| con_lo_corregido(datos::leer(&p.ficha.e.ruta), &p.ficha));
            }
        }
        colocar(&mut plan, piezas);
        plan.fichas = fichas_de(&plan, &con_detalle);
        plan.leyendo = false;
        buzon.enviar(Evento::Biblioteca(Noticia::Plan(Box::new(plan))));
    });
}

/// Lo que dice el archivo, con lo que haya corregido la persona encima.
fn con_lo_corregido(datos: Option<Datos>, f: &Ficha) -> Option<Datos> {
    let Some(d) = &f.l.dice else { return datos };
    let mut suyos = datos.unwrap_or_default();
    suyos.titulo = d.titulo.clone().or(suyos.titulo);
    suyos.autor = d.autor.clone().or(suyos.autor);
    suyos.serie = d.serie.clone().or(suyos.serie);
    suyos.numero = d.numero.or(suyos.numero);
    (suyos != Datos::default()).then_some(suyos)
}

/// Ha llegado lo que se propone.
pub(super) fn recibir(s: &mut State, plan: Plan) {
    if plan.solo {
        aplicar_plan(s, &plan);
        return;
    }
    // Si se cerró el cuadro o se pidió otra cosa, ya no viene a cuento.
    if let Some(Dialogo::Biblioteca(Cuadro::Organizar(puesto))) = &mut s.dialogo
        && puesto.ids == plan.ids
        && (puesto.estilo, puesto.con_fichas, puesto.solo_nuevo)
            == (plan.estilo, plan.con_fichas, plan.solo_nuevo)
    {
        **puesto = plan;
    }
}

/// Aplica lo que hay en el cuadro.
pub fn aplicar(s: &mut State) {
    let Some(Dialogo::Biblioteca(Cuadro::Organizar(plan))) = s.dialogo.take() else {
        return;
    };
    s.biblioteca.ordenando = plan.elegidas() > 0;
    aplicar_plan(s, &plan);
}

fn aplicar_plan(s: &mut State, plan: &Plan) {
    let cambios = plan.cambios();
    let fichas = plan.fichas.clone();
    if cambios.is_empty() && fichas.is_empty() {
        return;
    }
    let cuantos = match plan.elegidas() {
        0 => t!("sus fichas").to_owned(),
        1 => t!("1 elemento").to_owned(),
        n => tf!("{} elementos", formato::cantidad(n as u64)),
    };
    let titulo = tf!("Ordenar {cuantos}");
    let dicho = match plan.elegidas() {
        0 => t!("Fichas escritas junto a lo suyo").to_owned(),
        _ => tf!("{} en su carpeta", formato::mayuscula(&cuantos)),
    };
    en_fondo(s, titulo.clone(), dicho, move |motores, avance| {
        Box::pin(async move {
            motores
                .cambiar_de_sitio_con(&titulo, cambios, fichas, avance)
                .await
        })
    });
}

impl Plan {
    /// Cuántas fichas se van a dejar.
    pub fn con_cuantas_fichas(&self) -> usize {
        self.fichas.len()
    }

    /// Cuántas se van a mover.
    pub fn elegidas(&self) -> usize {
        self.propuestas.iter().filter(|p| !p.quitada).count()
    }

    pub fn chocan(&self) -> usize {
        self.propuestas
            .iter()
            .filter(|p| !p.quitada && p.choca)
            .count()
    }

    fn cambios(&self) -> Vec<CambioDeSitio> {
        self.propuestas
            .iter()
            .filter(|p| !p.quitada)
            .flat_map(|p| std::iter::once((&p.de, &p.a)).chain(p.con.iter().map(|(d, a)| (d, a))))
            .filter_map(|(de, a)| {
                Some(CambioDeSitio {
                    de: de.clone(),
                    carpeta: a.parent()?.to_owned(),
                    nombre: a.file_name()?.to_str()?.to_owned(),
                })
            })
            .collect()
    }
}

/// Decide dónde iría cada uno. Lo que viene en una misma descarga va junto.
fn colocar(plan: &mut Plan, piezas: Vec<Pieza>) {
    plan.propuestas.clear();
    plan.se_quedan.clear();
    plan.en_su_sitio = 0;
    // De las que hay más de una copia, cada una dice cuál es.
    let mut cuantas: HashMap<String, usize> = HashMap::new();
    for p in &piezas {
        *cuantas.entry(obras::clave_de_marca(&p.ficha)).or_default() += 1;
    }
    let varias: HashSet<String> = cuantas
        .into_iter()
        .filter_map(|(c, n)| (n > 1).then_some(c))
        .collect();
    let mut juntas: BTreeMap<PathBuf, Vec<Pieza>> = BTreeMap::new();
    let mut hay = Vec::new();
    for p in piezas {
        if let Some(no) = p.no {
            *plan.se_quedan.entry(no).or_default() += 1;
        } else if let Some(d) = &p.descarga {
            juntas.entry(d.clone()).or_default().push(p);
        } else {
            let datos = plan.datos.get(&p.ficha.e.ruta).cloned().flatten();
            let a = destino(&p.ficha, datos.as_ref(), &p.base, plan.estilo, &varias);
            hay.push((p.ficha.e.ruta.clone(), a, p.base, p.ficha.l.clase));
        }
    }
    for (ruta, suyas) in juntas {
        let primera = &suyas[0];
        let iguales = suyas
            .iter()
            .all(|p| p.ficha.l.clase == primera.ficha.l.clase && grupo(p) == grupo(primera));
        if !iguales {
            *plan
                .se_quedan
                .entry(t!("vienen juntos en un torrent y son cosas distintas"))
                .or_default() += suyas.len();
            continue;
        }
        let datos = plan.datos.get(&primera.ficha.e.ruta).cloned().flatten();
        let Some(a) = destino_de_carpeta(primera, datos.as_ref(), &ruta, suyas.len(), plan.estilo)
        else {
            plan.en_su_sitio += suyas.len();
            continue;
        };
        hay.push((ruta, Some(a), primera.base.clone(), primera.ficha.l.clase));
    }
    let mut destinos: HashSet<String> = HashSet::new();
    for (de, a, base, clase) in hay {
        let Some(a) = a.filter(|a| *a != de) else {
            plan.en_su_sitio += 1;
            continue;
        };
        // Cambiar solo mayúsculas no es chocar con nadie.
        let mismo = formato::llano(&a.to_string_lossy()) == formato::llano(&de.to_string_lossy());
        let choca = !destinos.insert(a.to_string_lossy().to_lowercase())
            || !mismo && a.symlink_metadata().is_ok();
        let con =
            if matches!(clase, Clase::Peliculas | Clase::Series | Clase::Videos) && de.is_file() {
                acompanantes(&de, &a)
            } else {
                Vec::new()
            };
        plan.propuestas.push(Propuesta {
            de,
            a,
            base,
            con,
            quitada: false,
            choca,
        });
    }
}

fn grupo(p: &Pieza) -> Option<&str> {
    p.ficha.l.grupo.as_ref().map(|g| g.clave.as_str())
}

/// Un nombre que vale para un archivo; lo que no puede llevar, se cambia por algo parecido.
fn nombre(texto: &str) -> Option<String> {
    let claro = texto.replace(['/', ':'], " - ").replace(" · ", " ");
    nombre_elegido(claro.trim())
}

/// Dónde iría un archivo suelto. Nada si no se sabe lo bastante para moverlo.
fn destino(
    f: &Ficha,
    datos: Option<&Datos>,
    base: &Path,
    estilo: Estilo,
    varias: &HashSet<String>,
) -> Option<PathBuf> {
    let suyo = f.e.ruta.file_name()?.to_str()?;
    let punto =
        f.e.ruta
            .extension()
            .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    if f.adulta {
        let suya = base.join(super::lectura::CARPETA_ADULTOS);
        return Some(if f.e.ruta.starts_with(&suya) {
            f.e.ruta.clone()
        } else {
            suya.join(suyo)
        });
    }
    let raiz = base.join(f.l.clase.titulo());
    let llamado = |claro: Option<String>| {
        claro
            .filter(|_| estilo != Estilo::ComoVienen)
            .and_then(|c| nombre(&format!("{c}{punto}")))
            .unwrap_or_else(|| suyo.to_owned())
    };
    let en = |carpetas: &[Option<String>], claro: Option<String>| {
        let mut ruta = raiz.clone();
        for c in carpetas.iter().flatten() {
            ruta.push(nombre(c)?);
        }
        Some(ruta.join(llamado(claro)))
    };
    match f.l.clase {
        Clase::Series => {
            let (serie, temporada) = serie_de(f, estilo)?;
            let mut claro = f.parte.map(|p| nombre_de_capitulo(&serie, &p, estilo));
            if estilo == Estilo::Servidor
                && let Some(c) = &mut claro
            {
                c.push_str(&cual_es(f, varias));
            }
            en(&[Some(serie), temporada], claro)
        }
        Clase::Peliculas if estilo == Estilo::Servidor && f.obra.is_some() => {
            // La copia tiene que empezar justo como su carpeta.
            let suyo = f.l.titulo.clone();
            let claro = format!("{suyo}{}", cual_es(f, varias));
            en(&[Some(suyo)], Some(claro))
        }
        Clase::Peliculas => en(&[], Some(f.l.titulo.clone())),
        Clase::Musica => {
            let (autor, disco) = disco_de(f, datos)?;
            let claro = datos.and_then(|d| {
                let titulo = d.titulo.clone()?;
                Some(d.numero.map_or(titulo.clone(), |n| match d.disco {
                    Some(disco) if disco > 1 => format!("{disco}-{n:02} {titulo}"),
                    _ => format!("{n:02} {titulo}"),
                }))
            });
            en(&[Some(autor), disco], claro)
        }
        Clase::Comics => {
            let (serie, parte) = datos
                .and_then(|d| Some((d.serie.clone()?, format!("#{:02}", d.numero?))))
                .or_else(|| {
                    let c = comic::leer(&f.e.ruta.file_name()?.to_string_lossy());
                    let parte = c.parte_de_archivo().filter(|_| !c.serie.is_empty())?;
                    Some((formato::titulo(&c.serie), parte))
                })?;
            let claro = format!("{serie} {parte}");
            en(&[Some(serie)], Some(claro))
        }
        Clase::Libros => {
            let d = datos?;
            let titulo = d.titulo.clone()?;
            let claro = match (&d.serie, d.numero) {
                (Some(serie), Some(n)) => format!("{serie} {n:02} - {titulo}"),
                _ => titulo,
            };
            en(std::slice::from_ref(&d.autor), Some(claro))
        }
        // De lo demás no se inventa nada: solo se recoge lo que está suelto en la raíz.
        _ => (f.e.ruta.parent() == Some(base)).then(|| raiz.join(suyo)),
    }
}

/// «Silo - S01E03», «Silo 1x03», «Silo (2023) - S01E01-E02».
fn nombre_de_capitulo(serie: &str, p: &obras::Parte, estilo: Estilo) -> String {
    let Some(t) = p.temporada else {
        if p.de_fecha {
            // Así se ordenan solos, y así los piden los servidores.
            let (d, m, a) = (p.desde % 100, p.desde / 100 % 100, p.desde / 10_000);
            return format!("{serie} - {a}-{m:02}-{d:02}");
        }
        return format!("{serie} - {}", p.escrita());
    };
    let (e, hasta) = (p.desde, p.hasta);
    match estilo {
        Estilo::Corto if hasta > e => format!("{serie} {t}x{e:02}-{hasta:02}"),
        Estilo::Corto => format!("{serie} {t}x{e:02}"),
        _ if hasta > e => format!("{serie} - S{t:02}E{e:02}-E{hasta:02}"),
        _ => format!("{serie} - S{t:02}E{e:02}"),
    }
}

/// « - 2160p», para distinguir las copias de lo mismo. Nada si solo hay una.
fn cual_es(f: &Ficha, varias: &HashSet<String>) -> String {
    if !varias.contains(&obras::clave_de_marca(f)) {
        return String::new();
    }
    let nombre = f.e.ruta.file_name().unwrap_or_default().to_string_lossy();
    let lineas = undaload_sources::publicacion::leer(&nombre, false).lineas;
    lineas.map_or_else(|| format!(" - {}", f.formato()), |n| format!(" - {n}p"))
}

/// Las fichas que se dejarían junto a cada obra: una por película y una por serie.
fn fichas_de(
    plan: &Plan,
    piezas: &[(PathBuf, Ficha, Option<Arc<Detalle>>)],
) -> Vec<(PathBuf, String)> {
    let queda = |ruta: &Path| {
        let suya = plan.propuestas.iter().filter(|p| !p.choca);
        suya.filter(|p| p.de == ruta)
            .map(|p| p.a.clone())
            .next()
            .unwrap_or_else(|| ruta.to_owned())
    };
    let mut hay: BTreeMap<PathBuf, String> = BTreeMap::new();
    for (ruta, f, d) in piezas {
        let (Some(o), Some(d)) = (&f.obra, d) else {
            continue;
        };
        let a = queda(ruta);
        let (donde, de) = if o.serie {
            let carpeta = a.parent().map(|c| match f.parte.and_then(|p| p.temporada) {
                Some(_) => c.parent().unwrap_or(c),
                None => c,
            });
            let Some(carpeta) = carpeta else { continue };
            (carpeta.join("tvshow.nfo"), De::Serie)
        } else {
            (a.with_extension("nfo"), De::Pelicula)
        };
        hay.entry(donde)
            .or_insert_with(|| nfo::escribir(&en_nfo(d, de)));
    }
    hay.into_iter().collect()
}

fn en_nfo(d: &Detalle, de: De) -> Nfo {
    Nfo {
        de,
        titulo: d.nombre.clone(),
        original: d.otros.first().cloned(),
        año: d.año,
        sinopsis: d.sinopsis.clone(),
        generos: d.generos.clone(),
        direccion: d.direccion.clone(),
        reparto: d
            .reparto
            .iter()
            .map(|q| (q.nombre.clone(), q.papel.clone()))
            .collect(),
        nota: d.nota,
        minutos: d.minutos,
        imdb: d.imdb.clone(),
        parte: None,
    }
}

/// Dónde iría la carpeta de una descarga de varios archivos.
fn destino_de_carpeta(
    p: &Pieza,
    datos: Option<&Datos>,
    ruta: &Path,
    cuantas: usize,
    estilo: Estilo,
) -> Option<PathBuf> {
    let raiz = p.base.join(p.ficha.l.clase.titulo());
    let a = match p.ficha.l.clase {
        Clase::Series => {
            let (serie, temporada) = serie_de(&p.ficha, estilo)?;
            let serie = raiz.join(nombre(&serie)?);
            match temporada {
                Some(t) => serie.join(t),
                None => serie,
            }
        }
        Clase::Musica => {
            let (autor, disco) = disco_de(&p.ficha, datos)?;
            raiz.join(nombre(&autor)?).join(nombre(&disco?)?)
        }
        Clase::Peliculas if cuantas == 1 => raiz.join(nombre(&p.ficha.l.titulo)?),
        Clase::Comics => raiz.join(nombre(&p.ficha.l.grupo.as_ref()?.titulo)?),
        _ if ruta.parent() == Some(p.base.as_path()) => raiz.join(ruta.file_name()?),
        _ => return None,
    };
    (a != ruta).then_some(a)
}

/// Las carpetas de una serie: la suya y la de su temporada.
fn serie_de(f: &Ficha, estilo: Estilo) -> Option<(String, Option<String>)> {
    let o = f.obra.as_ref().filter(|o| o.serie)?;
    let p = f.parte?;
    let servidor = estilo == Estilo::Servidor;
    let serie = match o.año {
        Some(a) if servidor => format!("{} ({a})", o.titulo),
        _ => o.titulo.clone(),
    };
    let temporada = match p.temporada {
        Some(t) if servidor => Some(format!("Season {t:02}")),
        Some(t) => Some(format!("Temporada {t}")),
        None => None,
    };
    Some((serie, temporada))
}

/// Quién y qué disco: lo que diga el archivo o, si no, su carpeta, «Nina Simone - Montreux».
fn disco_de(f: &Ficha, datos: Option<&Datos>) -> Option<(String, Option<String>)> {
    if let Some(d) = datos
        && let Some(autor) = &d.autor
    {
        return Some((autor.clone(), d.serie.clone()));
    }
    let (autor, disco) = f.l.grupo.as_ref()?.titulo.split_once(" - ")?;
    Some((autor.trim().to_owned(), Some(disco.trim().to_owned())))
}

/// Los subtítulos y demás que se llaman como el vídeo: van con él, y se siguen llamando como él.
pub(super) fn acompanantes(de: &Path, a: &Path) -> Vec<(PathBuf, PathBuf)> {
    let (Some(carpeta), Some(base), Some(nueva), Some(destino)) = (
        de.parent(),
        de.file_stem().and_then(|n| n.to_str()),
        a.file_stem().and_then(|n| n.to_str()),
        a.parent(),
    ) else {
        return Vec::new();
    };
    std::fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let nombre = e.file_name().into_string().ok()?;
            let resto = nombre.strip_prefix(base)?;
            let suya = resto.starts_with('.')
                && e.path() != de
                && e.file_type().ok()?.is_file()
                && !descomprimir::es_comprimido(&e.path())
                && super::visor::Especie::de(&e.path()) != super::visor::Especie::Video;
            suya.then(|| (e.path(), destino.join(format!("{nueva}{resto}"))))
        })
        .collect()
}

/// Lleva a su carpeta lo que acaba de llegar, si la persona lo ha pedido y el análisis lo da por bueno.
pub(super) fn lo_que_llega(s: &mut State) {
    let b = &mut s.biblioteca;
    let Some(vistas) = &mut b.ya_colocadas else {
        // Lo que había al abrir ya está donde la persona lo quiso.
        b.ya_colocadas = Some(b.rutas.descargas().clone());
        return;
    };
    let nuevas: HashSet<String> = b.rutas.descargas().difference(vistas).cloned().collect();
    if nuevas.is_empty() {
        return;
    }
    if !s.preferencias.biblioteca.ordenar_lo_que_llega {
        vistas.extend(nuevas);
        return;
    }
    let por_colocar: Vec<(String, i64)> = b
        .fichas
        .iter()
        .filter_map(|f| Some((f.e.descarga.clone()?, f.e.id)))
        .filter(|(d, _)| nuevas.contains(d))
        .collect();
    if por_colocar.is_empty() || s.biblioteca.en_marcha.is_some() {
        return;
    }
    let filas = filas_por_id(s);
    let mut ids = Vec::new();
    let mut listas = HashSet::new();
    for (d, id) in por_colocar {
        let Some(f) = s.biblioteca.ficha(id) else {
            continue;
        };
        if super::acceso(s, fila_de(&filas, &f.e), &f.e) == Acceso::Libre {
            ids.push(id);
            listas.insert(d);
        }
    }
    if ids.is_empty() {
        return;
    }
    if let Some(vistas) = &mut s.biblioteca.ya_colocadas {
        vistas.extend(listas);
    }
    pensar(
        s,
        Plan {
            ids,
            datos: HashMap::new(),
            leyendo: true,
            propuestas: Vec::new(),
            en_su_sitio: 0,
            se_quedan: BTreeMap::new(),
            estilo: s.preferencias.biblioteca.estilo,
            con_fichas: false,
            fichas: Vec::new(),
            solo_nuevo: false,
            solo: true,
        },
    );
}

/// Un plan ya pensado, para las escenas.
pub(crate) fn de_muestra(propuestas: Vec<Propuesta>) -> Plan {
    Plan {
        ids: Vec::new(),
        datos: HashMap::new(),
        leyendo: false,
        propuestas,
        en_su_sitio: 12,
        se_quedan: BTreeMap::from([(t!("eD2k los comparte desde su carpeta"), 2)]),
        estilo: Estilo::Casa,
        con_fichas: false,
        fichas: Vec::new(),
        solo_nuevo: false,
        solo: false,
    }
}

impl Propuesta {
    /// Una para las escenas.
    pub(crate) fn de_muestra(de: &str, a: &str, choca: bool) -> Self {
        let base = PathBuf::from("/yo/Undaload");
        Self {
            de: base.join(de),
            a: base.join(a),
            base,
            con: Vec::new(),
            quitada: false,
            choca,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biblioteca::Lectura;
    use undaload_engines::store::Elemento;

    const BASE: &str = "/yo/Undaload";

    fn pieza(ruta: &str, descarga: Option<&str>) -> Pieza {
        let ruta = Path::new(BASE).join(ruta);
        let l = Lectura::de(&ruta, false, &[BASE.into()]);
        let e = Elemento {
            ruta,
            ..Elemento::default()
        };
        Pieza {
            ficha: Ficha::nueva(e, l),
            base: BASE.into(),
            descarga: descarga.map(|d| Path::new(BASE).join(d)),
            no: None,
        }
    }

    fn plan(piezas: Vec<Pieza>, datos: &[(&str, Datos)]) -> Plan {
        let mut plan = de_muestra(Vec::new());
        plan.datos = datos
            .iter()
            .map(|(r, d)| (Path::new(BASE).join(r), Some(d.clone())))
            .collect();
        colocar(&mut plan, piezas);
        plan
    }

    fn a(p: &Plan) -> Vec<String> {
        p.propuestas
            .iter()
            .map(|p| p.a.strip_prefix(BASE).unwrap().display().to_string())
            .collect()
    }

    #[test]
    fn cada_cosa_va_a_su_carpeta_con_un_nombre_que_se_entiende() {
        let de = |autor: &str, serie: &str, titulo: &str, n| Datos {
            titulo: Some(titulo.into()),
            autor: Some(autor.into()),
            serie: (!serie.is_empty()).then(|| serie.into()),
            numero: n,
            ..Datos::default()
        };
        let p = plan(
            vec![
                pieza("Metropolis.1927.2160p.x265-GRUPO.mkv", None),
                pieza("Silo.S02E05.HDR.VOSE.mkv", None),
                pieza("PC_ep_38_es.cbz", None),
                pieza("cosa.epub", None),
                pieza("03.flac", None),
                pieza("qwen.gguf", None),
                pieza("Cosas mías/apuntes.txt", None),
            ],
            &[
                ("PC_ep_38_es.cbz", de("", "Pepper&Carrot", "", Some(38))),
                (
                    "cosa.epub",
                    de("Miguel de Cervantes", "", "Don Quijote", None),
                ),
                (
                    "03.flac",
                    de("Nina Simone", "Montreux", "Sinnerman", Some(3)),
                ),
            ],
        );
        assert_eq!(
            a(&p),
            [
                "Películas/Metropolis (1927).mkv",
                "Series/Silo/Temporada 2/Silo - S02E05.mkv",
                "Cómics/Pepper&Carrot/Pepper&Carrot #38.cbz",
                "Libros/Miguel de Cervantes/Don Quijote.epub",
                "Música/Nina Simone/Montreux/03 Sinnerman.flac",
                "Modelos/qwen.gguf",
            ]
        );
        assert_eq!(
            p.en_su_sitio, 1,
            "lo que la persona puso en su carpeta se queda"
        );
        // Otra vez, sobre lo ya ordenado, no hay nada que hacer.
        let otra = plan(
            vec![
                pieza("Películas/Metropolis (1927).mkv", None),
                pieza("Series/Silo/Temporada 2/Silo - S02E05.mkv", None),
                pieza("Cómics/Pepper&Carrot/Pepper&Carrot #38.cbz", None),
            ],
            &[],
        );
        assert_eq!((a(&otra), otra.en_su_sitio), (Vec::new(), 3));
    }

    /// El tomo, los decimales y los anuales se conservan en el nombre, y ordenarlo otra vez no lo cambia.
    #[test]
    fn un_comic_se_ordena_sin_perder_cual_es() {
        let piezas = |nombres: &[&str]| nombres.iter().map(|n| pieza(n, None)).collect();
        let p = plan(
            piezas(&[
                "Faros v4 c021 [Grupo].cbz",
                "Faros 7.5 (2020) (digital).cbz",
                "Faros Annual 1 (2021).cbz",
            ]),
            &[],
        );
        let puestos = a(&p);
        assert_eq!(
            puestos,
            [
                "Cómics/Faros/Faros v04 #21.cbz",
                "Cómics/Faros/Faros #07.5.cbz",
                "Cómics/Faros/Faros Annual #01.cbz",
            ]
        );
        let ya: Vec<&str> = puestos.iter().map(String::as_str).collect();
        let otra = plan(piezas(&ya), &[]);
        assert_eq!((a(&otra), otra.en_su_sitio), (Vec::new(), 3));
    }

    #[test]
    fn un_torrent_de_varios_va_entero_y_lo_mezclado_se_queda_junto() {
        let p = plan(
            vec![
                pieza("Silo.S02.1080p/Silo.S02E01.mkv", Some("Silo.S02.1080p")),
                pieza("Silo.S02.1080p/Silo.S02E02.mkv", Some("Silo.S02.1080p")),
                pieza("Lote/Uno.2001.mkv", Some("Lote")),
                pieza("Lote/libro.epub", Some("Lote")),
            ],
            &[],
        );
        assert_eq!(a(&p), ["Series/Silo/Temporada 2"]);
        assert_eq!(p.propuestas[0].de, Path::new(BASE).join("Silo.S02.1080p"));
        assert_eq!(p.se_quedan.values().sum::<usize>(), 2);
    }

    #[test]
    fn lo_que_no_se_sabe_no_se_mueve_y_lo_que_choca_se_dice() {
        let p = plan(
            vec![
                pieza("Libros/raro.epub", None),
                pieza("Música/pista.mp3", None),
                pieza("a/Silo.S02E05.mkv", None),
                pieza("b/Silo.2x05.mkv", None),
            ],
            &[],
        );
        assert_eq!(p.en_su_sitio, 2);
        assert_eq!((p.propuestas.len(), p.chocan()), (2, 1));
        let mut raro = p.clone();
        raro.propuestas[1].quitada = true;
        assert_eq!(
            (raro.elegidas(), raro.chocan(), raro.cambios().len()),
            (1, 0, 1)
        );
        // Un título con barras no crea carpetas ni se sale de su sitio.
        assert_eq!(
            nombre("AC/DC: en vivo").as_deref(),
            Some("AC - DC -  en vivo")
        );
        assert_eq!(nombre("../../fuera").map(|n| n.contains('/')), Some(false));
    }

    #[test]
    fn los_subtitulos_van_con_su_video() {
        let b = std::env::temp_dir().join(format!("undaload-acompana-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        for n in [
            "Peli.x265.mkv",
            "Peli.x265.es.srt",
            "Peli.x265.jpg",
            "Peli.x265.zip",
            "Otra.srt",
        ] {
            std::fs::write(b.join(n), "x").unwrap();
        }
        let mut hay = acompanantes(&b.join("Peli.x265.mkv"), Path::new("/a/Peli (1927).mkv"));
        hay.sort();
        let van: Vec<_> = hay.iter().map(|(_, a)| a.display().to_string()).collect();
        assert_eq!(van, ["/a/Peli (1927).es.srt", "/a/Peli (1927).jpg"]);
        std::fs::remove_dir_all(&b).unwrap();
    }
}
