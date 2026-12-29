//! Lo que la persona ha hecho con lo suyo, de un Mac a otro. Lo de la base lo saca y lo suma el almacén; aquí van los
//! archivos que la acompañan, lo de adultos que se queda, y dónde está aquí lo que allí estaba en otra carpeta.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use undaload_engines::store::{Como, LoSuyo, Store, Sumado, clave_de_lectura, ruta_de_clave};
use undaload_sources::veto::{self, Donde};
use undaload_sources::{Category, rank, secreto};

use super::{Parte, Traer};
use undaload_engines::apuntes::{Apuntes, Traslado};

use crate::biblioteca::obras;
use crate::continuar;
use crate::conversaciones::{self, Charla};
use crate::musica::podcast::Seguido;
use crate::state::State;
use crate::visor::documento::juntar;
use crate::visor::gustos;

/// Lo suyo, entero.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Personal {
    pub base: LoSuyo,
    /// Cómo se lee cada serie, y las páginas marcadas de los cómics.
    pub lectura: gustos::Guardado,
    pub podcast: Vec<Seguido>,
    /// Solo si se ha pedido.
    pub conversaciones: Vec<Charla>,
    /// Lo que Undine recuerda de la persona. Va con las conversaciones.
    pub recuerda: Traslado,
}

/// Pide lo suyo, que llega detrás de lo que se esté guardando, y dice cuántos pódcast llevan una clave: esos no van.
pub(super) fn pedir(
    s: &mut State,
    con_conversaciones: bool,
) -> (oneshot::Receiver<Result<Personal, String>>, usize) {
    let de_la_interfaz = DeLaInterfaz::de(s, con_conversaciones);
    let con_clave = de_la_interfaz.con_clave;
    let almacen = s.entorno.motores().store().clone();
    let (avisar, espera) = oneshot::channel();
    s.entorno.en_fila(move || {
        let _ = avisar.send(de_la_interfaz.reunir(&almacen));
    });
    (espera, con_clave)
}

/// Lo que se saca de la interfaz antes de leer la base.
struct DeLaInterfaz {
    lectura: gustos::Guardado,
    podcast: Vec<Seguido>,
    /// Los que llevan una clave en su dirección, que no van.
    con_clave: usize,
    quiero_ver: Option<i64>,
    /// Dónde están las conversaciones, si van.
    conversaciones: Option<PathBuf>,
    recuerda: Option<Apuntes>,
}

impl DeLaInterfaz {
    fn de(s: &mut State, con_conversaciones: bool) -> Self {
        if con_conversaciones {
            conversaciones::guardar_ya(s, false);
        }
        let seguidos = &s.musica.podcast.seguidos;
        let podcast: Vec<Seguido> = seguidos
            .iter()
            .filter(|x| !secreto::en_una_direccion(&x.url))
            .cloned()
            .collect();
        Self {
            con_clave: seguidos.len() - podcast.len(),
            lectura: gustos::para_copia(s),
            podcast,
            quiero_ver: s.preferencias.quiero_ver,
            conversaciones: con_conversaciones
                .then(|| s.entorno.junto_a_ajustes(conversaciones::CARPETA))
                .flatten(),
            recuerda: con_conversaciones
                .then(|| crate::apuntes::donde_estan(s))
                .flatten(),
        }
    }

    /// Todo junto. Se llama en un hilo de fondo.
    fn reunir(self, store: &Store) -> Result<Personal, String> {
        let mut base = store
            .lo_suyo()
            .map_err(undaload_engines::fallos::en_frase)?;
        for g in &mut base.colecciones {
            g.quiero_ver = Some(g.id) == self.quiero_ver;
        }
        let conversaciones = match &self.conversaciones {
            Some(carpeta) => conversaciones::para_copia(carpeta)?,
            None => Vec::new(),
        };
        let recuerda = match &self.recuerda {
            Some(con) => con
                .para_copia()
                .map_err(undaload_engines::fallos::en_frase)?,
            None => Traslado::default(),
        };
        Ok(Personal {
            base,
            lectura: self.lectura,
            podcast: self.podcast,
            conversaciones,
            recuerda,
        })
    }
}

/// Lo de adultos que se queda fuera de una copia.
#[derive(Default)]
pub(super) struct DeAdultos {
    /// Sus descargas.
    pub ids: HashSet<String>,
    rutas: HashSet<PathBuf>,
    /// Con qué se apunta lo que se sabe de esas obras y de esos archivos.
    claves: HashSet<String>,
    /// Con el candado echado no se dice ni que lo hay.
    pub se_dice: bool,
    /// Se queda. Si no, va todo.
    pub fuera: bool,
}

impl DeAdultos {
    pub(super) fn que_se_quedan(s: &State) -> Self {
        let filas = s.filas();
        let suyas = filas.iter().filter(|f| crate::candado::es_de_adultos(s, f));
        let mut fuera = Self {
            ids: suyas.map(|f| f.id.clone()).collect(),
            se_dice: !crate::candado::tapado(s),
            fuera: true,
            ..Self::default()
        };
        let fichas = s.biblioteca.fichas.iter();
        for f in fichas.filter(|f| continuar::es_adulta_la_ficha(s, f, None)) {
            fuera.rutas.insert(f.e.ruta.clone());
            fuera.claves.insert(obras::clave_de_marca(f));
            fuera.claves.insert(obras::clave_de_archivo(f));
        }
        fuera
    }

    pub(super) fn nombra(&self, texto: &str) -> bool {
        self.fuera && rank::es_adulto(Category::Otros, texto)
    }

    /// Quita lo suyo. Dice si había algo.
    pub(super) fn apartar(&self, suyo: &mut Personal) -> bool {
        if !self.fuera {
            return false;
        }
        let ruta = |r: &Path| self.rutas.contains(r) || continuar::identificar(r).es_adulta();
        let clave = |c: &str| {
            let descarga = c.strip_prefix("descarga:").unwrap_or(c);
            let descarga = descarga.split('#').next().unwrap_or_default();
            self.claves.contains(c)
                || self.ids.contains(descarga)
                || ruta_de_clave(c).is_some_and(ruta)
                || self.nombra(c)
        };
        let antes = cuantas(suyo);
        let b = &mut suyo.base;
        let mut leidos: HashSet<String> = HashSet::new();
        b.archivos.retain(|x| {
            let suya = matches!(x.adulto, Some(1 | 2)) || x.adulto.is_none() && ruta(&x.ruta);
            if suya {
                leidos.insert(clave_de_lectura(&x.ruta, x.tamano, x.modificado));
            }
            !suya
        });
        let de_libro = |c: &str| leidos.contains(c.split('#').next().unwrap_or_default());
        b.miradas
            .retain(|m| !m.adulta && !clave(&m.obra) && !ruta(Path::new(&m.ruta)));
        b.vistos
            .retain(|(c, v)| !v.adulto && !clave(c) && !ruta(&v.ruta));
        b.como_se_ve.retain(|c, _| !clave(c));
        b.lecturas.retain(|x| !de_libro(&x.clave));
        b.apuntes.retain(|x| {
            !de_libro(&x.clave) && !juntar::de_que_son(&x.datos).iter().any(|t| self.nombra(t))
        });
        b.obras.retain(|o| {
            let dicho = [&o.titulo, &o.va_con];
            !clave(&o.clave) && !dicho.into_iter().flatten().any(|t| self.nombra(t))
        });
        for g in &mut b.colecciones {
            let habia = !g.rutas.is_empty();
            g.rutas.retain(|r| !ruta(r));
            if habia && g.rutas.is_empty() || self.nombra(&g.nombre) {
                // Se reconoce por no tener nombre, que ninguna de verdad deja de tener.
                g.nombre.clear();
            }
        }
        b.colecciones.retain(|g| !g.nombre.is_empty());
        b.canciones.retain(|x| !ruta(&x.ruta));
        for l in &mut b.listas {
            l.rutas.retain(|r| !ruta(r));
        }
        b.listas.retain(|l| !self.nombra(&l.nombre));
        b.de_adultos.clear();
        b.privadas.retain(|(c, _)| !clave(c) && !ruta(Path::new(c)));
        suyo.lectura
            .conservar(|s| !self.nombra(s), |c| !de_libro(c));
        suyo.podcast.retain(|x| !self.nombra(&x.titulo));
        cuantas(suyo) < antes
    }
}

fn cuantas(suyo: &Personal) -> usize {
    let b = &suyo.base;
    let dentro = b.colecciones.iter().map(|g| g.rutas.len());
    let listas = b.listas.iter().map(|l| l.rutas.len());
    b.archivos.len()
        + b.miradas.len()
        + b.vistos.len()
        + b.apuntes.len()
        + b.obras.len()
        + b.canciones.len()
        + b.colecciones.len()
        + b.listas.len()
        + suyo.podcast.len()
        + dentro.chain(listas).sum::<usize>()
}

impl Personal {
    /// Deja solo lo que se puede enseñar, y dice si trae más de lo que puede traer.
    pub(super) fn arreglar(&mut self) {
        let vale = |t: &str| !veto::vetado(t, Donde::Corriente);
        let b = &mut self.base;
        b.vistos.retain(|(_, v)| vale(&v.titulo));
        b.miradas.retain(|m| vale(&m.titulo));
        b.colecciones.retain(|g| vale(&g.nombre));
        b.listas.retain(|l| vale(&l.nombre));
        self.podcast
            .retain(|x| vale(&x.titulo) && crate::runtime::es_direccion_web(&x.url));
    }

    pub(super) fn cabe(&self) -> bool {
        let textos = (self.base.textos())
            .chain(self.podcast.iter().map(|x| x.titulo.as_str()))
            .chain(self.podcast.iter().map(|x| x.url.as_str()));
        self.base.mas_larga() <= super::MAX_VISTAS
            && self.podcast.len() <= super::MAX_LISTA
            && self.conversaciones.len() <= super::MAX_LISTA
            && self.recuerda.apuntes.len() <= super::MAX_LISTA
            && self.recuerda.pendientes.len() <= super::MAX_LISTA
            && textos.into_iter().all(|t| t.len() <= super::MAX_RUTA)
            && (self.base.rutas()).all(|r| r.as_os_str().len() <= super::MAX_RUTA)
    }

    /// ¿Lleva algo de una parte?
    pub(super) fn lleva_de(&self, parte: Parte) -> bool {
        let b = &self.base;
        match parte {
            Parte::Biblioteca => {
                !b.colecciones.is_empty()
                    || !b.obras.is_empty()
                    || !b.carpetas.is_empty()
                    || b.archivos.iter().any(|x| x.favorito.is_some())
            }
            Parte::Lectura => !b.apuntes.is_empty() || self.lectura != gustos::Guardado::default(),
            Parte::Musica => {
                !b.canciones.is_empty() || !b.listas.is_empty() || !self.podcast.is_empty()
            }
            Parte::Conversaciones => !self.conversaciones.is_empty() || !self.recuerda.vacio(),
            Parte::Posiciones => {
                !b.vistos.is_empty() || !b.miradas.is_empty() || !b.lecturas.is_empty()
            }
            _ => false,
        }
    }
}

/// Lo que pasará aquí con lo suyo, mirado antes de preguntar.
#[derive(Clone, Debug, Default)]
pub struct Previsto {
    pub suma: Sumado,
    /// Conversaciones que añaden algo, y las que no caben.
    pub conversaciones: usize,
    pub no_caben: usize,
    /// Lo que Undine recordaría de la persona y aquí no estaba, o era de antes: uno por línea, como entraría.
    pub recuerda: Vec<String>,
    /// La persona no quiere traerlo, aunque traiga las conversaciones.
    pub sin_recuerdos: bool,
    /// Ha pedido verlo entero, que puede ser largo.
    pub recuerda_entero: bool,
    /// Pódcast y emisoras que aquí no se siguen.
    pub podcast: usize,
    /// Las carpetas que ya mira la Biblioteca.
    raices: Vec<PathBuf>,
    /// Las del otro Mac que están aquí y aún no se miran.
    pub nuevas: Vec<PathBuf>,
}

/// Para las capturas.
impl Previsto {
    pub(super) fn de_muestra() -> Self {
        Self {
            suma: Sumado {
                favoritos: 48,
                colecciones: 3,
                en_colecciones: 61,
                obras: 12,
                vistos: 214,
                miradas: 9,
                lecturas: 17,
                libros: 6,
                canciones: 380,
                listas: 4,
                en_listas: 152,
                esperan: 126,
                quiero_ver: None,
            },
            conversaciones: 23,
            recuerda: vec![
                t!("lectura: Lee en un Kobo, casi siempre por la noche").to_owned(),
                t!("idioma: Prefiere las películas en versión original").to_owned(),
                t!("«este mes quiero ver más cine japonés»").to_owned(),
            ],
            podcast: 5,
            ..Self::default()
        }
    }
}

impl Personal {
    pub(super) fn de_muestra() -> Self {
        use undaload_engines::store::{Apunte, DeMusica, Grupo, Leida};
        Self {
            base: LoSuyo {
                colecciones: vec![Grupo {
                    nombre: t!("Quiero ver").to_owned(),
                    ..Grupo::default()
                }],
                lecturas: vec![Leida::default()],
                apuntes: vec![Apunte::default()],
                listas: vec![DeMusica::default()],
                ..LoSuyo::default()
            },
            conversaciones: vec![Charla::default()],
            ..Self::default()
        }
    }
}

/// De dónde se mira lo que hay aquí.
#[derive(Clone, Default)]
pub(super) struct Aqui {
    pub conversaciones: Option<PathBuf>,
    pub recuerda: Option<Apuntes>,
    pub podcast: HashSet<String>,
    pub quiero_ver: Option<i64>,
}

impl Aqui {
    pub(super) fn de(s: &State) -> Self {
        let seguidos = s.musica.podcast.seguidos.iter();
        Self {
            conversaciones: s.entorno.junto_a_ajustes(conversaciones::CARPETA),
            recuerda: crate::apuntes::donde_estan(s),
            podcast: seguidos.map(|x| x.url.clone()).collect(),
            quiero_ver: s.preferencias.quiero_ver,
        }
    }

    pub(super) fn como(&self) -> Como<'static> {
        Como {
            aporta: &crate::de_otras::aporta,
            juntar: &juntar::juntar,
            quiero_ver: self.quiero_ver,
        }
    }
}

impl Traer {
    /// Dónde está aquí lo que allí estaba en `ruta`. Nada, si sigue llamándose igual.
    fn ruta_de_aqui(&self, ruta: &Path) -> Option<PathBuf> {
        let casa = std::env::var_os("HOME").map(PathBuf::from);
        let parejas = (self.carpetas.iter())
            .filter_map(|(vieja, aqui)| Some((vieja.as_path(), aqui.as_deref()?)))
            .chain([(self.copia.descargas.as_path(), self.descargas.as_path())])
            .chain(casa.as_deref().map(|c| (self.copia.casa.as_path(), c)));
        // Una carpeta dentro de otra: manda la más honda.
        let (dentro, aqui) = parejas
            .filter(|(vieja, _)| vieja.is_absolute())
            .filter_map(|(vieja, aqui)| Some((ruta.strip_prefix(vieja).ok()?, aqui)))
            .min_by_key(|(dentro, _)| dentro.components().count())?;
        if !dentro
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        {
            return None;
        }
        let nueva = match dentro.as_os_str().is_empty() {
            true => aqui.to_owned(),
            false => aqui.join(dentro),
        };
        (nueva != ruta).then_some(nueva)
    }

    /// Dónde se propone que esté aquí una carpeta del otro Mac.
    pub(super) fn propuesta(&self, vieja: &Path) -> Option<PathBuf> {
        [Some(vieja.to_owned()), self.ruta_de_aqui(vieja)]
            .into_iter()
            .flatten()
            .find(|c| self.es_de_aqui(c))
    }

    /// Lo de la base que va con lo marcado, con sus rutas de aquí.
    pub(super) fn lo_marcado(&self) -> LoSuyo {
        self.lo_de(|p| self.lleva(p))
    }

    fn lo_de(&self, lleva: impl Fn(Parte) -> bool) -> LoSuyo {
        let mut b = self.copia.suyo.base.clone();
        if !lleva(Parte::Posiciones) {
            b.vistos.clear();
            b.miradas.clear();
            b.como_se_ve.clear();
            b.lecturas.clear();
        }
        if !lleva(Parte::Lectura) {
            b.apuntes.clear();
        }
        if !lleva(Parte::Biblioteca) {
            b.colecciones.clear();
            b.obras.clear();
            b.archivos.iter_mut().for_each(|x| x.favorito = None);
        }
        if !lleva(Parte::Musica) {
            b.canciones.clear();
            b.listas.clear();
        }
        let de_archivos = [
            Parte::Posiciones,
            Parte::Lectura,
            Parte::Biblioteca,
            Parte::Musica,
        ];
        if !de_archivos.into_iter().any(&lleva) {
            b.archivos.clear();
        }
        b.mudar(&|r| self.ruta_de_aqui(r));
        b
    }

    /// Las carpetas de la Biblioteca del otro Mac que aquí están y aún no se miran. Pregunta al disco.
    fn carpetas_nuevas(&self) -> Vec<PathBuf> {
        let mut nuevas: Vec<PathBuf> = Vec::new();
        for vieja in &self.copia.suyo.base.carpetas {
            let aqui = self.ruta_de_aqui(vieja).unwrap_or_else(|| vieja.clone());
            let mirada = |c: &PathBuf| aqui.starts_with(c);
            if self.es_de_aqui(&aqui)
                && !self.previsto.raices.iter().any(mirada)
                && !nuevas.iter().any(mirada)
                && !aqui.starts_with(&self.descargas)
            {
                nuevas.push(aqui);
            }
        }
        nuevas
    }

    /// ¿Es de la Biblioteca y no de los torrents ni de los ajustes?
    #[must_use]
    pub fn solo_de_la_biblioteca(&self, vieja: &Path) -> bool {
        let c = &self.copia;
        c.suyo.base.carpetas.iter().any(|b| b == vieja)
            && c.ajustes.vigilada != vieja
            && !c.ajustes.destinos.iter().any(|d| d == vieja)
            && !c.torrents.iter().any(|t| super::base_de(t) == Some(vieja))
    }

    /// Mira qué añadiría lo suyo a lo de aquí: se suma de verdad y se deshace, así que no puede decir otra cosa que lo
    /// que se hará.
    pub(super) fn prever(&mut self, store: &Store, aqui: &Aqui) -> Result<(), String> {
        let frase = undaload_engines::fallos::en_frase;
        let ahora = crate::consultor::ahora();
        let todo = self.lo_de(|_| true);
        let suma = store
            .que_sumaria(&todo, &aqui.como(), ahora)
            .map_err(frase)?;
        let charlas = &self.copia.suyo.conversaciones;
        let (nuevas, no_caben) = match &aqui.conversaciones {
            Some(carpeta) => conversaciones::que_anaden(carpeta, charlas),
            None => (Vec::new(), 0),
        };
        let recuerda = match &aqui.recuerda {
            Some(con) => {
                let vale = crate::apuntes::que_valgan(self.copia.suyo.recuerda.clone());
                crate::apuntes::uno_a_uno(&con.que_anade(vale).map_err(frase)?)
            }
            None => Vec::new(),
        };
        let podcast = self.copia.suyo.podcast.iter();
        self.previsto = Previsto {
            suma,
            conversaciones: nuevas.len(),
            no_caben,
            recuerda,
            // Lo que haya elegido sigue elegido al cambiar una carpeta.
            sin_recuerdos: self.previsto.sin_recuerdos,
            recuerda_entero: self.previsto.recuerda_entero,
            podcast: podcast.filter(|x| !aqui.podcast.contains(&x.url)).count(),
            raices: (store.raices().map_err(frase)?.into_iter())
                .map(|r| r.ruta)
                .collect(),
            nuevas: Vec::new(),
        };
        self.previsto.nuevas = self.carpetas_nuevas();
        Ok(())
    }

    /// Lo que añade lo suyo, una frase por cosa.
    pub(super) fn lo_que_anade(&self) -> Vec<String> {
        let (p, s) = (&self.previsto, &self.previsto.suma);
        let mut frases = Vec::new();
        let mut di = |parte: Parte, n: usize, frase: fn(usize) -> String| {
            if n > 0 && self.lleva(parte) {
                frases.push(frase(n));
            }
        };
        use Parte::{Biblioteca, Conversaciones, Lectura, Musica, Posiciones};
        di(Biblioteca, s.favoritos, |n| tf!("Favoritos: {n} más"));
        di(Biblioteca, s.colecciones, |n| {
            tf!("Colecciones nuevas: {n}")
        });
        di(Biblioteca, s.en_colecciones, |n| {
            tf!("Archivos en tus colecciones: {n} más")
        });
        di(Biblioteca, s.obras, |n| {
            tf!("Estrellas y datos corregidos: {n} obras")
        });
        di(Posiciones, s.vistos, |n| {
            tf!("Lo que ya has visto o leído: {n} más")
        });
        di(Posiciones, s.miradas, |n| {
            tf!("Para seguir viendo: {n} más")
        });
        di(Posiciones, s.lecturas, |n| {
            tf!("Por dónde ibas leyendo: {n} más")
        });
        di(Lectura, s.libros, |n| match n {
            1 => t!("Subrayados, notas y marcas de 1 libro").to_owned(),
            n => tf!("Subrayados, notas y marcas de {n} libros"),
        });
        di(Musica, s.listas, |n| tf!("Listas de música nuevas: {n}"));
        di(Musica, s.en_listas, |n| {
            tf!("Canciones en tus listas: {n} más")
        });
        di(Musica, s.canciones, |n| {
            tf!("Canciones con lo que has oído y corregido: {n}")
        });
        di(Musica, p.podcast, |n| tf!("Pódcast y emisoras: {n} más"));
        di(Conversaciones, p.conversaciones, |n| {
            tf!("Conversaciones con Undine: {n} más")
        });
        if !p.sin_recuerdos {
            di(Conversaciones, p.recuerda.len(), |n| {
                tf!("Lo que Undine recuerda de ti: {n} más")
            });
        }
        di(Conversaciones, p.no_caben, |n| {
            tf!("Hay {n} conversaciones que no caben: se traen las últimas")
        });
        let con_archivos = [Biblioteca, Posiciones, Lectura, Musica];
        if s.esperan > 0 && con_archivos.into_iter().any(|p| self.lleva(p)) {
            frases.push(match s.esperan {
                1 => t!("Hay 1 archivo que aún no está aquí: lo suyo queda guardado para cuando aparezca")
                    .to_owned(),
                n => tf!(
                    "Hay {n} archivos que aún no están aquí: lo suyo queda guardado para cuando aparezcan"
                ),
            });
        }
        if self.lleva(Biblioteca) {
            for c in &p.nuevas {
                frases.push(tf!(
                    "Carpeta nueva en tu Biblioteca: {}",
                    crate::formato::ruta_visible(c)
                ));
            }
        }
        frases
    }
}
