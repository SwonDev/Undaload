//! Lo que se hace con los comprimidos desde la lista: juntar los trozos en una sola cosa, pedir la contraseña
//! una vez, sacar lo que traen viendo cómo va, y ofrecer siempre por dónde seguir cuando algo se atasca.
//!
//! La contraseña va del campo a la memoria del motor, y al Llavero si la persona quiere. No pasa por los
//! ajustes, ni por ningún [`Evento`], ni se le cuenta al asistente.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rune::TextEdit;
use undaload_engines::claves::{self, Clave};
use undaload_engines::crear::{Clase, Receta};
use undaload_engines::descomprimir::{self, Como, Marcha};
use undaload_engines::manager::EngineManager;
use undaload_engines::salida::Salida;
use undaload_engines::verificacion::{Resumen, verificar_contenido};
use undaload_engines::{EngineKind, contenido, fallos, remendar, trozos};

use crate::descarga::Que;
use crate::errores::Sujeto;
use crate::runtime::{self, Evento, LLAVERO};
use crate::state::{Dialogo, Fila, State, Tono, Verificacion};

/// Lo que se espera a la página de una descarga para ver si trae la contraseña.
const PLAZO: Duration = Duration::from_secs(15);
/// Lo que se lee de ella.
const PAGINA: usize = 1024 * 1024;

/// Por qué no se ha podido abrir algo, si tiene arreglo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tropiezo {
    /// Lleva una contraseña que no se sabe.
    Clave,
    /// Falta algún trozo: ya es la frase.
    Falta(String),
    /// Está dañado.
    Danado,
}

impl Tropiezo {
    /// Lo que se entiende de un motivo del motor.
    pub(crate) fn de(motivo: &str) -> Option<Self> {
        let bajo = motivo.to_lowercase();
        if bajo.contains("contraseña") {
            Some(Self::Clave)
        } else if bajo.starts_with("falta un trozo") || bajo.starts_with("faltan ") {
            let corto = motivo.split(". ").next().unwrap_or(motivo);
            Some(Self::Falta(corto.to_owned()))
        } else if bajo.contains("está dañado") {
            Some(Self::Danado)
        } else {
            None
        }
    }

    fn de_analisis(r: &Resumen) -> Option<Self> {
        r.hallazgos
            .iter()
            .flat_map(|h| &h.por_que)
            .find_map(|m| Self::de(m))
    }

    /// Lo que se dice en la fila de la descarga.
    pub fn dicho(&self) -> String {
        match self {
            Self::Clave => t!("Lleva contraseña: hace falta para abrirla y analizarla").to_owned(),
            Self::Falta(cual) => cual.clone(),
            Self::Danado => t!("Está dañada: se puede salvar una parte").to_owned(),
        }
    }
}

/// Qué se está haciendo con algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Faena {
    Sacar,
    Arreglar,
}

/// Algo en marcha.
#[derive(Clone, Debug)]
pub struct Obra {
    pub que: Faena,
    pub marcha: Arc<Marcha>,
}

impl Obra {
    /// Lo que se dice mientras.
    pub fn dicho(&self) -> String {
        let que = match self.que {
            _ if self.marcha.en_pausa() => t!("En pausa"),
            Faena::Sacar => t!("Descomprimiendo"),
            Faena::Arreglar => t!("Arreglándola con sus PAR2"),
        };
        match self.marcha.parte() {
            Some(parte) => tf!("{que} · {:.0} %", parte * 100.0),
            None => que.to_owned(),
        }
    }
}

/// Lo que se sabe de los comprimidos de la lista.
#[derive(Debug, Default)]
pub struct Comprimidos {
    /// Lo que se está haciendo, por la descarga.
    pub en_marcha: BTreeMap<String, Obra>,
    /// Por qué no se abrió, cuando se intentó.
    tropiezos: HashMap<String, Tropiezo>,
    /// Dónde ha quedado entero lo que se arregló con sus PAR2.
    arreglados: HashMap<String, PathBuf>,
    /// Las que se quieren abrir en cuanto el análisis acabe bien.
    por_abrir: HashSet<String>,
    /// De las que ya se ha buscado la contraseña por su cuenta.
    buscadas: HashSet<String>,
    /// Lo último que se pintó de lo que avanza.
    pintado: u32,
    /// Los conjuntos de los que se ven todos los trozos.
    pub desplegados: HashSet<String>,
}

/// Lo que cuentan los trabajos de fondo.
#[derive(Debug)]
pub enum Noticia {
    /// Ha acabado de sacar o de arreglar.
    Acabado {
        id: String,
        nombre: String,
        que: Faena,
        fin: Result<Hecho, String>,
    },
    /// Se ha probado la contraseña escrita.
    Probada {
        id: String,
        fin: Result<Guardada, String>,
    },
    /// Se ha dado con ella sin preguntar.
    Encontrada(String),
}

/// Lo que queda.
#[derive(Debug, Default)]
pub struct Hecho {
    /// La carpeta en la que ha quedado arreglado.
    pub carpeta: Option<PathBuf>,
    /// Cuántos trae.
    pub hay: usize,
    /// Cuántos comprimidos se han abierto. Los que ya lo estaban no cuentan.
    pub abiertos: usize,
    /// Lo que ha salido roto.
    pub danados: usize,
}

/// Qué ha sido de la contraseña que valía.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guardada {
    SoloAhora,
    EnElLlavero,
    /// Vale, pero el Llavero no la ha querido.
    NoCabe,
}

/// Lo que le pasa a una descarga, por su análisis o por el último intento de abrirla.
pub fn tropiezo(s: &State, id: &str) -> Option<Tropiezo> {
    if s.comprimidos.arreglados.contains_key(id) {
        return None;
    }
    let del_analisis = match s.verificaciones.get(id) {
        Some(Verificacion::Hecha(r)) => Tropiezo::de_analisis(r),
        // Mientras se mira otra vez no se sabe.
        Some(Verificacion::Analizando) => return None,
        _ => None,
    };
    del_analisis.or_else(|| s.comprimidos.tropiezos.get(id).cloned())
}

/// Lo que se dice de una que se arregló: la de antes sigue rota, y la buena está a su lado.
pub fn arreglada(s: &State, id: &str) -> Option<String> {
    let nueva = s.comprimidos.arreglados.get(id)?;
    let nombre = nueva.file_name()?.to_string_lossy();
    Some(tf!("Arreglada: está entera en «{nombre}», a su lado"))
}

/// Lo que se ofrece para salir del atasco.
pub fn salidas(s: &State, f: &Fila) -> Vec<(Que, &'static str)> {
    if s.comprimidos.en_marcha.contains_key(&f.id) || !f.terminada() {
        return Vec::new();
    }
    match tropiezo(s, &f.id) {
        None => Vec::new(),
        Some(Tropiezo::Clave) => vec![(Que::Clave, t!("Poner la contraseña…"))],
        // Con sus PAR2 al lado se puede rehacer; si no, se busca. Cuál de las dos, lo dice el disco al pulsar.
        Some(Tropiezo::Falta(_)) => vec![
            (Que::Trozo, t!("Buscar lo que falta")),
            (Que::Rehacer, t!("Rehacerlo con sus PAR2")),
        ],
        Some(Tropiezo::Danado) => vec![
            (Que::Rehacer, t!("Arreglarla con sus PAR2")),
            (Que::Salvar, t!("Salvar lo que se pueda")),
            (Que::Trozo, t!("Buscar otra copia")),
        ],
    }
}

/// Los trozos de un comprimido que están en la lista, cada uno en su descarga.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Juntas {
    /// Cómo se llama entero.
    pub nombre: String,
    /// Dónde está cada trozo en la lista, por orden.
    pub filas: Vec<usize>,
    /// Los primeros que no están ni bajando, y cuántos son en total.
    pub faltan: Vec<String>,
    pub cuantos_faltan: usize,
    /// El que manda: por él se abre.
    pub cabeza: usize,
}

/// Junta las filas que son trozos de lo mismo. Las que van solas no salen.
pub fn juntar(filas: &[Fila]) -> Vec<Juntas> {
    let nombre_en_disco = |f: &Fila| -> Option<PathBuf> {
        // Un torrent lleva dentro todos los suyos.
        if f.motor == EngineKind::Rqbit {
            return None;
        }
        let ruta = f.ruta.as_deref().filter(|r| !r.is_empty());
        Some(Path::new(ruta.unwrap_or(&f.nombre)).file_name()?.into())
    };
    let nombres: Vec<Option<PathBuf>> = filas.iter().map(nombre_en_disco).collect();
    let suyos: Vec<&Path> = nombres.iter().flatten().map(PathBuf::as_path).collect();
    let mut puestos: HashMap<&Path, usize> = HashMap::new();
    for (i, nombre) in nombres.iter().enumerate() {
        if let Some(nombre) = nombre {
            puestos.entry(nombre).or_insert(i);
        }
    }
    trozos::juntar(&suyos)
        .into_iter()
        .filter_map(|c| {
            let puesto = |t: &Path| puestos.get(t).copied();
            let suyas: Vec<usize> = c.trozos.iter().filter_map(|t| puesto(t)).collect();
            let cabeza = puesto(c.primero())?;
            (suyas.len() > 1).then_some(Juntas {
                nombre: c.nombre,
                filas: suyas,
                faltan: c.faltan,
                cuantos_faltan: c.cuantos_faltan,
                cabeza,
            })
        })
        .collect()
}

/// Las descargas que llevan los demás trozos de esta, con ella.
fn hermanas(s: &State, id: &str) -> Vec<String> {
    let filas = s.filas();
    juntar(&filas)
        .into_iter()
        .map(|j| {
            j.filas
                .iter()
                .map(|i| filas[*i].id.clone())
                .collect::<Vec<_>>()
        })
        .find(|ids| ids.iter().any(|i| i == id))
        .unwrap_or_else(|| vec![id.to_owned()])
}

/// A quién alcanza lo que se le pide a esta: a todos los trozos mientras se vean como una sola cosa.
pub(crate) fn con_ella(s: &State, id: &str) -> Vec<String> {
    let filas = s.filas();
    juntar(&filas)
        .into_iter()
        .filter(|j| !s.comprimidos.desplegados.contains(&j.nombre))
        .map(|j| {
            j.filas
                .iter()
                .map(|i| filas[*i].id.clone())
                .collect::<Vec<_>>()
        })
        .find(|ids| ids.iter().any(|i| i == id))
        .unwrap_or_else(|| vec![id.to_owned()])
}

/// Los comprimidos que son de una descarga. Mira el disco: nunca en el hilo de la interfaz.
fn suyos(motores: &EngineManager, id: &str, ruta: Option<&str>) -> Vec<PathBuf> {
    let Some(ruta) = ruta.filter(|r| !r.is_empty()).map(Path::new) else {
        return Vec::new();
    };
    // En la carpeta de un torrent puede haber comprimidos que no son suyos.
    let suyos = motores.archivos_en(id, ruta);
    descomprimir::comprimidos(ruta)
        .into_iter()
        .filter(|c| suyos.as_ref().is_none_or(|s| s.contains(c)))
        .collect()
}

/// Por qué se saca lo que trae una descarga.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saca {
    /// Lo ha pedido la persona.
    Pedido,
    /// Lo mismo, y de una dañada: lo que se pueda.
    Salvando,
    /// Ha terminado de bajar. Si no trae nada comprimido, no hay nada que contar.
    AlTerminar,
}

/// Saca lo que trae una descarga, al lado del original.
pub fn descomprimir(s: &mut State, id: &str, como_se_pide: Saca) {
    let Some(f) = s.filas().into_iter().find(|f| f.id == id) else {
        return;
    };
    let nombre = f.titulo();
    // Ya se está con ella: se dice por dónde va.
    if let Some(obra) = s.comprimidos.en_marcha.get(id) {
        let dicho = obra.dicho();
        return s.avisar_de(Tono::Bien, dicho, &nombre);
    }
    let Some(marcha) = poner(s, id, Faena::Sacar) else {
        return;
    };
    let tirar = s.preferencias.tirar_comprimido
        && matches!(f.motor, EngineKind::Directa | EngineKind::Video)
        && !s.propias.contains(id);
    let (motores, buzon, a_medias) = (s.entorno.motores(), s.entorno.buzon(), s.entorno.a_medias());
    let (id, ruta) = (id.to_owned(), f.ruta.clone());
    let hilos = s.entorno.runtime.handle().clone();
    let componentes = s.entorno.componentes().cloned();
    s.entorno.runtime.spawn_blocking(move || {
        let _a_medias = a_medias;
        if let Some(componentes) = componentes {
            hilos.block_on(componentes.preparar_7zz());
        }
        let hacer = || -> Result<Hecho, String> {
            let hay = suyos(&motores, &id, ruta.as_deref());
            let mut cupo = descomprimir::Cupo::default();
            if hay.is_empty() && como_se_pide != Saca::AlTerminar {
                let esta = ruta.as_deref().is_some_and(|r| Path::new(r).exists());
                let no = if esta {
                    t!("no trae nada comprimido")
                } else {
                    t!("ya no está donde estaba")
                };
                return Err(no.to_owned());
            }
            let mut hecho = Hecho {
                hay: hay.len(),
                ..Hecho::default()
            };
            let como = Como {
                lo_que_se_pueda: como_se_pide == Saca::Salvando,
                marcha: Some(&marcha),
            };
            for archivo in hay {
                let salida = descomprimir::descomprimir(&archivo, &mut cupo, como)
                    .map_err(fallos::en_frase)?;
                let Some(salida) = salida else { continue };
                reservar_como(&motores, &id, &salida.ruta);
                hecho.abiertos += 1;
                hecho.danados += salida.danados.len();
                if tirar && salida.danados.is_empty() {
                    let sobran =
                        trozos::de(&archivo).map_or_else(|| vec![archivo.clone()], |c| c.trozos);
                    // Si no se puede tirar, se queda: lo que importa ya está fuera.
                    if let Err(e) = hilos.block_on(motores.tirar(t!("Tirar el comprimido"), sobran))
                    {
                        undaload_sistema::diario::anotar("comprimidos", e);
                    }
                }
            }
            Ok(hecho)
        };
        let fin = hacer();
        buzon.enviar(Evento::Comprimidos(Noticia::Acabado {
            id,
            nombre,
            que: Faena::Sacar,
            fin,
        }));
    });
}

/// Rehace lo que falta o está roto con los PAR2 que haya al lado.
fn arreglar(s: &mut State, id: &str) {
    let Some(f) = s.filas().into_iter().find(|f| f.id == id) else {
        return;
    };
    let nombre = f.titulo();
    let Some(marcha) = poner(s, id, Faena::Arreglar) else {
        return;
    };
    let (buzon, a_medias, suyo) = (s.entorno.buzon(), s.entorno.a_medias(), id.to_owned());
    let motores = s.entorno.motores();
    let hay = s.entorno.con_analizador(move |gate, _, dentro| {
        let _a_medias = a_medias;
        let hacer = || -> Result<Hecho, String> {
            let hay = suyos(&motores, &suyo, f.ruta.as_deref());
            let archivo = hay.first().ok_or(t!("Ya no está donde estaba"))?;
            let bueno = remendar::remendar(archivo, &marcha).map_err(fallos::en_frase)?;
            reservar_como(&motores, &suyo, &bueno);
            let carpeta = bueno.parent().map(Path::to_owned);
            let mut hecho = Hecho {
                carpeta: carpeta.clone(),
                ..Hecho::default()
            };
            // Es nuevo: se mira como todo lo demás, y solo si sale limpio se abre.
            let clave = format!("{}{suyo}", crate::reproduccion::SUYO);
            let donde = carpeta.unwrap_or_default();
            let visto = dentro
                .block_on(verificar_contenido(&gate, &clave, &donde))
                .map_err(fallos::en_frase)?;
            if crate::descarga::es_limpia(&Verificacion::Hecha(visto)) {
                let como = Como {
                    lo_que_se_pueda: false,
                    marcha: Some(&marcha),
                };
                let mut cupo = descomprimir::Cupo::default();
                let salida = descomprimir::descomprimir(&bueno, &mut cupo, como)
                    .map_err(fallos::en_frase)?;
                if let Some(salida) = &salida {
                    reservar_como(&motores, &suyo, &salida.ruta);
                }
                hecho.abiertos = usize::from(salida.is_some());
            }
            Ok(hecho)
        };
        let fin = hacer();
        buzon.enviar(Evento::Comprimidos(Noticia::Acabado {
            id: suyo,
            nombre,
            que: Faena::Arreglar,
            fin,
        }));
    });
    if !hay {
        s.comprimidos.en_marcha.remove(id);
        s.avisar(
            Tono::Mal(Sujeto::descarga(id)),
            t!("Undaload no puede escribir en su carpeta, así que no hay dónde analizarlo"),
        );
    }
}

/// Lo que sale de una descarga es tan reservado como ella: si se pidió en privado o es para adultos, tampoco se
/// enseña fuera de la app.
fn reservar_como(motores: &EngineManager, descarga: &str, sacado: &Path) {
    if let Err(e) = motores.store().heredar_reserva(descarga, sacado) {
        undaload_sistema::diario::anotar("comprimidos", e);
    }
}

/// Lo apunta como en marcha. Nada si ya lo estaba.
fn poner(s: &mut State, id: &str, que: Faena) -> Option<Arc<Marcha>> {
    if s.comprimidos.en_marcha.contains_key(id) {
        return None;
    }
    let marcha = Arc::new(Marcha::default());
    let obra = Obra {
        que,
        marcha: Arc::clone(&marcha),
    };
    s.comprimidos.tropiezos.remove(id);
    s.comprimidos.por_abrir.remove(id);
    s.comprimidos.en_marcha.insert(id.to_owned(), obra);
    Some(marcha)
}

/// Hace esperar a lo que está en marcha, o lo deja seguir.
pub fn alternar_pausa(s: &mut State, id: &str) {
    if let Some(obra) = s.comprimidos.en_marcha.get(id) {
        obra.marcha.pausar(!obra.marcha.en_pausa());
    }
}

/// Deja lo que está en marcha. No queda nada a medias.
pub fn parar(s: &mut State, id: &str) {
    if let Some(obra) = s.comprimidos.en_marcha.get(id) {
        obra.marcha.parar();
    }
}

/// Hace lo que se ha elegido de [`salidas`].
pub fn hacer(s: &mut State, id: &str, que: Que) {
    match que {
        Que::Clave => pedir_clave(s, id),
        Que::Rehacer => arreglar(s, id),
        Que::Salvar => descomprimir(s, id, Saca::Salvando),
        Que::Trozo => buscar_lo_que_falta(s, id),
        _ => {}
    }
}

fn buscar_lo_que_falta(s: &mut State, id: &str) {
    let Some(f) = s.filas().into_iter().find(|f| f.id == id) else {
        return;
    };
    let nombre = Path::new(&f.nombre);
    let que = match tropiezo(s, id) {
        // El nombre va entre comillas dentro de la frase.
        Some(Tropiezo::Falta(cual)) => cual
            .split_once('«')
            .and_then(|(_, r)| r.split_once('»'))
            .map(|(n, _)| n.to_owned()),
        _ => None,
    };
    let que = que.unwrap_or_else(|| {
        let entero = trozos::entero(nombre).unwrap_or_else(|| nombre.to_owned());
        entero
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    runtime::buscar_otra(s, &que);
}

/// Abre el cuadro para escribirla.
pub fn pedir_clave(s: &mut State, id: &str) {
    let Some(f) = s.filas().into_iter().find(|f| f.id == id) else {
        return;
    };
    s.abrir(Dialogo::ClaveDeComprimido {
        id: id.to_owned(),
        nombre: f.titulo(),
        clave: TextEdit::new("").secure(),
        recordar: false,
        probando: false,
        fallo: None,
    });
}

/// Prueba la que se ha escrito.
pub fn probar(s: &mut State) {
    let Some(Dialogo::ClaveDeComprimido {
        id,
        clave,
        recordar,
        probando,
        fallo,
        ..
    }) = &mut s.dialogo
    else {
        return;
    };
    if *probando {
        return;
    }
    let suya = match Clave::nueva(&clave.text) {
        Ok(suya) => suya,
        Err(no) => {
            *fallo = Some(no.to_owned());
            return;
        }
    };
    (*probando, *fallo) = (true, None);
    let (id, recordar) = (id.clone(), *recordar);
    let ruta = s
        .filas()
        .into_iter()
        .find(|f| f.id == id)
        .and_then(|f| f.ruta);
    let (buzon, llavero, motores) = (s.entorno.buzon(), s.entorno.llavero(), s.entorno.motores());
    s.entorno.runtime.spawn_blocking(move || {
        let archivos = suyos(&motores, &id, ruta.as_deref());
        let cuenta = fuente(&motores, &id).map(|f| en_el_llavero(&f));
        let mut fin = Err(t!("Ya no está donde estaba").to_owned());
        for archivo in &archivos {
            fin = contenido::probar_clave(archivo, &suya).map_err(fallos::en_frase);
            if fin.is_ok() {
                break;
            }
        }
        let fin = fin.map(|()| match cuenta.filter(|_| recordar) {
            None => Guardada::SoloAhora,
            Some(cuenta) => {
                match llavero.write_account(LLAVERO, &cuenta, suya.en_claro().as_bytes()) {
                    Ok(()) => Guardada::EnElLlavero,
                    Err(_) => Guardada::NoCabe,
                }
            }
        });
        buzon.enviar(Evento::Comprimidos(Noticia::Probada { id, fin }));
    });
}

/// De qué sitio ha salido una descarga: el de su página o, si no consta, la fuente que la dio.
fn fuente(motores: &EngineManager, id: &str) -> Option<String> {
    let recibo = motores.store().recibo(id).ok()??;
    let sitio = recibo.pagina.as_deref().and_then(|p| {
        let (_, resto) = p.split_once("://")?;
        let sitio = resto.split(['/', '?', '#']).next()?;
        let sitio = sitio.rsplit('@').next()?.trim_start_matches("www.");
        (!sitio.is_empty()).then(|| sitio.to_lowercase())
    });
    sitio.or_else(|| (!recibo.fuente.is_empty()).then(|| recibo.fuente.clone()))
}

fn en_el_llavero(fuente: &str) -> String {
    format!("comprimidos:{fuente}")
}

/// Busca la contraseña de una descarga sin preguntar: la guardada para su fuente, la que venga en su nombre y
/// la que diga su página. Una vez por descarga.
fn buscar_clave(s: &mut State, id: &str) {
    if !s.comprimidos.buscadas.insert(id.to_owned()) {
        return;
    }
    let Some(f) = s.filas().into_iter().find(|f| f.id == id) else {
        return;
    };
    let motores = s.entorno.motores();
    let recibo = motores.store().recibo(id).ok().flatten();
    let cuenta = fuente(&motores, id).map(|f| en_el_llavero(&f));
    let titulo = recibo
        .as_ref()
        .map(|r| r.titulo.clone())
        .unwrap_or_default();
    // En privado no se vuelve a la página: diría que se ha bajado.
    let pagina = recibo
        .and_then(|r| r.pagina)
        .filter(|p| p.starts_with("https://") && !s.preferencias.privada);
    let (buzon, llavero, id) = (s.entorno.buzon(), s.entorno.llavero(), id.to_owned());
    // Por la misma red que lo demás: con una VPN elegida, por ella o no se va.
    let salida = s.entorno.salida.clone();
    s.entorno.lanzar(async move {
        let mut hay = claves::en_el_texto(&f.nombre);
        hay.extend(claves::en_el_texto(&titulo));
        let guardada = tokio::task::spawn_blocking(move || {
            let suya = llavero
                .read_account(LLAVERO, &cuenta?)
                .inspect_err(|e| undaload_sistema::diario::anotar("llavero", e))
                .ok()??;
            Clave::nueva(std::str::from_utf8(suya.secret()).ok()?).ok()
        });
        if let Ok(Some(suya)) = guardada.await {
            hay.insert(0, suya);
        }
        if let Some(pagina) = pagina
            && let Some(Ok(Some(texto))) = motores
                .cierre()
                .mientras(tokio::time::timeout(PLAZO, leer_pagina(&salida, &pagina)))
                .await
        {
            hay.extend(claves::en_el_texto(&sin_etiquetas(&texto)));
        }
        let suya = id.clone();
        let vale = tokio::task::spawn_blocking(move || {
            let archivos = suyos(&motores, &suya, f.ruta.as_deref());
            hay.iter().any(|c| {
                archivos
                    .iter()
                    .any(|a| contenido::probar_clave(a, c).is_ok())
            })
        });
        if let Ok(true) = vale.await {
            buzon.enviar(Evento::Comprimidos(Noticia::Encontrada(id)));
        }
    });
}

/// El principio de una página, si contesta.
async fn leer_pagina(salida: &Salida, pagina: &str) -> Option<String> {
    let mut respuesta = salida.pedir(pagina, &[]).await.ok()?;
    let mut hay = Vec::new();
    while let Ok(Some(trozo)) = respuesta.chunk().await {
        hay.extend_from_slice(&trozo);
        if hay.len() > PAGINA {
            hay.truncate(PAGINA);
            break;
        }
    }
    Some(String::from_utf8_lossy(&hay).into_owned())
}

/// Lo que se lee en una página, sin sus etiquetas: «<b>Clave:</b> x» es «Clave: x», y lo de otro párrafo va en
/// otra línea.
fn sin_etiquetas(html: &str) -> String {
    const SEGUIDAS: [&str; 10] = [
        "a", "b", "i", "u", "em", "strong", "span", "font", "code", "small",
    ];
    let mut sale = String::with_capacity(html.len() / 2);
    let mut resto = html;
    while let Some((antes, despues)) = resto.split_once('<') {
        sale.push_str(antes);
        let (etiqueta, sigue) = despues.split_once('>').unwrap_or((despues, ""));
        let nombre = etiqueta
            .trim_start_matches('/')
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();
        if !SEGUIDAS.iter().any(|e| nombre.eq_ignore_ascii_case(e)) {
            sale.push('\n');
        }
        resto = sigue;
    }
    sale.push_str(resto);
    sale.replace("&nbsp;", " ").replace("&amp;", "&")
}

/// Lo que toca al acabar de mirar una descarga.
/// `estrena` es que acaba de terminar de bajar.
pub(crate) fn al_analizar(s: &mut State, id: &str, limpia: bool, estrena: bool) {
    s.comprimidos.tropiezos.remove(id);
    match tropiezo(s, id) {
        Some(Tropiezo::Clave) => {
            buscar_clave(s, id);
            return;
        }
        // Dañado lo están todos: volver a mirar a los demás no acabaría nunca.
        Some(Tropiezo::Falta(_) | Tropiezo::Danado) => return,
        None => {}
    }
    // Ha llegado el que faltaba: los que lo esperaban se miran otra vez, ya con él.
    for otra in hermanas(s, id) {
        if otra != id
            && matches!(
                tropiezo(s, &otra),
                Some(Tropiezo::Falta(_) | Tropiezo::Danado)
            )
        {
            runtime::analizar_otra_vez(s, &otra);
        }
    }
    let toca = s.comprimidos.por_abrir.remove(id);
    // Al terminar de bajar, si la persona lo quiere así.
    let sola = estrena && s.preferencias.descomprimir && trae_algo(s, id);
    if limpia && (toca || sola) {
        let como = if toca { Saca::Pedido } else { Saca::AlTerminar };
        descomprimir(s, id, como);
    }
}

/// ¿Puede traer algo comprimido, por su nombre? De una carpeta no se sabe hasta mirarla.
fn trae_algo(s: &State, id: &str) -> bool {
    s.filas().into_iter().any(|f| {
        let ruta = f.ruta.as_deref().unwrap_or(&f.nombre);
        f.id == id && matches!(crate::encargo::clase(s, &f), "comprimido" | "carpeta")
            || f.id == id && descomprimir::es_comprimido(Path::new(ruta))
    })
}

pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Acabado {
            id,
            nombre,
            que,
            fin,
        } => acabar(s, &id, &nombre, que, fin),
        Noticia::Encontrada(id) => mirar_con_ella(s, &id),
        Noticia::Probada { id, fin } => {
            let cuadro = match &mut s.dialogo {
                Some(Dialogo::ClaveDeComprimido {
                    id: suyo,
                    probando,
                    fallo,
                    ..
                }) if *suyo == id => Some((probando, fallo)),
                _ => None,
            };
            match (fin, cuadro) {
                (Err(no), Some((probando, fallo))) => {
                    (*probando, *fallo) = (false, Some(crate::formato::mayuscula(&no)));
                }
                // Se cerró el cuadro: la persona cambió de idea.
                (Err(_), None) => {}
                (Ok(guardada), cuadro) => {
                    if cuadro.is_some() {
                        s.dialogo = None;
                    }
                    if guardada == Guardada::NoCabe {
                        s.avisar(Tono::Mal(Sujeto::descarga(&id)), t!("Es esa, pero no se pudo guardar en el Llavero: vale hasta que cierres la app"));
                    }
                    mirar_con_ella(s, &id);
                }
            }
        }
    }
}

/// Ya se sabe la contraseña: se analiza lo de dentro y, si está bien, se abre.
fn mirar_con_ella(s: &mut State, id: &str) {
    s.comprimidos.por_abrir.insert(id.to_owned());
    for suya in hermanas(s, id) {
        runtime::analizar_otra_vez(s, &suya);
    }
}

fn acabar(s: &mut State, id: &str, nombre: &str, que: Faena, fin: Result<Hecho, String>) {
    s.comprimidos.en_marcha.remove(id);
    s.biblioteca.ensuciar();
    match (que, fin) {
        (Faena::Sacar, Ok(h)) if h.danados > 0 => s.avisar_de(
            Tono::Bien,
            match h.danados {
                1 => t!("Salvado lo que se ha podido: uno ha salido dañado y lo dice su nombre")
                    .to_owned(),
                n => tf!("Salvado lo que se ha podido: {n} han salido dañados o no han salido"),
            },
            nombre,
        ),
        (Faena::Sacar, Ok(h)) if h.abiertos == 0 => {
            if h.hay > 0 {
                s.avisar_de(Tono::Bien, t!("Ya estaba descomprimido, a su lado"), nombre);
            }
        }
        (Faena::Sacar, Ok(_)) => s.avisar_de(Tono::Bien, t!("Descomprimido"), nombre),
        (Faena::Arreglar, Ok(h)) => {
            let dicho = if h.abiertos > 0 {
                t!("Arreglado y descomprimido, en una carpeta nueva a su lado")
            } else {
                t!(
                    "Arreglado, en una carpeta nueva a su lado. El análisis no lo da por bueno: míralo en la Biblioteca"
                )
            };
            if let Some(carpeta) = h.carpeta {
                s.comprimidos.arreglados.insert(id.to_owned(), carpeta);
            }
            s.avisar_de(Tono::Bien, dicho, nombre);
        }
        (_, Err(no)) if no.to_lowercase().contains("a medias") => {
            s.avisar_de(
                Tono::Bien,
                t!("Parado: no ha quedado nada a medias"),
                nombre,
            );
        }
        (_, Err(no)) => {
            if let Some(tropiezo) = Tropiezo::de(&no) {
                s.comprimidos.tropiezos.insert(id.to_owned(), tropiezo);
            }
            let dicho = match que {
                Faena::Sacar => tf!("No se descomprime: {no}"),
                Faena::Arreglar => tf!("No se puede arreglar: {no}"),
            };
            s.avisar(Tono::Mal(Sujeto::descarga_o(s, id, nombre)), dicho);
        }
    }
}

/// Lo que se elige al comprimir.
#[derive(Clone, Debug)]
pub struct Pedido {
    pub ids: Vec<i64>,
    /// De qué se habla: «3 archivos».
    pub cuales: String,
    pub nombre: TextEdit,
    pub clase: Clase,
    pub clave: TextEdit,
    /// Posición en [`TAMANOS`].
    pub trozo: usize,
    /// Por qué no se puede así.
    pub fallo: Option<String>,
}

textos! { /// En cuánto se parte, y para qué sirve cada medida.
pub const TAMANOS: [(&str, Option<u64>); 5] = [
    (t!("Entero"), None),
    (t!("25 MB, para el correo"), Some(25_000_000)),
    ("100 MB", Some(100_000_000)),
    ("1 GB", Some(1_000_000_000)),
    (t!("4 GB, para USB y tarjetas FAT"), Some(4_000_000_000)),
]; }

impl Pedido {
    /// Cómo hay que hacerlo.
    ///
    /// # Errors
    /// Lo que hay que cambiar antes.
    pub fn receta(&self) -> Result<Receta, String> {
        let clave = match self.clave.text.as_str() {
            "" => None,
            suya => Some(Clave::nueva(suya)?),
        };
        let receta = Receta {
            clase: self.clase,
            clave,
            trozo: TAMANOS.get(self.trozo).and_then(|(_, t)| *t),
        };
        match receta.por_que_no() {
            Some(no) => Err(crate::formato::mayuscula(no)),
            None => Ok(receta),
        }
    }
}

/// ¿Hay que volver a pintar lo que avanza? Solo cuando cambia lo que se lee.
pub(crate) fn latir(s: &mut State) -> bool {
    let va = |m: &Marcha| {
        let parte = m.parte().map_or(0, |p| (p * 100.0) as u32);
        parte + u32::from(m.rematando())
    };
    let suma = s
        .comprimidos
        .en_marcha
        .values()
        .map(|o| va(&o.marcha))
        .chain(s.biblioteca.marcha.iter().map(|m| va(m)))
        .chain(s.moviendo.values().map(|m| va(m)))
        .chain(s.mudando.iter().map(|m| va(&m.marcha)))
        .sum();
    std::mem::replace(&mut s.comprimidos.pintado, suma) != suma
}

/// ¿Cómo está el conjunto? Lo que menos avanzado va es lo que manda.
pub fn resumen(filas: &[Fila], j: &Juntas) -> String {
    let total = j.filas.len() + j.cuantos_faltan;
    let hechos = j.filas.iter().filter(|i| filas[**i].terminada()).count();
    let mut dicho = if hechos == total {
        tf!("{total} trozos")
    } else {
        tf!("{hechos} de {total} trozos")
    };
    // Mientras baja lo demás no lo dice nadie; con todo bajado lo cuenta ya su situación.
    if hechos < j.filas.len() {
        match &*j.faltan {
            [] => {}
            [uno] => dicho.push_str(&tf!(" · falta «{uno}»")),
            [uno, ..] => {
                let mas = j.cuantos_faltan - 1;
                dicho.push_str(&tf!(" · faltan «{uno}» y {mas} más"));
            }
        }
    }
    dicho
}

#[cfg(test)]
mod tests;
