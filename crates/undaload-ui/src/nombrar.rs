//! El nombre con el que se guarda lo que se va a bajar. Se propone el original y se puede cambiar
//! antes de empezar; si no se sabe todavía, o no se puede, se baja con el suyo.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use rune::TextEdit;
use undaload_engines::directa::{nombre_de_obra, nombre_elegido, sanear_nombre, va_en_claro};
use undaload_engines::manager::{EngineManager, TorrentMirado};
use undaload_engines::video::Calidad;

use crate::consultor::{self, InfraRed, Obtenido};
use crate::enlace::Enlace;
use crate::modo::Modo;
use crate::nombres::Arbol;
use crate::paginas::QueHay;
use crate::runtime::Evento;
use crate::state::{Dialogo, PreviaTorrent, Resultado, State};

/// Hasta cuántos archivos salen ya a la vista, para elegir sin un paso más. Con más, la lista espera a que se pida.
pub(crate) const A_LA_VISTA: usize = 8;

/// Lo que se sabe de lo que hay escrito en el diálogo de añadir.
#[derive(Clone, Debug)]
pub struct Nombrar {
    /// El enlace del que es.
    enlace: String,
    /// Lo que trae, si es un torrent; `None` mientras se mira.
    pub torrent: Option<TorrentMirado>,
    /// El campo, si se le puede cambiar el nombre.
    pub campo: Option<Campo>,
    /// Se han pedido las opciones que casi nunca se tocan: cómo se llama lo que trae un torrent.
    pub mas: bool,
    /// Los nombres de dentro, si se han abierto para cambiarlos.
    pub dentro: Option<Arbol>,
    /// Sus archivos, si se han abierto para elegirlos: lo escrito para encontrar unos.
    pub archivos: Option<TextEdit>,
    /// Se han quitado todos, para quedarse solo con unos pocos: así no se puede descargar.
    pub ninguno: bool,
    /// Las carpetas recogidas en la lista.
    pub plegadas: HashSet<PathBuf>,
}

/// Un renglón de la lista de archivos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Renglon {
    /// Una carpeta, con todo lo que lleva dentro, esté a la vista o no.
    Carpeta {
        ruta: PathBuf,
        hondo: usize,
        suyos: Vec<usize>,
        tamano: u64,
        plegada: bool,
    },
    Archivo {
        indice: usize,
        hondo: usize,
    },
}

impl Renglon {
    pub fn clave(&self) -> String {
        match self {
            Self::Carpeta { ruta, .. } => format!("carpeta-{}", ruta.display()),
            Self::Archivo { indice, .. } => format!("archivo-{indice}"),
        }
    }
}

/// Un nombre que se puede cambiar.
#[derive(Clone, Debug)]
pub struct Campo {
    /// Lo escrito.
    pub texto: TextEdit,
    /// El suyo.
    pub original: String,
    /// Extensión, con su punto. No se cambia: dice qué es el archivo.
    pub extension: String,
}

impl Campo {
    pub(crate) fn nuevo(original: &str, extension: String) -> Self {
        Self {
            texto: TextEdit::new(original),
            original: original.to_owned(),
            extension,
        }
    }

    /// El que se ha escrito; si se ha borrado, el suyo.
    pub fn escrito(&self) -> &str {
        match self.texto.text.trim() {
            "" => &self.original,
            escrito => escrito,
        }
    }

    /// El nombre pedido, si no es el que ya tenía.
    fn pedido(&self) -> Option<String> {
        if self.texto.text.trim() == self.original.trim() {
            return None;
        }
        let nombre = nombre_elegido(&self.texto.text)?;
        Some(format!("{nombre}{}", self.extension))
    }
}

impl Nombrar {
    /// Cómo se llama el torrent de `enlace`, si ya se ha mirado.
    pub(crate) fn nombre_del_torrent(&self, enlace: &str) -> Option<&str> {
        self.torrent
            .as_ref()
            .filter(|_| self.enlace == enlace)
            .map(|t| t.nombre.as_str())
    }

    /// ¿Se ha escrito otro nombre, fuera o dentro?
    pub fn cambiado(&self) -> bool {
        self.otra_carpeta() || self.otros_dentro()
    }

    /// ¿Se ha escrito otro nombre para la carpeta?
    pub fn otra_carpeta(&self) -> bool {
        self.campo
            .as_ref()
            .is_some_and(|c| c.escrito() != c.original.trim())
    }

    /// ¿Se ha escrito otro nombre para algo de dentro?
    pub fn otros_dentro(&self) -> bool {
        self.dentro.as_ref().is_some_and(Arbol::tocado)
    }

    pub(crate) fn de_torrent(enlace: String, mirado: TorrentMirado) -> Self {
        let a_la_vista = (2..=A_LA_VISTA).contains(&mirado.archivos);
        Self {
            enlace,
            campo: mirado
                .renombrable
                .then(|| Campo::nuevo(&mirado.nombre, String::new())),
            torrent: Some(mirado),
            mas: false,
            dentro: None,
            archivos: a_la_vista.then(|| TextEdit::new("")),
            ninguno: false,
            plegadas: HashSet::new(),
        }
    }
}

/// Con qué nombre quedaría un vídeo si se pidiera ahora.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queda {
    /// Cómo se titula o se quiere llamar.
    pedido: String,
    /// Dónde iría.
    carpeta: PathBuf,
    /// El que tendrá su archivo; `None` mientras se mira.
    nombre: Option<String>,
}

/// El vídeo que se tiene delante sin haberlo pedido: su nombre y dónde iría. Nada si no es un vídeo.
fn delante(s: &State) -> Option<(String, PathBuf)> {
    if let Some(Dialogo::Anadir { carpeta, .. }) = &s.dialogo {
        let que = s.pagina.as_ref()?.que.as_ref()?.as_ref().ok()?;
        let campo = s.nombrar.as_ref()?.campo.as_ref()?;
        let carpeta = carpeta
            .clone()
            .or_else(|| crate::paginas::carpeta_de_videos(s))?;
        let detras = s.pagina.as_ref().map(|p| p.apellido()).unwrap_or_default();
        return matches!(que, QueHay::Video(_))
            .then(|| (format!("{}{detras}", campo.escrito()), carpeta));
    }
    let r = s.ficha().filter(|r| r.hit.video.is_some())?;
    if s.descarga_de(r).is_some() || s.altas.contains_key(&r.clave()) {
        return None;
    }
    let general = s.entorno.motores().carpeta_general()?;
    let suya = crate::runtime::tipo_de(r.hit.category).nombre_carpeta();
    Some((r.hit.title.clone(), general.join(suya)))
}

/// Mira en el disco con qué nombre quedará el vídeo que se tiene delante, cada vez que cambia.
pub fn latir(s: &mut State) {
    let Some((pedido, carpeta)) = delante(s) else {
        s.queda = None;
        return;
    };
    let ya = |q: &Queda| (&q.pedido, &q.carpeta) == (&pedido, &carpeta);
    if s.queda.as_ref().is_some_and(ya) {
        return;
    }
    let mirando = Queda {
        pedido,
        carpeta,
        nombre: None,
    };
    s.queda = Some(mirando.clone());
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        // Un disco que no contesta no puede parar la ventana.
        let mirado = tokio::task::spawn_blocking(move || Queda {
            nombre: Some(motores.nombre_de_video(&mirando.pedido, &mirando.carpeta)),
            ..mirando
        });
        if let Ok(queda) = mirado.await {
            buzon.enviar(Evento::Queda(queda));
        }
    });
}

/// Ya se sabe. Si entretanto se ha escrito otro, no vale.
pub fn ya_se_sabe(s: &mut State, queda: Queda) {
    let vale = |q: &Queda| (&q.pedido, &q.carpeta) == (&queda.pedido, &queda.carpeta);
    if s.queda.as_ref().is_some_and(vale) {
        s.queda = Some(queda);
    }
}

/// Como si ya hubiera otro con el nombre del vídeo que se tiene delante.
pub(crate) fn de_muestra(s: &mut State) {
    s.entorno.descargas = Some(PathBuf::from("/tmp/undaload-de-muestra"));
    s.queda = delante(s).map(|(pedido, carpeta)| Queda {
        nombre: Some(format!("{}-2", nombre_de_obra(&pedido))),
        pedido,
        carpeta,
    });
}

/// El que tendrá en el disco un vídeo que se quiere llamar así.
pub fn el_que_queda(s: &State, pedido: &str) -> String {
    s.queda
        .as_ref()
        .filter(|q| q.pedido.trim() == pedido.trim())
        .and_then(|q| q.nombre.clone())
        .unwrap_or_else(|| nombre_de_obra(pedido))
}

/// Lo que hay que avisar del nombre: que ya hay otro igual, o que el escrito no vale tal cual.
pub fn aviso(s: &State, pedido: &str) -> Option<String> {
    let queda = el_que_queda(s, pedido);
    if queda == pedido.trim() {
        return None;
    }
    Some(if queda == nombre_de_obra(pedido) {
        tf!("Se guardará como «{queda}»")
    } else {
        tf!("Ya hay otro igual: se guardará como «{queda}»")
    })
}

/// Cambió lo escrito. Si se acaba de pegar un torrent, se mira qué trae sin añadirlo. Con la búsqueda privada no
/// se pregunta por él a otras personas, que no puede ser por Tor: solo se lee el que ya venga entero.
pub fn al_escribir(s: &mut State, enlace: Option<&Enlace>, pegado: bool) {
    if s.nombrar.as_ref().map(|n| n.enlace.as_str()) == enlace.map(Enlace::texto) {
        return;
    }
    s.nombrar = None;
    let Some(enlace @ (Enlace::Magnet(_) | Enlace::Torrent(_) | Enlace::Archivo(_))) =
        enlace.filter(|_| pegado)
    else {
        return;
    };
    if crate::runtime::ya_esta(s, enlace, Calidad::default()) {
        return;
    }
    let entre_todos = !s.preferencias.privada;
    if !se_puede_mirar(enlace, entre_todos) {
        return;
    }
    let (enlace, clave) = (enlace.clone(), enlace.texto().to_owned());
    s.nombrar = Some(Nombrar {
        enlace: clave.clone(),
        torrent: None,
        campo: None,
        mas: false,
        dentro: None,
        archivos: None,
        ninguno: false,
        plegadas: HashSet::new(),
    });
    let motores = s.entorno.motores();
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let mirado = mirar(&motores, &infra, enlace, entre_todos).await;
        buzon.enviar(Evento::TorrentMirado(clave, mirado));
    });
}

/// ¿Se sabe lo que trae sin salir por fuera de Tor? Con la búsqueda privada (sin `entre_todos`), ni un magnet, que se
/// pregunta a la gente, ni una dirección que no cifra: antes de nada se prueba la cifrada, y eso no va por Tor.
fn se_puede_mirar(enlace: &Enlace, entre_todos: bool) -> bool {
    entre_todos
        || match enlace {
            Enlace::Magnet(_) => false,
            Enlace::Torrent(url) => !va_en_claro(url),
            _ => true,
        }
}

/// Lo que trae el torrent de un enlace; nada si no lo es o no se puede saber. Sin `entre_todos` no se pregunta a la
/// gente que lo comparte.
pub(crate) async fn mirar(
    motores: &EngineManager,
    infra: &InfraRed,
    enlace: Enlace,
    entre_todos: bool,
) -> Option<TorrentMirado> {
    if !se_puede_mirar(&enlace, entre_todos) {
        return None;
    }
    let mirado = match enlace {
        Enlace::Magnet(m) => motores.mirar_magnet(&m).await,
        Enlace::Archivo(ruta) => motores.mirar_archivo_torrent(Path::new(&ruta)).await,
        // Si solo se da sin cifrar no se mira: se preguntará al pedirlo.
        Enlace::Torrent(url) => match consultor::torrent(
            infra,
            &crate::paginas::sin_que_se_vea(motores, url).await.ok()?,
        )
        .await
        .ok()?
        {
            Obtenido::Magnet(m) if entre_todos => motores.mirar_magnet(&m).await,
            Obtenido::Magnet(_) => return None,
            Obtenido::Torrent(bytes) => TorrentMirado::leer(bytes),
        },
        Enlace::Ed2k(_) | Enlace::Pagina(_) => return None,
    };
    // Si no se puede saber, se descarga igual: el motivo saldrá entonces.
    mirado.ok()
}

/// Pide la lista de archivos de un resultado torrent solo después de que se pulse en su ficha.
pub(crate) fn pedir_previa(s: &mut State, resultado: &Resultado) {
    let clave = resultado.clave();
    if s.previa_torrent.as_ref().is_some_and(|(de, previa)| {
        de == &clave && matches!(previa, PreviaTorrent::Pidiendo | PreviaTorrent::Lista(_))
    }) {
        return;
    }
    let privada = s.preferencias.privada;
    let Some(enlace) = enlace_para_mirar(resultado, privada) else {
        if privada {
            s.previa_torrent = Some((clave, PreviaTorrent::NoDisponibleEnTor));
        }
        return;
    };
    s.previa_torrent = Some((clave.clone(), PreviaTorrent::Pidiendo));
    let (motores, infra, buzon) = (s.entorno.motores(), s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let mirado = mirar(&motores, &infra, enlace, !privada).await;
        buzon.enviar(Evento::TorrentPrevia(clave, mirado));
    });
}

/// Con qué se mira lo que trae un resultado sin añadirlo; nada si no es un torrent o no se puede preguntar.
pub(crate) fn enlace_para_mirar(resultado: &Resultado, privada: bool) -> Option<Enlace> {
    let mut hit = resultado.hit.clone();
    hit.ensure_magnet();
    enlace_previa(hit.magnet, hit.torrent_url, privada)
}

/// Con Tor se puede leer el `.torrent` que ofrece la fuente, pero no buscar los metadatos de un magnet entre pares.
fn enlace_previa(
    magnet: Option<String>,
    torrent_url: Option<String>,
    privada: bool,
) -> Option<Enlace> {
    if privada {
        torrent_url.map(Enlace::Torrent)
    } else {
        magnet
            .map(Enlace::Magnet)
            .or_else(|| torrent_url.map(Enlace::Torrent))
    }
}

/// Guarda solo la respuesta correspondiente a la ficha que aún está abierta.
pub(crate) fn recibir_previa(s: &mut State, clave: &str, mirado: Option<TorrentMirado>) {
    if s.abierto.as_ref().map(Resultado::clave).as_deref() != Some(clave) {
        return;
    }
    if let Some((de, previa)) = &mut s.previa_torrent
        && de == clave
    {
        *previa = mirado.map_or(PreviaTorrent::Fallo, |t| PreviaTorrent::Lista(Box::new(t)));
    }
}

/// Llegó lo que trae un torrent, o no se ha podido saber.
pub fn recibir(s: &mut State, enlace: &str, mirado: Option<TorrentMirado>) {
    // Lo que ya se ha mirado puede tener algo elegido.
    let lo_espera = |n: &Nombrar| n.enlace == enlace && n.torrent.is_none();
    if s.nombrar.as_ref().is_some_and(lo_espera) {
        let nunca = &s.preferencias.nunca;
        s.nombrar = mirado.map(|mut m| {
            Modo::default().elegir(&mut m, nunca);
            Nombrar::de_torrent(enlace.to_owned(), m)
        });
    }
}

/// Se sabe lo que hay en una página: un archivo o un vídeo admiten otro nombre, una lista no.
pub fn de_pagina(s: &mut State, url: &str, que: &QueHay) {
    let campo = match que {
        QueHay::Archivo { nombre, .. } => {
            let nombre = nombre
                .clone()
                .unwrap_or_else(|| Enlace::Torrent(url.to_owned()).nombre());
            // El que tendrá en el disco: es lo que se promete.
            let nombre = sanear_nombre(&nombre);
            let ruta = PathBuf::from(&nombre);
            let extension = ruta
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            let base = nombre.strip_suffix(&extension).unwrap_or(&nombre);
            Campo::nuevo(base, extension)
        }
        QueHay::Video(f) => Campo::nuevo(&nombre_de_obra(&f.titulo), String::new()),
        QueHay::Lista(_)
        | QueHay::Copias(_)
        | QueHay::Emision(_)
        | QueHay::SinCifrar
        | QueHay::FaltanVideos
        | QueHay::FaltanGalerias => {
            s.nombrar = None;
            return;
        }
    };
    s.nombrar = Some(Nombrar {
        enlace: url.to_owned(),
        torrent: None,
        campo: Some(campo),
        mas: false,
        dentro: None,
        archivos: None,
        ninguno: false,
        plegadas: HashSet::new(),
    });
}

/// Enseña o recoge los archivos que trae, para elegirlos.
pub fn alternar_archivos(s: &mut State) {
    if let Some(n) = &mut s.nombrar {
        n.archivos = match n.archivos {
            Some(_) => None,
            None => Some(TextEdit::new("")),
        };
    }
}

/// Los que llevan lo escrito, por su número.
pub fn que_coinciden(n: &Nombrar) -> Vec<usize> {
    let Some(t) = &n.torrent else {
        return Vec::new();
    };
    let buscado = n.archivos.as_ref().map(|e| e.text.trim());
    let buscado = crate::formato::llano(buscado.unwrap_or_default());
    let palabras: Vec<&str> = buscado.split_whitespace().collect();
    t.contenido
        .iter()
        .filter(|(_, ruta)| {
            let ruta = crate::formato::llano(&ruta.to_string_lossy());
            palabras.iter().all(|p| ruta.contains(p))
        })
        .map(|(i, _)| *i)
        .collect()
}

/// Esos archivos, cada uno en su carpeta y en el orden en que vienen. Buscando algo no hay carpetas recogidas: taparían lo
/// que se busca.
pub fn en_arbol(n: &Nombrar, visibles: &[usize]) -> Vec<Renglon> {
    let Some(t) = &n.torrent else {
        return Vec::new();
    };
    let visibles: HashSet<usize> = visibles.iter().copied().collect();
    let buscando = n
        .archivos
        .as_ref()
        .is_some_and(|e| !e.text.trim().is_empty());
    let suyos: Vec<Suyo> = t
        .contenido
        .iter()
        .zip(&t.tamanos)
        .filter(|((i, _), _)| visibles.contains(i))
        .map(|((indice, ruta), tamano)| (*indice, ruta.iter().collect(), *tamano))
        .collect();
    let mut hay = Vec::with_capacity(suyos.len());
    let plegada = |ruta: &Path| !buscando && n.plegadas.contains(ruta);
    una_carpeta(&suyos, 0, Path::new(""), &plegada, &mut hay);
    hay
}

/// Un archivo, con su ruta partida y lo que ocupa.
type Suyo<'a> = (usize, Vec<&'a OsStr>, u64);

fn una_carpeta(
    suyos: &[Suyo],
    hondo: usize,
    base: &Path,
    plegada: &dyn Fn(&Path) -> bool,
    hay: &mut Vec<Renglon>,
) {
    /// Una ruta más honda que esto no la hace nadie: lo que cuelgue sale en su última carpeta.
    const HONDO: usize = 24;
    let carpeta_de =
        |s: &Suyo<'_>| (s.1.len() > hondo + 1 && hondo < HONDO).then(|| s.1[hondo].to_owned());
    let mut por_carpeta: HashMap<_, Vec<Suyo>> = HashMap::new();
    for s in suyos {
        if let Some(c) = carpeta_de(s) {
            por_carpeta.entry(c).or_default().push(s.clone());
        }
    }
    for s in suyos {
        let Some(c) = carpeta_de(s) else {
            hay.push(Renglon::Archivo { indice: s.0, hondo });
            continue;
        };
        // Sale entera donde sale el primero de los suyos.
        let Some(dentro) = por_carpeta.remove(&c) else {
            continue;
        };
        let ruta = base.join(&c);
        let plegada_esta = plegada(&ruta);
        hay.push(Renglon::Carpeta {
            hondo,
            suyos: dentro.iter().map(|s| s.0).collect(),
            tamano: dentro.iter().map(|s| s.2).sum(),
            plegada: plegada_esta,
            ruta: ruta.clone(),
        });
        if !plegada_esta {
            una_carpeta(&dentro, hondo + 1, &ruta, plegada, hay);
        }
    }
}

/// Recoge o abre una carpeta de la lista. Lo elegido no cambia.
pub fn alternar_carpeta(s: &mut State, ruta: &Path) {
    if let Some(n) = &mut s.nombrar
        && !n.plegadas.remove(ruta)
    {
        n.plegadas.insert(ruta.to_owned());
    }
}

/// ¿Se quiere ese archivo?
pub fn se_quiere(n: &Nombrar, indice: usize) -> bool {
    !n.ninguno && n.torrent.as_ref().is_some_and(|t| t.elegido(indice))
}

/// Quiere o deja de querer esos archivos.
pub fn elegir(s: &mut State, indices: &[usize], si: bool) {
    let Some(n) = &mut s.nombrar else { return };
    let quedan: Vec<usize> = n
        .torrent
        .iter()
        .flat_map(|t| &t.contenido)
        .map(|(i, _)| *i)
        .collect();
    let quedan: Vec<usize> = quedan
        .into_iter()
        .filter(|i| {
            if indices.contains(i) {
                si
            } else {
                se_quiere(n, *i)
            }
        })
        .collect();
    n.ninguno = quedan.is_empty();
    if let Some(t) = n.torrent.as_mut().filter(|_| !quedan.is_empty()) {
        t.elegir(&quedan);
    }
}

/// Enseña o recoge cómo se llama lo que trae un torrent.
pub fn alternar_mas(s: &mut State) {
    if let Some(n) = &mut s.nombrar {
        n.mas = !n.mas;
    }
}

/// Enseña o recoge los nombres de dentro del torrent mirado.
pub fn alternar_dentro(s: &mut State) {
    let Some(n) = &mut s.nombrar else { return };
    n.dentro = match (&n.dentro, &n.torrent) {
        (None, Some(t)) => Some(Arbol::nuevo(t.contenido.clone(), &t.contenido, None)),
        _ => None,
    };
}

/// El árbol abierto en el diálogo de añadir.
pub fn dentro(s: &mut State) -> Option<&mut Arbol> {
    s.nombrar.as_mut()?.dentro.as_mut()
}

/// Que los nombres escritos para `enlace` se puedan poner.
///
/// # Errors
/// Con lo que se le dice a la persona.
pub fn comprobar(s: &State, enlace: &str) -> Result<(), String> {
    s.nombrar
        .as_ref()
        .filter(|n| n.enlace == enlace)
        .and_then(|n| n.dentro.as_ref())
        .map_or(Ok(()), Arbol::comprobar)
}

/// Lo que se ha decidido sobre un enlace: el nombre, si se ha cambiado, y el torrent ya mirado, con
/// los de dentro que se hayan cambiado.
pub fn decidido(s: &mut State, enlace: &str) -> (Option<String>, Option<TorrentMirado>) {
    let Some(mut n) = s.nombrar.take().filter(|n| n.enlace == enlace) else {
        return (None, None);
    };
    if let (Some(torrent), Some(dentro)) = (&mut n.torrent, &n.dentro) {
        for (nodo, nuevo) in dentro.cambios() {
            // Ya lo ha dado por bueno `comprobar`, con la misma regla.
            if let Err(e) = torrent.renombrar(&nodo, &nuevo) {
                undaload_sistema::diario::anotar("nombres", e);
            }
        }
    }
    (n.campo.and_then(|c| c.pedido()), n.torrent)
}

#[cfg(test)]
mod tests {
    /// Cada carpeta sale una vez, con todos los suyos y lo que suman, y recogida no enseña los suyos.
    #[test]
    fn los_archivos_van_en_el_arbol_de_sus_carpetas() {
        let mut s = State::default();
        let archivos = [
            ("Sintel.mkv", 5_000),
            ("Extras/Cómo se hizo.mkv", 400),
            ("Portada.jpg", 5),
            ("Extras/Fotos/Uno.jpg", 30),
            ("Extras/Comentario.flac", 90),
        ];
        crate::escenas::anadir_con(&mut s, "Sintel", &archivos);
        let ver = |s: &State| -> Vec<(String, usize)> {
            let n = s.nombrar.as_ref().expect("mirado");
            en_arbol(n, &que_coinciden(n))
                .iter()
                .map(|r| match r {
                    Renglon::Carpeta {
                        ruta,
                        suyos,
                        tamano,
                        ..
                    } => (format!("{} {tamano}", ruta.display()), suyos.len()),
                    Renglon::Archivo { indice, hondo } => (format!("archivo {indice}"), *hondo),
                })
                .collect()
        };
        let todo = [
            ("archivo 0".to_owned(), 0),
            ("Extras 520".to_owned(), 3),
            ("archivo 1".to_owned(), 1),
            ("Extras/Fotos 30".to_owned(), 1),
            ("archivo 3".to_owned(), 2),
            ("archivo 4".to_owned(), 1),
            ("archivo 2".to_owned(), 0),
        ];
        assert_eq!(ver(&s), todo);
        alternar_carpeta(&mut s, Path::new("Extras"));
        assert_eq!(ver(&s), [todo[0].clone(), todo[1].clone(), todo[6].clone()]);
        // Buscando, lo que se busca se ve aunque su carpeta esté recogida.
        s.nombrar.as_mut().expect("mirado").archivos = Some(TextEdit::new("uno"));
        assert_eq!(ver(&s).len(), 3);
        // Una carpeta se quita entera.
        elegir(&mut s, &[1, 3, 4], false);
        let n = s.nombrar.as_ref().expect("mirado");
        assert!(se_quiere(n, 0) && se_quiere(n, 2) && !se_quiere(n, 3));
    }

    use super::*;

    fn escribir(s: &mut State, texto: &str) {
        let campo = s.nombrar.as_mut().and_then(|n| n.campo.as_mut());
        campo.expect("se puede cambiar").texto = TextEdit::new(texto);
    }

    #[test]
    fn el_nombre_cambia_y_la_extension_no() {
        let url = "https://a.example/libro.final.epub";
        let archivo = QueHay::Archivo {
            nombre: Some("libro.final.epub".into()),
            tamano: None,
            sha256: None,
            google_sin_analizar: false,
        };
        let mut s = State::default();
        for (escrito, sale) in [
            ("libro.final", None),
            ("", None),
            ("  ", None),
            ("El Quijote", Some("El Quijote.epub")),
            ("../a/b", Some("-a-b.epub")),
        ] {
            de_pagina(&mut s, url, &archivo);
            escribir(&mut s, escrito);
            assert_eq!(decidido(&mut s, url).0.as_deref(), sale, "{escrito:?}");
        }
        de_pagina(&mut s, url, &archivo);
        escribir(&mut s, "Otro");
        assert_eq!(decidido(&mut s, "https://b.example").0, None);
        // Sin nombre conocido se propone el de la dirección.
        let sin = QueHay::Archivo {
            nombre: None,
            tamano: None,
            sha256: None,
            google_sin_analizar: false,
        };
        de_pagina(&mut s, "https://a.example/x/Mi%20tema.flac?t=1", &sin);
        let campo = s.nombrar.as_ref().and_then(|n| n.campo.as_ref());
        let campo = campo.expect("se puede cambiar");
        assert_eq!(
            (campo.original.as_str(), campo.extension.as_str()),
            ("Mi tema", ".flac")
        );
    }

    #[test]
    fn escribir_otra_cosa_olvida_el_nombre() {
        let mut s = State::default();
        let url = "https://a.example/a.zip";
        let que = QueHay::Archivo {
            nombre: Some("a.zip".into()),
            tamano: None,
            sha256: None,
            google_sin_analizar: false,
        };
        de_pagina(&mut s, url, &que);
        al_escribir(&mut s, Some(&Enlace::Pagina(url.into())), false);
        assert!(s.nombrar.is_some(), "sigue siendo el mismo enlace");
        al_escribir(&mut s, None, false);
        assert!(s.nombrar.is_none());
        // Lo que se pidió de otro enlace llega tarde y no cuenta.
        recibir(&mut s, url, None);
        assert!(s.nombrar.is_none());
    }

    #[test]
    fn por_tor_la_previa_usa_el_archivo_torrent_y_no_consulta_el_magnet() {
        const IMAN: &str = "magnet:?xt=urn:btih:abc";
        const ARCHIVO: &str = "https://fuente.example/obra.torrent";
        let previa = |archivo: Option<&str>, privada| {
            enlace_previa(Some(IMAN.to_owned()), archivo.map(str::to_owned), privada)
        };
        assert_eq!(
            previa(Some(ARCHIVO), true),
            Some(Enlace::Torrent(ARCHIVO.to_owned()))
        );
        assert_eq!(previa(None, true), None);
        assert_eq!(
            previa(Some(ARCHIVO), false),
            Some(Enlace::Magnet(IMAN.to_owned()))
        );
    }

    /// Al pegarla se probaba la dirección cifrada por la conexión de siempre, sin que nadie lo pidiera.
    #[test]
    fn en_privado_un_torrent_sin_cifrar_no_se_mira_al_pegarlo() {
        let mut s = State::default();
        s.preferencias.privada = true;
        let en_claro = Enlace::Torrent("http://fuente.example/obra.torrent".into());
        al_escribir(&mut s, Some(&en_claro), true);
        assert!(s.nombrar.is_none(), "no se ha pedido nada");
        let cifrado = Enlace::Torrent("https://fuente.example/obra.torrent".into());
        for (enlace, entre_todos, se_mira) in [
            (&en_claro, false, false),
            (&en_claro, true, true),
            (&cifrado, false, true),
        ] {
            assert_eq!(se_puede_mirar(enlace, entre_todos), se_mira, "{enlace:?}");
        }
    }

    /// De un `.torrent` del disco a su carpeta, con el nombre escrito en el diálogo.
    #[test]
    fn un_torrent_elegido_se_guarda_con_el_nombre_que_se_escribe() {
        use std::time::{Duration, Instant};
        let base = std::env::temp_dir().join(format!("undaload-nombrar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bajadas = base.join("bajadas");
        let mut s = State {
            entorno: crate::runtime::Entorno::en(&base.join("datos"), &bajadas).expect("entorno"),
            ..State::default()
        };
        let archivo = base.join("Una serie.torrent");
        let muestra = crate::escenas::torrent_de_muestra("Serie.S01.1080p.WEB-GRUPO");
        std::fs::write(&archivo, muestra).expect("torrent");
        let hasta = |s: &mut State, que: &dyn Fn(&State) -> bool| {
            let limite = Instant::now() + Duration::from_secs(20);
            while !que(s) {
                assert!(Instant::now() < limite, "no llega: {:?}", s.altas);
                std::thread::sleep(Duration::from_millis(10));
                crate::runtime::poll(s, 0.0, &mut rune::Tx::default());
            }
        };
        s.abrir(Dialogo::Anadir {
            texto: TextEdit::new(&*archivo.to_string_lossy()),
            carpeta: None,
        });
        let mirando = |s: &State| s.nombrar.as_ref().is_some_and(|n| n.torrent.is_none());
        assert!(mirando(&s), "se mira sin pedirlo");
        hasta(&mut s, &|s| {
            s.nombrar.as_ref().is_some_and(|n| n.campo.is_some())
        });
        assert!(!bajadas.join("Serie.S01.1080p.WEB-GRUPO").exists());
        escribir(&mut s, "Mi serie: 1/2");
        crate::runtime::anadir(&mut s);
        assert!(s.dialogo.is_none());
        let suya = |s: &State| {
            let hay = s.entorno.motores().store().listar().expect("lista");
            hay.iter().any(|d| d.nombre == "Mi serie - 1-2")
        };
        hasta(&mut s, &suya);
        assert!(bajadas.join("Mi serie - 1-2").is_dir());
        assert!(!bajadas.join("Serie.S01.1080p.WEB-GRUPO").exists());

        // Volver a elegirlo no lo añade otra vez: se dice que ya está.
        let guardadas = s.entorno.motores().store().listar().expect("lista");
        s.registro = guardadas;
        s.abrir(Dialogo::Anadir {
            texto: TextEdit::new(&*archivo.to_string_lossy()),
            carpeta: None,
        });
        hasta(&mut s, &|s| {
            s.nombrar.as_ref().is_some_and(|n| n.torrent.is_some())
        });
        s.altas.clear();
        crate::runtime::anadir(&mut s);
        assert!(s.altas.is_empty() && s.dialogo.is_none());
        let aviso = s.aviso.as_ref().expect("se dice");
        assert!(aviso.texto.contains("Ya está en tus descargas"));
        drop(s);
        let _ = std::fs::remove_dir_all(&base);
    }
}
