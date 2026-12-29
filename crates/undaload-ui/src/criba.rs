//! Con qué se queda la persona de lo que ya ha llegado: unas fuentes, una calidad, un tramo de tamaño. Se aplica sobre
//! la lista, sin volver a preguntar a nadie. Lo que se pide al buscar está en [`Filtros`](crate::consultor::Filtros).

use std::collections::HashMap;
use std::hash::Hash;

use rune::TextEdit;
use undaload_sources::SourceKind;
use undaload_sources::idioma::Idioma;
use undaload_sources::obra::Calidad;

use crate::consultor;
use crate::formato;
use crate::state::{Busqueda, Orden, Resultado, State};

/// Por qué se puede filtrar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Por {
    Fuente,
    Calidad,
    Idioma,
    Formato,
    Gente,
    Tamano,
    Fecha,
    Licencia,
}

impl Por {
    pub const TODOS: [Self; 8] = [
        Self::Fuente,
        Self::Calidad,
        Self::Idioma,
        Self::Formato,
        Self::Gente,
        Self::Tamano,
        Self::Fecha,
        Self::Licencia,
    ];

    /// Con qué se reconoce en las claves de la interfaz.
    pub fn id(self) -> &'static str {
        match self {
            Self::Fuente => "fuente",
            Self::Calidad => "calidad",
            Self::Idioma => "idioma",
            Self::Formato => "formato",
            Self::Gente => "gente",
            Self::Tamano => "tamano",
            Self::Fecha => "fecha",
            Self::Licencia => "licencia",
        }
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Las columnas de la lista: cada una ordena y filtra.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Columna {
    Calidad,
    Fuente,
    Gente,
    Tamano,
    Fecha,
}

impl Columna {
    pub const TODAS: [Self; 5] = [
        Self::Calidad,
        Self::Fuente,
        Self::Gente,
        Self::Tamano,
        Self::Fecha,
    ];

    /// Lo que se filtra en ella.
    pub fn por(self) -> &'static [Por] {
        match self {
            Self::Calidad => &[Por::Calidad, Por::Idioma, Por::Formato],
            Self::Fuente => &[Por::Fuente],
            Self::Gente => &[Por::Gente],
            Self::Tamano => &[Por::Tamano],
            Self::Fecha => &[Por::Fecha],
        }
    }

    pub fn orden(self) -> Orden {
        match self {
            Self::Calidad => Orden::Calidad,
            Self::Fuente => Orden::Fuente,
            Self::Gente => Orden::Compartidos,
            Self::Tamano => Orden::Tamano,
            Self::Fecha => Orden::Recientes,
        }
    }

    /// La clave de la punta que abre su hoja, a la que se ancla.
    pub fn ancla(self) -> &'static str {
        match self {
            Self::Calidad => "filtrar-calidad",
            Self::Fuente => "filtrar-fuente",
            Self::Gente => "filtrar-gente",
            Self::Tamano => "filtrar-tamano",
            Self::Fecha => "filtrar-fecha",
        }
    }
}

/// La hoja de filtros abierta: la de una columna, o la que los tiene todos.
#[derive(Clone, Debug, Default)]
pub struct Filtrando {
    pub columna: Option<Columna>,
    /// Para encontrar una fuente entre muchas.
    pub buscar: TextEdit,
}

/// Desde cuándo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Plazo {
    Hoy,
    Semana,
    Mes,
    Ano,
}

impl Plazo {
    pub const TODOS: [Self; 4] = [Self::Hoy, Self::Semana, Self::Mes, Self::Ano];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Hoy => t!("Hoy"),
            Self::Semana => t!("Esta semana"),
            Self::Mes => t!("Este mes"),
            Self::Ano => t!("Este año"),
        }
    }

    /// El más corto en el que caben esos días.
    pub fn de_dias(dias: u32) -> Self {
        match dias {
            0..=1 => Self::Hoy,
            2..=7 => Self::Semana,
            8..=31 => Self::Mes,
            _ => Self::Ano,
        }
    }

    /// Hoy es el día que se lee en la columna de la fecha; lo demás, los últimos días, como al escribirlo al buscar.
    fn desde(self, ahora: i64) -> i64 {
        const DIA: i64 = 24 * 60 * 60;
        match self {
            Self::Hoy => ahora - ahora.rem_euclid(DIA),
            Self::Semana => ahora - 7 * DIA,
            Self::Mes => ahora - 31 * DIA,
            Self::Ano => ahora - 366 * DIA,
        }
    }
}

/// Las opciones marcadas de una lista; ninguna es todas.
type Marcadas<T> = Vec<T>;

fn deja<T: PartialEq>(marcadas: &Marcadas<T>, suya: &T) -> bool {
    marcadas.is_empty() || marcadas.contains(suya)
}

fn alternar<T: PartialEq>(marcadas: &mut Marcadas<T>, cual: T) {
    match marcadas.iter().position(|x| *x == cual) {
        Some(i) => {
            marcadas.remove(i);
        }
        None => marcadas.push(cual),
    }
}

/// Entre dos cifras, y si además vale lo que no la dice. Marcar solo lo que no la dice enseña solo eso.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tramo {
    pub desde: Option<u64>,
    pub hasta: Option<u64>,
    pub sin_decir: bool,
}

impl Tramo {
    fn acota(self) -> bool {
        self.desde.is_some() || self.hasta.is_some()
    }

    fn puesto(self) -> bool {
        self.acota() || self.sin_decir
    }

    fn deja(self, suya: Option<u64>) -> bool {
        match suya {
            _ if !self.puesto() => true,
            None => self.sin_decir,
            Some(n) => {
                self.acota()
                    && self.desde.is_none_or(|d| n >= d)
                    && self.hasta.is_none_or(|h| n <= h)
            }
        }
    }
}

/// Lo que se ha elegido ver.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Criba {
    pub fuentes: Marcadas<SourceKind>,
    /// `None`, sin decirlo. Aquí y en los formatos.
    pub calidades: Marcadas<Option<Calidad>>,
    pub idiomas: Marcadas<Idioma>,
    pub formatos: Marcadas<Option<String>>,
    pub gente: Tramo,
    pub tamano: Tramo,
    pub plazo: Option<Plazo>,
    pub sin_fecha: bool,
    /// Solo lo que declara un permiso que se conoce.
    pub con_licencia: bool,
}

/// Lo que dice un resultado de cada cosa por la que se filtra.
struct Dice {
    calidad: Option<Calidad>,
    idioma: Idioma,
    formato: Option<String>,
    gente: Gente,
    tamano: Option<u64>,
    fecha: Option<i64>,
    licencia: bool,
}

#[derive(Clone, Copy)]
enum Gente {
    Dicha(u64),
    /// Se baja de una web: no depende de que alguien lo comparta.
    DeUnaWeb,
    SinDecir,
}

impl Dice {
    fn de(r: &Resultado) -> Self {
        let de_una_web = r.hit.descarga_directa.is_some() || r.hit.source.es_plataforma();
        let gente = match (&r.proyecto, r.hit.seeders) {
            (Some(p), _) => Gente::Dicha(p.estrellas),
            (None, Some(n)) => Gente::Dicha(n),
            (None, None) if de_una_web => Gente::DeUnaWeb,
            (None, None) => Gente::SinDecir,
        };
        Self {
            calidad: calidad_de(r),
            idioma: if r.ficha.varios_idiomas {
                Idioma::Multi
            } else {
                r.hit.idioma
            },
            formato: consultor::formato_de(r),
            gente,
            tamano: r.hit.size,
            fecha: r.hit.added,
            licencia: crate::procedencia::permiso(r).permite(),
        }
    }
}

impl Criba {
    pub fn puesta(&self) -> bool {
        Por::TODOS.into_iter().any(|p| self.lleva(p))
    }

    /// ¿Filtra por eso?
    pub fn lleva(&self, por: Por) -> bool {
        match por {
            Por::Fuente => !self.fuentes.is_empty(),
            Por::Calidad => !self.calidades.is_empty(),
            Por::Idioma => !self.idiomas.is_empty(),
            Por::Formato => !self.formatos.is_empty(),
            Por::Gente => self.gente.puesto(),
            Por::Tamano => self.tamano.puesto(),
            Por::Fecha => self.plazo.is_some() || self.sin_fecha,
            Por::Licencia => self.con_licencia,
        }
    }

    pub fn quitar(&mut self, por: Por) {
        match por {
            Por::Fuente => self.fuentes.clear(),
            Por::Calidad => self.calidades.clear(),
            Por::Idioma => self.idiomas.clear(),
            Por::Formato => self.formatos.clear(),
            Por::Gente => self.gente = Tramo::default(),
            Por::Tamano => self.tamano = Tramo::default(),
            Por::Fecha => (self.plazo, self.sin_fecha) = (None, false),
            Por::Licencia => self.con_licencia = false,
        }
    }

    pub fn alternar_fuente(&mut self, cual: SourceKind) {
        alternar(&mut self.fuentes, cual);
    }

    pub fn alternar_calidad(&mut self, cual: Option<Calidad>) {
        alternar(&mut self.calidades, cual);
    }

    pub fn alternar_idioma(&mut self, cual: Idioma) {
        alternar(&mut self.idiomas, cual);
    }

    pub fn alternar_formato(&mut self, cual: Option<String>) {
        alternar(&mut self.formatos, cual);
    }

    /// ¿Se ve lo de esa fuente?
    pub fn deja_ver(&self, fuente: SourceKind) -> bool {
        deja(&self.fuentes, &fuente)
    }

    /// La única que se ve, si es una sola.
    pub fn unica_fuente(&self) -> Option<SourceKind> {
        match self.fuentes[..] {
            [una] => Some(una),
            _ => None,
        }
    }

    /// De las que lo dan, la que se ha elegido ver.
    pub fn fuente_elegida(&self, r: &Resultado) -> Option<SourceKind> {
        self.fuentes.iter().copied().find(|f| r.esta_en(*f))
    }

    /// Por qué no pasa, un bit por cada cosa; cero si pasa.
    fn falla(&self, r: &Resultado, dice: &Dice, ahora: i64) -> u8 {
        let fuente = self.fuentes.is_empty() || self.fuente_elegida(r).is_some();
        let gente = match dice.gente {
            Gente::Dicha(n) => self.gente.deja(Some(n)),
            Gente::DeUnaWeb => !self.gente.puesto() || self.gente.acota(),
            Gente::SinDecir => self.gente.deja(None),
        };
        let fecha = match dice.fecha {
            _ if !self.lleva(Por::Fecha) => true,
            None => self.sin_fecha,
            Some(cuando) => self.plazo.is_some_and(|p| cuando >= p.desde(ahora)),
        };
        let pasa = [
            (Por::Fuente, fuente),
            (Por::Calidad, deja(&self.calidades, &dice.calidad)),
            (Por::Idioma, deja(&self.idiomas, &dice.idioma)),
            (Por::Formato, deja(&self.formatos, &dice.formato)),
            (Por::Gente, gente),
            (Por::Tamano, self.tamano.deja(dice.tamano)),
            (Por::Fecha, fecha),
            (Por::Licencia, !self.con_licencia || dice.licencia),
        ];
        pasa.into_iter()
            .filter(|(_, si)| !si)
            .fold(0, |falla, (por, _)| falla | por.bit())
    }

    /// ¿Se ve?
    pub fn pasa(&self, r: &Resultado, ahora: i64) -> bool {
        !self.puesta() || self.falla(r, &Dice::de(r), ahora) == 0
    }

    /// Lo que filtra por eso, dicho corto: «1080p y 4K», «Hasta 5 GB».
    pub fn dicho(&self, por: Por) -> String {
        /// Con más, se dice cuántas.
        const NOMBRADAS: usize = 2;
        let de_varias = |nombres: Vec<String>, tantas: fn(usize) -> String| {
            if nombres.len() > NOMBRADAS {
                return tantas(nombres.len());
            }
            let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
            formato::enumerar(&nombres)
        };
        match por {
            Por::Fuente => de_varias(
                self.fuentes.iter().map(|f| f.label().to_owned()).collect(),
                |n| tf!("{n} fuentes"),
            ),
            Por::Calidad => {
                let mut suyas = self.calidades.clone();
                suyas.sort_by_key(|c| std::cmp::Reverse(c.map(Calidad::rango)));
                let corto = |c: &Option<Calidad>| match c {
                    // «Muy buena · 1080p»: en una ficha basta lo último.
                    Some(c) => c.palabras().rsplit(" · ").next().unwrap_or_default(),
                    None => t!("Calidad sin decir"),
                };
                de_varias(suyas.iter().map(|c| corto(c).to_owned()).collect(), |n| {
                    tf!("{n} calidades")
                })
            }
            Por::Idioma => de_varias(
                self.idiomas
                    .iter()
                    .map(|i| match i {
                        Idioma::NoDice => t!("Idioma sin decir").to_owned(),
                        i => nombre_de_idioma(*i).to_owned(),
                    })
                    .collect(),
                |n| tf!("{n} idiomas"),
            ),
            Por::Formato => de_varias(
                self.formatos
                    .iter()
                    .map(|f| match f {
                        Some(_) => nombre_de_formato(f.as_deref()),
                        None => t!("Formato sin decir").to_owned(),
                    })
                    .collect(),
                |n| tf!("{n} formatos"),
            ),
            Por::Gente => {
                let n = |n: u64| formato::cantidad(n);
                let suyo = match (self.gente.desde, self.gente.hasta) {
                    (Some(d), Some(h)) => tf!("De {} a {} personas", n(d), n(h)),
                    (Some(1), None) => t!("1 persona o más").to_owned(),
                    (Some(d), None) => tf!("{} personas o más", n(d)),
                    (None, Some(h)) => tf!("Hasta {} personas", n(h)),
                    (None, None) => return t!("Sin decir cuánta gente").to_owned(),
                };
                con_lo_callado(suyo, self.gente.sin_decir)
            }
            Por::Tamano => {
                let n = formato::tamano;
                let suyo = match (self.tamano.desde, self.tamano.hasta) {
                    (Some(d), Some(h)) => tf!("De {} a {}", n(d), n(h)),
                    (Some(d), None) => tf!("Desde {}", n(d)),
                    (None, Some(h)) => tf!("Hasta {}", n(h)),
                    (None, None) => return t!("Tamaño sin decir").to_owned(),
                };
                con_lo_callado(suyo, self.tamano.sin_decir)
            }
            Por::Fecha => match self.plazo {
                Some(plazo) => con_lo_callado(plazo.nombre().to_owned(), self.sin_fecha),
                None => t!("Fecha sin decir").to_owned(),
            },
            Por::Licencia => t!("Con licencia").to_owned(),
        }
    }
}

fn con_lo_callado(suyo: String, tambien: bool) -> String {
    if tambien {
        tf!("{suyo} o sin decirlo")
    } else {
        suyo
    }
}

/// La calidad que se enseña en su columna. Que un libro sea EPUB o PDF es su formato.
fn calidad_de(r: &Resultado) -> Option<Calidad> {
    if r.hit.video.is_some() && r.hit.quality.is_some() {
        return crate::obra::rango_de_calidad(r).map(|rango| match rango {
            4.. => Calidad::Uhd,
            3 => Calidad::FullHd,
            2 => Calidad::Hd,
            _ => Calidad::Dvd,
        });
    }
    r.ficha
        .calidad
        .filter(|c| !matches!(c, Calidad::Epub | Calidad::Pdf))
}

/// La de una imagen de esas líneas.
pub fn calidad_de_lineas(lineas: u32) -> Calidad {
    match lineas {
        2160.. => Calidad::Uhd,
        1080.. => Calidad::FullHd,
        720.. => Calidad::Hd,
        _ => Calidad::Dvd,
    }
}

/// Los que valen para quien pide uno por su código. Lo que lleva varios puede llevarlo.
pub fn idiomas_de(codigo: &str) -> Vec<Idioma> {
    match codigo {
        "es" => vec![
            Idioma::Castellano,
            Idioma::Latino,
            Idioma::Vose,
            Idioma::Multi,
        ],
        "en" => vec![Idioma::Ingles, Idioma::Multi],
        _ => vec![Idioma::Otro, Idioma::Multi],
    }
}

pub fn nombre_de_calidad(calidad: Option<Calidad>) -> &'static str {
    calidad.map_or(t!("Sin decirlo"), Calidad::palabras)
}

pub fn nombre_de_idioma(idioma: Idioma) -> &'static str {
    match idioma {
        Idioma::NoDice => t!("Sin decirlo"),
        Idioma::Multi => t!("Varios idiomas"),
        Idioma::Otro => t!("Otro idioma"),
        otro => otro.label(),
    }
}

pub fn nombre_de_formato(formato: Option<&str>) -> String {
    formato.map_or_else(|| t!("Sin decirlo").to_owned(), str::to_uppercase)
}

/// Una opción y cuántos quedarían con ella, puesto lo demás.
pub type Opciones<T> = Vec<(T, usize)>;

/// Qué se puede elegir en esta búsqueda, y cuántos hay de cada cosa. Se cuenta al ordenar la lista, y no al pintarla.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facetas {
    /// Cuántos hay sin filtrar.
    pub total: usize,
    pub fuentes: Opciones<SourceKind>,
    pub calidades: Opciones<Option<Calidad>>,
    pub idiomas: Opciones<Idioma>,
    pub formatos: Opciones<Option<String>>,
    /// Desde cuánta gente.
    pub gente: Opciones<u64>,
    pub sin_gente: usize,
    /// Lo que menos y lo que más ocupa de todo lo que ha llegado.
    pub tamanos: Option<(u64, u64)>,
    pub sin_tamano: usize,
    pub plazos: Opciones<Plazo>,
    pub sin_fecha: usize,
    pub con_licencia: usize,
    /// Si no queda ninguno: el filtro que, quitado él solo, devuelve más, y cuántos.
    pub estorba: Option<(Por, usize)>,
}

/// Escalones de gente que se ofrecen.
const ESCALONES: [u64; 6] = [1, 5, 20, 50, 200, 1_000];

/// Cuenta mientras se criba.
struct Cuenta<'a> {
    criba: &'a Criba,
    ahora: i64,
    total: usize,
    pasan: usize,
    fuentes: HashMap<SourceKind, usize>,
    calidades: HashMap<Option<Calidad>, usize>,
    idiomas: HashMap<Idioma, usize>,
    formatos: HashMap<Option<String>, usize>,
    /// De cada uno, cuánta gente; y si pasa lo demás.
    gente: Vec<(u64, bool)>,
    sin_gente: usize,
    tamanos: Option<(u64, u64)>,
    sin_tamano: usize,
    fechas: Vec<(i64, bool)>,
    sin_fecha: usize,
    con_licencia: usize,
    /// Cuántos no pasan solo por eso.
    solo_por: HashMap<u8, usize>,
}

fn sumar<T: Eq + Hash>(donde: &mut HashMap<T, usize>, cual: T, cuenta: bool) {
    *donde.entry(cual).or_default() += usize::from(cuenta);
}

impl Cuenta<'_> {
    /// Apunta uno y dice si se ve.
    fn mirar(&mut self, r: &Resultado) -> bool {
        let dice = Dice::de(r);
        let falla = self.criba.falla(r, &dice, self.ahora);
        // Cada cosa se cuenta con lo demás puesto: es lo que quedaría al marcarla.
        let con = |por: Por| falla & !por.bit() == 0;
        self.total += 1;
        self.pasan += usize::from(falla == 0);
        for fuente in std::iter::once(r.hit.source).chain(r.hit.tambien_en.iter().copied()) {
            sumar(&mut self.fuentes, fuente, con(Por::Fuente));
        }
        sumar(&mut self.calidades, dice.calidad, con(Por::Calidad));
        sumar(&mut self.idiomas, dice.idioma, con(Por::Idioma));
        sumar(&mut self.formatos, dice.formato, con(Por::Formato));
        match dice.gente {
            Gente::Dicha(n) => self.gente.push((n, con(Por::Gente))),
            Gente::DeUnaWeb => self.gente.push((u64::MAX, con(Por::Gente))),
            Gente::SinDecir => self.sin_gente += usize::from(con(Por::Gente)),
        }
        match dice.tamano {
            Some(n) => {
                let (min, max) = self.tamanos.unwrap_or((n, n));
                self.tamanos = Some((min.min(n), max.max(n)));
            }
            None => self.sin_tamano += usize::from(con(Por::Tamano)),
        }
        match dice.fecha {
            Some(cuando) => self.fechas.push((cuando, con(Por::Fecha))),
            None => self.sin_fecha += usize::from(con(Por::Fecha)),
        }
        self.con_licencia += usize::from(dice.licencia && con(Por::Licencia));
        if falla.is_power_of_two() {
            *self.solo_por.entry(falla).or_default() += 1;
        }
        falla == 0
    }

    fn facetas(self) -> Facetas {
        fn por_cuantos<T, K: Ord>(de: HashMap<T, usize>, clave: impl Fn(&T) -> K) -> Opciones<T> {
            let mut todas: Vec<(T, usize)> = de.into_iter().collect();
            todas.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| clave(&a.0).cmp(&clave(&b.0))));
            todas
        }
        // Lo que no lo dice va siempre al final.
        fn callado_al_final<T>(opciones: &mut Opciones<T>, callado: impl Fn(&T) -> bool) {
            opciones.sort_by_key(|(x, _)| callado(x));
        }
        let mut calidades = por_cuantos(self.calidades, |c| c.map(Calidad::palabras));
        calidades.sort_by_key(|(c, _)| std::cmp::Reverse(c.map(Calidad::rango)));
        let mut idiomas = por_cuantos(self.idiomas, |i| i.id());
        callado_al_final(&mut idiomas, |i| *i == Idioma::NoDice);
        let mut formatos = por_cuantos(self.formatos, Clone::clone);
        callado_al_final(&mut formatos, Option::is_none);
        let desde = |n: u64| {
            let suyos = self.gente.iter().filter(|(g, _)| *g >= n);
            (suyos.clone().count(), suyos.filter(|(_, si)| *si).count())
        };
        // Un escalón que no aparta a nadie más que el de antes no dice nada.
        let mut antes = usize::MAX;
        let mut gente = Vec::new();
        let de_una_web = self.gente.iter().filter(|(g, _)| *g == u64::MAX).count();
        for n in ESCALONES {
            let (hay, quedan) = desde(n);
            if hay < antes && hay > de_una_web {
                gente.push((n, quedan));
                antes = hay;
            }
        }
        let puesto = self.criba.gente.desde;
        if let Some(suyo) = puesto.filter(|n| gente.iter().all(|(g, _)| g != n)) {
            gente.push((suyo, desde(suyo).1));
            gente.sort_unstable();
        }
        let plazos = Plazo::TODOS
            .into_iter()
            .map(|p| {
                let desde = p.desde(self.ahora);
                let suyos = self.fechas.iter().filter(|(c, si)| *si && *c >= desde);
                (p, suyos.count())
            })
            .collect();
        let estorba = Por::TODOS
            .into_iter()
            .filter_map(|p| Some((p, *self.solo_por.get(&p.bit())?)))
            .max_by_key(|(_, n)| *n)
            .filter(|_| self.pasan == 0);
        Facetas {
            total: self.total,
            fuentes: por_cuantos(self.fuentes, |f| f.label()),
            calidades,
            idiomas,
            formatos,
            gente,
            sin_gente: self.sin_gente,
            tamanos: self.tamanos,
            sin_tamano: self.sin_tamano,
            plazos: if self.fechas.is_empty() {
                Vec::new()
            } else {
                plazos
            },
            sin_fecha: self.sin_fecha,
            con_licencia: self.con_licencia,
            estorba,
        }
    }
}

/// Aparta de la lista lo que no pasa y cuenta qué hay de cada cosa. `al_apartar` recibe cada uno de los que se van.
pub fn cribar(
    lista: &mut Vec<Resultado>,
    criba: &Criba,
    ahora: i64,
    mut al_apartar: impl FnMut(&Resultado),
) -> Facetas {
    let mut cuenta = Cuenta {
        criba,
        ahora,
        total: 0,
        pasan: 0,
        fuentes: HashMap::new(),
        calidades: HashMap::new(),
        idiomas: HashMap::new(),
        formatos: HashMap::new(),
        gente: Vec::with_capacity(lista.len()),
        sin_gente: 0,
        tamanos: None,
        sin_tamano: 0,
        fechas: Vec::new(),
        sin_fecha: 0,
        con_licencia: 0,
        solo_por: HashMap::new(),
    };
    lista.retain(|r| {
        let pasa = cuenta.mirar(r);
        if !pasa {
            al_apartar(r);
        }
        pasa
    });
    cuenta.facetas()
}

impl Busqueda {
    /// Lo que se pidió al buscar sobre lo mismo deja de valer: manda lo último que se ha elegido. Dice si había algo.
    fn soltar_lo_pedido(&mut self, por: Por) -> bool {
        let f = &mut self.filtros;
        match por {
            Por::Calidad => f.resolucion.take().is_some(),
            Por::Formato => {
                let habia = f.extension.take().is_some() | !f.formato.is_empty();
                f.formato.clear();
                habia
            }
            Por::Gente => f.min_gente.take().is_some(),
            Por::Tamano => f.max_bytes.take().is_some(),
            Por::Fecha => f.desde.take().is_some(),
            Por::Idioma => {
                let habia = f.idioma.take().is_some();
                if habia {
                    self.lenguas = crate::entera::lenguas_pedidas(&self.texto, None);
                }
                habia
            }
            Por::Fuente | Por::Licencia => false,
        }
    }
}

impl State {
    /// Lo que se ha elegido ver de esta búsqueda.
    pub fn criba(&self) -> Option<&Criba> {
        self.busqueda.as_ref().map(|b| &b.criba)
    }

    /// «38 de 412» o, sin filtrar, cuántos hay.
    pub fn cuantos_quedan(&self) -> String {
        let (n, total) = (self.resultados.len(), self.facetas.total);
        let cifra = |n: usize| formato::cantidad(n as u64);
        if self.criba().is_some_and(Criba::puesta) {
            tf!("{} de {}", cifra(n), cifra(total))
        } else if n == 1 {
            t!("1 resultado").to_owned()
        } else {
            tf!("{} resultados", cifra(n))
        }
    }

    /// ¿Hay resultados, y los filtros los esconden todos?
    pub fn cribado_del_todo(&self) -> bool {
        self.resultados.is_empty()
            && self.facetas.total > 0
            && self.criba().is_some_and(Criba::puesta)
    }

    /// Cambia un filtro y enseña lo que queda, sin mover lo demás.
    pub fn cribar(&mut self, por: Por, cambio: impl FnOnce(&mut Criba)) {
        let Some(b) = &mut self.busqueda else { return };
        let antes = b.criba.clone();
        cambio(&mut b.criba);
        if b.criba == antes {
            return;
        }
        if b.soltar_lo_pedido(por) {
            self.soltar_orden();
        } else {
            self.reordenar();
        }
    }

    /// Abre la hoja de una columna o, sin ella, la de todos los filtros.
    pub fn abrir_filtros(&mut self, columna: Option<Columna>) {
        self.filtrando = Some(Filtrando {
            columna,
            buscar: TextEdit::default(),
        });
    }

    /// Pone varios de una vez. `toca` son los que se acaban de elegir.
    pub fn poner_criba(&mut self, criba: Criba, toca: &[Por]) {
        let Some(b) = &mut self.busqueda else { return };
        b.criba = criba;
        // Todos sueltan lo suyo, aunque ya haya soltado algo el primero.
        let mut soltar = false;
        for por in toca {
            soltar |= b.soltar_lo_pedido(*por);
        }
        if soltar {
            self.soltar_orden();
        } else {
            self.reordenar();
        }
    }

    /// Vuelve a enseñarlo todo.
    pub fn quitar_criba(&mut self) {
        let Some(b) = &mut self.busqueda else { return };
        b.criba = Criba::default();
        self.reordenar();
    }

    /// Enseña solo lo de una fuente; la misma otra vez, lo de todas.
    pub fn solo_de_fuente(&mut self, fuente: SourceKind) {
        self.cribar(Por::Fuente, |c| {
            c.fuentes = if c.unica_fuente() == Some(fuente) {
                Vec::new()
            } else {
                vec![fuente]
            };
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use undaload_sources::Category;

    use super::*;
    use crate::escenas::{de_muchas_fuentes, resultado};

    const GB: u64 = 1_000_000_000;

    fn uno(titulo: &str, fuente: SourceKind, gb: Option<u64>, gente: Option<u64>) -> Resultado {
        let mut r = resultado(titulo, fuente, Category::Movies, 1, 0);
        r.hit.size = gb.map(|n| n * GB);
        r.hit.seeders = gente;
        r.hit.added = None;
        r
    }

    fn buscando(brutos: Vec<Resultado>) -> State {
        let mut s = State {
            busqueda: Some(Busqueda {
                id: 1,
                texto: "el maquinista de la general".to_owned(),
                brutos,
                asentada: true,
                ..Busqueda::default()
            }),
            ..State::default()
        };
        s.reordenar();
        s
    }

    fn cuatro() -> State {
        let mut lista = vec![
            uno(
                "El maquinista de La General 1080p Castellano",
                SourceKind::DE_MUESTRA,
                Some(8),
                Some(60),
            ),
            uno(
                "El maquinista de La General 720p",
                SourceKind::InternetArchive,
                Some(2),
                Some(3),
            ),
            uno(
                "El maquinista de La General.mkv",
                SourceKind::OTRA_DE_MUESTRA,
                None,
                None,
            ),
            uno(
                "El maquinista de La General 2160p",
                SourceKind::OTRA_DE_MUESTRA,
                Some(30),
                Some(12),
            ),
        ];
        lista[0].hit.tambien_en = vec![SourceKind::InternetArchive];
        buscando(lista)
    }

    #[test]
    fn lo_que_no_lo_dice_solo_sale_si_se_pide() {
        let mut s = cuatro();
        s.cribar(Por::Tamano, |c| c.tamano.hasta = Some(10 * GB));
        assert_eq!(s.resultados.len(), 2);
        assert_eq!(s.facetas.sin_tamano, 1);
        s.cribar(Por::Tamano, |c| c.tamano.sin_decir = true);
        assert_eq!(s.resultados.len(), 3);
        s.cribar(Por::Tamano, |c| c.tamano.hasta = None);
        assert_eq!(s.resultados.len(), 1, "solo lo que no lo dice");
        assert_eq!(s.resultados[0].hit.size, None);
        s.quitar_criba();
        s.cribar(Por::Calidad, |c| c.alternar_calidad(None));
        assert_eq!(s.resultados.len(), 1);
        s.cribar(Por::Calidad, |c| c.alternar_calidad(Some(Calidad::Uhd)));
        assert_eq!(s.resultados.len(), 2);
    }

    /// Lo que se baja de una web no depende de cuánta gente lo comparta.
    #[test]
    fn pidiendo_gente_no_se_va_lo_que_se_baja_de_una_web() {
        let mut s = cuatro();
        if let Some(b) = &mut s.busqueda {
            b.brutos[2].hit.descarga_directa = Some("https://ejemplo.org/a.mkv".to_owned());
        }
        s.reordenar();
        assert_eq!(s.facetas.sin_gente, 0);
        s.cribar(Por::Gente, |c| c.gente.desde = Some(20));
        assert_eq!(s.resultados.len(), 2);
    }

    /// Lo escrito al buscar y lo elegido en la cabecera son lo mismo: manda lo último.
    #[test]
    fn lo_elegido_en_la_cabecera_releva_a_lo_escrito() {
        let mut s = cuatro();
        if let Some(b) = &mut s.busqueda {
            b.filtros.max_bytes = Some(3 * GB);
            b.filtros.idioma = Some("es".to_owned());
        }
        s.soltar_orden();
        s.cribar(Por::Tamano, |c| c.tamano.desde = Some(5 * GB));
        let b = s.busqueda.as_ref().expect("busca");
        assert_eq!(b.filtros.max_bytes, None);
        assert_eq!(b.filtros.idioma.as_deref(), Some("es"), "lo demás sigue");
    }

    /// Con 400 de 40 fuentes no se pierde ni un fotograma.
    #[test]
    fn filtrar_cuatrocientos_no_se_nota() {
        const VECES: u32 = 12;
        let fuentes = &SourceKind::ALL[..40];
        let mut s = buscando(de_muchas_fuentes(400, fuentes));
        let hay = s.resultados.len();
        assert!(hay > 300 && s.facetas.fuentes.len() > 30, "{hay}");
        let mut tardanzas: Vec<Duration> = (0..VECES)
            .map(|i| {
                let empieza = Instant::now();
                s.cribar(Por::Tamano, |c| {
                    c.tamano.hasta = Some(u64::from(i + 2) * GB)
                });
                empieza.elapsed()
            })
            .collect();
        tardanzas.sort_unstable();
        let media = tardanzas[tardanzas.len() / 2];
        eprintln!("filtrar 400 de 40 fuentes: {media:?}");
        // Sin optimizar va varias veces más lento que en la app.
        let tope = if cfg!(debug_assertions) { 8 } else { 1 };
        assert!(media < tope * Duration::from_micros(16_600), "{media:?}");
    }
}
