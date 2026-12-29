//! Las copias de una misma obra, juntas en una fila. Se deriva de la lista plana y ordenada, que es la
//! que manda: aquí no se decide qué se enseña ni en qué orden llegan las copias.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use undaload_sources::idioma::Idioma;
use undaload_sources::obra::{Calidad, DE_FOTOS, DE_TROZOS, de_un_torrent};
use undaload_sources::rank::Cobertura;
use undaload_sources::source::SourceKind;

use crate::aqui::{self, Criterio};
use crate::consultor::{self, Filtros};
use crate::state::{Orden, Resultado};

/// Una obra y sus copias.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Obra {
    /// Con qué se la reconoce aunque la lista cambie.
    pub clave: String,
    /// Posiciones de sus copias en la lista, en el orden de la lista.
    pub copias: Vec<usize>,
    /// La que se enseña delante y se descarga sin abrir la fila.
    pub recomendada: usize,
    /// Ordenando por fuente, en el apartado de cuál va.
    pub fuente: Option<SourceKind>,
}

impl Obra {
    /// ¿Son varias fotos de una serie, y no copias de lo mismo?
    pub fn son_fotos(&self) -> bool {
        self.copias.len() > 1 && self.clave.starts_with(DE_FOTOS)
    }

    /// ¿Son los trozos de un archivo partido? Hacen falta todos.
    pub fn son_trozos(&self) -> bool {
        self.copias.len() > 1 && self.clave.starts_with(DE_TROZOS)
    }

    /// ¿Van juntas porque se quieren todas, y no para elegir una?
    pub fn van_todas(&self) -> bool {
        self.son_fotos() || self.son_trozos()
    }
}

/// Una línea de la lista: una obra o, si está abierta, cada una de sus copias debajo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Linea {
    /// La obra del grupo.
    Obra(usize),
    /// Una copia, por su posición en la lista.
    Copia(usize, usize),
    /// La cabecera de «En plataformas», con cuántas publicaciones hay en ella.
    Plataformas(usize),
    /// La cabecera de «Se parecen poco», con cuántos hay.
    Parecidas(usize),
    /// La cabecera de una fuente, con cuántas filas tiene.
    Fuente(SourceKind, usize),
    /// Lo que cierra el apartado de una fuente si no se enseña entero, con las que no se ven.
    MasDe(SourceKind, usize),
    /// Lo que cierra las copias que han salido abiertas sin pedirlo si son muchas, con las que no se ven.
    MasCopias(usize, usize),
}

/// Lo que se ve de cada fuente sin desplegarla.
pub const A_LA_VISTA: usize = 5;

/// Con más filas, una fuente tapa a las demás: va al final y plegada.
const DE_SOBRA: usize = 100;

/// ¿Va al final y plegada? Lo de eD2k llega a cientos y durante minutos: siempre, para que no cambie de sitio.
pub fn es_de_las_largas(fuente: SourceKind, filas: usize) -> bool {
    fuente == SourceKind::Ed2k || filas > DE_SOBRA
}

/// ¿Se pliega lo de una fuente? Si es la única, no tapa a nadie: se ve entera.
pub fn se_pliega(fuente: SourceKind, filas: usize, unica: bool) -> bool {
    !unica && (es_de_las_largas(fuente, filas) || filas > A_LA_VISTA)
}

/// Con qué se agrupa un resultado; el que no se sabe qué es va solo.
pub fn clave_de(r: &Resultado) -> String {
    match &r.ficha.obra {
        // Las fotos de dos sitios distintos no son la misma serie aunque se llamen igual.
        Some(obra) if obra.starts_with(DE_FOTOS) => format!("{obra}|{}", r.hit.source.id()),
        // Un proyecto es de su autor aunque se llame como otro.
        Some(obra) if r.proyecto.is_none() => obra.clone(),
        _ => igual_que_otro(r).unwrap_or_else(|| r.clave()),
    }
}

/// Con qué se juntan dos que en la lista se leerían igual: el mismo nombre en la misma fuente. Cuál es cada uno (su
/// tamaño, su fecha, cuánta gente) se ve al abrir la fila. De otra fuente no: «Nosferatu», a secas, son dos películas.
fn igual_que_otro(r: &Resultado) -> Option<String> {
    // Un proyecto es de su autor, y un trabajo con DOI es ese y no otro.
    if r.proyecto.is_some() || r.juego.is_some() || r.hit.procedencia.doi.is_some() {
        return None;
    }
    let nombre = undaload_sources::piezas::sin_sitio(&r.hit.title).to_lowercase();
    // Lo publicado en una plataforma se titula como quiere quien lo sube: es lo mismo si además dura lo mismo.
    let dura = match &r.hit.video {
        Some(v) => v.segundos?,
        None => 0,
    };
    let (fuente, clase) = (r.hit.source.id(), r.hit.category);
    Some(format!("igual|{fuente}|{clase:?}|{dura}|{nombre}"))
}

/// Con qué se reconoce una línea aunque la lista cambie: la obra, o la copia dentro de ella.
pub fn clave_de_linea(grupos: &[Obra], lista: &[Resultado], linea: Linea) -> String {
    match linea {
        Linea::Obra(g) => grupos.get(g).map_or_else(String::new, clave_de_obra),
        Linea::Copia(g, i) => {
            let fuente = grupos.get(g).and_then(|g| g.fuente);
            lista
                .get(i)
                .map_or_else(String::new, |r| clave_de_copia(r, fuente))
        }
        Linea::Plataformas(_) => "plataformas".to_owned(),
        Linea::Parecidas(_) => "parecidas".to_owned(),
        Linea::Fuente(f, _) => format!("fuente-{}", f.id()),
        Linea::MasDe(f, _) => format!("mas-de-{}", f.id()),
        Linea::MasCopias(g, _) => {
            let obra = grupos.get(g).map_or_else(String::new, clave_de_obra);
            format!("mas-copias-{obra}")
        }
    }
}

/// Lo mismo puede estar en el apartado de varias fuentes.
fn en_su_apartado(fuente: Option<SourceKind>) -> String {
    fuente.map_or_else(String::new, |f| format!("{}-", f.id()))
}

/// La de la línea de una obra.
pub fn clave_de_obra(obra: &Obra) -> String {
    format!("obra-{}{}", en_su_apartado(obra.fuente), obra.clave)
}

/// Con qué se recuerda cuál enseña una obra: por fuentes, la de cada apartado, que lo mejor de una sola fuente no es lo
/// mejor de la obra.
pub fn clave_fija(obra: &Obra) -> Cow<'_, str> {
    if obra.fuente.is_none() {
        Cow::Borrowed(&obra.clave)
    } else {
        Cow::Owned(clave_de_obra(obra))
    }
}

/// Por fuentes y con la lista ya fija: los apartados y sus filas siguen como estaban en `puestas`, y lo que llega va
/// detrás. Si no, una fuente que contesta tarde con lo que ya daba otra se pondría delante de lo que se mira.
pub fn en_su_puesto(grupos: &mut [Obra], puestas: &[String]) {
    if puestas.is_empty() {
        return;
    }
    let donde: HashMap<&str, usize> = puestas
        .iter()
        .enumerate()
        .map(|(i, clave)| (clave.as_str(), i))
        .collect();
    let puesto = |g: &Obra| {
        g.fuente
            .and_then(|_| donde.get(clave_de_obra(g).as_str()).copied())
            .unwrap_or(usize::MAX)
    };
    let mut apartados: HashMap<SourceKind, usize> = HashMap::new();
    for g in grupos.iter() {
        if let Some(f) = g.fuente {
            let suyo = apartados.entry(f).or_insert(usize::MAX);
            *suyo = (*suyo).min(puesto(g));
        }
    }
    grupos.sort_by_cached_key(|g| {
        let apartado = g.fuente.and_then(|f| apartados.get(&f).copied());
        (
            g.fuente.is_none(),
            apartado.unwrap_or(usize::MAX),
            puesto(g),
        )
    });
}

/// La de una de sus copias.
pub fn clave_de_copia(r: &Resultado, fuente: Option<SourceKind>) -> String {
    format!("copia-{}{}", en_su_apartado(fuente), r.clave())
}

/// Junta las copias. `elegidas` recuerda la recomendada de lo que ya se está mirando, para que una
/// copia que llega tarde no cambie lo que baja el botón.
pub fn agrupar(
    lista: &[Resultado],
    filtros: &Filtros,
    claves: &[Vec<String>],
    orden: Orden,
    elegidas: &HashMap<String, String>,
    criterio: &Criterio,
    dudosas: &HashSet<String>,
) -> Vec<Obra> {
    let mut sitio: HashMap<(Option<SourceKind>, String), usize> = HashMap::new();
    let mut grupos: Vec<Obra> = Vec::new();
    for (i, r) in lista.iter().enumerate() {
        let clave = clave_de(r);
        // Lo que dan dos fuentes sale en las dos: en la suya es donde se busca. Lo que va detrás de todo, no se reparte.
        let suelta = orden.derecho() != Orden::Fuente
            || r.hit.source.es_plataforma()
            || !dudosas.is_empty() && dudosas.contains(&r.clave());
        let fuentes: Vec<Option<SourceKind>> = if suelta {
            vec![None]
        } else {
            std::iter::once(r.hit.source)
                .chain(r.hit.tambien_en.iter().copied())
                .map(Some)
                .collect()
        };
        for fuente in fuentes {
            let donde = (fuente, clave.clone());
            match sitio.get(&donde) {
                Some(&g) => grupos[g].copias.push(i),
                None => {
                    sitio.insert(donde, grupos.len());
                    grupos.push(Obra {
                        clave: clave.clone(),
                        copias: vec![i],
                        recomendada: i,
                        fuente,
                    });
                }
            }
        }
    }
    for grupo in &mut grupos {
        if grupo.copias.len() < 2 {
            continue;
        }
        let fijada = elegidas
            .get(&*clave_fija(grupo))
            .and_then(|elegida| grupo.copias.iter().find(|&&i| lista[i].clave() == *elegida));
        grupo.recomendada = match fijada {
            Some(&i) => i,
            None => mejor(lista, &grupo.copias, filtros, claves, criterio),
        };
    }
    // En «Mejores» la obra va donde su mejor copia; en los demás órdenes, donde la que se enseña,
    // para que las columnas se lean ordenadas.
    if orden != Orden::Mejores {
        grupos.sort_by_key(|g| g.recomendada);
    }
    if orden.derecho() == Orden::Fuente {
        por_apartados(&mut grupos, orden == Orden::FuentePorNombre);
    }
    grupos
}

/// Las filas de cada fuente, seguidas: delante la que tiene la mejor, y al final las que tienen tantas que taparían a las
/// demás. O por su nombre. Lo que no va en ninguna, detrás de todas.
fn por_apartados(grupos: &mut [Obra], por_nombre: bool) {
    let mut puestos: HashMap<SourceKind, (usize, usize)> = HashMap::new();
    for g in grupos.iter() {
        if let Some(f) = g.fuente {
            let suyo = puestos.entry(f).or_insert((g.recomendada, 0));
            suyo.0 = suyo.0.min(g.recomendada);
            suyo.1 += 1;
        }
    }
    grupos.sort_by_key(
        |g| match g.fuente.and_then(|f| Some((f, puestos.get(&f)?))) {
            Some((f, _)) if por_nombre => (0, 0, f.label()),
            // Dos fuentes pueden tener la misma delante: el nombre desempata, y no se mezclan.
            Some((f, (primera, filas))) => {
                (u8::from(es_de_las_largas(f, *filas)), *primera, f.label())
            }
            None => (2, 0, ""),
        },
    );
}

/// La copia que se recomienda: que sea de fiar, que cumpla lo pedido, que no esté muerta, que no sea de sala, que
/// lleve lo buscado, que si es un programa vaya aquí y venga de quien lo hace y, a igualdad, la de más puntuación.
fn mejor(
    lista: &[Resultado],
    copias: &[usize],
    filtros: &Filtros,
    claves: &[Vec<String>],
    criterio: &Criterio,
) -> usize {
    copias
        .iter()
        .copied()
        .min_by_key(|&i| {
            let r = &lista[i];
            (
                // Un «.torrent» suelto lleva a la misma copia dando un rodeo.
                (r.aviso.is_some(), de_un_torrent(&r.hit.title).is_some()),
                !filtros.cumple(r),
                r.hit.seeders == Some(0),
                r.ficha.calidad == Some(Calidad::Cine),
                consultor::cobertura(r, claves),
                criterio.puesto(r),
                Reverse((r.score * 1e6) as i64),
            )
        })
        .unwrap_or(0)
}

const EN_CASTELLANO: &str = "en castellano";
const MEJOR_CALIDAD: &str = "mejor calidad";
const LA_MAS_COMPARTIDA: &str = "la más compartida";

/// En qué gana esa copia a las otras de su obra, con las mismas razones que la eligen; nada si no hay una que la
/// distinga.
pub fn razones(lista: &[Resultado], grupo: &Obra) -> Option<String> {
    let suyas = ventajas(lista, grupo);
    let suyas: Vec<&str> = suyas.into_iter().map(undaload_idioma::texto).collect();
    (!suyas.is_empty()).then(|| suyas.join(t!(" y ")))
}

/// Las dos primeras, de la que más pesa a la que menos.
fn ventajas(lista: &[Resultado], grupo: &Obra) -> Vec<&'static str> {
    let mut razones = Vec::new();
    let Some(r) = lista.get(grupo.recomendada) else {
        return razones;
    };
    let otras = || {
        grupo
            .copias
            .iter()
            .filter(|&&i| i != grupo.recomendada)
            .filter_map(|&i| lista.get(i))
    };
    if grupo.copias.len() < 2 || grupo.van_todas() {
        return razones;
    }
    if r.hit.idioma == Idioma::Castellano && otras().any(|o| o.hit.idioma != Idioma::Castellano) {
        razones.push(EN_CASTELLANO);
    }
    if let Some(suya) = r.ficha.calidad
        && suya != Calidad::Cine
        && otras().all(|o| o.ficha.calidad.is_none_or(|c| c.rango() <= suya.rango()))
        && otras().any(|o| o.ficha.calidad.is_none_or(|c| c.rango() < suya.rango()))
    {
        razones.push(MEJOR_CALIDAD);
    }
    if let Some(gente) = r.hit.seeders.filter(|&n| n > 0)
        && otras().all(|o| o.hit.seeders.unwrap_or(0) < gente)
    {
        razones.push(LA_MAS_COMPARTIDA);
    }
    razones.truncate(2);
    razones
}

/// La única que se recomienda de una lista.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recomendada {
    /// La obra a la que encabeza.
    pub obra: String,
    /// Por qué: «para tu Mac · oficial · la última».
    pub motivo: String,
    /// Lo que más pesa, para que en su fila se lea entero: «para tu Mac». Con la ficha abierta caben doce letras.
    pub corto: String,
}

/// La recomendada, si lo primero de la lista lo merece: que lleve lo buscado, que se pueda bajar y que haya un motivo
/// que decir. Ordenando por otra cosa, lo primero es lo que se ha pedido y no un consejo.
pub fn la_recomendada(
    lista: &[Resultado],
    grupos: &[Obra],
    claves: &[Vec<String>],
    orden: Orden,
    criterio: &Criterio,
) -> Option<Recomendada> {
    let grupo = grupos.first().filter(|_| orden == Orden::Mejores)?;
    let r = lista.get(grupo.recomendada)?;
    let se_puede = r.aviso.is_none() && r.hit.seeders != Some(0) && !r.hit.source.es_plataforma();
    let vale = se_puede && de_un_torrent(&r.hit.title).is_none() && !criterio.es_anadido(r);
    if !vale || consultor::cobertura(r, claves) != Cobertura::Toda {
        return None;
    }
    let (motivo, corto) = if criterio.es_programa(r) || aqui::es_programa(r) {
        (criterio.recomendar(r)?, criterio.en_corto(r))
    } else {
        let corto = match *ventajas(lista, grupo).first()? {
            EN_CASTELLANO => t!("castellano"),
            MEJOR_CALIDAD => t!("por calidad"),
            _ => t!("más gente"),
        };
        (razones(lista, grupo)?, corto.to_owned())
    };
    Some(Recomendada {
        obra: grupo.clave.clone(),
        motivo,
        corto,
    })
}

/// Cuántas de sus copias están en castellano, si la recomendada no lo está.
pub fn otras_en_castellano(lista: &[Resultado], grupo: &Obra) -> usize {
    let en_castellano = |i: &usize| {
        lista
            .get(*i)
            .is_some_and(|r| r.hit.idioma == Idioma::Castellano)
    };
    if en_castellano(&grupo.recomendada) {
        return 0;
    }
    grupo.copias.iter().filter(|i| en_castellano(i)).count()
}

/// Las líneas que se ven: cada obra y, debajo de las abiertas, todas sus copias. `parecidas` son cuántas se han
/// apartado por parecerse poco: su cabecera va siempre, y ellas, si se ha pedido verlas. Por fuentes, cada una lleva la
/// suya, y de las que no están en `desplegadas` se ven las primeras o, de las largas, ninguna.
pub fn lineas(
    grupos: &[Obra],
    abiertas: &std::collections::HashSet<String>,
    publicada: impl Fn(&Obra) -> bool,
    plegadas: bool,
    dudosa: impl Fn(&Obra) -> bool,
    mut parecidas: Option<usize>,
    desplegadas: &HashSet<SourceKind>,
) -> Vec<Linea> {
    let mut salida = Vec::with_capacity(grupos.len());
    let mut de_cada: HashMap<SourceKind, usize> = HashMap::new();
    for f in grupos.iter().filter_map(|g| g.fuente) {
        *de_cada.entry(f).or_default() += 1;
    }
    // De la fuente por la que se va, cuántas filas han pasado.
    let mut apartado: Option<(SourceKind, usize)> = None;
    // Lo publicado va seguido, detrás de las copias: su cabecera, delante del primero.
    let mut cabecera = false;
    for (g, grupo) in grupos.iter().enumerate() {
        if parecidas.is_some() && dudosa(grupo) {
            salida.extend(parecidas.take().map(Linea::Parecidas));
        }
        if publicada(grupo) {
            if !cabecera {
                cabecera = true;
                let cuantas = grupos.iter().filter(|g| publicada(g)).count();
                salida.push(Linea::Plataformas(cuantas));
            }
            if plegadas {
                continue;
            }
        }
        if let Some(f) = grupo.fuente {
            let filas = de_cada.get(&f).copied().unwrap_or_default();
            let van = match apartado {
                Some((esta, van)) if esta == f => van,
                _ => {
                    salida.push(Linea::Fuente(f, filas));
                    0
                }
            };
            apartado = Some((f, van + 1));
            let entera = !se_pliega(f, filas, de_cada.len() == 1);
            let caben = if entera || desplegadas.contains(&f) {
                filas
            } else if es_de_las_largas(f, filas) {
                0
            } else {
                A_LA_VISTA
            };
            if van >= caben {
                // Plegada del todo, ya lo dice su cabecera.
                if van == caben && caben > 0 {
                    salida.push(Linea::MasDe(f, filas - caben));
                }
                continue;
            }
        }
        salida.push(Linea::Obra(g));
        if grupo.copias.len() > 1 && abiertas.contains(&grupo.clave) {
            // La recomendada, delante.
            let otras = grupo.copias.iter().filter(|&&i| i != grupo.recomendada);
            salida.extend(
                std::iter::once(&grupo.recomendada)
                    .chain(otras)
                    .map(|&i| Linea::Copia(g, i)),
            );
        }
    }
    salida.extend(parecidas.map(Linea::Parecidas));
    salida
}

#[cfg(test)]
mod pruebas {
    use undaload_sources::{Category, SourceKind};

    use super::*;
    use crate::escenas::resultado;
    use crate::state::{Busqueda, State};

    fn copia(titulo: &str, seeders: u64) -> Resultado {
        resultado(
            titulo,
            SourceKind::OTRA_DE_MUESTRA,
            Category::Movies,
            4,
            seeders,
        )
    }

    fn buscando(brutos: Vec<Resultado>, asentada: bool) -> State {
        let mut s = State::default();
        s.busqueda.get_or_insert(Busqueda {
            id: 1,
            texto: "metropolis".into(),
            brutos,
            asentada,
            ..Busqueda::default()
        });
        s.reordenar();
        s
    }

    fn recomendada(s: &State) -> &str {
        &s.resultados[s.grupos[0].recomendada].hit.title
    }

    #[test]
    fn las_copias_van_en_una_fila_y_se_llega_a_todas() {
        let mut s = buscando(
            vec![
                copia("Metropolis (1927) 720p", 40),
                copia("Metropolis 1927 1080p BluRay", 300),
                copia("Metropolis.1927.CAM", 900),
                copia("Metropolis (2001) 1080p", 10),
            ],
            false,
        );
        // Las de la primera salen abiertas.
        assert_eq!((s.grupos.len(), s.lineas.len()), (2, 5));
        let clave = s.grupos[0].clave.clone();
        let copias: Vec<usize> = s
            .lineas
            .iter()
            .filter_map(|l| match l {
                Linea::Copia(0, i) => Some(*i),
                _ => None,
            })
            .collect();
        assert_eq!(copias.len(), 3);
        assert_eq!(
            copias[0], s.grupos[0].recomendada,
            "la recomendada, delante"
        );
        assert!(
            !recomendada(&s).contains("CAM"),
            "la de cine no se recomienda"
        );
        s.alternar_obra(&clave);
        assert_eq!(s.lineas.len(), 2);
    }

    /// Las copias del primero salen abiertas si es lo que se ha pedido. Si consta que es otra cosa, estorban.
    #[test]
    fn las_copias_salen_abiertas_solo_si_el_primero_responde() {
        let abiertas = |texto: &str, titulos: [&str; 2]| {
            let mut s = buscando(titulos.map(|t| copia(t, 100)).to_vec(), true);
            s.busqueda.as_mut().expect("busca").texto = texto.to_owned();
            s.obras_abiertas.clear();
            s.primera = crate::state::Primera::default();
            s.soltar_orden();
            assert_eq!((s.grupos.len(), s.resultados.len()), (1, 2), "{texto}");
            s.lineas.len() > 1
        };
        let pelicula = ["Metropolis (1927) 1080p", "Metropolis (1927) 720p"];
        let temporada = ["Silo S01 1080p WEB-DL", "Silo S01 720p WEB-DL"];
        let episodio = ["Silo S01E03 1080p WEB-DL", "Silo S01E03 720p WEB-DL"];
        for (texto, titulos, van) in [
            ("metropolis", pelicula, true),
            ("metropolis 1927", pelicula, true),
            ("metropolis 2001", pelicula, false),
            ("cine mudo", pelicula, false),
            ("silo", temporada, true),
            ("silo s01", temporada, true),
            ("silo s02", temporada, false),
            // Una temporada entera trae el episodio que se pide.
            ("silo s01e03", temporada, true),
            ("silo s01e03", episodio, true),
            ("silo s01e04", episodio, false),
        ] {
            assert_eq!(abiertas(texto, titulos), van, "{texto}: {}", titulos[0]);
        }
    }

    /// Con muchas salen cinco. Y mientras alguien anda por la lista, las que llegan esperan: empujarían lo de debajo.
    #[test]
    fn las_copias_que_llegan_no_empujan_lo_que_se_mira() {
        let una = |i: u64| copia(&format!("Metropolis (1927) 1080p Grupo{i}"), 300 + i);
        let mut s = buscando((0..4).map(una).collect(), false);
        assert_eq!(s.lineas.len(), 1 + 4);
        assert!(s.sujetar_lista());
        let antes = s.lineas.len();
        let llegan = |s: &mut State, cuales: std::ops::Range<u64>| {
            let b = s.busqueda.as_mut().expect("busca");
            b.brutos.extend(cuales.map(una));
            s.reordenar();
        };
        llegan(&mut s, 4..12);
        assert_eq!(s.grupos[0].copias.len(), 12);
        assert_eq!(s.lineas.len(), antes, "nada se mueve");
        s.soltar_lista();
        assert_eq!(s.lineas.len(), 1 + 5 + 1);
        assert!(matches!(s.lineas[6], Linea::MasCopias(0, 7)));
        s.ver_todas_las_copias();
        assert_eq!(s.lineas.len(), 1 + 12);
    }

    #[test]
    fn con_la_lista_fija_la_recomendada_no_cambia_hasta_que_se_pide() {
        let primera = copia("Metropolis (1927) 720p", 5);
        let mut s = buscando(vec![primera.clone()], true);
        let mejor = copia("Metropolis 1927 Castellano 1080p BluRay", 900);
        if let Some(b) = &mut s.busqueda {
            b.brutos.push(mejor);
        }
        s.reordenar();
        assert_eq!(s.grupos.len(), 1);
        assert_eq!(recomendada(&s), primera.hit.title, "el botón baja lo mismo");
        assert_eq!(s.busqueda.as_ref().map(|b| b.mejores_nuevos), Some(1));
        s.soltar_orden();
        assert!(recomendada(&s).contains("Castellano"));
    }

    #[test]
    fn se_dice_que_hay_otra_en_castellano_si_la_recomendada_no_lo_esta() {
        let s = buscando(
            vec![
                copia("Metropolis 1927 1080p BluRay", 900),
                copia("Metropolis 1927 Castellano 720p", 3),
            ],
            false,
        );
        assert_eq!(otras_en_castellano(&s.resultados, &s.grupos[0]), 1);
        let s = buscando(vec![copia("Metropolis 1927 Castellano 720p", 3)], false);
        assert_eq!(otras_en_castellano(&s.resultados, &s.grupos[0]), 0);
    }

    #[test]
    fn el_motivo_dice_en_que_gana_y_calla_si_en_nada() {
        let s = buscando(
            vec![
                copia("Metropolis 1927 Castellano 1080p", 900),
                copia("Metropolis 1927 720p", 3),
            ],
            false,
        );
        assert_eq!(
            razones(&s.resultados, &s.grupos[0]).as_deref(),
            Some("en castellano y mejor calidad")
        );
        let sola = buscando(vec![copia("Metropolis 1927 720p", 3)], false);
        assert_eq!(razones(&sola.resultados, &sola.grupos[0]), None);
    }
}
