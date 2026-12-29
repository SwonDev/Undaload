//! Buscar más a fondo: cuando lo primero no basta, o si la persona lo pide, se sigue preguntando de otras maneras. Por el
//! título original y los de otros idiomas, por quien la hizo, por la obra de la que sale, por más páginas y por otras
//! clases de fuentes.
//!
//! Solo se pregunta a catálogos abiertos y a quien reparte lo suyo. Va despacio, con un tope de preguntas por fuente, de
//! preguntas en total y de tiempo; se ve por dónde va, lo que ya hay se usa mientras, y se puede parar.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::AbortHandle;
use undaload_sources::adaptadores::lenguas::en_la_que_pide;
use undaload_sources::category::Category;
use undaload_sources::fichas::parientes::{self, Parientes};
use undaload_sources::fichas::{Ficha, Tipo};
use undaload_sources::source::SourceKind;
use undaload_sources::{rank, variantes};

use crate::consultor;
use crate::embudo::Siguiente;
use crate::runtime::Evento;
use crate::state::{Busqueda, State};

/// Preguntas a una misma fuente, en total y tiempo que dura; por Tor, más. Si la persona no lo ha pedido, está esperando la
/// respuesta y dura la mitad.
pub(crate) const POR_FUENTE: usize = 3;
pub(crate) const EN_TOTAL: usize = 18;
const DURA: Duration = Duration::from_secs(40);
const DURA_SOLA: Duration = Duration::from_secs(20);
const DURA_TOR: Duration = Duration::from_secs(150);
/// Lo que se deja respirar a una fuente entre dos preguntas.
const CALMA: Duration = Duration::from_millis(1_200);
/// Lo que se espera a saber cómo más se llama.
const PLAZO_PARIENTES: Duration = Duration::from_secs(8);

/// Por dónde va una búsqueda a fondo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Marcha {
    #[default]
    SinEmpezar,
    EnMarcha,
    /// Se ha preguntado todo, o se ha acabado el tiempo.
    Acabada,
    /// La paró la persona.
    Parada,
}

/// Lo que se lleva de una búsqueda a fondo.
#[derive(Clone, Debug, Default)]
pub struct Rondas {
    pub marcha: Marcha,
    /// Preguntas que han contestado y las que se van a hacer.
    pub hechas: usize,
    pub total: usize,
    /// Lo último por lo que se ha preguntado: «Dracula».
    pub ahora: String,
    /// Quién ha contestado: a la que se pregunta y no contesta no se ha mirado en ella.
    pub contestaron: Vec<SourceKind>,
    /// Por qué otros nombres suyos se ha preguntado, en orden. Las maneras de escribirlo que prueba la app por si acaso no
    /// se cuentan: «leave me alones» no es el nombre de nada.
    pub nombres: Vec<String>,
    /// La ha pedido la persona: se mira todo antes de volver a contestar.
    pub pedida: bool,
    corte: Option<AbortHandle>,
}

impl Rondas {
    #[must_use]
    pub fn en_marcha(&self) -> bool {
        self.marcha == Marcha::EnMarcha
    }

    /// Una para enseñar.
    pub(crate) fn de_muestra(marcha: Marcha, hechas: usize, total: usize, ahora: &str) -> Self {
        Self {
            marcha,
            hechas,
            total,
            ahora: ahora.to_owned(),
            contestaron: vec![SourceKind::InternetArchive, SourceKind::Gutenberg],
            nombres: vec![ahora.to_owned()],
            pedida: true,
            corte: None,
        }
    }

    /// «Busco más a fondo: «Dracula» · 5 de 14».
    #[must_use]
    pub fn frase(&self) -> String {
        if self.total == 0 {
            return t!("Busco más a fondo: miro cómo más se llama").to_owned();
        }
        // La cuenta va delante: en estrecho lo que se corta es el nombre.
        tf!(
            "Busco más a fondo · {} de {} · «{}»",
            self.hechas.min(self.total),
            self.total,
            self.ahora
        )
    }
}

/// Una pregunta a una fuente.
#[derive(Clone, Debug)]
pub(crate) struct Pregunta {
    pub(crate) fuente: SourceKind,
    pub(crate) texto: String,
    pub(crate) que: QuePide,
}

#[derive(Clone, Debug)]
pub(crate) enum QuePide {
    /// Lo de una clase, o de todo.
    Nombre(Option<Category>),
    /// La página que sigue a otra.
    Pagina(Box<Siguiente>),
}

/// Lo que se va sabiendo.
#[derive(Debug)]
pub enum Noticia {
    /// Cómo más se llama, y de qué obra sale.
    Parientes(Box<Parientes>),
    /// Cuántas preguntas van a ser.
    Plan(usize),
    /// Se pregunta por esto a esta.
    Va(String),
    /// Esta ha contestado, aunque no tenga nada.
    Contesta(SourceKind),
    /// Una pregunta menos, haya contestado o no.
    Hecha,
    Fin,
}

/// Los catálogos abiertos y oficiales de cada clase. La lista está cerrada a propósito: aquí no entran los índices de
/// torrents, los sitios de copias ni los que pone la persona, que ya han contestado una vez.
pub(crate) fn abiertas(clase: Option<Category>) -> &'static [SourceKind] {
    use SourceKind as F;
    match clase {
        Some(Category::Movies | Category::Tv | Category::Anime) => {
            &[F::InternetArchive, F::WikimediaCommons, F::PeerTube]
        }
        Some(Category::Music) => &[F::InternetArchive, F::WikimediaCommons],
        Some(Category::Libros) => &[
            F::Gutenberg,
            F::Wikisource,
            F::LibriVox,
            F::InternetArchive,
            F::OpenLibrary,
            F::Gallica,
        ],
        Some(Category::Programas) => &[F::HomebrewCasks, F::Homebrew, F::GitHub, F::Sistemas],
        Some(Category::Games) => &[F::GitHub],
        Some(Category::Modelos) => &[F::HuggingFace],
        Some(Category::Android) => &[F::Fdroid, F::IzzyOnDroid, F::GitHub],
        Some(Category::Recursos) => &[F::OpenGameArt, F::Mutopia],
        Some(Category::Otros) => &[F::Kiwix, F::WorldBank, F::DatosGob, F::Zenodo],
        Some(Category::Adult) => &[],
        None => &[
            F::InternetArchive,
            F::Gutenberg,
            F::WikimediaCommons,
            F::HomebrewCasks,
        ],
    }
}

/// A qué otra clase se mira si en la suya no está: un juego libre consta a veces como programa, y un documental, en los
/// datos abiertos.
fn vecina(clase: Category) -> Option<Category> {
    Some(match clase {
        Category::Games => Category::Programas,
        Category::Programas => Category::Games,
        Category::Libros => Category::Otros,
        Category::Otros => Category::Libros,
        Category::Music => Category::Movies,
        _ => return None,
    })
}

/// De qué clase es lo que se busca: la elegida, la que se ha dicho o la que dice su ficha.
fn clase_de(b: &Busqueda) -> Option<Category> {
    let dicha = b.pedido.as_ref().and_then(|p| p.senas.clase);
    b.categoria.or(dicha).or_else(|| {
        let suya = b
            .ficha
            .as_ref()?
            .lecturas
            .iter()
            .find(|l| l.tipo != Tipo::Otra)?;
        crate::dictamen::clase_de_tipo(suya.tipo)
    })
}

/// ¿Se puede salir a la red con este nombre? El mismo filtro que lo que escribe la persona, y además un nombre
/// alternativo no convierte una búsqueda corriente en una de adultos.
pub(crate) fn vale(nombre: &str, clase: Option<Category>, escrito: &str) -> bool {
    !nombre.trim().is_empty()
        && !rank::consulta_vetada(nombre, clase)
        && (!rank::pide_adultos(nombre) || rank::pide_adultos(escrito))
}

/// ¿Se escriben en una palabra los de esa clase? «LibreOffice», «OpenTTD». Sin saber cuál es, puede que sí.
pub(crate) fn se_junta(clase: Option<Category>) -> bool {
    use Category as C;
    matches!(
        clase,
        None | Some(C::Programas | C::Games | C::Android | C::Modelos)
    )
}

/// Con qué se va a preguntar.
pub(crate) struct Material<'a> {
    pub(crate) escrito: &'a str,
    pub(crate) clase: Option<Category>,
    /// De lo que más dice a lo que menos.
    pub(crate) nombres: Vec<String>,
    pub(crate) autores: Vec<String>,
    pub(crate) siguientes: Vec<Siguiente>,
    /// Si se quiere de una en concreto, solo se le pregunta a ella.
    pub(crate) fuente: Option<SourceKind>,
}

/// Qué se pregunta y a quién, de lo que más promete a lo que menos, sin repetir nada y sin pasar de los topes.
pub(crate) fn planear(m: &Material<'_>) -> Vec<Pregunta> {
    let llano = |t: &str| rank::plegar(t).to_lowercase();
    let suyas = m
        .fuente
        .as_ref()
        .map_or(abiertas(m.clase), std::slice::from_ref);
    let mut plan: Vec<Pregunta> = Vec::new();
    let mut por_fuente: BTreeMap<&'static str, usize> = BTreeMap::new();
    // Lo escrito ya se ha preguntado a todas las de su clase. A la que se nombra puede que no: no es de esa clase.
    let mut hechas: Vec<(SourceKind, String)> = match m.fuente {
        Some(_) => Vec::new(),
        None => suyas.iter().map(|f| (*f, llano(m.escrito))).collect(),
    };
    let mut poner = |fuente: SourceKind, texto: &str, que: QuePide| {
        let cuantas = por_fuente.entry(fuente.id()).or_default();
        let clave = match &que {
            QuePide::Nombre(_) => llano(texto),
            QuePide::Pagina(p) => format!("{texto} {:?}", p.paso),
        };
        if plan.len() >= EN_TOTAL
            || *cuantas >= POR_FUENTE
            || hechas.contains(&(fuente, clave.clone()))
            || !vale(texto, m.clase, m.escrito)
        {
            return;
        }
        *cuantas += 1;
        hechas.push((fuente, clave));
        plan.push(Pregunta {
            fuente,
            texto: texto.to_owned(),
            que,
        });
    };
    if let Some(f) = m.fuente {
        poner(f, m.escrito, QuePide::Nombre(m.clase));
    }
    // Primero, cada nombre a todas: así una fuente lenta no se queda con el turno de los demás.
    for nombre in m.nombres.iter().take(3) {
        for f in suyas {
            poner(*f, nombre, QuePide::Nombre(m.clase));
        }
    }
    // Lo de quien la hizo: su título puede estar escrito de una manera que nadie conoce.
    if matches!(
        m.clase,
        Some(Category::Libros | Category::Music | Category::Movies)
    ) {
        for autor in m.autores.iter().take(1) {
            for f in suyas {
                poner(*f, autor, QuePide::Nombre(m.clase));
            }
        }
    }
    for p in &m.siguientes {
        if suyas.contains(&p.kind) {
            poner(p.kind, &p.texto, QuePide::Pagina(Box::new(p.clone())));
        }
    }
    for otra in variantes::de(m.escrito, true, se_junta(m.clase)) {
        for f in suyas {
            poner(*f, &otra, QuePide::Nombre(m.clase));
        }
    }
    if let Some(vecina) = m.clase.and_then(vecina).filter(|_| m.fuente.is_none()) {
        for f in abiertas(Some(vecina)) {
            poner(*f, m.escrito, QuePide::Nombre(Some(vecina)));
        }
    }
    plan
}

/// ¿Se puede buscar más a fondo lo que se está viendo?
#[must_use]
pub fn puede(s: &State) -> bool {
    s.busqueda.as_ref().is_some_and(|b| {
        b.rondas.marcha == Marcha::SinEmpezar
            // A la que no ha contestado en lo que se le da no se la espera para seguir.
            && (b.pendientes() == 0 || b.esperada || parte_de_otra(b))
            && !b.fichando
            && b.vuelta.esperando == 0
            && !abiertas(clase_de(b)).is_empty()
            && vale(&b.texto, b.categoria, "")
            && !rank::pide_adultos(&b.texto)
    })
}

/// ¿Se pide la obra en la que se basa otra? Hasta saber cuál es no hay nada que encontrar.
pub(crate) fn parte_de_otra(b: &Busqueda) -> bool {
    use undaload_sources::senas::Relacion;
    b.pedido
        .as_ref()
        .is_some_and(|p| p.senas.relacion == Relacion::EnQueSeBasa && p.de.is_none())
}

/// La ficha de lo que se busca en Wikidata: la que se llama así, de la clase y del año que se han dicho.
fn su_ficha(b: &Busqueda) -> Option<String> {
    use undaload_sources::entera::Nombres;
    use undaload_sources::publicacion::nombre_llano;
    use undaload_sources::senas::Relacion;
    let f: &Ficha = b.ficha.as_deref()?;
    let pedido = b.pedido.as_ref();
    let nombre = pedido.map_or(b.texto.as_str(), |p| p.nombre.as_str());
    let exacta = Nombres::nuevos([nombre]);
    // «El libro en que se basa Nosferatu»: la ficha es la de la película.
    let de_origen = pedido.is_some_and(|p| p.senas.relacion == Relacion::EnQueSeBasa);
    let clase = if de_origen { None } else { clase_de(b) };
    let años = pedido.map(|p| p.senas.años.clone()).unwrap_or_default();
    let suya = |t: Tipo| match clase {
        Some(Category::Movies) => matches!(t, Tipo::Pelicula | Tipo::Saga),
        Some(Category::Tv | Category::Anime) => t == Tipo::Serie,
        Some(Category::Libros) => t == Tipo::Libro,
        Some(Category::Music) => t == Tipo::Disco,
        Some(Category::Games) => t == Tipo::Juego,
        Some(Category::Programas) => t == Tipo::Programa,
        _ if de_origen => t != Tipo::Libro && t != Tipo::Otra,
        _ => t != Tipo::Otra,
    };
    let del_año = |dato: &str| años.iter().any(|a| dato.contains(&a.to_string()));
    let suyas = || {
        f.lecturas
            .iter()
            .filter(|l| suya(l.tipo) && exacta.es_uno(&nombre_llano(&l.nombre)))
    };
    suyas()
        .find(|l| del_año(&l.dato))
        .or_else(|| suyas().next())
        .map(|l| l.id.clone())
}

/// Empieza a buscar más a fondo; `pedida`, si lo ha dicho la persona. Dice si lo ha hecho.
pub fn empezar(s: &mut State, pedida: bool) -> bool {
    if !puede(s) {
        return false;
    }
    let tor = s.preferencias.privada;
    let publicos = s.preferencias.datos_publicos;
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    let Some(b) = &mut s.busqueda else {
        return false;
    };
    let id = b.id;
    let fuente = b.pedido.as_ref().and_then(|p| p.fuente);
    let clase = match fuente {
        Some(SourceKind::WorldBank) => Some(Category::Otros),
        Some(SourceKind::Kiwix) => Some(Category::Libros),
        _ => clase_de(b),
    };
    let (texto, filtros) = (b.texto.clone(), b.filtros.clone());
    let (categoria, conocidos) = (b.categoria, b.nombres.clone());
    let qid = su_ficha(b).filter(|_| publicos);
    let de_origen = b
        .pedido
        .as_ref()
        .is_some_and(|p| p.senas.relacion == undaload_sources::senas::Relacion::EnQueSeBasa);
    let dicho: Vec<String> = b
        .pedido
        .iter()
        .filter_map(|p| p.senas.autor.clone())
        .collect();
    let siguientes = b
        .siguientes
        .iter()
        .filter(|x| abiertas(clase).contains(&x.kind))
        .cloned()
        .collect();
    b.rondas = Rondas {
        marcha: Marcha::EnMarcha,
        pedida,
        ..Rondas::default()
    };
    let corte = s.entorno.lanzar_cortable(async move {
        let decir = |que| buzon.enviar(Evento::Rondas(id, que));
        let seguir = async {
            let hallados = async {
                let red = infra.transporte_de_obras()?;
                parientes::averiguar(red.as_ref(), &qid?).await.ok()
            };
            let hallados = tokio::time::timeout(PLAZO_PARIENTES, hallados)
                .await
                .ok()
                .flatten()
                .unwrap_or_default();
            let de = match (&hallados.origen, de_origen) {
                (Some(origen), true) => origen.clone(),
                _ => hallados.suya.clone(),
            };
            let mut nombres: Vec<String> = de.nombres.clone();
            if !de_origen {
                nombres.extend(conocidos.iter().cloned());
            }
            nombres.retain(|n| vale(n, clase, &texto));
            // De quien dice la persona solo se pregunta si la ficha lo confirma.
            let suyo = |a: &String| {
                dicho.iter().any(|d| {
                    let d = rank::palabras_clave(d);
                    !d.is_empty() && rank::palabras_clave(a).ends_with(&d)
                })
            };
            let mut autores = de.autores.clone();
            autores.sort_by_key(|a| !suyo(a));
            decir(Noticia::Parientes(Box::new(Parientes {
                suya: parientes::Obra {
                    nombres: hallados
                        .suya
                        .nombres
                        .iter()
                        .filter(|n| vale(n, clase, &texto))
                        .cloned()
                        .collect(),
                    ..hallados.suya
                },
                origen: hallados.origen.filter(|_| de_origen),
            })));
            let plan = planear(&Material {
                escrito: &texto,
                clase,
                nombres: nombres.clone(),
                autores,
                siguientes,
                fuente,
            });
            decir(Noticia::Plan(plan.len()));
            let mut por_fuente: BTreeMap<&'static str, Vec<Pregunta>> = BTreeMap::new();
            for p in plan {
                por_fuente.entry(p.fuente.id()).or_default().push(p);
            }
            let mut con = conocidos;
            con.extend(nombres);
            let con: Arc<[String]> = con.into();
            let mut tareas = tokio::task::JoinSet::new();
            for suyas in por_fuente.into_values() {
                let (infra, buzon, con) = (infra.clone(), buzon.clone(), con.clone());
                let (texto, filtros) = (texto.clone(), filtros.clone());
                let pedida = filtros.idioma.clone();
                tareas.spawn(en_la_que_pide(pedida, async move {
                    for (i, p) in suyas.into_iter().enumerate() {
                        if i > 0 {
                            tokio::time::sleep(CALMA).await;
                        }
                        buzon.enviar(Evento::Rondas(id, Noticia::Va(p.texto.clone())));
                        let lote = match p.que {
                            QuePide::Nombre(clase) => {
                                consultor::consultar_lote(p.fuente, &p.texto, clase, &infra).await
                            }
                            QuePide::Pagina(pagina) => {
                                consultor::consultar_siguiente(*pagina, &infra).await
                            }
                        };
                        let fallo = lote.is_err();
                        if let Ok(lote) = lote {
                            buzon.enviar(Evento::Rondas(id, Noticia::Contesta(p.fuente)));
                            let (mas, llegada) =
                                consultor::preparar_lote(lote, &texto, &con, categoria, &filtros);
                            buzon.enviar(Evento::Llegada {
                                busqueda: id,
                                llegada,
                            });
                            buzon.enviar(Evento::Parcial { busqueda: id, mas });
                        }
                        buzon.enviar(Evento::Rondas(id, Noticia::Hecha));
                        // A la que no puede no se le insiste.
                        if fallo {
                            break;
                        }
                    }
                }));
            }
            while tareas.join_next().await.is_some() {}
        };
        let dura = match (tor, pedida) {
            (true, _) => DURA_TOR,
            (false, true) => DURA,
            (false, false) => DURA_SOLA,
        };
        let _ = tokio::time::timeout(dura, seguir).await;
        buzon.enviar(Evento::Rondas(id, Noticia::Fin));
    });
    if let Some(b) = &mut s.busqueda {
        b.rondas.corte = Some(corte);
    }
    true
}

/// La persona la para: lo que ya ha llegado se queda.
pub fn parar(s: &mut State) {
    cortar(s, Marcha::Parada);
}

/// Ya se sabe qué contestar: se deja de preguntar, y la persona puede volver a pedirlo.
pub(crate) fn dejar(s: &mut State) {
    cortar(s, Marcha::SinEmpezar);
}

fn cortar(s: &mut State, queda: Marcha) {
    if let Some(b) = s.busqueda.as_mut().filter(|b| b.rondas.en_marcha()) {
        b.rondas.marcha = queda;
        if let Some(corte) = b.rondas.corte.take() {
            corte.abort();
        }
        s.marcar_reordenar();
    }
}

/// Llega algo de una búsqueda a fondo.
pub(crate) fn recibir(s: &mut State, id: u64, noticia: Noticia) {
    let Some(b) = s
        .busqueda
        .as_mut()
        .filter(|b| b.id == id && b.rondas.en_marcha())
    else {
        return;
    };
    match noticia {
        Noticia::Parientes(p) => {
            let mut nombres = p.suya.nombres;
            if let Some(pedido) = b.pedido.as_mut() {
                let mut pedido_ = pedido.as_ref().clone();
                pedido_.autores = p.suya.autores;
                if let Some(origen) = p.origen {
                    pedido_.de = Some(std::mem::replace(
                        &mut pedido_.nombre,
                        origen.nombres[0].clone(),
                    ));
                    pedido_.autores = origen.autores;
                    nombres = origen.nombres;
                }
                *pedido = Arc::new(pedido_);
            }
            // Los que no son letras latinas también cuentan aquí: en las bibliotecas abiertas sí se busca así.
            for n in nombres {
                if !b.nombres.contains(&n) {
                    b.nombres.push(n);
                }
            }
            let (texto, nombres) = (&b.texto, &b.nombres);
            consultor::puntuar(&mut b.brutos, texto, nombres, b.categoria, &b.filtros);
            consultor::puntuar(&mut b.de_otra, texto, nombres, b.categoria, &b.filtros);
        }
        Noticia::Plan(total) => b.rondas.total = total,
        Noticia::Va(texto) => {
            let llano = |t: &str| rank::plegar(t).to_lowercase();
            let es = |cual: &String| llano(cual) == llano(&texto);
            let es_su_nombre = b.nombres.iter().any(es);
            let de_quien = b.pedido.as_ref().is_some_and(|p| p.autores.iter().any(es));
            if es_su_nombre && !es(&b.texto) && !b.rondas.nombres.iter().any(es) {
                b.rondas.nombres.push(texto.clone());
            }
            b.rondas.ahora = if es_su_nombre || de_quien {
                texto
            } else {
                b.texto.clone()
            };
            return;
        }
        Noticia::Contesta(fuente) => {
            if !b.rondas.contestaron.contains(&fuente) {
                b.rondas.contestaron.push(fuente);
            }
            return;
        }
        Noticia::Hecha => b.rondas.hechas += 1,
        Noticia::Fin => {
            b.rondas.marcha = Marcha::Acabada;
            b.rondas.corte = None;
        }
    }
    s.marcar_reordenar();
}

#[cfg(test)]
mod pruebas;
