//! Muchos enlaces de una vez. Lo pegado se lee entero, también lo que se repite, lo que ya se tiene y lo que está
//! cortado, y se enseña qué es cada cosa sin preguntar a nadie. Un solo destino y una sola calidad, con las
//! excepciones que se quieran. Cada uno entra o falla por su cuenta, y del conjunto se cuenta una vez.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use undaload_engines::store::ReglaCompartir;
use undaload_engines::video::Calidad;

use crate::biblioteca::Clase;
use crate::enlace::{Enlace, Hallado, MAX_ENLACES, RangoVisto};
use crate::errores::{Aviso, Lleva, Sujeto};
use crate::modo::Modo;
use crate::por_la_normal;
use crate::reglas::{self, Cosa};
use crate::runtime;
use crate::sitio;
use crate::state::{Alta, Dialogo, State, Tono};

/// Un enlace con dónde y cómo se quiere.
#[derive(Clone, Debug)]
pub struct Pedida {
    pub enlace: Enlace,
    /// Elegida a mano; sin ella, lo que digan las reglas o donde vaya siempre.
    pub carpeta: Option<PathBuf>,
    /// De un vídeo.
    pub calidad: Calidad,
    /// En pausa, con huella…
    pub modo: Modo,
    /// Regla enviada por un cliente qBittorrent compatible, si la eligió al añadir.
    pub regla_compartir: Option<ReglaCompartir>,
}

impl Pedida {
    /// Sin nada especial.
    pub fn simple(enlace: Enlace, carpeta: Option<PathBuf>) -> Self {
        Self {
            enlace,
            carpeta,
            calidad: Calidad::default(),
            modo: Modo::default(),
            regla_compartir: None,
        }
    }
}

/// Qué clase de enlace es, dicho para quien no sabe de redes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Torrent,
    Ed2k,
    /// Un archivo de una web.
    Archivo,
    /// Una página: casi siempre, un vídeo. Lo dirá ella.
    Pagina,
}

impl Tipo {
    fn de(e: &Enlace) -> Self {
        match e {
            Enlace::Magnet(_) | Enlace::Torrent(_) | Enlace::Archivo(_) => Self::Torrent,
            Enlace::Ed2k(_) => Self::Ed2k,
            Enlace::Pagina(url) if crate::paginas::es_archivo(url) => Self::Archivo,
            Enlace::Pagina(_) => Self::Pagina,
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Torrent => t!("Torrent"),
            Self::Ed2k => "eD2k",
            Self::Archivo => t!("Archivo de una web"),
            Self::Pagina => t!("Página o vídeo"),
        }
    }
}

/// Una línea de la lista: un enlace, las veces que salga.
#[derive(Clone, Debug)]
pub struct Linea {
    pub enlace: Enlace,
    pub nombre: String,
    pub tipo: Tipo,
    /// Lo que parece ser por su nombre.
    pub clase: Option<Clase>,
    pub tamano: Option<u64>,
    /// Cuántas veces está en lo pegado.
    pub veces: usize,
    /// Está ya en Descargas.
    pub ya: bool,
    /// La persona no la quiere.
    pub quitada: bool,
    /// Solo esta, a otra carpeta.
    pub carpeta: Option<PathBuf>,
    /// La carpeta a la que la lleva una regla.
    pub por_regla: Option<PathBuf>,
}

impl Linea {
    /// ¿Se va a pedir?
    pub fn va(&self) -> bool {
        !self.ya && !self.quitada
    }
}

/// Lo pegado, leído.
#[derive(Clone, Debug, Default)]
pub struct Lote {
    pub lineas: Vec<Linea>,
    /// Lo que empieza como un enlace y no vale.
    pub cortados: Vec<String>,
    /// Los que pasan del tope: hay que pegarlos después.
    pub de_mas: usize,
    /// Rangos expandidos (`[01-20]`, `[a-f]`) presentes en lo pegado.
    pub rangos: Vec<RangoVisto>,
    /// La de todos los vídeos.
    pub calidad: Calidad,
}

/// Con qué se sabe que dos enlaces son lo mismo: su huella o, si no la llevan, su dirección.
fn identidad(e: &Enlace) -> String {
    match e {
        Enlace::Pagina(url) => url.clone(),
        _ => e
            .identificadores(Calidad::default())
            .into_iter()
            .next()
            .unwrap_or_else(|| e.texto().to_owned()),
    }
}

impl Lote {
    /// Lee un texto. Nada si no hay más de un enlace: de uno solo se ocupa el cuadro de siempre.
    fn leer(s: &State, texto: &str) -> Option<Self> {
        let hay = Hallado::en(texto);
        let sin_generar: usize = hay.rangos.iter().fold(0_usize, |acc, r| {
            acc.saturating_add(r.salen.saturating_sub(r.caben))
        });
        let mut lote = Self {
            cortados: hay.cortados,
            rangos: hay.rangos,
            ..Self::default()
        };
        let tenidas: HashSet<String> = s
            .transferencias
            .iter()
            .map(|t| t.infohash.clone())
            .chain(s.registro.iter().map(|d| d.infohash.clone()))
            .collect();
        let mut puestos: HashMap<String, usize> = HashMap::new();
        let mut de_mas = HashSet::new();
        for enlace in hay.enlaces {
            let suya = identidad(&enlace);
            if let Some(&i) = puestos.get(&suya) {
                lote.lineas[i].veces += 1;
                continue;
            }
            if lote.lineas.len() == MAX_ENLACES {
                de_mas.insert(suya);
                continue;
            }
            puestos.insert(suya, lote.lineas.len());
            let c = Cosa::de_enlace(&enlace);
            let ids = enlace.identificadores(Calidad::default());
            let pidiendose = s
                .altas
                .get(enlace.texto())
                .is_some_and(|a| a.fallo.is_none());
            lote.lineas.push(Linea {
                nombre: crate::obra::titulo(&enlace.nombre()),
                tipo: Tipo::de(&enlace),
                ya: pidiendose || ids.iter().any(|id| tenidas.contains(id)),
                por_regla: runtime::segun_regla(s, &c),
                clase: c.clase,
                tamano: c.tamano,
                veces: 1,
                quitada: false,
                carpeta: None,
                enlace,
            });
        }
        lote.de_mas = de_mas.len().saturating_add(sin_generar);
        (lote.lineas.len() > 1).then_some(lote)
    }

    /// Cuántos se van a pedir.
    pub fn van(&self) -> usize {
        self.lineas.iter().filter(|l| l.va()).count()
    }

    /// ¿Ha quitado la persona alguno?
    pub fn falta_alguna(&self) -> bool {
        self.lineas.iter().any(|l| !l.ya && l.quitada)
    }

    /// Cuántos sobran por repetidos.
    pub fn repetidos(&self) -> usize {
        self.lineas.iter().map(|l| l.veces - 1).sum()
    }

    pub fn ya_estan(&self) -> usize {
        self.lineas.iter().filter(|l| l.ya).count()
    }

    /// ¿Hay alguno al que le importe la calidad?
    pub fn con_videos(&self) -> bool {
        let video = |l: &Linea| l.va() && l.tipo == Tipo::Pagina;
        self.lineas.iter().any(video)
    }

    /// Lo que hay que saber de los que no cifran, si alguno de los que van no lo hace.
    pub fn sin_cifrar(&self, en_privado: bool) -> Option<String> {
        let suyos = self.lineas.iter().filter(|l| l.va());
        let suyos: Vec<&str> = suyos
            .map(|l| l.enlace.texto())
            .filter(|u| undaload_engines::directa::va_en_claro(u))
            .collect();
        let cuantos = match suyos.len() {
            0 => return None,
            1 => t!("1 no cifra").to_owned(),
            n => tf!("{n} no cifran"),
        };
        if en_privado {
            return Some(tf!(
                "{cuantos}, y por Tor lo leería quien lleva la salida. Si su servidor tampoco lo da cifrado, se te preguntará si va por tu conexión."
            ));
        }
        let con_clave = suyos
            .iter()
            .any(|u| undaload_engines::credenciales::lleva(u));
        let que = if con_clave {
            t!("se podría leer tu contraseña, y ver o cambiar lo que descargas")
        } else {
            t!("se podría ver o cambiar lo que descargas")
        };
        Some(tf!(
            "{cuantos}. Si su servidor tampoco lo da cifrado, por el camino {que}."
        ))
    }

    /// Resumen de los rangos expandidos, si lo pegado llevaba alguno.
    pub fn rangos_dicho(&self) -> Option<String> {
        if self.rangos.is_empty() {
            return None;
        }
        let total = self
            .rangos
            .iter()
            .fold(0_usize, |acc, r| acc.saturating_add(r.salen));
        let cuantos = crate::formato::cantidad(total as u64);
        Some(if self.rangos.len() == 1 {
            tf!("Del rango salen {cuantos} enlaces")
        } else {
            tf!("De {} rangos salen {cuantos} enlaces", self.rangos.len())
        })
    }

    /// Lo que no entra y por qué, en una línea. Nada si entra todo.
    pub fn lo_que_no(&self) -> Option<String> {
        let mut partes = Vec::new();
        let mut decir = |n: usize, uno: &str, varios: &str| {
            if n > 0 {
                partes.push(format!("{n} {}", if n == 1 { uno } else { varios }));
            }
        };
        decir(self.ya_estan(), t!("ya lo tienes"), t!("ya los tienes"));
        decir(self.repetidos(), t!("repetido"), t!("repetidos"));
        decir(
            self.cortados.len(),
            t!("está cortado"),
            t!("están cortados"),
        );
        (!partes.is_empty()).then(|| partes.join(" · "))
    }

    fn pedidas(&self, s: &State, para_todos: Option<&Path>, en_pausa: bool) -> Vec<Pedida> {
        let van = self.lineas.iter().filter(|l| l.va());
        van.map(|l| Pedida {
            modo: Modo {
                en_pausa,
                // El cuadro lo avisa antes de que se pida nada. En privado iría por otro lado: se pregunta de cada servidor.
                ..por_la_normal::modo_para(s, l.enlace.texto(), !s.preferencias.privada)
            },
            regla_compartir: None,
            enlace: l.enlace.clone(),
            carpeta: l.carpeta.clone().or_else(|| para_todos.map(Path::to_owned)),
            calidad: self.calidad,
        })
        .collect()
    }
}

/// Ha cambiado lo escrito en el cuadro de añadir: se lee otra vez, y lo que ya se había decidido de cada uno se
/// conserva.
pub(crate) fn al_escribir(s: &mut State) {
    let Some(Dialogo::Anadir { texto, .. }) = &s.dialogo else {
        s.lote = None;
        return;
    };
    let mut nuevo = Lote::leer(s, &texto.text);
    if let (Some(nuevo), Some(viejo)) = (&mut nuevo, s.lote.take()) {
        nuevo.calidad = viejo.calidad;
        let mut decididas: HashMap<String, (bool, Option<PathBuf>)> = viejo
            .lineas
            .into_iter()
            .filter(|l| l.quitada || l.carpeta.is_some())
            .map(|l| (identidad(&l.enlace), (l.quitada, l.carpeta)))
            .collect();
        for l in &mut nuevo.lineas {
            if let Some((quitada, carpeta)) = decididas.remove(&identidad(&l.enlace)) {
                (l.quitada, l.carpeta) = (quitada, carpeta);
            }
        }
    }
    s.lote = nuevo;
}

/// Quita uno de la lista, o lo vuelve a poner.
pub fn alternar(s: &mut State, i: usize) {
    if let Some(l) = s.lote.as_mut().and_then(|lote| lote.lineas.get_mut(i)) {
        l.quitada = !l.quitada;
    }
}

/// Pone o quita de una vez todos los que se pueden bajar.
pub fn elegir_todas(s: &mut State, si: bool) {
    let Some(lote) = &mut s.lote else { return };
    for l in lote.lineas.iter_mut().filter(|l| !l.ya) {
        l.quitada = !si;
    }
}

/// Lleva solo ese a otra carpeta. Si ya iba aparte, vuelve con los demás.
pub fn aparte(s: &mut State, i: usize, tx: &mut rune::Tx) {
    let Some(l) = s.lote.as_mut().and_then(|lote| lote.lineas.get_mut(i)) else {
        return;
    };
    if l.carpeta.take().is_some() {
        return;
    }
    let cual = identidad(&l.enlace);
    runtime::elegir_carpeta(tx, move |s, carpeta| {
        runtime::recordar_destino(s, &carpeta);
        // Mientras se elegía han podido cambiar las líneas.
        let suya = s.lote.iter_mut().flat_map(|lote| &mut lote.lineas);
        if let Some(l) = suya.into_iter().find(|l| identidad(&l.enlace) == cual) {
            l.carpeta = Some(carpeta);
        }
    });
}

/// Pide todo lo que queda en la lista del cuadro.
pub(crate) fn anadir(s: &mut State, en_pausa: bool) {
    let Some(Dialogo::Anadir { carpeta, .. }) = &s.dialogo else {
        return;
    };
    let carpeta = carpeta.clone();
    // Alguno ha podido entrar mientras se miraba la lista.
    al_escribir(s);
    let Some(lote) = s.lote.take() else { return };
    let pedidas = lote.pedidas(s, carpeta.as_deref(), en_pausa);
    s.dialogo = None;
    if pedidas.is_empty() {
        s.pantalla = crate::state::Pantalla::Descargas;
        s.avisar(Tono::Bien, t!("Ya los tienes todos"));
        return;
    }
    if let Some(carpeta) = &carpeta {
        // Solo si son todos de lo mismo hay una costumbre que ver.
        let mut cosas = pedidas.iter().map(|p| Cosa::de_enlace(&p.enlace));
        if let Some(primera) = cosas.next()
            && cosas.all(|c| (&c.clase, &c.serie) == (&primera.clase, &primera.serie))
        {
            let nombre = pedidas[0].enlace.nombre();
            reglas::ofrecer(s, &primera, carpeta, &nombre);
        }
    }
    if let Some((ocupan, libre)) = no_caben(s, &pedidas) {
        let titulo = tf!("{} enlaces", pedidas.len());
        let pendiente = sitio::Pendiente::Enlaces(pedidas);
        sitio::preguntar(s, titulo, ocupan, libre, pendiente);
        return;
    }
    pedir(s, pedidas);
}

/// Si no caben donde van: lo que ocupan y lo que queda en la primera carpeta que no llega. De lo que no dice
/// cuánto ocupa no se sabe.
fn no_caben(s: &State, pedidas: &[Pedida]) -> Option<(u64, u64)> {
    // Dos carpetas del mismo disco se quitan el sitio la una a la otra.
    let mut por_disco: HashMap<Option<u64>, (Option<PathBuf>, Vec<Enlace>)> = HashMap::new();
    for p in pedidas {
        let a_donde = p
            .carpeta
            .clone()
            .or_else(|| runtime::segun_regla(s, &Cosa::de_enlace(&p.enlace)));
        let disco = sitio::disco_de(s, a_donde.as_deref());
        por_disco
            .entry(disco)
            .or_insert_with(|| (a_donde, Vec::new()))
            .1
            .push(p.enlace.clone());
    }
    por_disco.into_values().find_map(|(carpeta, enlaces)| {
        let ocupan = sitio::ocupan(&enlaces);
        let libre = sitio::no_cabe(s, Some(ocupan), carpeta.as_deref())?;
        Some((ocupan, libre))
    })
}

/// Un lote del que falta contar cómo ha ido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnMarcha {
    pub numero: u64,
    /// Cuántos se han pedido.
    pub de: usize,
}

/// Apunta un lote nuevo y da su número.
pub(crate) fn abrir(s: &mut State, de: usize) -> u64 {
    s.ultimo_lote += 1;
    let numero = s.ultimo_lote;
    s.lotes_en_marcha.push(EnMarcha { numero, de });
    numero
}

/// Pide varios, cada uno por su cuenta: el que falle se queda en la lista con su motivo.
pub(crate) fn pedir(s: &mut State, pedidas: Vec<Pedida>) {
    let cuantas = pedidas.len();
    if cuantas == 1 {
        for p in pedidas {
            runtime::anadir_uno(s, p);
        }
        return;
    }
    let lote = abrir(s, cuantas);
    for p in pedidas {
        if let Enlace::Ed2k(e) = &p.enlace
            && let Some((tamano, libre)) = sitio::no_cabe_en_ed2k(s, e, p.carpeta.as_deref())
        {
            // A la vista y con su «Reintentar», en vez de un aviso que se va.
            let alta = Alta {
                titulo: p.enlace.nombre(),
                // En español, como lo que dicen los motores: se traduce al enseñarlo.
                fallo: Some(undaload_idioma::con(
                    undaload_idioma::Idioma::Espanol,
                    || sitio::frase(tamano, libre),
                )),
                pedido: Some(crate::altas::Pedido::Enlace {
                    texto: p.enlace.texto().to_owned(),
                    carpeta: p.carpeta.clone(),
                    calidad: None,
                    modo: p.modo.clone(),
                }),
                lote: Some(lote),
                ..Alta::default()
            };
            s.altas.insert(p.enlace.texto().to_owned(), alta);
            continue;
        }
        runtime::pedir_enlace(s, p, Some(lote));
    }
    crate::altas::guardar(s);
    runtime::celebrar_alta(s);
    s.avisar(Tono::Bien, tf!("{cuantas} descargas pedidas"));
}

/// Cuenta los lotes que ya se han resuelto: de uno en el que ha entrado todo no hace falta decir nada más.
pub(crate) fn latir(s: &mut State) -> bool {
    if s.lotes_en_marcha.is_empty() {
        return false;
    }
    let mut contar = Vec::new();
    let altas = &s.altas;
    s.lotes_en_marcha.retain(|lote| {
        let suyas = altas.values().filter(|a| a.lote == Some(lote.numero));
        let (fallidas, pendientes): (Vec<&Alta>, Vec<&Alta>) =
            suyas.partition(|a| a.fallo.is_some());
        if !pendientes.is_empty() {
            return true;
        }
        contar.push((fallidas.len(), lote.de));
        false
    });
    let mut dicho = false;
    for (fallidas, de) in contar {
        if fallidas == 0 {
            continue;
        }
        dicho = true;
        s.poner_aviso(Aviso {
            texto: if fallidas == 1 {
                tf!("1 de {de} no se ha podido añadir")
            } else {
                tf!("{fallidas} de {de} no se han podido añadir")
            },
            detalle: t!("Los demás siguen. En la lista está el motivo de cada uno").to_owned(),
            tono: Tono::Mal(Sujeto::LaApp),
            hasta: None,
            lleva: Some(Lleva::Reintentar),
        });
    }
    dicho
}

#[cfg(test)]
mod tests;
