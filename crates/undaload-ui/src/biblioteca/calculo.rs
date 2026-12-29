//! Qué se enseña de la Biblioteca y en qué orden. Con pocos archivos se calcula al momento; con miles tarda más
//! que un fotograma y se hace aparte, con la ventana libre. Lo que se puede saber de antemano, como el puesto de
//! cada nombre, viene ya con el índice.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use undaload_engines::manager::EnDisco;
use undaload_engines::store::{Marca, Mirada};

use super::consulta::{Consulta, Mirado};
use super::lectura::Grupo;
use super::obras::Saber;
use super::{ALBUM, Clase, Cuentas, Entrada, Ficha, Filtro, GRANDE, Gustos, LIMPIO, Orden, Sitio};
use crate::adultos::Sale;
use crate::continuar;
use crate::descarga::{self, Acceso};
use crate::formato;
use crate::reproduccion::natural;
use crate::state::State;
use crate::vistos::Vistos;

/// Con más, se calcula aparte.
pub(super) const MUCHAS: usize = 2_000;

/// El índice, con lo que hace falta para usarlo sin recorrerlo. Se prepara fuera del hilo de la interfaz.
#[derive(Default)]
pub struct Preparado {
    pub(crate) fichas: Arc<Vec<Arc<Ficha>>>,
    pub(super) por_id: HashMap<i64, usize>,
    /// De cada descarga, el mayor de sus archivos.
    pub(super) por_descarga: HashMap<String, usize>,
    pub(super) cuentas: Cuentas,
    /// Con cómo salía lo de adultos al contarlas.
    pub(super) sale: Sale,
    pub(super) dichas: Dichas,
    pub(super) rutas: Rutas,
    pub(super) puestos: Arc<Puestos>,
    pub(super) por_obra: PorObra,
    /// Las colecciones que ya traen los nombres.
    pub(super) numeradas: Vec<super::hechas::Hecha>,
    /// Cuántas obras distintas hay, sin lo de adultos ni lo tirado.
    pub(super) distintas: usize,
}

/// Lo que la persona ha dicho de los archivos de una descarga.
pub(super) type Dichas = HashMap<String, Vec<(PathBuf, bool)>>;

impl std::fmt::Debug for Preparado {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Preparado({} fichas)", self.fichas.len())
    }
}

impl Preparado {
    pub fn de(fichas: impl IntoIterator<Item = Ficha>) -> Self {
        // Quien lo pone rehace las cuentas si la persona ha elegido otra cosa.
        let sale = Sale::default();
        let fichas: Vec<Arc<Ficha>> = fichas.into_iter().map(Arc::new).collect();
        let por_id = fichas.iter().enumerate().map(|(i, f)| (f.e.id, i));
        Self {
            por_id: por_id.collect(),
            por_descarga: por_descarga(&fichas),
            cuentas: contar(&fichas, sale),
            sale,
            dichas: dichas(&fichas),
            rutas: Rutas::de(&fichas),
            puestos: Arc::new(Puestos::de(&fichas)),
            por_obra: PorObra::de(&fichas),
            numeradas: super::hechas::todas(&fichas, sale),
            distintas: distintas(&fichas),
            fichas: Arc::new(fichas),
        }
    }
}

fn distintas(fichas: &[Arc<Ficha>]) -> usize {
    fichas
        .iter()
        .filter(|f| !f.adulta && f.e.tirado == 0)
        .map(|f| match (&f.obra, &f.l.grupo) {
            (Some(o), _) => OsStr::new(&o.clave),
            (None, Some(g)) => OsStr::new(&g.clave),
            (None, None) => f.e.ruta.as_os_str(),
        })
        .collect::<HashSet<_>>()
        .len()
}

fn por_descarga(fichas: &[Arc<Ficha>]) -> HashMap<String, usize> {
    let mut suyos: HashMap<String, usize> = HashMap::new();
    for (i, f) in fichas.iter().enumerate().filter(|(_, f)| f.e.tirado == 0) {
        let Some(id) = &f.e.descarga else {
            continue;
        };
        match suyos.get_mut(id) {
            Some(mayor) if fichas[*mayor].e.tamano >= f.e.tamano => {}
            Some(mayor) => *mayor = i,
            None => {
                suyos.insert(id.clone(), i);
            }
        }
    }
    suyos
}

pub(super) fn contar(fichas: &[Arc<Ficha>], sale: Sale) -> Cuentas {
    let (mut bytes, mut adultos) = (0, Obras::default());
    let (mut todo, mut favoritos) = (Obras::default(), Obras::default());
    let mut clases: BTreeMap<Clase, (Obras<'_>, u64)> = BTreeMap::new();
    for f in fichas.iter().filter(|f| f.e.tirado == 0) {
        // Lo de un servidor no ocupa nada aquí.
        let ocupa = if f.de_servidor() { 0 } else { f.e.tamano };
        bytes += ocupa;
        if f.adulta {
            adultos.poner(f);
        }
        if f.e.favorito && f.en_lo_de_la_persona(sale) {
            favoritos.poner(f);
        }
        if !f.con_lo_demas(sale) {
            continue;
        }
        todo.poner(f);
        let suya = clases.entry(f.l.clase).or_default();
        suya.0.poner(f);
        suya.1 += ocupa;
    }
    Cuentas {
        todo: todo.cuantas(),
        clases: clases
            .into_iter()
            .map(|(c, (n, bytes))| (c, (n.cuantas(), bytes)))
            .collect(),
        favoritos: favoritos.cuantas(),
        adultos: adultos.cuantas(),
        bytes,
    }
}

/// Las obras que hay en unas fichas: una serie, un disco o un álbum es una.
#[derive(Default)]
struct Obras<'a> {
    sueltas: usize,
    /// De cada grupo, cuántas y si son fotos.
    grupos: HashMap<&'a str, (usize, bool)>,
}

impl<'a> Obras<'a> {
    fn poner(&mut self, f: &'a Ficha) {
        match f.con_que_se_junta() {
            Some((clave, _)) => {
                let fotos = f.l.clase == Clase::Imagenes;
                self.grupos.entry(clave).or_insert((0, fotos)).0 += 1;
            }
            None => self.sueltas += 1,
        }
    }

    fn cuantas(&self) -> usize {
        // Unas pocas fotos no hacen un álbum: se enseñan sueltas.
        let de = |(n, fotos): &(usize, bool)| if *fotos && *n < ALBUM { *n } else { 1 };
        self.sueltas + self.grupos.values().map(de).sum::<usize>()
    }
}

/// Cuántas obras son.
pub(super) fn obras_en<'a>(fichas: impl Iterator<Item = &'a Ficha>) -> usize {
    let mut obras = Obras::default();
    fichas.for_each(|f| obras.poner(f));
    obras.cuantas()
}

pub(super) fn dichas(fichas: &[Arc<Ficha>]) -> Dichas {
    let mut dichas = Dichas::new();
    for f in fichas.iter().filter(|f| f.e.adulto.is_some()) {
        if let Some(d) = &f.e.descarga {
            dichas.entry(d.clone()).or_default();
        }
    }
    if dichas.is_empty() {
        return dichas;
    }
    for f in fichas {
        if let Some(suyas) = f.e.descarga.as_ref().and_then(|d| dichas.get_mut(d)) {
            suyas.push((f.e.ruta.clone(), f.adulta));
        }
    }
    dichas
}

/// Las obras que hay, en el orden del índice, y los puestos de sus archivos.
#[derive(Default)]
pub(super) struct PorObra {
    todas: Vec<(String, Vec<usize>)>,
    por_clave: HashMap<String, usize>,
}

impl PorObra {
    fn de(fichas: &[Arc<Ficha>]) -> Self {
        let mut hay = Self::default();
        for (i, f) in fichas.iter().enumerate() {
            let Some(o) = &f.obra else { continue };
            if let Some(cual) = hay.por_clave.get(&o.clave) {
                hay.todas[*cual].1.push(i);
            } else {
                hay.por_clave.insert(o.clave.clone(), hay.todas.len());
                hay.todas.push((o.clave.clone(), vec![i]));
            }
        }
        hay
    }

    pub(super) fn todas(&self) -> &[(String, Vec<usize>)] {
        &self.todas
    }

    pub(super) fn suyos(&self, clave: &str) -> &[usize] {
        let cual = self.por_clave.get(clave);
        cual.map_or(&[], |i| &self.todas[*i].1)
    }
}

/// Por dónde se busca en el índice sin recorrerlo.
#[derive(Default)]
pub(super) struct Rutas {
    /// En orden: lo que hay en una carpeta va seguido, detrás de ella.
    ordenadas: Vec<PathBuf>,
    descargas: HashSet<String>,
    /// Cómo se llama por dentro cada libro que lo dice.
    libros: Arc<HashMap<PathBuf, String>>,
}

impl Rutas {
    fn de(fichas: &[Arc<Ficha>]) -> Self {
        // Lo que va dentro de otra ficha también está.
        let con_otras = fichas
            .iter()
            .filter_map(|f| f.junto.as_ref().filter(|j| j.manda(f.e.id)))
            .flat_map(|j| j.acompanan.iter().cloned());
        let suyas = fichas.iter().map(|f| f.e.ruta.clone());
        let mut ordenadas: Vec<PathBuf> = suyas.chain(con_otras).collect();
        ordenadas.sort_unstable();
        let descargas = fichas.iter().filter_map(|f| f.e.descarga.clone());
        let libros = fichas
            .iter()
            .filter(|f| f.l.clase == Clase::Libros && !f.adulta)
            .filter(|f| f.l.dice.as_ref().is_some_and(|d| d.titulo.is_some()))
            .map(|f| (f.e.ruta.clone(), f.l.titulo.clone()));
        Self {
            ordenadas,
            descargas: descargas.collect(),
            libros: Arc::new(libros.collect()),
        }
    }

    /// ¿Hay algo en esa ruta, o dentro de ella?
    pub(super) fn hay_en(&self, ruta: &Path) -> bool {
        let i = self.ordenadas.partition_point(|r| r.as_path() < ruta);
        self.ordenadas.get(i).is_some_and(|r| r.starts_with(ruta))
    }

    pub(super) fn libros(&self) -> &Arc<HashMap<PathBuf, String>> {
        &self.libros
    }

    /// Las descargas que tienen algo en el índice.
    pub(super) fn descargas(&self) -> &HashSet<String> {
        &self.descargas
    }
}

/// El puesto que le toca a cada ficha por su nombre: comparar números no cuesta, y leer nombres sí.
#[derive(Default)]
pub(super) struct Puestos {
    titulo: Vec<u32>,
    grupo: Vec<u32>,
    ruta: Vec<u32>,
}

impl Puestos {
    fn de(fichas: &[Arc<Ficha>]) -> Self {
        let del_grupo = |f: &'_ Arc<Ficha>| f.con_que_se_junta().map(|(_, t)| t.to_owned());
        let mut titulos: Vec<String> = fichas
            .iter()
            .flat_map(|f| std::iter::once(f.l.titulo.clone()).chain(del_grupo(f)))
            .collect();
        titulos.sort_unstable();
        titulos.dedup();
        let por_titulo: HashMap<&str, u32> = titulos
            .iter()
            .map(String::as_str)
            .zip(numerar(titulos.iter().map(|t| natural(&formato::llano(t)))))
            .collect();
        let de = |t: &str| por_titulo.get(t).copied().unwrap_or(0);
        let rutas = fichas.iter().map(|f| f.e.ruta.to_string_lossy());
        Self {
            titulo: fichas.iter().map(|f| de(&f.l.titulo)).collect(),
            grupo: fichas
                .iter()
                .map(|f| f.con_que_se_junta().map_or(0, |(_, t)| de(t)))
                .collect(),
            ruta: numerar(rutas.map(|r| natural(&formato::llano(&r)))),
        }
    }

    /// Dónde va uno entre los de su grupo.
    pub(super) fn en_su_grupo(&self, f: &Ficha, i: usize) -> (Option<(u32, u32)>, u32, u32) {
        let ruta = self.ruta.get(i).copied().unwrap_or(0);
        (f.l.puesto, f.l.fraccion, ruta)
    }
}

/// El puesto de cada uno. Los iguales comparten el suyo.
fn numerar<T: Ord>(claves: impl Iterator<Item = T>) -> Vec<u32> {
    let mut todas: Vec<(T, usize)> = claves.zip(0..).collect();
    todas.sort_unstable();
    let mut puestos = vec![0; todas.len()];
    let mut n = 0;
    for (i, (clave, cual)) in todas.iter().enumerate() {
        if i > 0 && todas[i - 1].0 != *clave {
            n += 1;
        }
        puestos[*cual] = n;
    }
    puestos
}

fn resumen(t: &(impl Hash + ?Sized)) -> u64 {
    let mut h = DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

/// Con qué se mira si consta algo de una ficha: lo que se ha visto, lo que se ha dicho y por dónde se dejó.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Senas([u64; 3], bool);

impl Senas {
    /// ¿Es de esa obra? Por su resumen: falta mirarlo despacio.
    pub(super) fn puede_ser_de(self, obra: &str) -> bool {
        self.0[0] == resumen(obra)
    }

    pub(super) fn de(e: &super::Elemento) -> Self {
        let id = super::con_que_se_abre(e);
        let marca = crate::visor::clave_de(&e.ruta, e.tamano, e.modificado);
        let consta = [
            resumen(&continuar::obra_de(&id, &e.ruta)),
            resumen(&continuar::clave_de_visto(&id, &e.ruta)),
            resumen(&marca),
        ];
        Self(consta, continuar::identificar(&e.ruta).insinua())
    }

    /// ¿Hace pensar su nombre que puede ser para adultos?
    pub(super) fn insinua(self) -> bool {
        self.1
    }
}

/// Lo que consta de lo que ha visto y leído la persona.
#[derive(Clone, Copy)]
pub(super) struct Andado<'a> {
    pub vistos: &'a Vistos,
    pub miradas: &'a HashMap<String, Mirada>,
    pub marcas: &'a HashMap<String, Marca>,
}

impl<'a> Andado<'a> {
    pub(super) fn de(s: &'a State) -> Self {
        Self {
            vistos: &s.vistos,
            miradas: s.continuar.miradas(),
            marcas: &s.visor.marcas,
        }
    }

    /// Cambia si cambia algo de lo que depende el avance de cualquiera.
    fn huella(self) -> u64 {
        let mirada = |m: &Mirada| {
            let duracion = m.duracion.map(f64::to_bits);
            resumen(&(&m.obra, &m.ruta, m.segundo.to_bits(), duracion, m.cuando))
        };
        let marcas = self.marcas.iter();
        // Sin orden: los mapas no lo tienen.
        marcas
            .map(|(c, m)| resumen(&(c, m.avance().to_bits())))
            .chain(self.miradas.values().map(mirada))
            .chain(
                self.vistos
                    .todos()
                    .map(|(c, v)| resumen(&(c, v.visto, v.cuando))),
            )
            .fold(0, u64::wrapping_add)
    }

    fn avances(self, fichas: &[Arc<Ficha>]) -> Vec<Option<f32>> {
        let miradas = self.miradas.keys().map(resumen);
        let vistos = self.vistos.todos().map(|(c, _)| resumen(c));
        let marcas = self.marcas.keys().map(resumen);
        let consta: HashSet<u64> = miradas.chain(vistos).chain(marcas).collect();
        if consta.is_empty() {
            return vec![None; fichas.len()];
        }
        // De casi todo no consta nada, y de lo demás se mira despacio.
        let de = |f: &Arc<Ficha>| f.senas.0.iter().any(|s| consta.contains(s));
        fichas
            .iter()
            .map(|f| de(f).then(|| super::avance_con(self, f)).flatten())
            .collect()
    }
}

/// Lo que se lleva de cada ficha, y de cuándo es.
#[derive(Clone, Default)]
pub(super) struct Avances {
    huella: u64,
    indice: u64,
    de_cada_una: Arc<Vec<Option<f32>>>,
}

/// De dónde se saca lo que se lleva de cada ficha.
enum DeDonde {
    /// Ya se sabía.
    Sabidos(Avances),
    Calcular {
        huella: u64,
        vistos: Vistos,
        miradas: HashMap<String, Mirada>,
        marcas: HashMap<String, Marca>,
    },
}

/// Lo que hay que mirar de cada ficha para saber si se puede llegar a ella.
struct ConAvisos {
    /// Las descargas de la lista: si a sus archivos les pasa algo.
    descargas: HashMap<String, bool>,
    /// Las carpetas de los discos que no están.
    fuera: Vec<PathBuf>,
}

impl ConAvisos {
    fn de(s: &State) -> Self {
        let mal = |id: &str| {
            matches!(
                s.en_disco.get(id),
                Some(EnDisco::SinDisco(_) | EnDisco::Falta)
            )
        };
        let descargas = s.filas().into_iter().map(|f| {
            let libre = descarga::acceso_para_trabajar(s, &f) == Acceso::Libre;
            let mal = !libre || mal(&f.id);
            (f.id, mal)
        });
        let carpetas = s.biblioteca.carpetas.iter();
        Self {
            descargas: descargas.collect(),
            fuera: carpetas
                .filter(|(_, disco)| disco.is_some())
                .map(|(c, _)| c.clone())
                .collect(),
        }
    }

    fn tiene(&self, f: &Ficha) -> bool {
        let suya = f.e.descarga.as_ref().and_then(|d| self.descargas.get(d));
        suya.copied().unwrap_or(f.e.bajado && f.e.acceso != LIMPIO)
            || f.e.falta
            || self.fuera.iter().any(|c| f.e.ruta.starts_with(c))
    }
}

/// Todo lo que decide qué se enseña, para calcularlo donde haga falta.
pub(super) struct Pregunta {
    fichas: Arc<Vec<Arc<Ficha>>>,
    puestos: Arc<Puestos>,
    indice: u64,
    sitio: Sitio,
    dentro: Option<Grupo>,
    filtro: Filtro,
    buscado: Consulta,
    /// Una colección que se hace sola es una búsqueda guardada.
    regla: Option<Consulta>,
    saber: Arc<Saber>,
    baraja: u64,
    /// Los de la colección en la que se está, y su orden.
    coleccion: Option<HashMap<i64, usize>>,
    gustos: Gustos,
    sale: Sale,
    con_avisos: Option<ConAvisos>,
    avances: DeDonde,
}

/// Lo que sale.
#[derive(Default)]
pub struct Respuesta {
    pub(super) entradas: Vec<Entrada>,
    /// Cuántas obras son.
    pub(super) obras: usize,
    /// Las claves de los grupos que hay.
    pub(super) grupos: HashSet<String>,
    pub(super) avances: Avances,
}

impl std::fmt::Debug for Respuesta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Respuesta({} entradas)", self.entradas.len())
    }
}

/// Una entrada a medio hacer: quiénes van en ella, por su sitio en el índice.
struct Suelta<'a> {
    /// Su clave y su título.
    grupo: Option<(&'a str, &'a str)>,
    quienes: Vec<u32>,
    tamano: u64,
    anadido: i64,
    avance: Option<f32>,
}

fn huella_de(f: &Ficha) -> Option<u64> {
    f.l.dice.as_ref()?.huella
}

/// De los sesenta y cuatro puntos de una huella, los que pueden cambiar entre dos copias de la misma foto.
pub(super) const DISTINTAS: u32 = 5;

/// De cada huella, la primera de las que se le parecen; nada si no se parece a ninguna.
fn juntar_parecidas(huellas: &[u64]) -> Vec<Option<usize>> {
    let mut con_cual: Vec<Option<usize>> = vec![None; huellas.len()];
    for i in 0..huellas.len() {
        // La que ya va con otra no empieza un grupo: si no, de parecido en parecido irían todas juntas.
        if con_cual[i].is_some() {
            continue;
        }
        for j in i + 1..huellas.len() {
            if con_cual[j].is_none() && (huellas[i] ^ huellas[j]).count_ones() <= DISTINTAS {
                (con_cual[i], con_cual[j]) = (Some(i), Some(i));
            }
        }
    }
    con_cual
}

impl Pregunta {
    pub(super) fn de(s: &State) -> Self {
        let b = &s.biblioteca;
        let andado = Andado::de(s);
        let huella = andado.huella();
        let sabidos = (b.avances.huella, b.avances.indice) == (huella, b.indice)
            && b.avances.de_cada_una.len() == b.fichas.len();
        let suya = match b.sitio {
            Sitio::Coleccion(id) => b.colecciones.iter().find(|c| c.id == id),
            _ => None,
        };
        let regla = suya.and_then(|c| c.regla.as_deref());
        Self {
            fichas: Arc::clone(&b.fichas),
            puestos: Arc::clone(&b.puestos),
            indice: b.indice,
            dentro: b.dentro.clone(),
            filtro: b.filtro,
            buscado: Consulta::leer(&b.buscar.text),
            regla: regla.map(Consulta::leer),
            saber: Arc::clone(&b.saber),
            baraja: b.baraja,
            coleccion: suya.map(|c| {
                let elementos = c.elementos.iter().enumerate();
                elementos.map(|(i, e)| (*e, i)).collect()
            }),
            sitio: b.sitio.clone(),
            gustos: s.preferencias.biblioteca.clone(),
            sale: crate::adultos::como_sale(s),
            con_avisos: (b.filtro == Filtro::PorMirar).then(|| ConAvisos::de(s)),
            avances: if sabidos {
                DeDonde::Sabidos(b.avances.clone())
            } else {
                DeDonde::Calcular {
                    huella,
                    vistos: andado.vistos.clone(),
                    miradas: andado.miradas.clone(),
                    marcas: andado.marcas.clone(),
                }
            },
        }
    }

    /// Todo, o un apartado, para enseñarlo fuera de la ventana: lo último primero, tenga puesto en ella lo que
    /// tenga la persona.
    pub(super) fn para_fuera(s: &State, clase: Option<Clase>, texto: &str) -> Self {
        Self {
            sitio: clase.map_or(Sitio::Todo, Sitio::Clase),
            dentro: None,
            filtro: Filtro::Todo,
            buscado: Consulta::leer(texto),
            regla: None,
            coleccion: None,
            gustos: Gustos::default(),
            con_avisos: None,
            ..Self::de(s)
        }
    }

    pub(super) fn responder(mut self) -> Respuesta {
        let sabidos = DeDonde::Sabidos(Avances::default());
        let avances = match std::mem::replace(&mut self.avances, sabidos) {
            DeDonde::Sabidos(a) => a,
            DeDonde::Calcular {
                huella,
                vistos,
                miradas,
                marcas,
            } => {
                let andado = Andado {
                    vistos: &vistos,
                    miradas: &miradas,
                    marcas: &marcas,
                };
                Avances {
                    huella,
                    indice: self.indice,
                    de_cada_una: Arc::new(andado.avances(&self.fichas)),
                }
            }
        };
        let mut todas = self.juntar(&avances.de_cada_una);
        self.ordenar(&mut todas);
        if self.filtro == Filtro::Parecidas {
            todas = self.parecidas(todas);
        }
        let grupos = todas.iter().filter_map(|t| t.grupo);
        let quienes = todas.iter().flat_map(|t| &t.quienes);
        Respuesta {
            obras: obras_en(quienes.map(|i| self.ficha(*i))),
            grupos: grupos.map(|(clave, _)| format!("g:{clave}")).collect(),
            entradas: self.escribir(&todas),
            avances,
        }
    }

    fn ficha(&self, i: u32) -> &Ficha {
        &self.fichas[i as usize]
    }

    /// ¿Es de lo que se está mirando?
    fn toca(&self, f: &Ficha) -> bool {
        let va = match &self.sitio {
            Sitio::Adultos => f.adulta,
            Sitio::Favoritos => f.en_lo_de_la_persona(self.sale),
            // La que se hace sola no la ha llenado la persona.
            Sitio::Coleccion(_) if self.regla.is_none() => f.en_lo_de_la_persona(self.sale),
            _ => f.con_lo_demas(self.sale),
        };
        if f.e.tirado != 0 || !va {
            return false;
        }
        let del_sitio = match &self.sitio {
            Sitio::Todo | Sitio::Adultos => true,
            Sitio::Clase(c) => f.l.clase == *c,
            Sitio::Favoritos => f.e.favorito,
            Sitio::Coleccion(_) if self.regla.is_some() => true,
            Sitio::Coleccion(_) => {
                let suyos = self.coleccion.as_ref();
                suyos.is_some_and(|c| c.contains_key(&f.e.id))
            }
            Sitio::Papelera | Sitio::Espacio | Sitio::Semana | Sitio::Compras => false,
        };
        del_sitio && self.dentro.as_ref().is_none_or(|g| f.es_de(&g.clave))
    }

    fn pasa(&self, f: &Ficha, avance: Option<f32>) -> bool {
        let mirado = Mirado {
            f,
            saber: &self.saber,
            avance,
        };
        let regla = self.regla.as_ref();
        if !self.buscado.cumple(&mirado) || regla.is_some_and(|r| !r.cumple(&mirado)) {
            return false;
        }
        match self.filtro {
            Filtro::Todo => true,
            Filtro::Empezado => avance.is_some_and(|a| a < 1.0),
            Filtro::SinAbrir => avance.is_none(),
            Filtro::Visto => avance.is_some_and(|a| a >= 1.0),
            Filtro::Grande => f.e.tamano >= GRANDE,
            Filtro::PorMirar => self.con_avisos.as_ref().is_some_and(|c| c.tiene(f)),
            Filtro::Parecidas => huella_de(f).is_some(),
        }
    }

    fn juntar(&self, avances: &[Option<f32>]) -> Vec<Suelta<'_>> {
        let mut sueltas: Vec<Suelta<'_>> = Vec::new();
        let mut grupos: HashMap<&str, usize> = HashMap::new();
        let juntar = self.dentro.is_none()
            && self.buscado.vacia()
            && self.filtro != Filtro::Parecidas
            && !super::una_a_una(&self.sitio, self.gustos.orden);
        for ((i, f), avance) in (0_u32..).zip(self.fichas.iter()).zip(avances) {
            if !self.toca(f) || !self.pasa(f, *avance) {
                continue;
            }
            let grupo = f.con_que_se_junta().filter(|_| juntar);
            if let Some((clave, _)) = grupo {
                if let Some(puesta) = grupos.get(clave) {
                    let e = &mut sueltas[*puesta];
                    e.quienes.push(i);
                    e.tamano += f.e.tamano;
                    e.anadido = e.anadido.max(f.e.anadido);
                    // De una temporada, por cuántos capítulos se va.
                    e.avance = match (e.avance, *avance) {
                        (None, None) => None,
                        (a, b) => Some(a.unwrap_or_default() + b.unwrap_or_default()),
                    };
                    continue;
                }
                grupos.insert(clave, sueltas.len());
            }
            sueltas.push(Suelta {
                grupo,
                quienes: vec![i],
                tamano: f.e.tamano,
                anadido: f.e.anadido,
                avance: *avance,
            });
        }
        let mut todas = Vec::with_capacity(sueltas.len());
        for mut e in sueltas {
            let clase = self.ficha(e.quienes[0]).l.clase;
            let pocas = clase == Clase::Imagenes && e.quienes.len() < ALBUM;
            if e.grupo.is_none() || !(pocas || e.quienes.len() == 1) {
                if e.quienes.len() > 1 {
                    if let Some(a) = &mut e.avance {
                        *a /= e.quienes.len() as f32;
                    }
                    if clase == Clase::Peliculas {
                        // De varias copias, la mejor: es la que se abre.
                        let pesa = |i: &u32| std::cmp::Reverse(self.ficha(*i).e.tamano);
                        e.quienes.sort_by_key(pesa);
                        let suyos = e.quienes.iter().filter_map(|i| avances[*i as usize]);
                        e.avance = suyos.reduce(f32::max);
                    } else {
                        e.quienes.sort_by_key(|i| {
                            let i = *i as usize;
                            self.puestos.en_su_grupo(&self.fichas[i], i)
                        });
                    }
                }
                todas.push(e);
                continue;
            }
            // Un grupo de uno es él.
            todas.extend(e.quienes.into_iter().map(|i| {
                let f = self.ficha(i);
                Suelta {
                    grupo: None,
                    quienes: vec![i],
                    tamano: f.e.tamano,
                    anadido: f.e.anadido,
                    avance: avances[i as usize],
                }
            }));
        }
        todas
    }

    fn ordenar(&self, todas: &mut [Suelta<'_>]) {
        let primera = |e: &Suelta<'_>| e.quienes[0] as usize;
        let por_nombre = |e: &Suelta<'_>| {
            let puestos = if e.grupo.is_some() {
                &self.puestos.grupo
            } else {
                &self.puestos.titulo
            };
            puestos.get(primera(e)).copied()
        };
        if self.dentro.is_some() {
            todas.sort_by_key(|e| {
                let i = primera(e);
                self.puestos.en_su_grupo(&self.fichas[i], i)
            });
            return;
        }
        // Una colección va como la puso la persona, si no ha pedido otra cosa.
        let coleccion = self.coleccion.as_ref();
        if let Some(puestos) =
            coleccion.filter(|c| self.gustos.orden == Orden::Recientes && !c.is_empty())
        {
            todas.sort_by_key(|e| puestos.get(&self.fichas[primera(e)].e.id).copied());
            return;
        }
        match self.gustos.orden {
            Orden::Recientes => {
                // Las que van numeradas en una carpeta salen seguidas y por su número, y no por el día de cada una.
                let suya = |e: &Suelta<'_>| {
                    let f = self.ficha(e.quienes[0]);
                    let puesto = f.l.numerada.as_ref()?.puesto;
                    Some((f.e.ruta.parent()?, puesto))
                };
                let mut ultima: HashMap<&Path, i64> = HashMap::new();
                for e in todas.iter() {
                    if let Some((carpeta, _)) = suya(e) {
                        let u = ultima.entry(carpeta).or_insert(e.anadido);
                        *u = e.anadido.max(*u);
                    }
                }
                todas.sort_by_cached_key(|e| {
                    let numerada = suya(e);
                    let cuando = numerada.map_or(e.anadido, |(c, _)| ultima[c]);
                    (-cuando, numerada, por_nombre(e))
                });
            }
            Orden::Nombre => todas.sort_by_key(por_nombre),
            Orden::Tamano => {
                todas.sort_by_key(|e| (std::cmp::Reverse(e.tamano), por_nombre(e)));
            }
            Orden::Clase => {
                todas.sort_by_key(|e| (self.fichas[primera(e)].l.clase, por_nombre(e)));
            }
            Orden::Fecha => todas.sort_by_cached_key(|e| {
                let suya = e.quienes.iter().filter_map(|i| self.ficha(*i).fecha());
                // Lo que no se sabe de cuándo es, al final.
                (std::cmp::Reverse(suya.max()), por_nombre(e))
            }),
            Orden::Estrellas => todas.sort_by_cached_key(|e| {
                let suyas = e.quienes.iter().filter_map(|i| {
                    let marca = self.saber.marca(self.ficha(*i))?;
                    marca.estrellas
                });
                (std::cmp::Reverse(suyas.max()), por_nombre(e))
            }),
            // El mismo hasta que se vuelve a pedir: si no, cambiaría al marcar cualquier cosa.
            Orden::Azar => {
                todas.sort_by_cached_key(|e| barajado(self.baraja, &self.clave(e)));
            }
        }
        if self.gustos.al_reves {
            todas.reverse();
        }
    }

    /// Las que se parecen a alguna otra, cada una junto a las suyas y sin cambiar el orden de lo demás.
    fn parecidas<'a>(&self, todas: Vec<Suelta<'a>>) -> Vec<Suelta<'a>> {
        let huellas: Vec<u64> = todas
            .iter()
            .map(|e| huella_de(self.ficha(e.quienes[0])).unwrap_or_default())
            .collect();
        let con_cual = juntar_parecidas(&huellas);
        let mut suyas: Vec<(usize, Suelta<'a>)> = con_cual
            .into_iter()
            .zip(todas)
            .filter_map(|(g, e)| Some((g?, e)))
            .collect();
        suyas.sort_by_key(|(g, _)| *g);
        suyas.into_iter().map(|(_, e)| e).collect()
    }

    fn clave(&self, e: &Suelta<'_>) -> String {
        match e.grupo {
            Some((clave, _)) => format!("g:{clave}"),
            None => format!("e:{}", self.ficha(e.quienes[0]).e.id),
        }
    }

    fn escribir(&self, todas: &[Suelta<'_>]) -> Vec<Entrada> {
        let una = |e: &Suelta<'_>| {
            let f = self.ficha(e.quienes[0]);
            Entrada {
                clave: self.clave(e),
                titulo: e.grupo.map_or(f.l.titulo.as_str(), |(_, t)| t).to_owned(),
                clase: f.l.clase,
                ids: e.quienes.iter().map(|i| self.ficha(*i).e.id).collect(),
                tamano: e.tamano,
                anadido: e.anadido,
                avance: e.avance,
            }
        };
        todas.iter().map(una).collect()
    }
}

fn barajado(baraja: u64, clave: &str) -> u64 {
    resumen(&(baraja, clave))
}

#[cfg(test)]
mod parecidas {
    use super::juntar_parecidas;

    #[test]
    fn cada_una_va_con_la_primera_a_la_que_se_parece() {
        let h = [
            0b0000,
            u64::MAX,
            0b0011,
            0xffff_0000,
            u64::MAX - 1,
            0b0111_1111,
        ];
        let con_cual = juntar_parecidas(&h);
        // La última se parece a la tercera, pero no a la primera, que es con la que esa va.
        assert_eq!(con_cual, [Some(0), Some(1), Some(0), None, Some(1), None]);
        assert!(juntar_parecidas(&[]).is_empty());
    }

    #[test]
    fn con_diez_mil_no_se_nota() {
        let muchas: Vec<u64> = (1..=10_000_u64)
            .map(|i| i.wrapping_mul(0x9e37_79b9_7f4a_7c15))
            .collect();
        let reloj = std::time::Instant::now();
        assert_eq!(juntar_parecidas(&muchas).len(), muchas.len());
        println!("{:?}", reloj.elapsed());
        // Sin optimizar y con el Mac cargado.
        assert!(reloj.elapsed() < std::time::Duration::from_secs(8));
    }
}

#[cfg(test)]
mod de_una_descarga {
    use undaload_engines::store::Elemento;

    use super::*;
    use crate::biblioteca::Lectura;

    #[test]
    fn la_representa_el_mayor_de_sus_archivos_que_no_se_haya_tirado() {
        let una = |id: i64, descarga: Option<&str>, tamano, tirado| {
            let e = Elemento {
                id,
                ruta: format!("/yo/{id}.mkv").into(),
                descarga: descarga.map(str::to_owned),
                tamano,
                tirado,
                ..Elemento::default()
            };
            let l = Lectura::de(&e.ruta, false, &[]);
            Arc::new(Ficha::nueva(e, l))
        };
        let fichas = [
            una(1, Some("a"), 10, 0),
            una(2, Some("a"), 30, 0),
            una(3, Some("a"), 90, 5),
            una(4, None, 50, 0),
            una(5, Some("b"), 1, 7),
        ];
        assert_eq!(por_descarga(&fichas), HashMap::from([("a".to_owned(), 1)]));
    }
}
