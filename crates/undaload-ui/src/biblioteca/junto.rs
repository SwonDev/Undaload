//! Lo que se bajó junto es una cosa. Con una película llegan capturas, muestras, subtítulos y textos de quien la publica:
//! van dentro de su ficha, en «También venía», y no como si fueran otras obras. Un paquete con varias obras de verdad
//! sigue siendo varias.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use undaload_engines::store::carpetas::es_recibida;
use undaload_engines::store::{Coleccion, Store};
use undaload_sources::archivo::{self, carpeta_de_llegada, es_de_dentro};

use super::obras::Leida;
use super::{Biblioteca, Clase, Ficha, Noticia};
use crate::formato;
use crate::icons;
use crate::obra::{self, Vino};
use crate::runtime::Evento;
use crate::state::{Pantalla, State};

/// Con más imágenes que estas ya no son sus capturas: son fotos.
const CAPTURAS: usize = 100;
/// Con más documentos que estos no son su folleto: es lo que se quería.
const FOLLETOS: usize = 3;

/// Lo que llegó con unas obras.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Junto {
    /// La carpeta en la que llegó, si todo lo que hay en ella es suyo.
    pub carpeta: Option<PathBuf>,
    /// Las obras: su número, dónde están y lo que ocupan.
    pub obras: Vec<(i64, PathBuf, u64)>,
    /// Lo que está en el índice y no tiene ficha propia.
    pub acompanan: Vec<PathBuf>,
}

impl Junto {
    /// ¿Es la primera de las suyas? Así lo que es de todas se cuenta una vez.
    pub(super) fn manda(&self, id: i64) -> bool {
        self.obras.first().is_some_and(|(o, ..)| *o == id)
    }
}

/// Con qué se juntan.
pub(super) struct Contexto {
    /// Cómo se llama cada descarga que sigue en la lista.
    nombres: HashMap<String, String>,
    raices: Vec<PathBuf>,
    /// Los que la persona ha puesto en una colección: son algo por sí mismos.
    elegidos: HashSet<i64>,
}

impl Contexto {
    pub(super) fn leer(
        store: &Store,
        raices: &[PathBuf],
        colecciones: &[Coleccion],
    ) -> undaload_engines::Result<Self> {
        let nombres = store.listar()?.into_iter();
        Ok(Self {
            nombres: nombres.map(|d| (d.infohash, d.nombre)).collect(),
            raices: raices.to_vec(),
            elegidos: colecciones
                .iter()
                .flat_map(|c| c.elementos.iter().copied())
                .collect(),
        })
    }

    /// La carpeta en la que llegó, si no es una de las que se miran ni las contiene.
    fn llegada(&self, ruta: &Path) -> Option<PathBuf> {
        let suya = carpeta_de_llegada(ruta)?;
        let es_raiz = self.raices.iter().any(|r| r.starts_with(suya));
        (!es_raiz).then(|| suya.to_owned())
    }
}

/// Qué es cada uno dentro de lo que llegó. Lo primero que haya es la obra, y lo demás la acompaña.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Papel {
    Obra,
    Documento,
    Muestra,
    Imagen,
    Texto,
}

/// Con qué llegó cada uno.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Unidad {
    Descarga(String),
    Carpeta(PathBuf),
}

/// Junta lo que llegó junto: pone a cada obra el título de su descarga y quita las fichas de lo que las acompaña.
pub(super) fn juntar(mut fichas: Vec<Ficha>, con: &Contexto) -> Vec<Ficha> {
    let mut llegadas: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
    // Lo que falta no va con lo que está: si no, desaparecería sin decirlo.
    let mut unidades: BTreeMap<(Unidad, bool), Vec<usize>> = BTreeMap::new();
    for (i, f) in fichas.iter().enumerate().filter(|(_, f)| f.e.tirado == 0) {
        let unidad = match &f.e.descarga {
            Some(d) => Unidad::Descarga(d.clone()),
            None => {
                let en = f.e.ruta.parent().unwrap_or(&f.e.ruta).to_owned();
                let suya = llegadas.entry(en).or_insert_with(|| con.llegada(&f.e.ruta));
                match suya {
                    Some(c) => Unidad::Carpeta(c.clone()),
                    None => continue,
                }
            }
        };
        unidades.entry((unidad, f.e.falta)).or_default().push(i);
    }
    let mut fuera: HashSet<usize> = HashSet::new();
    for ((unidad, _), suyos) in unidades {
        fuera.extend(una(&mut fichas, &unidad, suyos, con));
    }
    let mut i = 0;
    fichas.retain(|_| {
        i += 1;
        !fuera.contains(&(i - 1))
    });
    fichas
}

/// Junta lo de una descarga o una carpeta. Devuelve los que van dentro de otra ficha.
fn una(fichas: &mut [Ficha], unidad: &Unidad, suyos: Vec<usize>, con: &Contexto) -> Vec<usize> {
    let mayor = suyos
        .iter()
        .filter(|i| es_video(&fichas[**i]))
        .map(|i| fichas[*i].e.tamano)
        .max()
        .unwrap_or_default();
    let (carpeta, nombre) = match unidad {
        Unidad::Descarga(d) => {
            let carpeta = con.llegada(&fichas[suyos[0]].e.ruta);
            let nombre = con.nombres.get(d).cloned();
            (
                carpeta.clone(),
                nombre.or_else(|| nombre_de(carpeta.as_deref()?)),
            )
        }
        Unidad::Carpeta(c) => (Some(c.clone()), nombre_de(c)),
    };
    // Una descarga es de quien la publicó, y su carpeta también si se llama como una publicación. En las demás, y en lo que
    // manda otra persona, puede haber cosas suyas, y solo se junta lo que no se puede confundir.
    let publicada = matches!(unidad, Unidad::Descarga(d) if !es_recibida(d))
        || suyos.iter().all(|i| fichas[*i].e.bajado)
            && nombre.as_deref().is_some_and(|n| {
                let leido = archivo::de_publicacion(n);
                leido.is_some_and(|o| o.año.is_some() || o.parte.is_some())
            });
    let papeles: Vec<(usize, Papel)> = suyos
        .iter()
        .map(|i| (*i, papel(&fichas[*i], carpeta.as_deref(), mayor)))
        .collect();
    let Some(primero) = papeles.iter().map(|(_, p)| *p).min() else {
        return Vec::new();
    };
    let bytes = |que: Papel| -> u64 {
        let suyos = papeles.iter().filter(|(_, p)| *p == que);
        suyos.map(|(i, _)| fichas[*i].e.tamano).sum()
    };
    let cuantos = |que: Papel| papeles.iter().filter(|(_, p)| *p == que).count();
    let son_fotos = cuantos(Papel::Imagen) > CAPTURAS || bytes(Papel::Imagen) > bytes(primero);
    let de_ver_u_oir = papeles.iter().any(|(i, p)| {
        *p == Papel::Obra && (es_video(&fichas[*i]) || fichas[*i].l.clase == Clase::Musica)
    });
    let son_folletos = de_ver_u_oir && cuantos(Papel::Documento) <= FOLLETOS;
    let publicables = papeles.iter().any(|(i, p)| {
        let f = &fichas[*i];
        // Un vídeo suelto puede ser una película si lo dice su carpeta.
        let por_su_carpeta = || {
            let vino = nombre.as_deref().map(Vino::ConOtras)?;
            obra::leer_archivo(&f.e.ruta, vino)
        };
        *p == Papel::Obra
            && match f.l.clase {
                Clase::Peliculas | Clase::Series | Clase::Musica => true,
                Clase::Videos => por_su_carpeta().is_some(),
                _ => false,
            }
    });
    let adultas = papeles
        .iter()
        .any(|(i, p)| *p == primero && fichas[*i].adulta);
    let acompana = |i: usize, p: Papel| {
        let f = &fichas[i];
        let puede = match p {
            _ if p == primero => false,
            Papel::Obra => false,
            Papel::Documento => son_folletos,
            Papel::Imagen => !son_fotos,
            Papel::Muestra | Papel::Texto => true,
        };
        // En una carpeta de la persona, solo lo que deja quien publica.
        let consta = publicada
            || publicables
                && (p == Papel::Muestra
                    || esta_dentro(&f.e.ruta, carpeta.as_deref())
                    || p == Papel::Texto && es_del_sitio(&f.e.ruta));
        let suyo = f.e.favorito || con.elegidos.contains(&f.e.id);
        puede && consta && !suyo && (adultas || !f.adulta)
    };
    let (van, obras): (Vec<_>, Vec<_>) =
        papeles.iter().copied().partition(|&(i, p)| acompana(i, p));
    let van: Vec<usize> = van.into_iter().map(|(i, _)| i).collect();

    let videos = obras.iter().filter(|(i, _)| es_video(&fichas[*i])).count();
    let una_sola = publicada && obras.len() == 1;
    if let Some(nombre) = nombre.as_deref().filter(|_| videos > 0) {
        let vino = if una_sola {
            Vino::Solo(nombre)
        } else {
            Vino::ConOtras(nombre)
        };
        for (i, _) in &obras {
            titular(&mut fichas[*i], vino, nombre);
        }
    }
    let junto = Arc::new(Junto {
        carpeta: carpeta.filter(|_| publicada),
        obras: obras
            .iter()
            .map(|(i, _)| {
                let e = &fichas[*i].e;
                (e.id, e.ruta.clone(), e.tamano)
            })
            .collect(),
        acompanan: van.iter().map(|i| fichas[*i].e.ruta.clone()).collect(),
    });
    if junto.carpeta.is_some() || !junto.acompanan.is_empty() {
        for (i, _) in &obras {
            fichas[*i].junto = Some(Arc::clone(&junto));
        }
    }
    van
}

/// Pone a un vídeo la obra que dice lo que llegó con él, si lo dice mejor que su nombre.
fn titular(f: &mut Ficha, vino: Vino<'_>, nombre: &str) {
    // De lo de adultos no se dice de qué obra es.
    if f.adulta || !es_video(f) {
        return;
    }
    // Si ya se sabe por su tarjeta, de lo que llegó con él solo interesa cómo viene.
    let por_su_tarjeta = f.l.tarjeta.is_some() && f.l.obra.is_some();
    if !por_su_tarjeta {
        let mejor = obra::leer_archivo(&f.e.ruta, vino).map(Leida::from);
        if mejor.is_none() || mejor == f.l.obra {
            return;
        }
        f.antes = std::mem::replace(&mut f.l.obra, mejor);
    }
    if f.l.como.is_empty() && matches!(vino, Vino::Solo(_)) {
        f.l.como.clone_from(&obra::leer(nombre, None).como_viene);
    }
}

fn nombre_de(carpeta: &Path) -> Option<String> {
    Some(carpeta.file_name()?.to_str()?.to_owned())
}

fn es_video(f: &Ficha) -> bool {
    matches!(f.l.clase, Clase::Peliculas | Clase::Series | Clase::Videos)
}

fn extension(ruta: &Path) -> String {
    let suya = ruta.extension().and_then(|e| e.to_str());
    suya.unwrap_or_default().to_ascii_lowercase()
}

/// Lo que solo dice algo de otra cosa: subtítulos, listas, huellas y textos.
pub(super) fn es_texto(ruta: &Path) -> bool {
    const TEXTOS: [&str; 29] = [
        "srt", "sub", "ass", "ssa", "vtt", "idx", "sup", "nfo", "sfv", "md5", "sha1", "sha256",
        "cue", "m3u", "m3u8", "pls", "xspf", "lrc", "log", "url", "webloc", "torrent", "txt",
        "rtf", "md", "htm", "html", "diz", "accurip",
    ];
    TEXTOS.contains(&extension(ruta).as_str())
}

/// Un texto de los que deja un sitio, y no uno de la persona.
fn es_del_sitio(ruta: &Path) -> bool {
    const DICEN: &[&str] = &[
        "torrent",
        "download",
        "descargad",
        "www",
        "http",
        "uindex",
        "read me",
        "readme",
        "leeme",
    ];
    if !["txt", "rtf", "md", "htm", "html", "log"].contains(&extension(ruta).as_str()) {
        return true;
    }
    let nombre = formato::llano(&ruta.file_stem().unwrap_or_default().to_string_lossy());
    DICEN.iter().any(|d| nombre.contains(d))
}

/// ¿Está en una carpeta de muestras, capturas o extras de lo que llegó?
fn esta_dentro(ruta: &Path, carpeta: Option<&Path>) -> bool {
    let hasta = |c: &&Path| Some(*c) != carpeta;
    ruta.ancestors()
        .skip(1)
        .take(3)
        .take_while(hasta)
        .filter_map(|c| c.file_name()?.to_str())
        .any(es_de_dentro)
}

/// `mayor` es lo que ocupa el vídeo más grande de los que llegaron: una muestra es mucho más pequeña.
fn papel(f: &Ficha, carpeta: Option<&Path>, mayor: u64) -> Papel {
    let ruta = &f.e.ruta;
    if f.e.paquete {
        return Papel::Obra;
    }
    if es_texto(ruta) {
        return Papel::Texto;
    }
    match f.l.clase {
        Clase::Imagenes => Papel::Imagen,
        Clase::Documentos => Papel::Documento,
        Clase::Peliculas | Clase::Series | Clase::Videos | Clase::Musica => {
            let muestra = es_video(f)
                && crate::reproduccion::es_muestra(ruta)
                && f.e.tamano.saturating_mul(4) <= mayor;
            if muestra || esta_dentro(ruta, carpeta) {
                Papel::Muestra
            } else {
                Papel::Obra
            }
        }
        _ => Papel::Obra,
    }
}

/// Lo que se va a la Papelera con unos: lo que venía con ellos, si no queda ninguna de sus obras.
pub(crate) fn se_van_con(b: &Biblioteca, ids: &[i64]) -> Vec<PathBuf> {
    ids.iter()
        .filter_map(|id| b.ficha(*id)?.junto.as_ref().filter(|j| j.manda(*id)))
        .filter(|j| j.obras.iter().all(|(id, ..)| ids.contains(id)))
        .flat_map(|j| j.acompanan.iter().cloned())
        .collect()
}

/// Algo que venía con una obra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suelto {
    pub ruta: PathBuf,
    pub tamano: u64,
}

impl Suelto {
    pub fn icono(&self) -> &'static rune::Icon {
        use crate::visor::Especie;
        match Especie::de(&self.ruta) {
            Especie::Imagen => &icons::IMAGEN,
            Especie::Video => &icons::VIDEO,
            Especie::Musica => &icons::MUSICA,
            _ => &icons::DOCUMENTO,
        }
    }

    /// ¿Es vídeo o sonido que se puede abrir en el reproductor?
    pub fn es_reproducible(&self) -> bool {
        use crate::visor::Especie;
        matches!(Especie::de(&self.ruta), Especie::Video | Especie::Musica)
    }

    /// Qué es cuando se puede reproducir: tráiler, escena, muestra o extra.
    pub fn clase(&self) -> Option<&'static str> {
        if !self.es_reproducible() {
            return None;
        }
        let padre = self
            .ruta
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| formato::llano(&n.to_string_lossy()))
            .unwrap_or_default();
        let nombre = formato::llano(&self.ruta.file_stem().unwrap_or_default().to_string_lossy());
        let hay = |palabras: &[&str]| {
            [padre.as_str(), nombre.as_str()].into_iter().any(|t| {
                t.split(|c: char| !c.is_alphanumeric())
                    .any(|p| palabras.contains(&p))
            })
        };
        if hay(&["trailer", "trailers", "teaser", "avance", "avances"]) {
            Some(t!("Tráiler"))
        } else if hay(&["sample", "samples", "muestra", "muestras"]) {
            Some(t!("Muestra"))
        } else if hay(&[
            "deleted",
            "escena",
            "escenas",
            "eliminada",
            "eliminadas",
            "scene",
            "scenes",
            "bloopers",
        ]) {
            Some(t!("Escena"))
        } else {
            Some(t!("Extra"))
        }
    }

    /// Los que se reproducen van delante para no quedar fuera cuando hay muchos archivos.
    fn orden(&self) -> u8 {
        use crate::visor::Especie;
        match Especie::de(&self.ruta) {
            Especie::Video | Especie::Musica => 0,
            Especie::Imagen => 1,
            _ => 2,
        }
    }
}

/// Lo que venía con la obra de la ficha abierta: se mira en el disco al abrirla.
#[derive(Debug, Default)]
pub struct Tambien {
    /// Por cuál se ha preguntado, y con qué índice.
    de: Option<(PathBuf, u64)>,
    hay: Vec<Suelto>,
}

impl Tambien {
    pub(super) fn poner(&mut self, de: &(PathBuf, u64), hay: Vec<Suelto>) {
        if self.de.as_ref() == Some(de) {
            self.hay = hay;
        }
    }

    /// Lo de la ficha que se ve, si hay algo.
    pub fn de_la_abierta(&self, b: &Biblioteca) -> Option<&[Suelto]> {
        let (primera, _) = de_la_ficha(b)?;
        let suya = self
            .de
            .as_ref()
            .is_some_and(|(de, _)| *de == primera.e.ruta);
        (suya && !self.hay.is_empty()).then_some(self.hay.as_slice())
    }
}

/// Pone lo que venía con la ficha abierta sin mirar el disco, para las escenas.
pub(crate) fn poner_en_la_abierta(b: &mut Biblioteca, mut hay: Vec<Suelto>) {
    hay.sort_by_key(Suelto::orden);
    let de = de_la_ficha(b).map(|(f, _)| (f.e.ruta.clone(), b.indice));
    b.tambien = Tambien { de, hay };
}

/// La primera de la ficha abierta y todos los suyos.
fn de_la_ficha(b: &Biblioteca) -> Option<(&Ficha, Vec<i64>)> {
    let e = b.de_clave(b.abierta.as_deref()?)?;
    let primera = b.ficha(e.ids[0])?;
    Some((primera, e.ids))
}

/// Mira lo que venía con la obra que se está enseñando, si aún no se ha mirado.
pub fn latir(s: &mut State) {
    if s.pantalla != Pantalla::Biblioteca || s.biblioteca.abierta.is_none() {
        return;
    }
    let b = &s.biblioteca;
    let Some((primera, ids)) = de_la_ficha(b) else {
        return;
    };
    let de = (primera.e.ruta.clone(), b.indice);
    if b.tambien.de.as_ref() == Some(&de) {
        return;
    }
    let obras: Vec<Obra> = ids
        .iter()
        .filter_map(|id| b.ficha(*id))
        .map(|f| Obra {
            ruta: f.e.ruta.clone(),
            junto: f.junto.clone(),
        })
        .collect();
    let otra = b.tambien.de.as_ref().is_none_or(|(ruta, _)| *ruta != de.0);
    let fichas = Arc::clone(&b.fichas);
    let t = &mut s.biblioteca.tambien;
    t.de = Some(de.clone());
    if otra {
        t.hay.clear();
    }
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let mirar = move || {
            let con_ficha: HashSet<&Path> = fichas.iter().map(|f| f.e.ruta.as_path()).collect();
            lo_que_venia(&obras, &con_ficha)
        };
        if let Ok(hay) = tokio::task::spawn_blocking(mirar).await {
            buzon.enviar(Evento::Biblioteca(Noticia::Venia(de, hay)));
        }
    });
}

/// Una obra de la que se quiere saber qué traía.
struct Obra {
    ruta: PathBuf,
    junto: Option<Arc<Junto>>,
}

/// Lo que hay en el disco con unas obras y no tiene ficha propia. De un paquete con varias, cada cosa va con la más cercana.
fn lo_que_venia(obras: &[Obra], con_ficha: &HashSet<&Path>) -> Vec<Suelto> {
    /// Más no caben en una ficha, ni hace falta recorrerlas.
    const TOPE: usize = 2_000;
    let suyas: HashSet<&Path> = obras.iter().map(|o| o.ruta.as_path()).collect();
    let mut hay: BTreeMap<PathBuf, u64> = BTreeMap::new();
    let mut vistas: HashSet<&Path> = HashSet::new();
    for o in obras {
        if let Some(j) = o.junto.as_deref() {
            let primera = j.obras.first().map(|(_, r, _)| r.as_path());
            if primera.is_some_and(|p| vistas.insert(p)) {
                let mut todos: Vec<PathBuf> = j.acompanan.clone();
                if let Some(c) = &j.carpeta {
                    recorrer(c, 0, TOPE, &mut todos);
                }
                for r in todos {
                    if cercana(&r, &j.obras).is_some_and(|c| suyas.contains(c)) {
                        anotar(&mut hay, r);
                    }
                }
            }
        }
        // En una carpeta con más cosas, lo que se llama como ella.
        let carpeta = o.ruta.parent().unwrap_or(&o.ruta);
        let tallo = o.ruta.file_stem().unwrap_or_default().to_string_lossy();
        let mut aqui = Vec::new();
        if o.junto.as_ref().is_none_or(|j| j.carpeta.is_none()) {
            recorrer(carpeta, HONDO, TOPE, &mut aqui);
        }
        for r in aqui {
            let nombre = r.file_name().unwrap_or_default().to_string_lossy();
            let resto = nombre.strip_prefix(&*tallo);
            if resto.is_some_and(|r| r.starts_with('.')) {
                anotar(&mut hay, r);
            }
        }
    }
    let mut sueltos: Vec<Suelto> = hay
        .into_iter()
        .filter(|(r, _)| !con_ficha.contains(r.as_path()))
        .map(|(ruta, tamano)| Suelto { ruta, tamano })
        .collect();
    sueltos.sort_by_key(Suelto::orden);
    sueltos
}

/// Hasta dónde se entra en lo que llegó.
const HONDO: usize = 4;

fn anotar(hay: &mut BTreeMap<PathBuf, u64>, ruta: PathBuf) {
    let datos = ruta.symlink_metadata().ok().filter(|d| d.is_file());
    if let Some(datos) = datos.filter(|_| !undaload_engines::recibo::es_de_undaload(&ruta)) {
        hay.insert(ruta, datos.len());
    }
}

/// Los archivos de una carpeta, sin lo oculto y sin seguir enlaces.
fn recorrer(carpeta: &Path, nivel: usize, tope: usize, hay: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        if hay.len() >= tope {
            return;
        }
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        match e.file_type() {
            Ok(t) if t.is_dir() && nivel < HONDO => recorrer(&e.path(), nivel + 1, tope, hay),
            Ok(t) if t.is_file() => hay.push(e.path()),
            _ => {}
        }
    }
}

/// De qué obra es algo: la que comparte con él más carpetas y, a igualdad, la más grande.
fn cercana<'a>(ruta: &Path, obras: &'a [(i64, PathBuf, u64)]) -> Option<&'a Path> {
    let comunes = |o: &Path| {
        let suyas = ruta.components().zip(o.components());
        suyas.take_while(|(a, b)| a == b).count()
    };
    obras
        .iter()
        .min_by_key(|(id, o, tamano)| (Reverse(comunes(o)), Reverse(*tamano), *id))
        .map(|(_, o, _)| o.as_path())
}

#[cfg(test)]
mod pruebas;
