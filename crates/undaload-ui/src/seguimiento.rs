//! Seguimiento de series: cada rato se mira qué episodios hay en las fuentes, se reúnen las copias de
//! los nuevos y se elige la mejor. Avisa, y solo lo descarga si la persona lo ha pedido en Ajustes.
//! Para lo que ya se bajó se sigue mirando un tiempo, por si aparece una copia claramente mejor.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use undaload_engines::fallos::HaFallado as _;
use undaload_engines::guardado;
use undaload_sources::publicacion::{self, Numero};
use undaload_sources::{Category, SourceKind};

use crate::consultor::{self, InfraRed};
use crate::eleccion::{self, Criterio, ESPERA, Lengua, Version};
use crate::motivo::Motivo;
use crate::seguidos::{self, Episodio, Mejora, PLAZO_MEJORA, Seguidos};
use crate::state::Resultado;

/// Donde se mira en cada vuelta si hay episodios: las que publican según salen y los índices
/// generales, que es donde aparecen las copias en español.
const DESCUBREN: [SourceKind; 0] = [];
/// Cada cuánto se pregunta a todas las fuentes por una copia mejor de un episodio.
const CADA_CUANTO_TODAS: i64 = 6 * 60 * 60;
/// Episodios de los que se avisa por serie en una vuelta: la primera vez no se vuelca el archivo.
const POR_SERIE: usize = 6;
/// Un episodio publicado más de esto antes de la última vez que se miró no es una novedad.
const RECIENTE: i64 = 4 * 24 * 60 * 60;
/// Identificadores que se recuerdan.
const MEMORIA: usize = 4_000;

/// Series elegidas, compartidas con la tarea de fondo.
pub type Series = Arc<Mutex<Vec<String>>>;

/// Lo ya enseñado, en disco. Sin ruta, solo se recuerda mientras la app está abierta.
#[derive(Default)]
pub struct Vistos {
    ruta: Option<PathBuf>,
    claves: Vec<String>,
}

impl Vistos {
    /// Lo apuntado, de lo más antiguo a lo más reciente.
    pub fn claves(&self) -> &[String] {
        &self.claves
    }

    /// Lee lo guardado en `ruta`.
    pub fn leer(ruta: Option<&Path>) -> Self {
        let claves = ruta
            .and_then(|r| guardado::leer(r, |b| serde_json::from_slice(b).ok()))
            .unwrap_or_default();
        Self {
            ruta: ruta.map(Path::to_path_buf),
            claves,
        }
    }

    /// Apunta algo como visto. Dice si es la primera vez.
    pub fn apuntar(&mut self, clave: String) -> bool {
        let nueva = !self.claves.contains(&clave);
        if nueva {
            self.claves.push(clave);
        }
        nueva
    }

    /// ¿Está apuntado?
    pub fn contiene(&self, clave: &str) -> bool {
        self.claves.iter().any(|c| c == clave)
    }

    /// Lo quita; dice si estaba.
    pub fn olvidar(&mut self, clave: &str) -> bool {
        let antes = self.claves.len();
        self.claves.retain(|c| c != clave);
        self.claves.len() < antes
    }

    /// Lo que lo guarda, para hacerlo donde se pueda esperar al disco. Nada, si no tiene dónde.
    pub(crate) fn por_guardar(&mut self) -> Option<impl FnOnce() + Send + 'static> {
        let sobran = self.claves.len().saturating_sub(MEMORIA);
        self.claves.drain(..sobran);
        let ruta = self.ruta.clone()?;
        let datos = serde_json::to_vec(&self.claves).ok()?;
        Some(move || {
            // Sin esta lista se repiten los avisos y, si se bajan solos, los episodios. De un fallo se sale en el siguiente
            // guardado: en memoria siguen apuntados.
            let _ = guardado::guardar_con_anterior(&ruta, &datos);
        })
    }

    /// Lo guarda en disco.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn intentar_guardar(&mut self) -> undaload_engines::Result<()> {
        let sobran = self.claves.len().saturating_sub(MEMORIA);
        self.claves.drain(..sobran);
        let Some(ruta) = &self.ruta else {
            return Ok(());
        };
        guardado::guardar_con_anterior(ruta, &serde_json::to_vec(&self.claves)?)
    }
}

/// La copia elegida, sabiendo de qué serie es: de eso depende si se avisa, se baja o se calla.
fn con_ficha(r: &Resultado) -> Resultado {
    let mut r = r.clone();
    consultor::poner_ficha(&mut r);
    r
}

/// Un episodio nuevo con la copia elegida.
#[derive(Clone, Debug)]
pub struct Novedad {
    /// Clave del episodio.
    pub episodio: String,
    /// La mejor copia.
    pub resultado: Resultado,
    /// Cumple el idioma pedido: se puede bajar sola.
    pub bajable: bool,
    /// Con qué se apunta el aviso cuando llegue.
    pub aviso: String,
}

/// Una copia claramente mejor que la que se tiene.
#[derive(Clone, Debug)]
pub struct Cambio {
    /// Clave del episodio.
    pub episodio: String,
    /// La mejor.
    pub resultado: Resultado,
}

/// Lo que ha dado una vuelta.
#[derive(Debug, Default)]
pub struct Ronda {
    /// Episodios de los que avisar.
    pub nuevos: Vec<Novedad>,
    /// Copias que merece la pena cambiar.
    pub cambios: Vec<Cambio>,
    /// Qué pasa con cada serie, por su nombre.
    pub motivos: BTreeMap<String, Motivo>,
    /// Cuándo hay que volver a mirar sin esperar a la vuelta siguiente.
    pub volver: Option<i64>,
}

/// Mira las fuentes y decide, de cada serie elegida.
pub async fn mirar(
    series: &Series,
    vistos: &Vistos,
    seguidos: &Seguidos,
    infra: &Arc<InfraRed>,
    ahora: i64,
) -> Ronda {
    let series = series
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let mut mirada = Mirada {
        vistos,
        seguidos,
        infra,
        ahora,
        ronda: Ronda::default(),
    };
    for serie in &series {
        mirada.serie(serie).await;
    }
    // Aquí no se apunta ningún aviso: lo hace la interfaz al recibirlo.
    let suya = seguidos::abrir(seguidos).por_guardar();
    let _ = suya.escribir();
    mirada.ronda
}

/// Cómo se puede llamar la serie en un título: como la eligió la persona y como más se conoce.
async fn nombres_de(serie: &str, infra: &InfraRed) -> Vec<String> {
    let mut nombres = vec![publicacion::nombre_llano(serie).join(" ")];
    for otro in consultor::otros_nombres(serie, infra).await.0 {
        let otro = publicacion::nombre_llano(&otro).join(" ");
        if !otro.is_empty() && !nombres.contains(&otro) {
            nombres.push(otro);
        }
    }
    nombres
}

/// Pregunta a la vez a todas las que sirven para descubrir. El booleano dice si alguna contestó.
async fn descubrir(
    nombres: &[String],
    seguidos: &Seguidos,
    infra: &Arc<InfraRed>,
) -> (Vec<Resultado>, bool) {
    let mut tareas = tokio::task::JoinSet::new();
    for nombre in nombres {
        a_las_suyas(&mut tareas, nombre, seguidos, infra);
        for kind in DESCUBREN {
            let (nombre, infra) = (nombre.clone(), infra.clone());
            tareas.spawn(async move { consultor::consultar(kind, &nombre, None, &infra).await });
        }
    }
    juntar(tareas).await
}

/// Lo mismo, a las fuentes que ha añadido la persona.
fn a_las_suyas(
    tareas: &mut tokio::task::JoinSet<Result<Vec<Resultado>, String>>,
    consulta: &str,
    seguidos: &Seguidos,
    infra: &Arc<InfraRed>,
) {
    let (indexadores, webs) = {
        let registro = seguidos::abrir(seguidos);
        (registro.indexadores.clone(), registro.webs.clone())
    };
    let categoria = Some(Category::Tv);
    if !indexadores.is_empty() {
        let consulta = consultor::consultar_indexadores(
            indexadores,
            consulta.to_owned(),
            categoria,
            infra.clone(),
        );
        tareas.spawn(async move { consulta.await.map(|lote| lote.resultados) });
    }
    if !webs.is_empty() {
        let consulta = crate::webs::consultar(
            webs,
            consulta.to_owned(),
            categoria,
            infra.clone(),
            |_, _| {},
            None,
        );
        tareas.spawn(async move { consulta.await.map(|lote| lote.resultados) });
    }
}

/// Todas las copias de un episodio, de todas las fuentes de series y de los indexadores propios.
async fn copias_de(
    nombre: &str,
    numero: &str,
    seguidos: &Seguidos,
    infra: &Arc<InfraRed>,
) -> Vec<Resultado> {
    let consulta = format!("{nombre} {}", numero.trim_start_matches('#'));
    let mut tareas = tokio::task::JoinSet::new();
    // Un vídeo suelto titulado como un episodio no es una copia del episodio.
    let fuentes = consultor::fuentes_para(Some(Category::Tv));
    for kind in fuentes.into_iter().filter(|k| !k.es_plataforma()) {
        let (consulta, infra) = (consulta.clone(), infra.clone());
        tareas.spawn(async move { consultor::consultar(kind, &consulta, None, &infra).await });
    }
    a_las_suyas(&mut tareas, &consulta, seguidos, infra);
    juntar(tareas).await.0
}

pub(crate) async fn juntar(
    mut tareas: tokio::task::JoinSet<Result<Vec<Resultado>, String>>,
) -> (Vec<Resultado>, bool) {
    let (mut lista, mut contesto) = (Vec::new(), false);
    while let Some(fin) = tareas.join_next().await {
        if let Ok(Ok(mas)) = fin {
            contesto = true;
            lista.extend(mas);
        }
    }
    (lista, contesto)
}

/// Qué parte de la serie es un resultado, si es de ella y no es un paquete de temporadas.
fn parte_de(nombres: &[String], r: &Resultado) -> Option<Numero> {
    // Las fuentes generales traen de todo con el mismo nombre.
    if matches!(
        r.hit.category,
        Category::Music | Category::Games | Category::Libros | Category::Adult
    ) {
        return None;
    }
    let p = eleccion::leida(r);
    let numero = p.numero?;
    let suya = nombres.contains(&p.serie);
    let paquete = matches!(numero, Numero::Temporadas { .. })
        || matches!(numero, Numero::Episodios { desde, hasta, .. } | Numero::Absoluto { desde, hasta } if hasta > desde + 1);
    (suya && !paquete).then_some(numero)
}

/// Las copias por la clave de su episodio.
fn agrupar(nombres: &[String], lista: Vec<Resultado>) -> BTreeMap<String, Vec<Resultado>> {
    let mut episodios: BTreeMap<String, Vec<Resultado>> = BTreeMap::new();
    let mut ya = HashSet::new();
    for r in lista {
        if let Some(numero) = parte_de(nombres, &r)
            && ya.insert(r.clave())
        {
            episodios.entry(numero.clave()).or_default().push(r);
        }
    }
    episodios
}

/// ¿Se le busca todavía una copia mejor?
fn por_mejorar(episodio: &Episodio, ahora: i64) -> bool {
    episodio.mejora == Mejora::Ninguna
        && episodio
            .copia
            .as_ref()
            .is_some_and(|c| c.id.is_some() && ahora - c.cuando < PLAZO_MEJORA)
}

/// Qué hacer con un episodio del que aún no se ha avisado.
#[derive(Debug)]
pub(crate) enum Fallo<'a> {
    Esperar(i64),
    Bajar(&'a Resultado, bool),
    Nada(Motivo),
}

pub(crate) fn resolver<'a>(
    copias: &'a [Resultado],
    criterio: &Criterio,
    desde: i64,
    ahora: i64,
) -> Fallo<'a> {
    let Some(mejor) = eleccion::elegir(copias, criterio) else {
        let sin_sitio = Criterio {
            libre: None,
            ..criterio.clone()
        };
        let sin_limite = Criterio {
            limite: Default::default(),
            ..criterio.clone()
        };
        return Fallo::Nada(if eleccion::elegir(copias, &sin_sitio).is_some() {
            Motivo::NoCabe
        } else if eleccion::elegir(copias, &sin_limite).is_some() {
            Motivo::SePasan
        } else {
            Motivo::SinNadie
        });
    };
    let version = Version::de(&eleccion::leida(mejor), criterio.idioma.as_deref());
    if !version.basta(criterio) && ahora - desde < ESPERA {
        return Fallo::Esperar(desde + ESPERA);
    }
    // Con un idioma dicho, lo que no lo trae se cuenta pero no se baja solo.
    Fallo::Bajar(
        mejor,
        criterio.idioma.is_none() || version.lengua != Lengua::Otra,
    )
}

/// Cuándo salió la primera copia, si alguna fuente lo dice.
fn salida(copias: &[Resultado]) -> Option<i64> {
    copias.iter().filter_map(|r| r.hit.added).min()
}

textos! { /// Lo que se añade a la marca cuando solo se avisó de una copia en otro idioma: la buena sigue
/// pendiente.
const OTRO_IDIOMA: &str = t!(" otro idioma"); }

/// Desde qué fecha de publicación cuenta un episodio: desde poco antes de la última vez que se miró,
/// por larga que haya sido la ausencia. El que ya se conocía y sigue pendiente no caduca tan pronto.
fn limite(ultima: Option<i64>, apuntado: Option<&Episodio>, ahora: i64) -> i64 {
    if apuntado.is_some_and(|e| ahora - e.desde < PLAZO_MEJORA) {
        return i64::MIN;
    }
    ultima.map_or(ahora, |u| u.min(ahora)) - RECIENTE
}

/// La marca con la que se apunta el aviso de un episodio, y cuándo salió, si aún hay que avisar.
fn por_avisar(
    vistos: &Vistos,
    avisados: &[String],
    clave: &str,
    copias: &[Resultado],
    limite: i64,
    ahora: i64,
) -> Option<(String, i64)> {
    let corregida = copias.iter().any(|r| eleccion::leida(r).revision > 0);
    let marca = if corregida {
        format!("{clave} corregida")
    } else {
        clave.to_owned()
    };
    if vistos.contiene(&marca) || avisados.contains(&marca) {
        return None;
    }
    // Mientras falte la del idioma pedido se espera lo mismo que a una copia mejor.
    let en_otro = avisados
        .iter()
        .any(|a| *a == format!("{marca}{OTRO_IDIOMA}"));
    let limite = if en_otro {
        limite.min(ahora - PLAZO_MEJORA)
    } else {
        limite
    };
    // Sin fecha en ninguna fuente no se sabe si es de hoy.
    let fecha = salida(copias).filter(|f| *f >= limite)?;
    Some((marca, fecha))
}

/// Lo que comparten las series de una misma vuelta.
struct Mirada<'a> {
    vistos: &'a Vistos,
    seguidos: &'a Seguidos,
    infra: &'a Arc<InfraRed>,
    ahora: i64,
    ronda: Ronda,
}

impl Mirada<'_> {
    async fn serie(&mut self, serie: &str) {
        let nombres = nombres_de(serie, self.infra).await;
        let (hallado, contesto) = descubrir(&nombres, self.seguidos, self.infra).await;
        let mut episodios = agrupar(&nombres, hallado);
        let nombre = &nombres[0];
        let prefijo = format!("{nombre} ");
        let (mejorar, criterio) = {
            let registro = seguidos::abrir(self.seguidos);
            // Lo que ya no sale en las fuentes pero aún puede mejorarse también se vuelve a preguntar.
            for (clave, episodio) in &registro.episodios {
                if por_mejorar(episodio, self.ahora)
                    && let Some(numero) = clave.strip_prefix(&prefijo)
                    // «silo stories s01e01» empieza por «silo » y es de otra serie.
                    && !numero.contains(' ')
                {
                    episodios.entry(numero.to_owned()).or_default();
                }
            }
            // Lo que se dijo de esta serie manda sobre lo de siempre.
            let criterio = crate::reglas::criterio_de(&registro.reglas, serie, &registro.criterio);
            (registro.mejorar, criterio)
        };
        let ultimo = episodios.values().filter_map(|c| salida(c)).max();
        let mut motivo = match ultimo {
            _ if !contesto => Motivo::SinFuentes,
            Some(fecha) => Motivo::Ultimo((self.ahora - fecha).max(0) / 86_400),
            None => Motivo::SinEpisodios,
        };
        // Se dice aunque ya se avisara: del último hay copias, pero ninguna se entiende.
        let sin_entender = criterio.idioma.is_some()
            && episodios
                .values()
                .filter(|c| salida(c).is_some() && salida(c) == ultimo)
                .any(|c| !entendible(c, &criterio));
        let ultima = seguidos::abrir(self.seguidos).miradas.get(nombre).copied();
        // Si el tope deja alguno para otra vuelta, la ventana no se puede cerrar todavía.
        let mut atrasados = false;
        let mut cuantos = 0;
        // De lo último a lo primero: si hay un tope, que se queden fuera los viejos.
        for (numero, mut copias) in episodios.into_iter().rev() {
            let clave = format!("{nombre} {numero}");
            let apuntado = seguidos::abrir(self.seguidos)
                .episodios
                .get(&clave)
                .cloned();
            // Una copia que el motor no llegó a aceptar no cuenta como tenida.
            let tenida = |e: &&Episodio| e.copia.as_ref().is_some_and(|c| c.id.is_some());
            if let Some(episodio) = apuntado.as_ref().filter(tenida) {
                if mejorar && por_mejorar(episodio, self.ahora) {
                    self.buscar_mejora(&nombres, &numero, copias, episodio, &criterio)
                        .await;
                }
                continue;
            }
            let desde_cuando = limite(ultima, apuntado.as_ref(), self.ahora);
            let avisados = apuntado.map(|e| e.avisados).unwrap_or_default();
            let Some((marca, fecha)) = por_avisar(
                self.vistos,
                &avisados,
                &clave,
                &copias,
                desde_cuando,
                self.ahora,
            ) else {
                continue;
            };
            if cuantos == POR_SERIE {
                atrasados = true;
                continue;
            }
            copias.extend(copias_de(nombre, &numero, self.seguidos, self.infra).await);
            copias.retain(|r| parte_de(&nombres, r).is_some_and(|n| n.clave() == numero));
            let desde = seguidos::abrir(self.seguidos)
                .episodio(&clave, self.ahora)
                .desde
                .min(fecha);
            let fallo = resolver(&copias, &criterio, desde, self.ahora);
            if !matches!(fallo, Fallo::Esperar(_)) {
                let elegida = match &fallo {
                    Fallo::Bajar(mejor, _) => Some(*mejor),
                    _ => None,
                };
                seguidos::abrir(self.seguidos)
                    .apuntar_no_elegidas(&clave, &copias, elegida, &criterio, self.ahora);
            }
            match fallo {
                Fallo::Esperar(hasta) => {
                    self.ronda.volver = Some(self.ronda.volver.map_or(hasta, |v| v.min(hasta)));
                    motivo = Motivo::Esperando;
                }
                Fallo::Nada(por) => motivo = por,
                Fallo::Bajar(mejor, bajable) => {
                    if !entendible(&copias, &criterio) {
                        motivo = Motivo::sin_idioma(criterio.idioma.as_deref());
                    }
                    let aviso = if bajable {
                        marca
                    } else {
                        format!("{marca}{OTRO_IDIOMA}")
                    };
                    // De la copia en otro idioma se avisa una sola vez.
                    if avisados.contains(&aviso) {
                        continue;
                    }
                    cuantos += 1;
                    self.ronda.nuevos.push(Novedad {
                        episodio: clave,
                        resultado: con_ficha(mejor),
                        bajable,
                        aviso,
                    });
                }
            }
        }
        if sin_entender {
            motivo = Motivo::sin_idioma(criterio.idioma.as_deref());
        }
        // Sin respuesta de ninguna fuente no se ha mirado nada.
        if contesto && !atrasados {
            seguidos::abrir(self.seguidos)
                .miradas
                .insert(nombre.clone(), self.ahora);
        }
        self.ronda.motivos.insert(serie.to_owned(), motivo);
    }

    /// Mira si de un episodio que ya se tiene ha salido algo claramente mejor.
    async fn buscar_mejora(
        &mut self,
        nombres: &[String],
        numero: &str,
        mut copias: Vec<Resultado>,
        episodio: &Episodio,
        criterio: &Criterio,
    ) {
        let Some(tenida) = &episodio.copia else {
            return;
        };
        // Si la que se tiene ya es de las buenas, basta con lo que se ve al descubrir; si no, se
        // pregunta a todas las fuentes, pero de tarde en tarde.
        let clave = format!("{} {numero}", nombres[0]);
        if !tenida.version.basta(criterio)
            && self.ahora - episodio.mirada_mejora >= CADA_CUANTO_TODAS
        {
            seguidos::abrir(self.seguidos)
                .episodio(&clave, self.ahora)
                .mirada_mejora = self.ahora;
            copias.extend(copias_de(&nombres[0], numero, self.seguidos, self.infra).await);
        }
        copias.retain(|r| parte_de(nombres, r).is_some_and(|n| n.clave() == numero));
        copias.retain(|r| {
            r.clave() != tenida.clave
                && Version::de(&eleccion::leida(r), criterio.idioma.as_deref())
                    .mejora_a(&tenida.version, criterio.pantalla)
        });
        if let Some(mejor) = eleccion::elegir(&copias, criterio) {
            self.ronda.cambios.push(Cambio {
                episodio: clave,
                resultado: con_ficha(mejor),
            });
        }
    }
}

/// Lo que ha salido de buscar unos episodios que faltaban.
#[derive(Debug)]
pub struct Buscados {
    pub serie: String,
    pub temporada: u32,
    /// La copia elegida y los episodios que trae de los que faltaban.
    pub elegidos: Vec<(Vec<u32>, Resultado)>,
    /// Los que no, y por qué.
    pub sin: Vec<(u32, Motivo)>,
}

/// Con menos episodios que estos, un paquete de la temporada entera trae casi todo repetido.
const PARA_UN_PAQUETE: usize = 3;

/// Busca unos episodios de una temporada y elige la mejor copia de cada uno, con los gustos de la persona. De lo que
/// hace tiempo que salió no se espera nada mejor. Apunta por qué no se eligieron las demás.
pub async fn buscar_los_que_faltan(
    serie: &str,
    temporada: u32,
    episodios: &[u32],
    seguidos: &Seguidos,
    infra: &Arc<InfraRed>,
    ahora: i64,
) -> Buscados {
    let nombres = nombres_de(serie, infra).await;
    let criterio = {
        let registro = seguidos::abrir(seguidos);
        crate::reglas::criterio_de(&registro.reglas, serie, &registro.criterio)
    };
    // Primero todas juntas: con una pregunta suelen salir casi todos.
    let mut todas = Vec::new();
    for nombre in &nombres {
        todas.extend(copias_de(nombre, &format!("s{temporada:02}"), seguidos, infra).await);
    }
    let mut reparto = Reparto::de(&nombres, temporada, episodios, &todas);
    let mut decididos = BTreeMap::new();
    for e in episodios {
        let numero = format!("s{temporada:02}e{e:02}");
        let bien = |copias: &[Resultado]| {
            matches!(
                resolver(copias, &criterio, i64::MIN / 2, ahora),
                Fallo::Bajar(_, true)
            )
        };
        if !bien(reparto.de_uno(*e)) {
            // Un índice enseña lo último: de este se pregunta por su número.
            let mas = copias_de(&nombres[0], &numero, seguidos, infra).await;
            reparto.sumar(&nombres, temporada, *e, mas);
        }
        let copias = reparto.de_uno(*e);
        let fin = match resolver(copias, &criterio, i64::MIN / 2, ahora) {
            Fallo::Bajar(mejor, true) => Ok(mejor.clone()),
            Fallo::Bajar(_, false) => Err(Motivo::sin_idioma(criterio.idioma.as_deref())),
            Fallo::Nada(_) if copias.is_empty() => Err(Motivo::SinEpisodios),
            Fallo::Nada(por) => Err(por),
            // Sin nada que esperar no pasa.
            Fallo::Esperar(_) => Err(Motivo::Esperando),
        };
        if !copias.is_empty() {
            let clave = format!("{} {numero}", nombres[0]);
            seguidos::abrir(seguidos).apuntar_no_elegidas(
                &clave,
                copias,
                fin.as_ref().ok(),
                &criterio,
                ahora,
            );
        }
        decididos.insert(*e, fin);
    }
    let suya = seguidos::abrir(seguidos).por_guardar();
    let _ = suya.escribir().ha_fallado("seguidos");
    let sueltos: Vec<u32> = decididos
        .iter()
        .filter(|(_, fin)| fin.is_err())
        .map(|(e, _)| *e)
        .collect();
    let mut elegidos: Vec<(Vec<u32>, Resultado)> = Vec::new();
    if sueltos.len() >= PARA_UN_PAQUETE
        && let Some(paquete) = reparto.paquete(&criterio)
    {
        for e in &sueltos {
            decididos.remove(e);
        }
        elegidos.push((sueltos, paquete.clone()));
    }
    let mut sin = Vec::new();
    for (e, fin) in decididos {
        match fin {
            // Una copia puede traer dos seguidos.
            Ok(r) => match elegidos.iter_mut().find(|(_, x)| x.clave() == r.clave()) {
                Some((suyos, _)) => suyos.push(e),
                None => elegidos.push((vec![e], r)),
            },
            Err(motivo) => sin.push((e, motivo)),
        }
    }
    Buscados {
        serie: serie.to_owned(),
        temporada,
        elegidos,
        sin,
    }
}

/// Las copias de una temporada, por el episodio que traen.
#[derive(Default)]
struct Reparto {
    de: BTreeMap<u32, Vec<Resultado>>,
    /// Las que traen la temporada entera, y con cuántos episodios se cuenta para saber si ocupan lo normal.
    enteras: Vec<Resultado>,
    episodios: u64,
}

impl Reparto {
    fn de(nombres: &[String], temporada: u32, episodios: &[u32], todas: &[Resultado]) -> Self {
        let mut suyo = Self {
            episodios: u64::from(episodios.iter().copied().max().unwrap_or(1)),
            ..Self::default()
        };
        for e in episodios {
            suyo.sumar(nombres, temporada, *e, todas.to_vec());
        }
        let mut ya = HashSet::new();
        suyo.enteras = todas
            .iter()
            .filter(|r| {
                let p = eleccion::leida(r);
                let entera = matches!(
                    p.numero,
                    Some(Numero::Temporadas { primera, ultima }) if primera == temporada && ultima == temporada
                );
                entera && nombres.contains(&p.serie) && ya.insert(r.clave())
            })
            .cloned()
            .collect();
        suyo
    }

    fn sumar(&mut self, nombres: &[String], temporada: u32, episodio: u32, mas: Vec<Resultado>) {
        let suyas = self.de.entry(episodio).or_default();
        for r in mas {
            let trae = matches!(
                parte_de(nombres, &r),
                Some(Numero::Episodios { temporada: t, desde, hasta })
                    if t == temporada && (desde..=hasta).contains(&episodio)
            );
            if trae && suyas.iter().all(|x| x.clave() != r.clave()) {
                suyas.push(r);
            }
        }
    }

    fn de_uno(&self, episodio: u32) -> &[Resultado] {
        self.de.get(&episodio).map_or(&[], Vec::as_slice)
    }

    /// La mejor de las enteras que cumple lo pedido. Lo más que se quiere de cada episodio se cuenta por episodio.
    fn paquete(&self, criterio: &Criterio) -> Option<&Resultado> {
        let mut suyo = criterio.clone();
        suyo.limite.bytes = criterio
            .limite
            .bytes
            .map(|b| b.saturating_mul(self.episodios));
        let vale = |r: &&Resultado| {
            let version = Version::de(&eleccion::leida(r), criterio.idioma.as_deref());
            eleccion::sirve(r, &suyo)
                && (criterio.idioma.is_none() || version.lengua != Lengua::Otra)
        };
        self.enteras.iter().filter(vale).max_by_key(|r| {
            let leida = &crate::entera::leido(r).publicacion;
            eleccion::nota(r, leida, self.episodios, criterio)
        })
    }
}

/// ¿Alguna copia se entiende en el idioma pedido?
fn entendible(copias: &[Resultado], criterio: &Criterio) -> bool {
    copias.iter().any(|r| {
        Version::de(&eleccion::leida(r), criterio.idioma.as_deref()).lengua != Lengua::Otra
    })
}

/// La serie de un resultado que es un episodio o una temporada: lo que se puede seguir.
pub fn serie_de(r: &Resultado) -> Option<&str> {
    let de_tele = matches!(r.hit.category, Category::Tv | Category::Anime);
    (de_tele && r.proyecto.is_none() && r.ficha.capitulo.is_some() && !r.ficha.titulo.is_empty())
        .then_some(r.ficha.titulo.as_str())
}

/// Clave del episodio que anuncia un título cualquiera: «silo s02e05». Una versión corregida (PROPER
/// o REPACK) cuenta como otra.
pub fn episodio(titulo: &str) -> Option<String> {
    let p = publicacion::leer(titulo, false);
    let numero = p.numero.filter(|n| n.uno_solo())?;
    let marca = if p.revision > 0 { " corregida" } else { "" };
    (!p.serie.is_empty()).then(|| format!("{} {}{marca}", p.serie, numero.clave()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capitulo(titulo: &str, added: i64) -> Resultado {
        let mut r = crate::escenas::resultado(
            titulo,
            SourceKind::DE_MUESTRA_CON_AVISOS,
            Category::Tv,
            1,
            10,
        );
        r.hit.added = Some(added);
        r
    }

    #[test]
    fn las_copias_se_juntan_por_episodio_y_no_entra_lo_de_otra_serie() {
        let nombres = vec!["silo".to_owned()];
        let grupos = agrupar(
            &nombres,
            vec![
                capitulo("Silo S03E04 1080p WEB h264", 1),
                capitulo("Silo.S03E04.720p.WEB", 1),
                capitulo("Silo Stories S01E01 1080p", 1),
                capitulo("Silo S03 Complete 1080p", 1),
                capitulo("Silo 3x05 [HDTV 720p][Castellano]", 1),
            ],
        );
        assert_eq!(grupos.keys().collect::<Vec<_>>(), ["s03e04", "s03e05"]);
        assert_eq!(grupos["s03e04"].len(), 2);
    }

    #[test]
    fn avisa_una_vez_de_cada_episodio_reciente_de_la_serie() {
        let ahora = 1_800_000_000;
        let vistos = Vistos::default();
        let grupos = agrupar(
            &["silo".to_owned()],
            vec![
                capitulo("Silo S03E04 1080p WEB h264", ahora - 60),
                capitulo("Silo.S03E04.720p.WEB", ahora - 60),
                capitulo("Silo Stories S01E01 1080p", ahora - 60),
                capitulo("Silo S01E01 1080p", ahora - RECIENTE - 1),
            ],
        );
        let avisos: Vec<String> = grupos
            .iter()
            .filter_map(|(numero, copias)| {
                por_avisar(
                    &vistos,
                    &[],
                    &format!("silo {numero}"),
                    copias,
                    ahora - RECIENTE,
                    ahora,
                )
            })
            .map(|(marca, _)| marca)
            .collect();
        assert_eq!(avisos, ["silo s03e04"]);
        let dados = [avisos[0].clone()];
        assert!(
            por_avisar(
                &vistos,
                &dados,
                "silo s03e04",
                &grupos["s03e04"],
                ahora - RECIENTE,
                ahora
            )
            .is_none()
        );
        // La versión corregida cuenta como otra.
        let corregida = [capitulo("Silo S03E04 PROPER 1080p", ahora)];
        assert!(
            por_avisar(
                &vistos,
                &dados,
                "silo s03e04",
                &corregida,
                ahora - RECIENTE,
                ahora
            )
            .is_some()
        );
    }

    #[test]
    fn un_aviso_que_no_llego_se_vuelve_a_dar_al_abrir_de_nuevo() {
        let ahora = 1_800_000_000;
        let carpeta = std::env::temp_dir().join(format!("undaload-aviso-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta temporal");
        let ruta = carpeta.join("seguidos.json");
        let copias = [capitulo("Silo S03E04 1080p", ahora)];
        // Lo que hace una vuelta: decidir y guardar, sin apuntar nada como avisado.
        let vuelta = || {
            let mut registro = seguidos::Registro::default();
            registro.leer(Some(&ruta));
            let avisados = registro.episodio("silo s03e04", ahora).avisados.clone();
            registro.guardar().expect("guardar");
            por_avisar(
                &Vistos::default(),
                &avisados,
                "silo s03e04",
                &copias,
                ahora - RECIENTE,
                ahora,
            )
        };
        let (marca, _) = vuelta().expect("hay que avisar");
        // La app se cierra antes de recibirlo: la siguiente vez sigue pendiente.
        assert!(vuelta().is_some());
        let mut registro = seguidos::Registro::default();
        registro.leer(Some(&ruta));
        registro.entregar("silo s03e04", &marca, ahora);
        registro.guardar().expect("guardar");
        assert!(vuelta().is_none(), "ya lo recibió: una sola vez");
        let _ = std::fs::remove_dir_all(carpeta);
    }

    #[test]
    fn la_copia_en_el_idioma_pedido_llega_aunque_antes_saliera_en_otro() {
        let ahora = 1_800_000_000;
        let criterio = Criterio {
            idioma: Some("es".to_owned()),
            ..Criterio::default()
        };
        let inglesa = [capitulo("Silo S03E04 1080p WEB", ahora)];
        let (marca, desde) = por_avisar(
            &Vistos::default(),
            &[],
            "silo s03e04",
            &inglesa,
            ahora - RECIENTE,
            ahora,
        )
        .expect("aviso");
        assert!(matches!(
            resolver(&inglesa, &criterio, desde, ahora + ESPERA),
            Fallo::Bajar(_, false)
        ));
        let dados = [format!("{marca}{OTRO_IDIOMA}")];
        // Cinco días después sale en castellano: la fecha más antigua sigue siendo la inglesa.
        let ambas = [
            inglesa[0].clone(),
            capitulo("Silo S03E04 1080p Castellano", ahora + 5 * 86_400),
        ];
        let luego = ahora + 5 * 86_400 + 60;
        let (otra_vez, desde) = por_avisar(
            &Vistos::default(),
            &dados,
            "silo s03e04",
            &ambas,
            luego - RECIENTE,
            luego,
        )
        .expect("sigue pendiente");
        assert_eq!(otra_vez, marca);
        assert!(matches!(
            resolver(&ambas, &criterio, desde, luego),
            Fallo::Bajar(r, true) if r.hit.title.contains("Castellano")
        ));
        // Ya avisado en el idioma pedido, no se repite.
        let dados = [dados[0].clone(), marca];
        assert!(
            por_avisar(
                &Vistos::default(),
                &dados,
                "silo s03e04",
                &ambas,
                luego - RECIENTE,
                luego,
            )
            .is_none()
        );
    }

    #[test]
    fn tras_una_ausencia_larga_cuenta_desde_la_ultima_vez_que_se_miro() {
        let ahora = 1_800_000_000;
        let dia = 86_400;
        let copias = [capitulo("Silo S03E04 1080p", ahora - 10 * dia)];
        let avisar = |desde_cuando| {
            por_avisar(
                &Vistos::default(),
                &[],
                "silo s03e04",
                &copias,
                desde_cuando,
                ahora,
            )
        };
        // Sin haber mirado nunca, o mirando hace nada, lo de hace diez días no es novedad.
        assert!(avisar(limite(None, None, ahora)).is_none());
        assert!(avisar(limite(Some(ahora - 1_800), None, ahora)).is_none());
        // Un mes sin abrir la app: sí.
        assert!(avisar(limite(Some(ahora - 30 * dia), None, ahora)).is_some());
        // El que ya se conocía y sigue pendiente no se pierde al avanzar la ventana.
        let apuntado = Episodio {
            desde: ahora - 2 * dia,
            ..Episodio::default()
        };
        assert!(avisar(limite(Some(ahora - 1_800), Some(&apuntado), ahora)).is_some());
    }

    #[test]
    fn de_lo_recien_salido_se_espera_a_una_buena_y_luego_se_toma_la_que_haya() {
        let ahora = 1_800_000_000;
        let criterio = Criterio::default();
        let flojas = [capitulo("Silo S03E04 720p WEB", ahora)];
        assert!(matches!(
            resolver(&flojas, &criterio, ahora, ahora + 60),
            Fallo::Esperar(h) if h == ahora + ESPERA
        ));
        assert!(matches!(
            resolver(&flojas, &criterio, ahora, ahora + ESPERA),
            Fallo::Bajar(_, true)
        ));
        let buena = [capitulo("Silo S03E04 1080p Castellano", ahora)];
        assert!(matches!(
            resolver(&buena, &criterio, ahora, ahora),
            Fallo::Bajar(_, true)
        ));
        // Quien pidió castellano no recibe sola una copia en otro idioma, pero se le cuenta.
        let en_castellano = Criterio {
            idioma: Some("es".to_owned()),
            ..Criterio::default()
        };
        assert!(matches!(
            resolver(&flojas, &en_castellano, ahora, ahora + ESPERA),
            Fallo::Bajar(_, false)
        ));
        let lleno = Criterio {
            libre: Some(10),
            ..Criterio::default()
        };
        let mut grande = buena.clone();
        grande[0].hit.size = Some(1_000);
        assert!(matches!(
            resolver(&grande, &lleno, ahora, ahora),
            Fallo::Nada(Motivo::NoCabe)
        ));
        // Con un máximo, la 4K y la que pesa de más no valen, y se dice por qué.
        let hasta = Criterio {
            limite: crate::reglas::Limite {
                lineas: Some(1080),
                bytes: Some(2_000_000_000),
            },
            pantalla: 2160,
            ..Criterio::default()
        };
        let de = |titulo: &str, bytes: Option<u64>| {
            let mut r = capitulo(titulo, ahora);
            r.hit.size = bytes;
            r
        };
        let mut copias = vec![
            de("Silo S03E04 2160p Castellano", Some(1_900_000_000)),
            de("Silo S03E04 1080p Castellano", Some(9_000_000_000)),
            de("Silo S03E04 1080p WEB Castellano", None),
        ];
        assert!(matches!(
            resolver(&copias, &hasta, ahora, ahora),
            Fallo::Nada(Motivo::SePasan)
        ));
        copias.push(de(
            "Silo S03E04 1080p WEB-DL Castellano",
            Some(1_800_000_000),
        ));
        assert!(matches!(
            resolver(&copias, &hasta, ahora, ahora),
            Fallo::Bajar(r, true) if r.hit.size == Some(1_800_000_000)
        ));
    }
}
